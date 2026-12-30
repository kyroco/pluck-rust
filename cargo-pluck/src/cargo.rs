//! What cargo is asked to do: name the project, build its test programs, and start each of them
//! through this program.

use crate::{build::Package, map::Map, run};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};

/// Set for the programs cargo starts, which are this one in its other roles.
pub const FOLDER: &str = "PLUCK_FOLDER";
/// The roles beside a test program: running its tests one by one, only listing them, or only
/// naming the functions in it.
pub const RUN: &str = "__run";
pub const LIST: &str = "__list";
pub const NAMES: &str = "__names";

/// The project as cargo describes it.
pub struct Project {
    pub root: PathBuf,
    /// Where Pluck keeps its files.
    pub folder: PathBuf,
    // Where cargo puts all that it builds and that isn't a finished program.
    build: PathBuf,
    pub crates: BTreeSet<String>,
    /// The source file of each target, by its package's folder and its name.
    pub files: BTreeMap<(String, String), String>,
    /// What can hold tests, by that source file.
    pub programs: BTreeMap<String, Program>,
    /// By the folder of each.
    pub packages: BTreeMap<PathBuf, Package>,
    // What to tell cargo to take every crate, or those that `default-members` names when the project
    // sets it. The others may be of a kind that can't be built here.
    every_crate: Vec<String>,
    pub sets_default: bool,
}

/// The targets that share a name in one package, such as a library and its program.
#[derive(Default)]
pub struct Program {
    /// The package's folder.
    pub folder: PathBuf,
    /// The source file of each, and whether it sits beside the library as a test does.
    pub sources: BTreeMap<PathBuf, bool>,
    picks: Vec<Pick>,
}

struct Pick {
    // What to tell cargo to test this one alone.
    args: Vec<String>,
    // The features without which cargo refuses it.
    features: BTreeSet<String>,
    // Whether cargo tests it unless it is told otherwise.
    usual: bool,
}

impl Program {
    /// How many of these cargo tests with these features on, unless it is told otherwise.
    pub fn usual(&self, on: &BTreeSet<String>) -> usize {
        self.picks.iter().filter(|pick| pick.usual && pick.features.is_subset(on)).count()
    }

    /// What to tell cargo to test these again as they were built. Those that need more features are
    /// left out, as cargo does, unless there is no other.
    pub fn again(&self, package: &Package, build: &str) -> (Vec<String>, Vec<String>) {
        let on = package.enabled(build);
        let mut options: Vec<String> = build.split_whitespace().map(String::from).collect();
        let mut picks: Vec<_> = self.picks.iter().filter(|pick| pick.features.is_subset(&on)).collect();
        if picks.is_empty() {
            picks = self.picks.iter().collect();
            let features: Vec<_> = picks.iter().flat_map(|pick| pick.features.iter().cloned()).collect();
            options.push(format!("--features={}", features.join(",")));
        }
        (picks.into_iter().flat_map(|pick| pick.args.clone()).collect(), options)
    }
}

/// What a run found, and whether cargo was content with it.
pub struct Found {
    pub map: Map,
    pub good: bool,
}

impl Found {
    // Cargo has said why already when it is not content, such as code that doesn't compile.
    fn with_tests(self) -> Result<Self, String> {
        if self.good && self.map.tests.is_empty() {
            return Err("there are no tests here".into());
        }
        Ok(self)
    }
}

/// Cargo compiles the project's own crates through this, and not the ones they depend on.
pub fn compile(rustc: &str, args: &[String]) -> Result<ExitCode, String> {
    let status = Command::new(rustc)
        .args(args)
        .args(["-Cinstrument-coverage", "-Cllvm-args=-enable-name-compression=false"])
        .status()
        .map_err(|why| format!("{rustc}: {why}"))?;
    Ok(if status.success() { ExitCode::SUCCESS } else { ExitCode::FAILURE })
}

/// Every test with its label. Nothing is counted, so these are the programs cargo builds anyway.
pub fn list(project: &Project, args: &[String]) -> Result<Found, String> {
    find(project, args, LIST)?.with_tests()
}

/// Every test with the functions it ran.
pub fn count(project: &Project, args: &[String]) -> Result<Found, String> {
    find(project, args, RUN)?.with_tests()
}

/// The same for the whole project.
pub fn count_all(project: &Project) -> Result<Found, String> {
    count(project, &project.every_crate)
}

/// The same for some test files of one package, which may have no tests left.
pub fn count_again(
    project: &Project,
    package: &Path,
    options: &[String],
    picks: &[String],
) -> Result<Found, String> {
    let manifest = package.join("Cargo.toml").to_string_lossy().into_owned();
    let args = ["--manifest-path".into(), manifest];
    find(project, &[&args, options, picks].concat(), RUN)
}

/// The project's functions, without running a test.
pub fn names(project: &Project) -> Result<Found, String> {
    find(project, &project.every_crate, NAMES)
}

fn find(project: &Project, args: &[String], role: &str) -> Result<Found, String> {
    let run = project.folder.join("run");
    if run.exists() {
        fs::remove_dir_all(&run).map_err(|why| format!("{}: {why}", run.display()))?;
    }
    fs::create_dir_all(&run).map_err(|why| format!("{}: {why}", run.display()))?;

    let picked = args.iter().take_while(|arg| *arg != "--").any(|arg| {
        let picks = ["--lib", "--bin", "--bins", "--test", "--tests", "--example", "--examples", "--bench"];
        picks.contains(&arg.split('=').next().unwrap_or(arg))
    });
    let mut cargo = cargo();
    cargo
        .arg("--config")
        .arg(format!("target.'cfg(all())'.runner = [{:?}, {role:?}]", me()?.to_string_lossy()))
        .args(["test", "--no-fail-fast"])
        // Examples in the documentation are compiled apart, without the counters.
        .args((!picked).then_some("--tests"))
        .args(args)
        .env(FOLDER, &run);
    if role != LIST {
        cargo
            .env("RUSTC_WORKSPACE_WRAPPER", me()?)
            .env("LLVM_PROFILE_FILE", run::NOWHERE)
            // The programs that count go here, or they would take the place of the project's own.
            // What the project depends on is shared, so it isn't compiled again.
            .env("CARGO_TARGET_DIR", project.folder.join("programs"))
            .env("CARGO_BUILD_BUILD_DIR", &project.build);
    }
    let status = cargo.status().map_err(|why| format!("cargo: {why}"))?;
    Ok(Found { map: Map::read(&run, project, args)?, good: status.success() })
}

fn me() -> Result<PathBuf, String> {
    env::current_exe().map_err(|why| why.to_string())
}

fn cargo() -> Command {
    Command::new(env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
}

pub fn project() -> Result<Project, String> {
    let out = cargo()
        .args(["metadata", "--no-deps", "--format-version", "1"])
        .output()
        .map_err(|why| format!("cargo: {why}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    let data: Value = serde_json::from_slice(&out.stdout).map_err(|why| why.to_string())?;
    let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
    let all = |value: &Value| value.as_array().cloned().unwrap_or_default();
    let mut project = Project {
        root: text(&data["workspace_root"]).into(),
        folder: Path::new(&text(&data["target_directory"])).join("pluck"),
        build: text(&data["build_directory"]).into(),
        crates: BTreeSet::new(),
        files: BTreeMap::new(),
        programs: BTreeMap::new(),
        packages: BTreeMap::new(),
        every_crate: vec!["--workspace".into()],
        sets_default: false,
    };
    let manifest = fs::read_to_string(project.root.join("Cargo.toml")).unwrap_or_default();
    if manifest.lines().any(|line| line.trim_start().starts_with("default-members")) {
        let chosen = all(&data["workspace_default_members"]);
        project.every_crate = chosen.iter().flat_map(|id| ["-p".into(), text(id)]).collect();
        project.sets_default = true;
    }
    let folder = |package: &Value| {
        let manifest = PathBuf::from(text(&package["manifest_path"]));
        manifest.parent().unwrap_or(&manifest).to_path_buf()
    };
    let packages = all(&data["packages"]);
    // By name, since a `[patch]` can put a package of the project where another one is asked for.
    let folders: BTreeMap<String, PathBuf> =
        packages.iter().map(|package| (text(&package["name"]), folder(package))).collect();
    for package in packages {
        let folder = folder(&package);
        let needs = all(&package["dependencies"]);
        let needs = needs.iter().filter_map(|one| folders.get(one["name"].as_str()?).cloned());
        let features = serde_json::from_value(package["features"].clone()).unwrap_or_default();
        let known = Package { name: text(&package["name"]), needs: needs.collect(), features };
        project.packages.insert(folder.clone(), known);

        for target in all(&package["targets"]) {
            let name = text(&target["name"]);
            let source = PathBuf::from(text(&target["src_path"]));
            let file = source.strip_prefix(&project.root).unwrap_or(&source).to_string_lossy().into_owned();
            let kind = text(&target["kind"][0]);
            let is_test = matches!(kind.as_str(), "test" | "bench" | "example");
            if !is_test && kind != "custom-build" {
                project.crates.insert(name.replace('-', "_"));
            }
            let key = (folder.to_string_lossy().into_owned(), name.replace('-', "_"));
            let file = project.files.entry(key).or_insert(file).clone();
            if kind == "custom-build" {
                continue;
            }
            let program = project.programs.entry(file).or_default();
            program.folder.clone_from(&folder);
            program.sources.insert(source, is_test);
            let pick = match kind.as_str() {
                "test" | "bench" | "example" | "bin" => vec![format!("--{kind}"), name],
                _ => vec!["--lib".into()],
            };
            let features = all(&target["required-features"]).iter().map(text).collect();
            program.picks.push(Pick { args: pick, features, usual: target["test"] == true });
        }
    }
    Ok(project)
}
