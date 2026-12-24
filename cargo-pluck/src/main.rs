//! `cargo pluck` runs a project's tests and shows which function each one runs.

mod map;
mod name;
mod record;
mod run;

use map::{Map, Project, Test};
use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};

/// Set for the programs cargo starts, which are this one in its two other roles.
pub const FOLDER: &str = "PLUCK_FOLDER";
const RUN: &str = "__run";
const SHOWN: usize = 5;
const USAGE: &str = "\
cargo pluck                      run the tests, and fail one that never runs the function it names
cargo pluck itall                map every function to the tests that call it
cargo pluck callers cart::total  list the tests that call a function

Everything after that goes to cargo test, such as -p shop, or -- total";

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let done = match (env::var_os(FOLDER), args.split_first()) {
        (Some(folder), Some((run, args))) if run == RUN && !args.is_empty() => {
            run::program(Path::new(&folder), &args[0], &args[1..])
        }
        (Some(_), Some((rustc, args))) if rustc != "pluck" => compile(rustc, args),
        (_, Some((pluck, args))) if pluck == "pluck" => pluck_tests(args),
        _ => pluck_tests(&args),
    };
    done.unwrap_or_else(|why| {
        eprintln!("cargo pluck: {why}");
        ExitCode::from(2)
    })
}

// Cargo compiles the project's own crates through this, and not the ones they depend on.
fn compile(rustc: &str, args: &[String]) -> Result<ExitCode, String> {
    let status = Command::new(rustc)
        .args(args)
        .args(["-Cinstrument-coverage", "-Cllvm-args=-enable-name-compression=false"])
        .status()
        .map_err(|why| format!("{rustc}: {why}"))?;
    Ok(if status.success() { ExitCode::SUCCESS } else { ExitCode::FAILURE })
}

fn pluck_tests(args: &[String]) -> Result<ExitCode, String> {
    let (what, asked, args) = match args {
        [help, ..] if ["--help", "-h", "help"].contains(&help.as_str()) => {
            println!("{USAGE}");
            return Ok(ExitCode::SUCCESS);
        }
        [itall, rest @ ..] if itall == "itall" => ("itall", "", rest),
        [callers, asked, rest @ ..] if callers == "callers" && !asked.starts_with('-') => {
            ("callers", asked.as_str(), rest)
        }
        [first, ..] if !first.starts_with('-') => {
            return Err(format!("this can't be read: {first}\n\n{USAGE}"));
        }
        rest => ("test", "", rest),
    };

    let (project, target, build) = project()?;
    let (folder, run) = (target.join("pluck"), target.join("pluck").join("run"));
    if run.exists() {
        fs::remove_dir_all(&run).map_err(|why| format!("{}: {why}", run.display()))?;
    }
    fs::create_dir_all(&run).map_err(|why| format!("{}: {why}", run.display()))?;

    let me = env::current_exe().map_err(|why| why.to_string())?;
    let picked = args.iter().take_while(|arg| *arg != "--").any(|arg| {
        let picks = ["--lib", "--bin", "--bins", "--test", "--tests", "--example", "--examples"];
        picks.contains(&arg.split('=').next().unwrap_or(arg))
    });
    let status = cargo()
        .arg("--config")
        .arg(format!("target.'cfg(all())'.runner = [{:?}, {RUN:?}]", me.to_string_lossy()))
        .args(["test", "--no-fail-fast"])
        // Examples in the documentation are compiled apart, without the counters.
        .args((!picked).then_some("--tests"))
        .args(args)
        .env("RUSTC_WORKSPACE_WRAPPER", &me)
        .env(FOLDER, &run)
        .env("LLVM_PROFILE_FILE", run::NOWHERE)
        // The programs that count go here, or they would take the place of the project's own.
        // What the project depends on is shared, so it isn't compiled again.
        .env("CARGO_TARGET_DIR", folder.join("programs"))
        .env("CARGO_BUILD_BUILD_DIR", build)
        .status()
        .map_err(|why| format!("cargo: {why}"))?;

    let map = Map::read(&run, &project)?;
    let wrong = wrong(&map);
    let failed = map.tests.iter().filter(|test| test.result == "failed").count();
    // Cargo has said why already, such as code that doesn't compile.
    if !status.success() {
        return Ok(ExitCode::FAILURE);
    }
    if map.tests.is_empty() {
        return Err("no test ran".into());
    }
    print!("{wrong}");
    match what {
        "itall" => itall(&map, &folder)?,
        "callers" => callers(&map, asked)?,
        _ => {
            let labeled = map.tests.iter().filter(|test| !test.labels.is_empty()).count();
            println!("\n{}, {failed} failed, {labeled} labeled", count(map.tests.len(), "test"));
        }
    }
    Ok(if failed == 0 && wrong.is_empty() { ExitCode::SUCCESS } else { ExitCode::FAILURE })
}

fn wrong(map: &Map) -> String {
    let mut out = String::new();
    for test in &map.tests {
        for label in test.labels.iter().filter(|label| !label.ran) {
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

fn itall(map: &Map, folder: &Path) -> Result<(), String> {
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
    for (function, tests) in &callers {
        for test in tests {
            let _ = writeln!(whole, "  {function}  {}", line(test, function));
        }
    }
    let _ = writeln!(whole, "\n{none}");
    uncalled.iter().for_each(|name| whole += &format!("  {name}\n"));
    let _ = writeln!(whole, "\n{alike}");
    same.iter().for_each(|one| whole += &group(one, usize::MAX));
    let file = folder.join("itall.txt");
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
    println!("\nThe whole map, with one function and one test on each line: {}", file.display());
    Ok(())
}

fn callers(map: &Map, asked: &str) -> Result<(), String> {
    let functions = map.named(asked);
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
    format!("{} {}{}", test.file, test.name, if labeled { " (labeled)" } else { "" })
}

fn count(number: usize, what: &str) -> String {
    format!("{number} {what}{}", if number == 1 { "" } else { "s" })
}

fn cargo() -> Command {
    Command::new(env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
}

// The project, and the folders where cargo puts finished programs and everything else it builds.
fn project() -> Result<(Project, PathBuf, PathBuf), String> {
    let out = cargo()
        .args(["metadata", "--no-deps", "--format-version", "1"])
        .output()
        .map_err(|why| format!("cargo: {why}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    let data: serde_json::Value = serde_json::from_slice(&out.stdout).map_err(|why| why.to_string())?;
    let text = |value: &serde_json::Value| value.as_str().unwrap_or_default().to_string();
    let root = PathBuf::from(text(&data["workspace_root"]));
    let (mut crates, mut files) = (BTreeSet::new(), BTreeMap::new());
    for package in data["packages"].as_array().into_iter().flatten() {
        let manifest = PathBuf::from(text(&package["manifest_path"]));
        let folder = manifest.parent().unwrap_or(&root).to_string_lossy().into_owned();
        for target in package["targets"].as_array().into_iter().flatten() {
            let name = text(&target["name"]).replace('-', "_");
            let source = PathBuf::from(text(&target["src_path"]));
            let source = source.strip_prefix(&root).unwrap_or(&source).to_string_lossy().into_owned();
            let kind = text(&target["kind"][0]);
            if !matches!(kind.as_str(), "test" | "bench" | "example" | "custom-build") {
                crates.insert(name.clone());
            }
            files.entry((folder.clone(), name)).or_insert(source);
        }
    }
    let folder = |name: &str| PathBuf::from(text(&data[name]));
    Ok((Project { crates, files }, folder("target_directory"), folder("build_directory")))
}
