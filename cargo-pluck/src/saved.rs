//! The map that stays between runs: one file with a line of JSON for each test file, in the format
//! that Pluck for Elixir writes too.
//!
//! `labels` holds the functions that each test names. Rust has no `setup_all`, so that list is
//! empty. A line whose fingerprint is empty holds only a part of what its file calls,
//! or some that is old.

use crate::{
    cargo::{Program, Project},
    map::{Map, Test},
};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Default)]
pub struct Line {
    pub fingerprint: String,
    pub tests: BTreeMap<String, Calls>,
}

#[derive(Default)]
pub struct Calls {
    pub functions: BTreeSet<String>,
    pub labels: BTreeSet<String>,
}

pub type Lines = BTreeMap<String, Line>;

impl Line {
    pub fn calls(&self, function: &str) -> bool {
        self.functions().any(|name| name == function)
    }

    pub fn functions(&self) -> impl Iterator<Item = &String> {
        self.tests.values().flat_map(|test| &test.functions)
    }

    fn read(line: &str) -> Option<(String, Self)> {
        let line: Value = serde_json::from_str(line).ok()?;
        let names = |list: &Value| -> BTreeSet<String> {
            list.as_array()
                .into_iter()
                .flatten()
                .filter_map(|name| Some(name.as_str()?.to_string()))
                .collect()
        };
        let tests = line["tests"].as_object()?.iter().map(|(test, functions)| {
            let calls = Calls { functions: names(functions), labels: names(&line["labels"][test]) };
            (test.clone(), calls)
        });
        let fingerprint = line["fingerprint"].as_str()?.to_string();
        Some((line["file"].as_str()?.to_string(), Self { fingerprint, tests: tests.collect() }))
    }

    fn write(&self, file: &str) -> String {
        let tests: BTreeMap<_, _> = self.tests.iter().map(|(test, calls)| (test, &calls.functions)).collect();
        let labels = self.tests.iter().filter(|(_, calls)| !calls.labels.is_empty());
        let labels: BTreeMap<_, _> = labels.map(|(test, calls)| (test, &calls.labels)).collect();
        let mut line =
            json!({"file": file, "fingerprint": self.fingerprint, "setup_all": [], "tests": tests});
        if !labels.is_empty() {
            line["labels"] = json!(labels);
        }
        format!("{line}\n")
    }
}

/// The tests that call a function, each as a line to show.
pub fn tests(lines: &Lines, function: &str) -> Vec<String> {
    let tests = lines.iter().flat_map(|(file, line)| line.tests.iter().map(move |test| (file, test)));
    let calls = tests.filter(|(_, (_, calls))| calls.functions.contains(function));
    calls.map(|(file, (test, calls))| shown(file, test, calls.labels.contains(function))).collect()
}

pub fn shown(file: &str, test: &str, labeled: bool) -> String {
    format!("{file} {test}{}", if labeled { " (labeled)" } else { "" })
}

fn path(project: &Project) -> PathBuf {
    project.folder.join("map.jsonl")
}

/// The lines by file, without those of test files that are gone.
pub fn read(project: &Project) -> Lines {
    let text = fs::read_to_string(path(project)).unwrap_or_default();
    text.lines().filter_map(Line::read).filter(|(file, _)| project.programs.contains_key(file)).collect()
}

/// Puts what a run found in the map. `prints` are the fingerprints from before the run, so what
/// changed meanwhile is out of date.
pub fn save(project: &Project, map: &Map, prints: &BTreeMap<String, String>) -> Result<(), String> {
    let mut lines = read(project);
    for (file, left_out) in &map.programs {
        let Some(print) = prints.get(file) else { continue };
        let mut line = Line { fingerprint: print.clone(), tests: BTreeMap::new() };
        let (ignored, ran): (Vec<&Test>, _) =
            map.tests.iter().filter(|test| test.file == *file).partition(|test| test.result == "ignored");
        for test in ran {
            // A library and a program of one name can each have a test of the same name.
            let calls = line.tests.entry(test.name.clone()).or_default();
            calls.functions.extend(test.calls.iter().cloned());
            calls.labels.extend(test.labels.iter().map(|label| label.function.clone()));
        }
        // What the other tests called stays, and is as current as it was.
        let mut old = lines.remove(file).unwrap_or_default();
        let current = old.fingerprint == *print;
        if !*left_out && !current {
            old.tests.retain(|name, _| ignored.iter().any(|test| test.name == *name));
        }
        old.tests.retain(|name, _| !line.tests.contains_key(name));
        if !current && (*left_out || !old.tests.is_empty()) {
            line.fingerprint.clear();
        }
        line.tests.extend(old.tests);
        lines.insert(file.clone(), line);
    }
    let text: String = lines.iter().map(|(file, line)| line.write(file)).collect();
    // Another run may read the map meanwhile, so it changes in one step.
    let new = path(project).with_extension(std::process::id().to_string());
    let problem = |why: io::Error| format!("{}: {why}", path(project).display());
    fs::write(&new, text).map_err(problem)?;
    fs::rename(&new, path(project)).map_err(problem)
}

/// The fingerprint of each test file: one short value that changes when the file does, or the
/// project's code that its tests can run. The first half stands for the file and the second for
/// the code.
///
/// The code is that of the file's own package, and of the project's packages that it depends on.
/// Nothing says which file a function is in, and a constant or a macro of another file can change
/// what it does.
pub fn fingerprints(project: &Project) -> BTreeMap<String, String> {
    let targets: BTreeSet<&Path> =
        project.programs.values().flat_map(|program| program.sources.keys()).map(PathBuf::as_path).collect();
    let code: BTreeMap<&Path, Code> =
        project.packages.keys().map(|folder| (folder.as_path(), Code::read(folder, &targets))).collect();
    let print = |(file, program): (&String, &Program)| {
        let own = program.sources.iter().flat_map(|(source, is_test)| own_files(source, *is_test)).collect();
        let mut rest = String::new();
        if program.sources.values().any(|is_test| *is_test) {
            rest += &code[program.folder.as_path()].helpers;
        }
        for folder in with_what_it_needs(&program.folder, project) {
            rest += &code[folder.as_path()].library;
        }
        (file.clone(), short(&hash(own)) + &short(&rest))
    };
    project.programs.iter().map(print).collect()
}

/// Whether two fingerprints are of the same file, whatever became of the code.
pub fn same_file(one: &str, other: &str) -> bool {
    one.get(..8) == other.get(..8)
}

struct Code {
    library: String,
    /// What sits beside the package's tests and is no test file, such as `tests/common/mod.rs`, or
    /// is part of another one, such as `tests/common.rs`.
    helpers: String,
}

impl Code {
    fn read(folder: &Path, targets: &BTreeSet<&Path>) -> Self {
        let mut files = BTreeSet::new();
        rust_files(folder, &mut files);
        let beside = ["tests", "benches", "examples"].map(|name| folder.join(name));
        let (tests, library): (BTreeSet<_>, _) =
            files.into_iter().partition(|file| beside.iter().any(|folder| file.starts_with(folder)));
        let targets: Vec<_> = targets.iter().filter(|target| target.starts_with(folder)).collect();
        let of_a_target = |file: &PathBuf| {
            targets.iter().any(|target| {
                let home = home(target).filter(|home| beside.iter().all(|one| one != home));
                file == *target || home.is_some_and(|home| file.starts_with(home))
            })
        };
        let named: BTreeSet<_> = tests.iter().flat_map(|file| names_files(file)).collect();
        let is_named = |file: &PathBuf| file.file_name().is_some_and(|name| named.contains(name));
        let helpers = tests.into_iter().filter(|file| !of_a_target(file) || is_named(file)).collect();
        Self { library: hash(library), helpers: hash(helpers) }
    }
}

// The other files that a file brings in, with `mod common;` or by their own name in quotes.
fn names_files(file: &Path) -> Vec<OsString> {
    let text = fs::read_to_string(file).unwrap_or_default();
    let modules = text.lines().filter_map(|line| line.trim().strip_suffix(';')?.rsplit_once("mod "));
    let modules = modules.map(|(_, name)| format!("{}.rs", name.trim()));
    let quoted = text.split('"').filter(|part| part.ends_with(".rs"));
    let quoted = quoted.filter_map(|part| part.rsplit(['/', '\\']).next()).map(String::from);
    modules.chain(quoted).map(OsString::from).collect()
}

/// How many functions of this name the project's code writes.
pub fn written(project: &Project, name: &str) -> usize {
    let mut files = BTreeSet::new();
    project.packages.keys().for_each(|folder| rust_files(folder, &mut files));
    let start = format!("fn {name}");
    let ends = |rest: &&str| !rest.starts_with(|next: char| next.is_alphanumeric() || next == '_');
    let count =
        |file| fs::read_to_string(file).unwrap_or_default().split(&start).skip(1).filter(ends).count();
    files.iter().map(count).sum()
}

// The folder of a test like `tests/cart/main.rs`, which brings the files beside it.
fn home(source: &Path) -> Option<&Path> {
    source.parent().filter(|_| source.file_name().is_some_and(|name| name == "main.rs"))
}

// The tests of a library or a program can be in any file of it.
fn own_files(source: &Path, is_test: bool) -> BTreeSet<PathBuf> {
    let mut files = BTreeSet::from([source.to_path_buf()]);
    if let Some(folder) = if is_test { home(source) } else { source.parent() } {
        rust_files(folder, &mut files);
    }
    files
}

fn with_what_it_needs(folder: &Path, project: &Project) -> BTreeSet<PathBuf> {
    let (mut found, mut next) = (BTreeSet::new(), vec![folder.to_path_buf()]);
    while let Some(folder) = next.pop() {
        if let Some(needs) = project.packages.get(&folder) {
            if found.insert(folder) {
                next.extend(needs.iter().cloned());
            }
        }
    }
    found
}

// Those of the package in this folder, and not of a package inside it or of what cargo built.
fn rust_files(folder: &Path, files: &mut BTreeSet<PathBuf>) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        // A link to a folder could lead back here.
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            let hidden = entry.file_name().to_string_lossy().starts_with('.');
            if !hidden && !path.join("CACHEDIR.TAG").exists() && !path.join("Cargo.toml").exists() {
                rust_files(&path, files);
            }
        } else if path.extension().is_some_and(|end| end == "rs") {
            files.insert(path);
        }
    }
}

fn hash(files: BTreeSet<PathBuf>) -> String {
    let mut all = md5::Context::new();
    for file in files {
        all.consume(file.to_string_lossy().as_bytes());
        all.consume(md5::compute(fs::read(&file).unwrap_or_default()).0);
    }
    format!("{:x}", all.finalize())
}

fn short(text: &str) -> String {
    format!("{:x}", md5::compute(text))[..8].to_string()
}
