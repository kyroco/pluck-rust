//! What a run found: the functions of the project, and the tests that call each one.

use crate::{cargo::Project, name::home};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

#[derive(Default)]
pub struct Test {
    pub name: String,
    pub file: String,
    pub result: String,
    pub labels: Vec<Label>,
    /// Why it names no function.
    pub reason: Option<String>,
    pub calls: BTreeSet<String>,
}

impl Test {
    /// Nobody has said what it checks, nor why it names nothing.
    pub fn is_bare(&self) -> bool {
        self.labels.is_empty() && self.reason.is_none()
    }
}

pub struct Label {
    pub function: String,
    /// The file and the line.
    pub place: String,
    pub ran: bool,
}

impl Label {
    pub fn file(&self) -> &str {
        self.place.rsplit_once(':').map_or(&self.place, |(file, _)| file)
    }
}

#[derive(Default)]
pub struct Map {
    pub tests: Vec<Test>,
    pub functions: BTreeSet<String>,
    /// The file of each test program that ran, and whether some of its tests were left out because
    /// of what `cargo test` was asked for.
    pub programs: BTreeMap<String, bool>,
}

impl Map {
    pub fn read(folder: &Path, project: &Project, asked: &[String], picked: bool) -> Result<Self, String> {
        let mut map = Map::default();
        let mut started: BTreeMap<String, usize> = BTreeMap::new();
        let ours = |name: &str| project.crates.contains(home(name)) && !in_tests(name);
        for file in fs::read_dir(folder).map_err(|why| why.to_string())?.flatten() {
            // A folder is what a program left behind that stopped with an error of its own.
            if file.path().is_dir() {
                continue;
            }
            let text = fs::read_to_string(file.path()).map_err(|why| why.to_string())?;
            let mut source = String::new();
            for line in text.lines() {
                let parts: Vec<_> = line.split('\t').collect();
                match parts[..] {
                    ["P", package, target] => {
                        let key = (package.to_string(), target.replace('-', "_"));
                        source = project.files.get(&key).cloned().unwrap_or_else(|| target.to_string());
                        map.programs.entry(source.clone()).or_default();
                        *started.entry(source.clone()).or_default() += 1;
                    }
                    ["S"] => {
                        map.programs.insert(source.clone(), true);
                    }
                    ["T", name, result] => map.tests.push(Test {
                        name: name.into(),
                        file: source.clone(),
                        result: result.into(),
                        ..Test::default()
                    }),
                    ["L", function, place, ran] => map.tests.last_mut().unwrap().labels.push(Label {
                        function: function.into(),
                        place: place.into(),
                        ran: ran == "true",
                    }),
                    ["R", reason] => map.tests.last_mut().unwrap().reason = Some(reason.into()),
                    ["C", name] if ours(name) => {
                        map.tests.last_mut().unwrap().calls.insert(name.into());
                    }
                    ["N", name] if ours(name) => {
                        map.functions.insert(name.into());
                    }
                    _ => {}
                }
            }
        }
        // `--lib` leaves out the tests of a program with the library's name.
        for (file, left_out) in &mut map.programs {
            let Some(program) = project.programs.get(file) else { continue };
            let on = project.enabled(&program.folder, asked.iter().map(String::as_str));
            // Nobody knows whether one that did not start was not asked for, or lacks a feature.
            *left_out |= started[file] < if picked { program.most() } else { program.usual(&on) };
        }
        map.tests.sort_by(|a, b| (&a.file, &a.name).cmp(&(&b.file, &b.name)));
        Ok(map)
    }

    pub fn callers(&self) -> BTreeMap<&str, Vec<&Test>> {
        let mut callers: BTreeMap<&str, Vec<&Test>> = BTreeMap::new();
        for test in &self.tests {
            for function in &test.calls {
                callers.entry(function).or_default().push(test);
            }
        }
        callers
    }

    /// Tests that ran exactly the same functions, those that share the most first. Each group's
    /// functions start with the ones fewest tests call, which say the most about it.
    pub fn same(&self) -> Vec<(Vec<&str>, Vec<&Test>)> {
        let callers = self.callers();
        let mut groups: BTreeMap<&BTreeSet<String>, Vec<&Test>> = BTreeMap::new();
        for test in self.tests.iter().filter(|test| !test.calls.is_empty()) {
            groups.entry(&test.calls).or_default().push(test);
        }
        let mut same: Vec<_> = groups
            .into_iter()
            .filter(|(_, tests)| tests.len() > 1)
            .map(|(functions, tests)| {
                let mut functions: Vec<_> = functions.iter().map(String::as_str).collect();
                functions.sort_by_key(|function| (callers[function].len(), *function));
                (functions, tests)
            })
            .collect();
        same.sort_by_key(|(functions, tests)| (usize::MAX - functions.len(), usize::MAX - tests.len()));
        same
    }
}

/// The functions someone means by a whole name or by the end of one.
pub fn named<'a>(functions: impl IntoIterator<Item = &'a String>, asked: &str) -> BTreeSet<&'a str> {
    let end = format!("::{asked}");
    let functions = functions.into_iter().map(String::as_str);
    functions.filter(|name| *name == asked || name.ends_with(&end)).collect()
}

// A helper beside the tests is no function of the project.
fn in_tests(name: &str) -> bool {
    let test =
        |part: &str| matches!(part, "test" | "tests") || part.ends_with("_test") || part.ends_with("_tests");
    name.split("::").any(test)
}
