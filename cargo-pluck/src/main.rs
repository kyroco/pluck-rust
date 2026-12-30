//! `cargo pluck` runs a project's tests and shows which function each one runs.

mod build;
mod callers;
mod cargo;
mod labels;
mod map;
mod name;
mod record;
mod run;
mod saved;

use cargo::{Found, Project, LIST, NAMES, RUN};
use map::{Map, Test};
use std::{collections::BTreeSet, env, fmt::Write as _, fs, path::Path, process::ExitCode};

const SHOWN: usize = 5;
const USAGE: &str = "\
cargo pluck                      run the tests, and fail one that never runs the function it names
cargo pluck tests cart::total    list the tests labeled for a function, a type or a module
cargo pluck tests                show the functions with the most tests, and the tests with no label
cargo pluck callers cart::total  list the tests that call a function, from the saved map, and run
                                 those of them that are out of date
cargo pluck itall                run the tests, and save the map of which functions each one calls
cargo pluck check                refuse new tests with neither a label nor a reason
    --one-file                   and those that are not in one file with their function's other tests
    --write-old-tests            write down the tests you have now, which it then leaves alone

`tests` and `check` run none of the tests, and `callers` runs them all when it has no map or when
something comes after the function.
Everything after that goes to cargo test, such as -p shop, or -- total";

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let done = match (env::var_os(cargo::FOLDER), args.split_first()) {
        (Some(folder), Some((role, args))) if role == NAMES && !args.is_empty() => {
            run::names(Path::new(&folder), &args[0])
        }
        (Some(folder), Some((role, args))) if (role == RUN || role == LIST) && !args.is_empty() => {
            run::program(Path::new(&folder), &args[0], &args[1..], role == LIST)
        }
        (Some(_), Some((rustc, args))) if rustc != "pluck" => cargo::compile(rustc, args),
        (_, Some((pluck, args))) if pluck == "pluck" => pluck_tests(args),
        _ => pluck_tests(&args),
    };
    done.unwrap_or_else(|why| {
        eprintln!("cargo pluck: {why}");
        ExitCode::from(2)
    })
}

fn pluck_tests(args: &[String]) -> Result<ExitCode, String> {
    let (what, rest) = match args {
        [help, ..] if ["--help", "-h", "help"].contains(&help.as_str()) => {
            println!("{USAGE}");
            return Ok(ExitCode::SUCCESS);
        }
        [first, rest @ ..] if !first.starts_with('-') => (first.as_str(), rest),
        rest => ("", rest),
    };
    let project = &cargo::project()?;
    match (what, rest) {
        ("", _) => count_calls(project, rest, |map| {
            let failed = map.tests.iter().filter(|test| test.result == "failed").count();
            let labeled = map.tests.iter().filter(|test| !test.labels.is_empty()).count();
            println!("\n{}, {failed} failed, {labeled} labeled", count(map.tests.len(), "test"));
            Ok(())
        }),
        ("itall", _) => {
            let prints = saved::fingerprints(project);
            count_calls(project, rest, |map| {
                saved::save(project, map, &prints, |folder| project.build(folder, rest))?;
                itall(project, map)
            })
        }
        ("callers", [asked]) if !asked.starts_with('-') => callers::from_map(project, asked),
        ("callers", [asked, rest @ ..]) if !asked.starts_with('-') => {
            count_calls(project, rest, |map| callers(map, asked))
        }
        ("tests", [asked, rest @ ..]) if !asked.starts_with('-') => {
            print!("{}", labels::of(&list(project, rest)?, asked));
            Ok(ExitCode::SUCCESS)
        }
        ("tests", _) => {
            print!("{}", labels::all(&list(project, rest)?, &project.root, &project.folder)?);
            Ok(ExitCode::SUCCESS)
        }
        ("check", _) => check(project, rest),
        _ => Err(format!("this can't be read: {}\n\n{USAGE}", args.join(" "))),
    }
}

fn check(project: &Project, args: &[String]) -> Result<ExitCode, String> {
    let mine = |arg: &&String| ["--one-file", "--write-old-tests"].contains(&arg.as_str());
    let asked = |option: &str| args.iter().any(|arg| arg == option);
    let map = list(project, &args.iter().filter(|arg| !mine(arg)).cloned().collect::<Vec<_>>())?;
    if asked("--write-old-tests") {
        print!("{}", labels::write_old_tests(&map, &project.root)?);
        return Ok(ExitCode::SUCCESS);
    }
    let (good, said) = labels::check(&map, &project.root, asked("--one-file"));
    print!("{said}");
    Ok(if good { ExitCode::SUCCESS } else { ExitCode::FAILURE })
}

fn list(project: &Project, args: &[String]) -> Result<Map, String> {
    let Found { map, good } = cargo::list(project, args)?;
    if good {
        Ok(map)
    } else {
        Err("the tests could not be listed, see above".into())
    }
}

// Runs the tests, says which labels are wrong, and shows what was asked for.
fn count_calls(
    project: &Project,
    args: &[String],
    show: impl Fn(&Map) -> Result<(), String>,
) -> Result<ExitCode, String> {
    let Found { map, good } = cargo::count(project, args)?;
    if !good {
        return Ok(ExitCode::FAILURE);
    }
    let wrong = wrong(&map);
    print!("{wrong}");
    show(&map)?;
    let good = wrong.is_empty() && map.tests.iter().all(|test| test.result != "failed");
    Ok(if good { ExitCode::SUCCESS } else { ExitCode::FAILURE })
}

fn wrong(map: &Map) -> String {
    let mut out = String::new();
    for test in &map.tests {
        // A test that was left out ran nothing.
        for label in test.labels.iter().filter(|label| !label.ran && test.result != "ignored") {
            let why = match map.functions.contains(&label.function) {
                true => "never ran it",
                false => "cargo pluck can't follow that one: it follows only this project's own functions",
            };
            let _ = writeln!(
                out,
                "\n{} {}\n  {}\n  This test is labeled as checking {}, and {why}.",
                test.file, test.name, label.place, label.function
            );
        }
    }
    out
}

fn itall(project: &Project, map: &Map) -> Result<(), String> {
    let (callers, same) = (map.callers(), map.same());
    let uncalled: Vec<&str> =
        map.functions.iter().map(String::as_str).filter(|name| !callers.contains_key(name)).collect();
    let none = format!("Functions that no test in this run calls: {}", uncalled.len());
    let alike = format!(
        "Tests that run exactly the same functions: {}, in {}. They may repeat each other or check \
         different things, so read them before you change one",
        same.iter().map(|(_, tests)| tests.len()).sum::<usize>(),
        count(same.len(), "group")
    );
    let group = |(functions, tests): &(Vec<&str>, Vec<&Test>), shown: usize| {
        let more = functions.len().saturating_sub(3);
        let more = if more > 0 { format!(" and {more} more") } else { String::new() };
        let named = functions.iter().take(3).copied().collect::<Vec<_>>().join(", ");
        let mut out = format!("  {} tests run {named}{more}\n", tests.len());
        tests.iter().take(shown).for_each(|test| out += &format!("    {} {}\n", test.file, test.name));
        if tests.len() > shown {
            out += &format!("    and {} more\n", tests.len() - shown);
        }
        out
    };

    let mut whole = String::from("Each function and a test that calls it\n");
    let lines = saved::read(project);
    let called: BTreeSet<_> = lines.values().flat_map(saved::Line::functions).collect();
    for function in called {
        for test in saved::tests(&lines, function) {
            let _ = writeln!(whole, "  {function}  {test}");
        }
    }
    let _ = writeln!(whole, "\n{none}");
    uncalled.iter().for_each(|name| whole += &format!("  {name}\n"));
    let _ = writeln!(whole, "\n{alike}");
    same.iter().for_each(|one| whole += &group(one, usize::MAX));
    let file = project.folder.join("itall.txt");
    fs::write(&file, whole).map_err(|why| format!("{}: {why}", file.display()))?;

    println!(
        "\ncargo pluck mapped {} and {}.",
        count(map.functions.len(), "function"),
        count(map.tests.len(), "test")
    );
    println!("\n{none}");
    uncalled.iter().take(SHOWN * 2).for_each(|name| println!("  {name}"));
    if uncalled.len() > SHOWN * 2 {
        println!("  and {} more", uncalled.len() - SHOWN * 2);
    }
    println!("\n{alike}");
    same.iter().take(SHOWN).for_each(|one| print!("{}", group(one, SHOWN)));
    if same.len() > SHOWN {
        println!("  and {} more groups", same.len() - SHOWN);
    }
    println!(
        "\nThe whole map, with one function and one test on each line: {}",
        file.strip_prefix(&project.root).unwrap_or(&file).display()
    );
    Ok(())
}

fn callers(map: &Map, asked: &str) -> Result<(), String> {
    let functions = map::named(&map.functions, asked);
    if functions.is_empty() {
        return Err(format!("this project has no function {asked}"));
    }
    let callers = map.callers();
    for function in functions {
        let tests = callers.get(function).map_or(&[][..], Vec::as_slice);
        println!("\nTests that call {function}: {}", tests.len());
        tests.iter().for_each(|test| println!("  {}", line(test, function)));
    }
    Ok(())
}

fn line(test: &Test, function: &str) -> String {
    let labeled = test.labels.iter().any(|label| label.function == function);
    saved::shown(&test.file, &test.name, labeled)
}

fn count(number: usize, what: &str) -> String {
    format!("{number} {what}{}", if number == 1 { "" } else { "s" })
}
