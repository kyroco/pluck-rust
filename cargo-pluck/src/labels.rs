//! What the labels say, without running a test: the tests of one function, where all the tests
//! are, and which new ones have no label.

use crate::{
    count,
    map::{Label, Map, Test},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
    fs,
    path::Path,
    process::Command,
};

const OLD_TESTS: &str = "pluck_old_tests.txt";
const SHOWN: usize = 10;

/// The tests labeled for a function or for everything in a module or a type.
pub fn of(map: &Map, asked: &str) -> String {
    let mut found: BTreeMap<&str, Vec<&Test>> = BTreeMap::new();
    for (test, label) in labels(map).filter(|(_, label)| within(&label.function, asked)) {
        found.entry(&label.function).or_default().push(test);
    }
    if found.is_empty() {
        return format!(
            "\nNo test is labeled as checking {asked}. That means nobody has looked yet, not that \
             nothing tests it. To list the tests that call a function, labeled or not:\n\n    \
             cargo pluck callers {asked}\n"
        );
    }
    let mut out = String::new();
    for (function, tests) in found {
        let _ = writeln!(out, "\nTests labeled as checking {function}: {}", tests.len());
        tests.iter().for_each(|test| out += &format!("  {} {}\n", test.file, test.name));
    }
    out
}

/// Where the tests are, on the screen and whole in a file.
pub fn all(map: &Map, root: &Path, folder: &Path) -> Result<String, String> {
    let mut files: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (_, label) in labels(map) {
        files.entry(&label.function).or_default().push(label.file());
    }
    let mut most: Vec<_> = files.into_iter().collect();
    most.sort_by_key(|(function, files)| (usize::MAX - files.len(), *function));
    let most: Vec<String> = most
        .iter()
        .map(|(function, files)| {
            let different: BTreeSet<_> = files.iter().collect();
            format!("{function}: {} in {}", count(files.len(), "test"), count(different.len(), "file"))
        })
        .collect();

    let line = |test: &Test| format!("{} {}", test.file, test.name);
    let why: Vec<String> = map
        .tests
        .iter()
        .filter_map(|test| test.reason.as_ref().map(|why| format!("{}: {why}", line(test))))
        .collect();
    let neither: Vec<String> = map.tests.iter().filter(|test| test.is_bare()).map(line).collect();

    let heading = "Functions with the most tests, where repeats hide";
    let file = folder.join("tests.txt");
    let whole = [
        section(heading, &most, usize::MAX),
        section("Tests that say why they name no function", &why, usize::MAX),
        section("Tests with neither", &neither, usize::MAX),
    ];
    fs::create_dir_all(folder)
        .and_then(|()| fs::write(&file, whole.concat()))
        .map_err(|why| format!("{}: {why}", file.display()))?;

    Ok(format!(
        "\nTests: {}. They name {}. {} none, and {} neither.\n{}\nAll of them, and the tests with no label: {}\n",
        map.tests.len(),
        count(most.len(), "function"),
        match why.len() {
            1 => "1 says why it names".to_string(),
            many => format!("{many} say why they name"),
        },
        match neither.len() {
            1 => "1 has".to_string(),
            many => format!("{many} have"),
        },
        section(heading, &most, SHOWN),
        file.strip_prefix(root).unwrap_or(&file).display()
    ))
}

/// Refuses each new test with neither a label nor a reason and, when asked, one that is not in the
/// file with the other tests of its function. The answer says whether all is well.
pub fn check(map: &Map, root: &Path, one_file: bool) -> (bool, String) {
    let old = fs::read_to_string(root.join(OLD_TESTS)).unwrap_or_default();
    let old: BTreeSet<&str> = old.lines().collect();
    let new = |test: &Test| !old.contains(key(test).as_str());

    let mut refused: Vec<String> = map
        .tests
        .iter()
        .filter(|test| test.is_bare() && new(test))
        .map(|test| {
            format!(
                "{}\n    names no function. Put #[checks(...)] above it, or #[unlabeled(\"why\")] if there is none to name.",
                key(test)
            )
        })
        .collect();
    if one_file {
        refused.extend(second_files(map, root, new));
    }
    if refused.is_empty() {
        return (true, format!("\nTests checked: {}\n", map.tests.len()));
    }
    let mut out = format!("\ncargo pluck refused {}:\n", refused.len());
    refused.iter().for_each(|one| out += &format!("\n  {one}\n"));
    if old.is_empty() {
        out += "\nTo leave the tests you already have alone, run this once and commit the file it writes:\n\n    \
                cargo pluck check --write-old-tests\n";
    }
    (false, out)
}

/// Writing it again would forgive every test added since.
pub fn write_old_tests(map: &Map, root: &Path) -> Result<String, String> {
    let file = root.join(OLD_TESTS);
    if file.exists() {
        return Err(format!("{} is already written", file.display()));
    }
    let lines: BTreeSet<String> = map.tests.iter().map(|test| key(test) + "\n").collect();
    fs::write(&file, lines.iter().map(String::as_str).collect::<String>())
        .map_err(|why| format!("{}: {why}", file.display()))?;
    Ok(format!("\nTests written to {OLD_TESTS}: {}. Commit the file.\n", lines.len()))
}

fn labels(map: &Map) -> impl Iterator<Item = (&Test, &Label)> {
    map.tests.iter().flat_map(|test| test.labels.iter().map(move |label| (test, label)))
}

fn key(test: &Test) -> String {
    format!("{} {}", test.file, test.name)
}

// `cart` holds `shop::cart::total`, and `Basket` holds `<shop::Basket as shop::Weigh>::weight`.
fn within(function: &str, asked: &str) -> bool {
    let path = |name: &str| format!("::{}::", name.replace(['<', '>', '&'], "").replace(" as ", "::"));
    path(function).contains(&path(asked))
}

fn section(heading: &str, lines: &[String], shown: usize) -> String {
    if lines.is_empty() {
        return String::new();
    }
    let mut out = format!("\n{heading}\n");
    lines.iter().take(shown).for_each(|line| out += &format!("  {line}\n"));
    if lines.len() > shown {
        out += &format!("  and {} more, in the file below\n", lines.len() - shown);
    }
    out
}

fn second_files(map: &Map, root: &Path, new: impl Fn(&Test) -> bool) -> Vec<String> {
    let mut functions: BTreeMap<&str, Vec<(&Test, &Label)>> = BTreeMap::new();
    for (test, label) in labels(map) {
        functions.entry(&label.function).or_default().push((test, label));
    }
    let mut refused = vec![];
    for (function, tests) in functions {
        let mut files: BTreeMap<&str, Vec<_>> = BTreeMap::new();
        tests.iter().for_each(|one| files.entry(one.1.file()).or_default().push(one));
        if files.len() < 2 {
            continue;
        }
        // The file that had a test for the function first: one with an old test, then the earliest
        // as git remembers it. Without git's answer it is the file with the most of them.
        let home = files
            .iter()
            .min_by_key(|(file, tests)| {
                let first = tests.iter().map(|(_, label)| written_at(root, &label.place)).min();
                (tests.iter().all(|(test, _)| new(test)), first, usize::MAX - tests.len(), **file)
            })
            .map(|(file, _)| *file)
            .unwrap_or_default();
        for (test, label) in tests.iter().filter(|(test, label)| label.file() != home && new(test)) {
            refused.push(format!(
                "{}\n    {} checks {function}, whose tests are in {home}. It belongs there.",
                key(test),
                label.place
            ));
        }
    }
    refused
}

// When the label was written, or the end of time when git can't tell.
fn written_at(root: &Path, place: &str) -> u64 {
    let (file, line) = place.rsplit_once(':').unwrap_or((place, "1"));
    Command::new("git")
        .args(["blame", "--porcelain", "-L", &format!("{line},{line}"), "--", file])
        .current_dir(root)
        // In a git hook, this would make git take the folder for the top of the repository.
        .env_remove("GIT_DIR")
        .output()
        .ok()
        .and_then(|out| {
            let said = String::from_utf8_lossy(&out.stdout).into_owned();
            said.lines().find_map(|line| line.strip_prefix("author-time ")?.parse().ok())
        })
        .unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pluck_rust::checks;

    #[checks(within)]
    #[test]
    fn a_function_is_found_by_its_end_its_module_or_its_type() {
        for asked in ["total", "cart::total", "shop::cart::total", "cart", "shop"] {
            assert!(within("shop::cart::total", asked), "{asked}");
        }
        for asked in ["Basket", "Weigh::weight", "weight"] {
            assert!(within("<shop::Basket as shop::Weigh>::weight", asked), "{asked}");
        }
        for asked in ["tot", "art::total", "shop::total", "total::cart"] {
            assert!(!within("shop::cart::total", asked), "{asked}");
        }
    }
}
