//! The map that stays between runs: one file with a line of JSON for each test file, in the format
//! that Pluck for Elixir writes too.
//!
//! `labels` holds the functions that each test names. Rust has no `setup_all`, so that list is
//! empty. A line whose fingerprint is empty holds only a part of what its file calls,
//! or some that is old. Some tests are only there in some builds, such as those of a feature, so
//! `builds` has what each build found, when there was one with options of its own.

use crate::{
    build::is_choice,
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

/// What each build of a test file found.
#[derive(Default)]
pub struct Line {
    pub builds: BTreeMap<String, Found>,
    // Those with a package or a feature that the project doesn't have now. Another branch may.
    gone: BTreeMap<String, Found>,
}

#[derive(Clone, Default)]
pub struct Found {
    /// That of the last run of the whole file.
    pub fingerprint: String,
    pub tests: BTreeMap<String, Calls>,
}

#[derive(Clone, Default)]
pub struct Calls {
    pub functions: BTreeSet<String>,
    pub labels: BTreeSet<String>,
}

pub type Lines = BTreeMap<String, Line>;

impl Found {
    fn read(of: &Value) -> Option<Self> {
        let names = |list: &Value| -> BTreeSet<String> {
            let names = list.as_array().into_iter().flatten().filter_map(Value::as_str);
            names.map(String::from).collect()
        };
        let tests = of["tests"].as_object()?.iter().map(|(test, functions)| {
            (test.clone(), Calls { functions: names(functions), labels: names(&of["labels"][test]) })
        });
        Some(Self { fingerprint: of["fingerprint"].as_str()?.into(), tests: tests.collect() })
    }

    fn write(&self) -> Value {
        let tests: BTreeMap<_, _> = self.tests.iter().map(|(test, calls)| (test, &calls.functions)).collect();
        let labels = self.tests.iter().filter(|(_, calls)| !calls.labels.is_empty());
        let labels: BTreeMap<_, _> = labels.map(|(test, calls)| (test, &calls.labels)).collect();
        let mut of = json!({"fingerprint": self.fingerprint, "tests": tests});
        if !labels.is_empty() {
            of["labels"] = json!(labels);
        }
        of
    }
}

impl Line {
    pub fn calls(&self, function: &str) -> bool {
        self.functions().any(|name| name == function)
    }

    pub fn functions(&self) -> impl Iterator<Item = &String> {
        self.builds.values().flat_map(|of| of.tests.values()).flat_map(|test| &test.functions)
    }

    pub fn is_current(&self, print: &str) -> bool {
        self.builds.values().all(|of| of.fingerprint == print)
    }

    // What all the builds found together.
    fn whole(&self) -> Found {
        let mut whole = Found::default();
        for (test, calls) in self.builds.values().flat_map(|of| &of.tests) {
            let both = whole.tests.entry(test.clone()).or_default();
            both.functions.extend(calls.functions.iter().cloned());
            both.labels.extend(calls.labels.iter().cloned());
        }
        let first = self.builds.values().next().map(|of| of.fingerprint.clone());
        whole.fingerprint = first.filter(|print| self.is_current(print)).unwrap_or_default();
        whole
    }

    fn read(line: &str, project: &Project) -> Option<(String, Self)> {
        let line: Value = serde_json::from_str(line).ok()?;
        let file = line["file"].as_str()?.to_string();
        let folder = &project.programs.get(&file)?.folder;
        let Some(written) = line["builds"].as_object() else {
            let builds = BTreeMap::from([(String::new(), Found::read(&line)?)]);
            return Some((file, Self { builds, ..Self::default() }));
        };
        let mut found = Self::default();
        for (build, of) in written {
            let there = project.left(build) == *build;
            let builds = if there { &mut found.builds } else { &mut found.gone };
            builds.insert(build.clone(), Found::read(of)?);
        }
        // What was built with something that is gone runs with the rest of it, or as a plain build does.
        for (build, of) in &found.gone {
            let mut left = project.left(build);
            if is_choice(&left) {
                if !found.builds.is_empty() {
                    continue;
                }
                left = project.plain(folder);
            }
            let old = || Found { fingerprint: String::new(), ..of.clone() };
            found.builds.entry(left).or_insert_with(old);
        }
        Some((file, found))
    }

    fn write(&self, file: &str) -> String {
        let mut line = self.whole().write();
        line["file"] = json!(file);
        line["setup_all"] = json!([]);
        if self.builds.keys().chain(self.gone.keys()).any(|build| !build.is_empty()) {
            line["builds"] =
                self.builds.iter().chain(&self.gone).map(|(build, of)| (build.clone(), of.write())).collect();
        }
        format!("{line}\n")
    }
}

/// The tests that call a function, each as a line to show.
pub fn tests(lines: &Lines, function: &str) -> Vec<String> {
    let mut found = vec![];
    for (file, line) in lines.iter().filter(|(_, line)| line.calls(function)) {
        let tests = line.whole().tests.into_iter().filter(|(_, calls)| calls.functions.contains(function));
        found.extend(tests.map(|(test, calls)| shown(file, &test, calls.labels.contains(function))));
    }
    found
}

pub fn shown(file: &str, test: &str, labeled: bool) -> String {
    format!("{file} {test}{}", if labeled { " (labeled)" } else { "" })
}

pub fn path(project: &Project) -> PathBuf {
    project.folder.join("map.jsonl")
}

/// The lines by file, without those of test files that are gone.
pub fn read(project: &Project) -> Lines {
    let text = fs::read_to_string(path(project)).unwrap_or_default();
    text.lines().filter_map(|line| Line::read(line, project)).collect()
}

/// Puts what a run found in the map. `prints` are the fingerprints from before the run, so what
/// changed meanwhile is out of date. `build` says how the tests of the package in a folder were built.
pub fn save(
    project: &Project,
    map: &Map,
    prints: &BTreeMap<String, String>,
    build: impl Fn(&Path) -> String,
) -> Result<(), String> {
    let mut lines = read(project);
    for (file, left_out) in &map.programs {
        let Some(print) = prints.get(file) else { continue };
        let build = build(&project.programs[file].folder);
        let line = lines.entry(file.clone()).or_default();
        let found = line.builds.entry(build.clone()).or_default();
        let (ignored, ran): (Vec<&Test>, _) =
            map.tests.iter().filter(|test| test.file == *file).partition(|test| test.result == "ignored");
        // What a test that was left out called stays, and is as current as it was.
        found.tests.retain(|name, _| {
            let is_ignored = ignored.iter().any(|test| test.name == *name);
            !ran.iter().any(|test| test.name == *name) && (*left_out || is_ignored)
        });
        if found.fingerprint != *print {
            let whole = !*left_out && found.tests.is_empty();
            found.fingerprint = if whole { print.clone() } else { String::new() };
        }
        for test in ran {
            // A library and a program of one name can each have a test of the same name.
            let calls = found.tests.entry(test.name.clone()).or_default();
            calls.functions.extend(test.calls.iter().cloned());
            calls.labels.extend(test.labels.iter().map(|label| label.function.clone()));
        }
        // A crate that was left out of the plain run since has another plain build now.
        let folder = &project.programs[file].folder;
        if !found.fingerprint.is_empty() && project.is_plain(folder, &build) {
            line.builds.retain(|one, _| *one == build || !project.is_plain(folder, one));
        }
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
        let mut rest = project.features.clone();
        if program.sources.values().any(|is_test| *is_test) {
            rest += &code[program.folder.as_path()].helpers;
        }
        for folder in project.with_what_it_needs(&program.folder) {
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
