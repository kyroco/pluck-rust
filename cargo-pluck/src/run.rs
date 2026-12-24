//! Stands between `cargo test` and one test program: runs each of its tests in a process of its
//! own, so that what ran can only have been run for that test.

use crate::{
    name::plain,
    record::{Names, Record},
};
use std::{
    collections::{BTreeSet, HashMap},
    env, fs,
    path::{Path, PathBuf},
    process::{Command, ExitCode, Output},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Mutex,
    },
    thread,
};

/// Where the profile of a process goes when nobody wants it.
pub const NOWHERE: &str = if cfg!(windows) { "NUL" } else { "/dev/null" };

/// Ends well even when a test failed, or cargo would add an error of its own for each program.
/// What this writes down says which tests failed.
pub fn program(folder: &Path, program: &str, args: &[String]) -> Result<ExitCode, String> {
    let (threads, args) = threads(args);
    let tests = list(program, &args)?;
    let whole = tests.is_none();
    let tests = tests.unwrap_or_else(|| vec![String::new()]);
    let kept: Vec<_> = args.iter().filter(|arg| arg.ends_with("ignored")).cloned().collect();

    let mine = folder.join(std::process::id().to_string());
    fs::create_dir_all(&mine).map_err(|why| format!("{}: {why}", mine.display()))?;
    let names = Mutex::new(HashMap::new());
    let lines = Mutex::new(vec![String::new(); tests.len()]);
    let next = AtomicUsize::new(0);
    let problem = Mutex::new(None);

    thread::scope(|scope| {
        for _ in 0..threads.min(tests.len()) {
            scope.spawn(|| loop {
                let at = next.fetch_add(1, Ordering::Relaxed);
                let Some(test) = tests.get(at) else { break };
                let mut command = command(program);
                if whole {
                    command.args(&args);
                } else {
                    command.args(&kept).args(["--exact", test]);
                }
                match one(&mut command, &mine.join(at.to_string()), test, &names) {
                    Ok(line) => lines.lock().unwrap()[at] = line,
                    Err(why) => *problem.lock().unwrap() = Some(why),
                }
            });
        }
    });
    if let Some(why) = problem.into_inner().unwrap() {
        return Err(why);
    }

    let known: BTreeSet<String> = names
        .into_inner()
        .unwrap()
        .into_values()
        .flat_map(|names: Names| names.into_values().map(|name| plain(&name)))
        .collect();
    let package = env::var("CARGO_MANIFEST_DIR").unwrap_or_default();
    let mut out = format!("P\t{package}\t{}\n", target(program));
    out.extend(lines.into_inner().unwrap());
    out.extend(known.iter().map(|name| format!("N\t{name}\n")));
    fs::write(mine.with_extension("txt"), out).map_err(|why| why.to_string())?;
    fs::remove_dir_all(&mine).map_err(|why| why.to_string())?;
    Ok(ExitCode::SUCCESS)
}

// The program's tests, or None when it doesn't answer the way Rust's own test programs do.
fn list(program: &str, args: &[String]) -> Result<Option<Vec<String>>, String> {
    let out = command(program)
        .args(args)
        .args(["--list", "--format", "terse"])
        .env("LLVM_PROFILE_FILE", NOWHERE)
        .output()
        .map_err(|why| format!("{program}: {why}"))?;
    let text = String::from_utf8_lossy(&out.stdout);
    let usual = |line: &str| line.ends_with(": test") || line.ends_with(": benchmark");
    if !out.status.success() || !text.lines().all(usual) {
        return Ok(None);
    }
    Ok(Some(text.lines().filter_map(|line| line.strip_suffix(": test")).map(String::from).collect()))
}

fn one(
    command: &mut Command,
    files: &Path,
    test: &str,
    names: &Mutex<HashMap<[u8; 16], Names>>,
) -> Result<String, String> {
    fs::create_dir_all(files).map_err(|why| why.to_string())?;
    let labels = files.join("labels");
    let out = command
        // One file for each process, since a test may start the project's own programs.
        .env("LLVM_PROFILE_FILE", files.join("%p.profraw"))
        .env("PLUCK_LABELS", &labels)
        .output()
        .map_err(|why| why.to_string())?;

    let mut ran = BTreeSet::new();
    for file in fs::read_dir(files).map_err(|why| why.to_string())?.flatten() {
        if file.path().extension().is_some_and(|end| end == "profraw") {
            let bytes = fs::read(file.path()).map_err(|why| why.to_string())?;
            // A process that was killed leaves an empty file.
            if bytes.is_empty() {
                continue;
            }
            let record = Record::read(&bytes)?;
            let key = record.key();
            let mut names = names.lock().unwrap();
            if let std::collections::hash_map::Entry::Vacant(new) = names.entry(key) {
                new.insert(record.names()?);
            }
            ran.extend(record.ran().iter().filter_map(|hash| names[&key].get(hash)).map(|name| plain(name)));
        }
    }

    let result = result(&out);
    let mut text = format!("T\t{test}\t{result}\n");
    for label in fs::read_to_string(&labels).unwrap_or_default().lines() {
        let (name, place) = label.split_once('\t').unwrap_or((label, ""));
        let name = plain(name);
        text += &format!("L\t{name}\t{place}\t{}\n", ran.contains(&name));
    }
    text.extend(ran.iter().map(|name| format!("C\t{name}\n")));
    if result == "failed" {
        let (said, warned) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        println!("\n---- {test} ----\n{said}{warned}");
    }
    fs::remove_dir_all(files).map_err(|why| why.to_string())?;
    Ok(text)
}

fn result(out: &Output) -> &'static str {
    let skipped = || String::from_utf8_lossy(&out.stdout).contains("0 passed; 0 failed; 1 ignored");
    match out.status.success() {
        false => "failed",
        true if skipped() => "ignored",
        true => "passed",
    }
}

// What cargo-pluck told cargo is not for a test that starts cargo itself.
fn command(program: &str) -> Command {
    let mut command = Command::new(program);
    command.env_remove("RUSTC_WORKSPACE_WRAPPER").env_remove(crate::FOLDER);
    command
}

fn threads(args: &[String]) -> (usize, Vec<String>) {
    let mut threads = env::var("RUST_TEST_THREADS").ok().and_then(|n| n.parse().ok());
    let mut kept = vec![];
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        if arg == "--test-threads" {
            threads = args.next().and_then(|n| n.parse().ok());
        } else if let Some(n) = arg.strip_prefix("--test-threads=") {
            threads = n.parse().ok();
        } else {
            kept.push(arg.clone());
        }
    }
    let threads = threads.unwrap_or_else(|| thread::available_parallelism().map_or(1, usize::from));
    (threads.max(1), kept)
}

// `names-0081622a75654a5c` is the program of the target `names`.
fn target(program: &str) -> String {
    let stem = PathBuf::from(program).file_stem().unwrap_or_default().to_string_lossy().into_owned();
    stem.rsplit_once('-').map_or(stem.clone(), |(name, _)| name.to_string())
}
