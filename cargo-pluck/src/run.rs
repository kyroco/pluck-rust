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

/// The file with the programs to start, one on each line, when not all of them are wanted. Cargo
/// can't be told to test the library of one package and still build it together with the others.
pub fn only(folder: &Path) -> PathBuf {
    folder.join("only").join("programs.txt")
}

/// Runs the tests of a program, or only lists them with their labels.
///
/// Ends well even when a test failed, or cargo would add an error of its own for each program.
/// What this writes down says which tests failed.
pub fn program(folder: &Path, program: &str, args: &[String], list_only: bool) -> Result<ExitCode, String> {
    let package = env::var("CARGO_MANIFEST_DIR").unwrap_or_default();
    let only = fs::read_to_string(only(folder)).unwrap_or_default();
    let me = format!("{package}\t{}", target(program).replace('-', "_"));
    if !only.is_empty() && !only.lines().any(|one| one == me) {
        return Ok(ExitCode::SUCCESS);
    }
    let (threads, args) = threads(args);
    let mine = folder.join(std::process::id().to_string());
    fs::create_dir_all(&mine).map_err(|why| format!("{}: {why}", mine.display()))?;
    let (tests, labels) = list(program, &args, &mine.join("labels"))?;
    let whole = tests.is_none();
    let some = !args.is_empty()
        && !list_only
        && (whole || list(program, &[], &mine.join("every"))?.0.as_ref() != tests.as_ref());
    let tests = tests.unwrap_or_else(|| vec![String::new()]);
    let kept: Vec<_> = args.iter().filter(|arg| arg.ends_with("ignored")).cloned().collect();

    let names = Mutex::new(HashMap::new());
    let lines = Mutex::new(vec![String::new(); tests.len()]);
    let next = AtomicUsize::new(0);
    let problem = Mutex::new(None);

    thread::scope(|scope| {
        for _ in 0..threads.min(tests.len()) {
            scope.spawn(|| loop {
                let at = next.fetch_add(1, Ordering::Relaxed);
                let Some(test) = tests.get(at) else { break };
                if list_only {
                    lines.lock().unwrap()[at] = written(test, "listed", &labels, &BTreeSet::new());
                    continue;
                }
                let mut command = command(program);
                if whole {
                    command.args(&args);
                } else {
                    command.args(&kept).args(["--exact", test]);
                }
                match one(&mut command, &mine.join(at.to_string()), test, &labels, &names) {
                    Ok(line) => lines.lock().unwrap()[at] = line,
                    Err(why) => *problem.lock().unwrap() = Some(why),
                }
            });
        }
    });
    if let Some(why) = problem.into_inner().unwrap() {
        return Err(why);
    }

    let mut out = format!("P\t{package}\t{}\n", target(program));
    if some {
        out += "S\n";
    }
    out.extend(lines.into_inner().unwrap());
    done(&mine, out, names)
}

/// Writes down the functions that a program holds, and runs none of its tests.
pub fn names(folder: &Path, program: &str) -> Result<ExitCode, String> {
    let mine = folder.join(std::process::id().to_string());
    fs::create_dir_all(&mine).map_err(|why| format!("{}: {why}", mine.display()))?;
    let names = Mutex::new(HashMap::new());
    one(command(program).arg("--list"), &mine.join("list"), "", &vec![], &names)?;
    done(&mine, String::new(), names)
}

fn done(mine: &Path, mut out: String, names: Mutex<HashMap<[u8; 16], Names>>) -> Result<ExitCode, String> {
    let names = names.into_inner().unwrap().into_values();
    let known: BTreeSet<String> =
        names.flat_map(|names| names.into_values().map(|name| plain(&name))).collect();
    out.extend(known.iter().map(|name| format!("N\t{name}\n")));
    fs::write(mine.with_extension("txt"), out).map_err(|why| why.to_string())?;
    fs::remove_dir_all(mine).map_err(|why| why.to_string())?;
    Ok(ExitCode::SUCCESS)
}

// What stands above the tests of a program: the test, `L` for a function or `R` for a reason, that
// function or reason, and the place.
type Labels = Vec<[String; 4]>;

// The program's tests and their labels. There is None for the tests when it doesn't answer the way
// Rust's own test programs do.
fn list(program: &str, args: &[String], file: &Path) -> Result<(Option<Vec<String>>, Labels), String> {
    let out = command(program)
        .args(args)
        .args(["--list", "--format", "terse"])
        .env("LLVM_PROFILE_FILE", NOWHERE)
        .env("PLUCK_LABELS", file)
        .output()
        .map_err(|why| format!("{program}: {why}"))?;
    let label = |line: &str| {
        let mut parts = line.splitn(4, '\t').map(String::from);
        // The first part of a test's name is its crate, which the program leaves out.
        let test = parts.next()?.split_once("::")?.1.to_string();
        Some([test, parts.next()?, parts.next()?, parts.next()?])
    };
    let labels = fs::read_to_string(file).unwrap_or_default().lines().filter_map(label).collect();

    let text = String::from_utf8_lossy(&out.stdout);
    let usual = |line: &str| line.ends_with(": test") || line.ends_with(": benchmark");
    if !out.status.success() || !text.lines().all(usual) {
        return Ok((None, labels));
    }
    let tests = text.lines().filter_map(|line| line.strip_suffix(": test")).map(String::from);
    Ok((Some(tests.collect()), labels))
}

fn one(
    command: &mut Command,
    files: &Path,
    test: &str,
    labels: &Labels,
    names: &Mutex<HashMap<[u8; 16], Names>>,
) -> Result<String, String> {
    fs::create_dir_all(files).map_err(|why| why.to_string())?;
    let out = command
        // One file for each process, since a test may start the project's own programs.
        .env("LLVM_PROFILE_FILE", files.join("%p.profraw"))
        .output()
        .map_err(|why| why.to_string())?;

    let ran = ran(files, names)?;
    let result = result(&out);
    let mut text = written(test, result, labels, &ran);
    text.extend(ran.iter().map(|name| format!("C\t{name}\n")));
    if result == "failed" {
        let (said, warned) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        println!("\n---- {test} ----\n{said}{warned}");
    }
    fs::remove_dir_all(files).map_err(|why| why.to_string())?;
    Ok(text)
}

// What the processes ran that left a profile in this folder.
fn ran(files: &Path, names: &Mutex<HashMap<[u8; 16], Names>>) -> Result<BTreeSet<String>, String> {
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
    Ok(ran)
}

// A program that is no test program of Rust's own is one test, with all the labels in it.
fn written(test: &str, result: &str, labels: &Labels, ran: &BTreeSet<String>) -> String {
    let mut text = format!("T\t{test}\t{result}\n");
    for [_, kind, what, place] in labels.iter().filter(|[of, ..]| test.is_empty() || of == test) {
        if kind == "R" {
            text += &format!("R\t{what}\n");
        } else {
            let name = plain(what);
            text += &format!("L\t{name}\t{place}\t{}\n", ran.contains(&name));
        }
    }
    text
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
    command.env_remove("RUSTC_WORKSPACE_WRAPPER").env_remove(crate::cargo::FOLDER);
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
