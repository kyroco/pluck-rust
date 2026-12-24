//! What cargo is asked to do: name the project, build its test programs, and start each of them
//! through this program.

use crate::{
    map::{Map, Project},
    run,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};

/// Set for the programs cargo starts, which are this one in its other roles.
pub const FOLDER: &str = "PLUCK_FOLDER";
/// The two roles beside a test program: running its tests one by one, or only listing them.
pub const RUN: &str = "__run";
pub const LIST: &str = "__list";

/// What a run found, whether cargo was content with it, and where Pluck keeps its files.
pub struct Found {
    pub map: Map,
    pub good: bool,
    pub root: PathBuf,
    pub folder: PathBuf,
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
pub fn list(args: &[String]) -> Result<Found, String> {
    find(args, LIST, |_, _, _| Ok(()))
}

/// Every test with the functions it ran.
pub fn count(args: &[String]) -> Result<Found, String> {
    find(args, RUN, |cargo, folder, build| {
        cargo
            .env("RUSTC_WORKSPACE_WRAPPER", me()?)
            .env("LLVM_PROFILE_FILE", run::NOWHERE)
            // The programs that count go here, or they would take the place of the project's own.
            // What the project depends on is shared, so it isn't compiled again.
            .env("CARGO_TARGET_DIR", folder.join("programs"))
            .env("CARGO_BUILD_BUILD_DIR", build);
        Ok(())
    })
}

fn find(
    args: &[String],
    role: &str,
    prepare: impl Fn(&mut Command, &Path, &Path) -> Result<(), String>,
) -> Result<Found, String> {
    let (project, target, build) = project()?;
    let (folder, run) = (target.join("pluck"), target.join("pluck").join("run"));
    if run.exists() {
        fs::remove_dir_all(&run).map_err(|why| format!("{}: {why}", run.display()))?;
    }
    fs::create_dir_all(&run).map_err(|why| format!("{}: {why}", run.display()))?;

    let picked = args.iter().take_while(|arg| *arg != "--").any(|arg| {
        let picks = ["--lib", "--bin", "--bins", "--test", "--tests", "--example", "--examples"];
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
    prepare(&mut cargo, &folder, &build)?;
    let status = cargo.status().map_err(|why| format!("cargo: {why}"))?;

    let map = Map::read(&run, &project)?;
    // Cargo has said why already when it is not content, such as code that doesn't compile.
    if status.success() && map.tests.is_empty() {
        return Err("there are no tests here".into());
    }
    Ok(Found { map, good: status.success(), root: project.root, folder })
}

fn me() -> Result<PathBuf, String> {
    env::current_exe().map_err(|why| why.to_string())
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
    Ok((Project { root, crates, files }, folder("target_directory"), folder("build_directory")))
}
