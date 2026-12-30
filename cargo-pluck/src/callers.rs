//! The tests that call a function, from the saved map. Only the test files that call it and are out
//! of date run again.

use crate::{
    build,
    cargo::{self, Found, Program, Project},
    count,
    map::named,
    saved::{self, Lines},
    wrong,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    process::ExitCode,
};

/// How many files are named when they may be many. Those that changed are all named.
const SHOWN: usize = 10;

pub fn from_map(project: &Project, asked: &str) -> Result<ExitCode, String> {
    let mut prints = saved::fingerprints(project);
    let mut lines = saved::read(project);
    let mut known = None;
    let (mut good, mut said) = (true, BTreeSet::new());

    // What cargo is to run again: the test files of each build, with the options that give it.
    let mut runs: BTreeMap<(&str, Vec<String>), BTreeSet<&str>> = BTreeMap::new();
    let functions = called(&lines, asked);
    for (file, line) in &lines {
        if functions.iter().any(|name| line.calls(name)) {
            for (build, _) in line.builds.iter().filter(|(_, of)| of.fingerprint != prints[file]) {
                let options = project.again(&project.programs[file].folder, build);
                runs.entry((build, options)).or_default().insert(file);
            }
        }
    }
    let nothing = lines.is_empty();
    let mut keep = |found: Found, build: &str| -> Result<Option<Found>, String> {
        if !found.good {
            return Ok(None);
        }
        let wrong = wrong(&found.map);
        // A file that runs once for each build says the same each time.
        if said.insert(wrong.clone()) {
            print!("{wrong}");
        }
        good &= wrong.is_empty() && found.map.tests.iter().all(|test| test.result != "failed");
        saved::save(project, &found.map, &prints, |_| build.into())?;
        Ok(Some(found))
    };
    if nothing {
        // Every crate that a plain run has is there, each in the plain build of whoever asks.
        let folder = project.usual.first().unwrap_or(&project.root);
        let Some(found) = keep(cargo::count_all(project)?, &project.plain(folder))? else {
            return Ok(ExitCode::FAILURE);
        };
        known = Some(found.map.functions);
    }
    let is_current = |file: &&str| lines[*file].builds.values().any(|of| of.fingerprint == prints[*file]);
    let mut answers = runs.is_empty() || runs.values().flatten().any(is_current);
    let mut broken = false;
    for ((build, options), files) in &runs {
        let mut found = cargo::count_again(project, options, files)?;
        let folder = files.first().map(|file| &project.programs[*file].folder);
        let all = folder.map(|folder| project.again_with_all(folder, build));
        if let Some(all) = all.filter(|all| !found.good && all != options && project.packages.len() > 1) {
            eprintln!("\nThe same with all the crates that it was mapped with:");
            found = cargo::count_again(project, &all, files)?;
        }
        // One that no longer compiles doesn't keep the others from answering.
        if keep(found, build)?.is_some() {
            answers = true;
            continue;
        }
        broken = true;
        if !build.is_empty() {
            eprintln!(
                "\nThese ran with the options that they were mapped with: {}\nIf those no longer work, \
                 remove {} and ask again.",
                build::shown(build),
                saved::path(project).display()
            );
        }
    }
    if !answers {
        return Ok(ExitCode::FAILURE);
    }
    if nothing || !runs.is_empty() {
        lines = saved::read(project);
        prints = saved::fingerprints(project);
    }

    let mut functions = called(&lines, asked);
    if functions.is_empty() && known.is_none() {
        let found = cargo::names(project)?;
        if !found.good {
            return Ok(ExitCode::FAILURE);
        }
        known = Some(found.map.functions);
    }
    let last = asked.rsplit("::").next().unwrap_or(asked);
    functions.extend(named(known.iter().flatten(), asked));
    if functions.is_empty() && !project.usual.is_empty() && saved::written(project, last) > 0 {
        return Err(format!(
            "the crates in this project's default-members have no function {asked}. For one of another \
             crate, name that crate too: cargo pluck callers {asked} -p <crate>"
        ));
    }
    if functions.is_empty() {
        return Err(format!("this project has no function {asked}"));
    }
    functions.iter().for_each(|function| print!("{}", answer(project, function, &lines, &prints)));
    // The map has no function that no test calls, and one of those may be meant too.
    let whole = functions.contains(asked);
    let all_known = known.is_some() && project.usual.is_empty();
    if !all_known && !whole && saved::written(project, last) > functions.len() {
        println!(
            "\nThere may be another {last}, which is not in the map. To see it, ask for its whole name."
        );
    }
    Ok(if good && !broken { ExitCode::SUCCESS } else { ExitCode::FAILURE })
}

fn called<'a>(lines: &'a Lines, asked: &str) -> BTreeSet<&'a str> {
    named(lines.values().flat_map(saved::Line::functions), asked)
}

fn answer(project: &Project, function: &str, lines: &Lines, prints: &BTreeMap<String, String>) -> String {
    let (mut old, mut changed, mut code, mut unknown) = (vec![], vec![], vec![], vec![]);
    for (file, line) in lines.iter().filter(|(file, line)| !line.is_current(&prints[*file])) {
        let mut made = line.builds.values().map(|of| of.fingerprint.as_str());
        let group = if line.calls(function) {
            &mut old
        } else if made.clone().any(str::is_empty) {
            &mut unknown
        } else if made.all(|print| saved::same_file(print, &prints[file])) {
            &mut code
        } else {
            &mut changed
        };
        group.push(file.as_str());
    }
    let is_usual = |program: &Program| program.usual(&project.enabled(&program.folder, [])) > 0;
    let new =
        project.programs.iter().filter(|(file, program)| is_usual(program) && !lines.contains_key(*file));
    unknown.extend(new.map(|(file, _)| file.as_str()));
    unknown.sort_unstable();

    let mut doubts = vec![];
    if !old.is_empty() {
        doubts.push(format!(
            "Not every test ran in these, or they changed meanwhile, so more tests may call it: {}. \
 An ignored test needs `cargo pluck itall -- --include-ignored`.",
            old.join(", ")
        ));
    }
    doubts.extend(may_call(&changed, ["changed since the map was saved"; 2], changed.len()));
    doubts.extend(may_call(&unknown, ["is not in the map yet", "are not in the map yet"], SHOWN));
    doubts.extend(may_call(&code, ["ran code that changed since the map was saved"; 2], SHOWN));

    let (all, what) = match (project.usual.is_empty(), project.packages.len()) {
        (false, _) => ("`cargo pluck itall -p` with the name of a crate", "its part"),
        (_, 1) => ("`cargo pluck itall`", "the whole map"),
        _ => ("`cargo pluck itall --workspace`", "the whole map"),
    };
    // The builds that a plain run doesn't bring up to date, of the files that are wanted.
    let builds = |wanted: &dyn Fn(&str, &saved::Line) -> bool| {
        let mut builds = BTreeSet::new();
        for (file, line) in lines.iter().filter(|(file, line)| wanted(file, line)) {
            let folder = &project.programs[file].folder;
            builds.extend(line.builds.keys().filter(|build| !project.is_plain(folder, build)));
        }
        let shown = |build: &String| match build::shown(build) {
            plain if plain.is_empty() => "no options".into(),
            shown => format!("`{shown}`"),
        };
        builds.into_iter().map(shown).collect::<Vec<_>>().join(" or ")
    };
    // A plain build may have tests that no other has.
    let other = builds(&|file, line| {
        let program = &project.programs[file];
        is_usual(program) && !line.builds.keys().any(|build| project.is_plain(&program.folder, build))
    });
    // These are not in a plain build at all.
    let needing = project.programs.iter().filter(|(file, program)| {
        // One that ran may have no tests.
        let ran = lines.get(*file).is_some_and(|line| {
            let on = |build: &String| {
                project.enabled(&program.folder, build::words(build).iter().map(String::as_str))
            };
            line.builds.iter().any(|(build, of)| !of.tests.is_empty() || program.usual(&on(build)) > 0)
        });
        program.most() > 0 && !is_usual(program) && !ran
    });
    let needing: Vec<_> = needing.map(|(file, _)| file.as_str()).collect();
    let current = match (doubts.is_empty(), other.is_empty() && needing.is_empty()) {
        (true, true) => " The map is current.",
        (true, false) => " The map is current for the builds that it has.",
        _ => "",
    };
    if !doubts.is_empty() {
        doubts.push(format!("{all} brings {what} up to date."));
        let stale = builds(&|file, line| !line.is_current(&prints[file]));
        if !stale.is_empty() {
            doubts.push(format!(
                "Some tests were mapped with {stale}, so run it with that too, at the top of the project."
            ));
        }
    } else if !other.is_empty() {
        let plain = match project.usual.is_empty() {
            true => all,
            false => {
                "`cargo pluck itall` at the top of the project, or `-p` with a crate that it leaves out,"
            }
        };
        let more = format!("{plain} adds what a plain build has.");
        doubts.push(format!("Some test files were mapped only with {other}. {more}"));
    }

    if !needing.is_empty() {
        doubts.push(format!(
            "Not in the map, since `required-features` keeps them out of a plain build: {}. \
             `cargo pluck itall --features` with those adds them.",
            first(&needing, SHOWN)
        ));
    }

    let tests = saved::tests(lines, function);
    let calls = if tests.len() == 1 { "calls" } else { "call" };
    let mut out = format!("\n{} {calls} {function}.{current}\n", count(tests.len(), "test"));
    tests.iter().for_each(|test| out += &format!("  {test}\n"));
    doubts.iter().for_each(|doubt| out += &format!("\n{doubt}\n"));
    out
}

fn may_call(files: &[&str], [one, many]: [&str; 2], shown: usize) -> Option<String> {
    let why = if files.len() == 1 { format!("file {one}") } else { format!("files {many}") };
    (!files.is_empty())
        .then(|| format!("{} other test {why} and may call it too: {}.", files.len(), first(files, shown)))
}

fn first(files: &[&str], shown: usize) -> String {
    let more = files.len().saturating_sub(shown);
    let more = if more > 0 { format!(" and {more} more") } else { String::new() };
    files.iter().take(shown).copied().collect::<Vec<_>>().join(", ") + &more
}
