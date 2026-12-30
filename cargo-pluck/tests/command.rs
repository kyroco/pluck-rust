//! Runs the built command on a copy of the small project beside this file.

use std::{env, fs, path::Path, process::Command};

const SHOP: &str = concat!(env!("CARGO_TARGET_TMPDIR"), "/shop");
const BUILT: &str = concat!(env!("CARGO_TARGET_TMPDIR"), "/built");
const TRACE: &str = concat!(env!("CARGO_TARGET_TMPDIR"), "/trace");

fn pluck(args: &[&str]) -> (bool, String) {
    run(Command::new(env!("CARGO_BIN_EXE_cargo-pluck")).arg("pluck").args(args))
}

fn run(command: &mut Command) -> (bool, String) {
    command.current_dir(SHOP).env("CARGO_TARGET_DIR", BUILT).env("LEAVE_A_TRACE", TRACE);
    let out = command.env_remove("GIT_DIR").output().unwrap();
    let said = String::from_utf8(out.stdout).unwrap();
    (out.status.success(), said + &String::from_utf8_lossy(&out.stderr))
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    // Whoever tried the shop by hand left a build in it.
    for file in fs::read_dir(from).unwrap().flatten().filter(|file| file.file_name() != "target") {
        let to = to.join(file.file_name());
        if file.path().is_dir() {
            copy(&file.path(), &to);
        } else {
            fs::copy(file.path(), to).unwrap();
        }
    }
}

// One test, since the runs share a build folder and would only wait for each other.
#[pluck_rust::unlabeled("runs the built program, and calls no function itself")]
#[test]
fn the_shop() {
    let _ = (fs::remove_dir_all(SHOP), fs::remove_file(TRACE));
    copy(Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/shop")), Path::new(SHOP));
    let manifest = Path::new(SHOP).join("Cargo.toml");
    let here = concat!(env!("CARGO_MANIFEST_DIR"), "/../pluck-rust");
    let text = fs::read_to_string(&manifest).unwrap();
    fs::write(manifest, text.replace("path = \"../../../pluck-rust\"", &format!("path = {here:?}"))).unwrap();

    lists_the_labels_and_runs_nothing();
    fails_a_wrong_label_and_leaves_the_program_alone();
    shows_who_calls_what();
    refuses_new_tests();
}

fn lists_the_labels_and_runs_nothing() {
    let (good, said) = pluck(&["tests", "cart::total"]);
    assert!(good, "{said}");
    let total = "\nTests labeled as checking shop::cart::total: 2\n  \
                 tests/right.rs an_empty_cart_costs_nothing\n  \
                 tests/right.rs another_thread_counts\n";
    assert!(said.contains(total), "{said}");

    let (_, said) = pluck(&["tests", "cart"]);
    let rounded = "\nTests labeled as checking shop::cart::rounded: 1\n  \
                   src/lib.rs cart::tests::a_whole_price_stays\n";
    assert!(said.contains(rounded) && said.contains(total), "{said}");

    let (good, said) = pluck(&["tests", "checkout::cancel"]);
    assert!(good && said.contains("\nNo test is labeled as checking checkout::cancel."), "{said}");
    assert!(said.contains("\n    cargo pluck callers checkout::cancel\n"), "{said}");

    let (good, said) = pluck(&["tests"]);
    assert!(good, "{said}");
    let where_they_are =
        "\nTests: 11. They name 9 functions. 1 says why it names none, and 1 has neither.\n\n\
         Functions with the most tests, where repeats hide\n  \
         shop::checkout::refund: 3 tests in 2 files\n  \
         shop::cart::total: 2 tests in 1 file\n";
    assert!(said.contains(where_they_are), "{said}");
    let whole = fs::read_to_string(format!("{BUILT}/pluck/tests.txt")).unwrap();
    assert!(whole.contains("\n  tests/right.rs leaves_a_trace: writes a file, and calls no function\n"));
    assert!(whole.contains("\nTests with neither\n  tests/right.rs the_receipt_says_what_you_paid\n"));

    assert!(!Path::new(TRACE).exists(), "a test ran");
}

fn fails_a_wrong_label_and_leaves_the_program_alone() {
    let (built, said) = run(Command::new(env!("CARGO")).arg("build"));
    assert!(built, "{said}");
    let program = format!("{BUILT}/debug/shop{}", env::consts::EXE_SUFFIX);
    let before = fs::read(&program).unwrap();

    let (good, said) = pluck(&[]);
    assert!(before == fs::read(&program).unwrap(), "the shop's own program is not the one cargo built");
    assert!(Path::new(TRACE).exists(), "no test ran");
    assert!(!good, "{said}");
    assert!(said.contains("\n11 tests, 0 failed, 9 labeled\n"), "{said}");
    assert!(said.contains("tests/wrong.rs never_refunds\n  tests/wrong.rs:4\n"), "{said}");
    assert!(said.contains("labeled as checking shop::checkout::refund, and never ran it."), "{said}");
    assert!(said.contains("core::str::len, and cargo pluck can't follow that one"), "{said}");
    assert_eq!(said.matches("This test is labeled").count(), 2, "{said}");

    let (good, said) = pluck(&["--test", "right", "--", "receipt"]);
    assert!(good && said.contains("\n1 test, 0 failed, 0 labeled\n"), "{said}");
}

fn shows_who_calls_what() {
    let (good, said) = pluck(&["callers", "cart::total", "--test", "right"]);
    assert!(good, "{said}");
    let callers = "\nTests that call shop::cart::total: 4\n  \
                   tests/right.rs an_empty_cart_costs_nothing (labeled)\n  \
                   tests/right.rs another_thread_counts (labeled)\n  \
                   tests/right.rs the_receipt_says_what_you_paid\n  \
                   tests/right.rs the_shops_own_program_counts\n";
    assert!(said.contains(callers), "{said}");

    // Another crate's function, and a set-up that tests share: each test ran it for itself.
    let (_, said) = pluck(&["callers", "take", "--test", "right"]);
    let callers = "\nTests that call bank::take: 2\n  \
                   tests/right.rs the_receipt_says_what_you_paid\n  \
                   tests/right.rs the_shops_own_program_counts\n";
    assert!(said.contains(callers), "{said}");
    let (_, said) = pluck(&["callers", "bank::open", "--test", "right"]);
    let callers = "\nTests that call bank::open: 2\n  \
                   tests/right.rs an_empty_cart_costs_nothing\n  \
                   tests/right.rs the_receipt_says_what_you_paid\n";
    assert!(said.contains(callers), "{said}");

    let (_, said) = pluck(&["itall"]);
    assert!(said.contains("cargo pluck mapped 12 functions and 11 tests."), "{said}");
    assert!(said.contains("no test in this run calls: 1\n  shop::checkout::cancel\n"), "{said}");
    assert!(said.contains("the same functions: 2, in 1 group."), "{said}");
    assert!(said.contains("  2 tests run shop::cart::rounded, shop::cart::total\n"), "{said}");

    let (good, said) = pluck(&["callers", "cart::gone"]);
    assert!(!good && said.contains("this project has no function cart::gone"), "{said}");
}

fn refuses_new_tests() {
    let bare = "\n  tests/right.rs the_receipt_says_what_you_paid\n    names no function.";
    let (good, said) = pluck(&["check"]);
    assert!(!good && said.contains("cargo pluck refused 1:\n") && said.contains(bare), "{said}");
    assert!(said.contains("cargo pluck check --write-old-tests"), "{said}");

    // Nobody knows which file was first, so it is the one with the most tests for the function.
    let (_, said) = pluck(&["check", "--one-file"]);
    assert!(said.contains("cargo pluck refused 2:\n") && said.contains(bare), "{said}");
    let second = "\n  tests/right.rs not_now\n    tests/right.rs:44 checks shop::checkout::refund, \
                  whose tests are in tests/wrong.rs. It belongs there.\n";
    assert!(said.contains(second), "{said}");

    git(&["init", "-q"], "");
    for (file, year) in [("tests/right.rs", "2020"), ("tests/wrong.rs", "2021")] {
        git(&["add", file], "");
        git(&["commit", "-qm", file], &format!("{year}-01-01T12:00:00Z"));
    }
    let (_, said) = pluck(&["check", "--one-file"]);
    assert!(said.contains("cargo pluck refused 3:\n"), "{said}");
    assert_eq!(said.matches("whose tests are in tests/right.rs. It belongs there.").count(), 2, "{said}");

    let (good, said) = pluck(&["check", "--write-old-tests"]);
    assert!(good && said.contains("Tests written to pluck_old_tests.txt: 11."), "{said}");
    let (good, said) = pluck(&["check", "--write-old-tests"]);
    assert!(!good && said.contains("is already written"), "{said}");
    let (good, said) = pluck(&["check", "--one-file"]);
    assert!(good && said.contains("\nTests checked: 11\n"), "{said}");

    let new = "#[test]\nfn bare() {}\n\n\
               #[pluck_rust::checks(shop::cart::total)]\n#[test]\nfn elsewhere() {}\n";
    fs::write(Path::new(SHOP).join("tests/new.rs"), new).unwrap();
    let (good, said) = pluck(&["check"]);
    assert!(!good && said.contains("cargo pluck refused 1:\n\n  tests/new.rs bare\n"), "{said}");
    let (_, said) = pluck(&["check", "--one-file"]);
    assert!(said.contains("cargo pluck refused 2:\n"), "{said}");
    assert!(
        said.contains("\n  tests/new.rs elsewhere\n    tests/new.rs:4 checks shop::cart::total"),
        "{said}"
    );
}

fn git(args: &[&str], date: &str) {
    let who = ["user.name=Made", "user.email=made@example.com", "core.hooksPath=/dev/null"];
    let who = who.iter().chain(&["commit.gpgsign=false"]).flat_map(|one| ["-c", one]);
    let mut command = Command::new("git");
    command.args(who).args(args).env("GIT_AUTHOR_DATE", date).env("GIT_COMMITTER_DATE", date);
    let (good, said) = run(&mut command);
    assert!(good, "{said}");
}
