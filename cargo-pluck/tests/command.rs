//! Runs the built command on a copy of the small project beside this file.

use std::{collections::BTreeMap, env, fs, path::Path, process::Command};

const SHOP: &str = concat!(env!("CARGO_TARGET_TMPDIR"), "/shop");
const BUILT: &str = concat!(env!("CARGO_TARGET_TMPDIR"), "/built");
const MAP: &str = concat!(env!("CARGO_TARGET_TMPDIR"), "/built/pluck/map.jsonl");
const TRACE: &str = concat!(env!("CARGO_TARGET_TMPDIR"), "/trace");

fn pluck(args: &[&str]) -> (bool, String) {
    pluck_with("", args)
}

fn pluck_with(flags: &str, args: &[&str]) -> (bool, String) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_cargo-pluck"));
    run(command.env("RUSTFLAGS", flags).arg("pluck").args(args))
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
    let _ = (fs::remove_dir_all(SHOP), fs::remove_file(TRACE), fs::remove_file(MAP));
    copy(Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/shop")), Path::new(SHOP));
    let manifest = Path::new(SHOP).join("Cargo.toml");
    let here = concat!(env!("CARGO_MANIFEST_DIR"), "/../pluck-rust");
    let text = fs::read_to_string(&manifest).unwrap();
    fs::write(manifest, text.replace("path = \"../../../pluck-rust\"", &format!("path = {here:?}"))).unwrap();

    lists_the_labels_and_runs_nothing();
    fails_a_wrong_label_and_leaves_the_program_alone();
    shows_who_calls_what();
    keeps_one_map_of_every_test_file();
    answers_from_the_map();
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

// The line of each test file in the saved map.
fn saved() -> BTreeMap<String, serde_json::Value> {
    let text = fs::read_to_string(MAP).unwrap();
    let lines = text.lines().map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap());
    lines.map(|line| (line["file"].as_str().unwrap().to_string(), line)).collect()
}

fn change(file: &str, from: &str, to: &str) {
    let file = Path::new(SHOP).join(file);
    let text = fs::read_to_string(&file).unwrap();
    assert!(text.contains(from), "{text}");
    fs::write(file, text.replacen(from, to, 1)).unwrap();
}

// OSS-30 S4
fn keeps_one_map_of_every_test_file() {
    let (good, said) = pluck(&["itall"]);
    assert!(good || said.contains("never_refunds"), "{said}");
    let before = saved();
    assert_eq!(before.keys().collect::<Vec<_>>(), ["src/lib.rs", "tests/right.rs", "tests/wrong.rs"]);
    let receipt = &before["tests/right.rs"]["tests"]["the_receipt_says_what_you_paid"];
    assert!(receipt.as_array().unwrap().contains(&"bank::take".into()), "{receipt}");

    let refund = "assert_eq!(checkout::refund(1), 1);";
    change("tests/wrong.rs", refund, "checkout::cancel();");
    pluck(&["itall", "--test", "wrong"]);
    let mut later = saved();
    let wrong = later.insert("tests/wrong.rs".into(), before["tests/wrong.rs"].clone()).unwrap();
    assert_eq!(later, before);
    assert_eq!(wrong["tests"]["refunds"], serde_json::json!(["shop::checkout::cancel"]));

    // One test of the file: the others keep what they called.
    pluck(&["itall", "--test", "wrong", "--", "never_refunds"]);
    assert_eq!(saved()["tests/wrong.rs"], wrong);
    change("tests/wrong.rs", "checkout::cancel();", refund);
}

// OSS-9. Cargo names each test program that it starts.
fn answers_from_the_map() {
    let started = |said: &str| {
        let files = ["src/lib.rs", "tests/right.rs", "tests/wrong.rs"];
        files.into_iter().filter(|file| said.contains(&format!("{file} ("))).collect::<Vec<_>>()
    };
    let map = ["bank/src/lib.rs", "src/lib.rs", "tests/right.rs", "tests/wrong.rs"];
    let refunds = "\n1 test calls shop::checkout::refund. The map is current.\n  \
                   tests/wrong.rs refunds (labeled)\n";

    // S5: with no map, all the tests run, also those of the other crates.
    fs::remove_file(MAP).unwrap();
    let (_, said) = pluck(&["callers", "checkout::refund"]);
    assert!(said.contains(refunds), "{said}");
    assert_eq!(started(&said), ["src/lib.rs", "tests/right.rs", "tests/wrong.rs"], "{said}");
    assert_eq!(saved().keys().collect::<Vec<_>>(), map);

    // S1: nothing changed, so no test runs.
    let (good, said) = pluck(&["callers", "checkout::refund"]);
    assert!(good && said.contains(refunds) && started(&said).is_empty(), "{said}");
    let (good, said) = pluck(&["callers", "checkout::cancel"]);
    assert!(good && said.contains("\n0 tests call shop::checkout::cancel. The map is current.\n"), "{said}");
    assert!(!said.contains("test result"), "{said}");
    let (good, said) = pluck(&["callers", "cart::gone"]);
    assert!(!good && said.contains("this project has no function cart::gone"), "{said}");

    // S2: a test file that calls it changed.
    change("tests/wrong.rs", "fn refunds()", "fn pays_back()");
    let (_, said) = pluck(&["callers", "checkout::refund"]);
    assert!(said.contains(&refunds.replace("wrong.rs refunds", "wrong.rs pays_back")), "{said}");
    assert_eq!(started(&said), ["tests/wrong.rs"], "{said}");

    // The same for a test that only some builds have: it runs again as it was built.
    change("Cargo.toml", "[workspace]", "[features]\nslow = []\n\n[workspace]");
    let slow = "#[cfg(feature = \"slow\")]\n#[test]\nfn waits() {\n    checkout::cancel();\n}\n\n";
    change("tests/wrong.rs", "#[checks(checkout::refund)]", &format!("{slow}#[checks(checkout::refund)]"));
    pluck(&["itall", "--workspace"]);
    pluck(&["itall", "--test", "wrong", "--features", "slow"]);
    let waits = "\n1 test calls shop::checkout::cancel. The map is current";
    change("tests/wrong.rs", "fn waits()", "// Changed.\nfn waits()");
    let (_, said) = pluck(&["callers", "checkout::cancel"]);
    assert!(said.contains(waits) && said.contains("\n  tests/wrong.rs waits\n"), "{said}");
    assert_eq!(started(&said), ["tests/wrong.rs"], "{said}");
    // The plain build of the file is still in the map, and only that one has this test.
    let idles = "#[cfg(not(feature = \"slow\"))]\n#[test]\nfn idles() {\n    checkout::cancel();\n}\n\n";
    let changed = slow.replace("fn waits", "// Changed.\nfn waits");
    change("tests/wrong.rs", &changed, &format!("{idles}{changed}"));
    let (_, said) = pluck(&["callers", "checkout::cancel"]);
    let both = "\n2 tests call shop::checkout::cancel. The map is current.\n  tests/wrong.rs idles\n  tests/wrong.rs waits\n";
    assert!(said.contains(both), "{said}");
    // They are still there after a look at a branch that has no such feature.
    change("Cargo.toml", "slow = []", "fast = []");
    pluck(&["itall", "--workspace"]);
    change("Cargo.toml", "fast = []", "slow = []");
    let (_, said) = pluck(&["callers", "checkout::cancel"]);
    assert!(said.contains("\n  tests/wrong.rs idles\n  tests/wrong.rs waits\n"), "{said}");
    // Without a plain build, the answer says so.
    fs::remove_file(MAP).unwrap();
    pluck(&["itall", "--workspace", "--features", "slow"]);
    let (_, said) = pluck(&["callers", "checkout::cancel"]);
    let only = "\nSome test files were mapped only with `--features=slow`.";
    assert!(said.contains(waits) && !said.contains("is current.") && said.contains(only), "{said}");
    change("tests/wrong.rs", idles, "");

    // So does what `RUSTFLAGS` turns on, whoever asks.
    let cfg = "#[cfg(sleepy)]\n#[test]\nfn sleeps() {\n    checkout::cancel();\n}\n\n";
    change("tests/wrong.rs", &changed, &format!("{cfg}{changed}"));
    fs::remove_file(MAP).unwrap();
    pluck_with("--cfg sleepy", &["itall", "--workspace"]);
    change("tests/wrong.rs", "fn sleeps()", "// Changed.\nfn sleeps()");
    let sleeps = "\n1 test calls shop::checkout::cancel. The map is current";
    let (_, said) = pluck(&["callers", "checkout::cancel"]);
    let only = "\nSome test files were mapped only with `RUSTFLAGS='--cfg sleepy' cargo pluck itall`.";
    assert!(said.contains(sleeps) && !said.contains("is current.") && said.contains(only), "{said}");
    let (_, said) = pluck_with("--cfg sleepy", &["callers", "checkout::cancel"]);
    assert!(said.contains(&format!("{sleeps}.")) && started(&said).is_empty(), "{said}");
    pluck(&["itall", "--workspace"]);
    let (_, said) = pluck(&["callers", "checkout::cancel"]);
    assert!(said.contains(&format!("{sleeps}.")), "{said}");
    // It stays when a feature that it was mapped with is gone, and a line break in it does no harm.
    fs::remove_file(MAP).unwrap();
    pluck(&["itall", "--workspace"]);
    pluck_with("--cfg sleepy\n", &["itall", "--workspace", "--features", "slow"]);
    change("Cargo.toml", "slow = []", "fast = []");
    let (_, said) = pluck(&["callers", "checkout::cancel"]);
    assert!(said.contains("\n  tests/wrong.rs sleeps\n"), "{said}");
    change("Cargo.toml", "fast = []", "slow = []");
    fs::remove_file(MAP).unwrap();
    pluck(&["itall", "--workspace"]);
    let (_, said) = pluck_with("--cfg sleepy", &["callers", "checkout::cancel"]);
    assert!(said.contains("\n0 tests call") && !said.contains("is current."), "{said}");
    change("tests/wrong.rs", &cfg.replace("fn sleeps", "// Changed.\nfn sleeps"), "");
    pluck(&["itall", "--workspace"]);
    pluck(&["itall", "--test", "wrong", "--features", "slow"]);

    // A run without the feature says nothing about it.
    change("tests/wrong.rs", "// Changed.\nfn waits()", "fn waits()");
    let (_, said) = pluck(&["callers", "bank::open"]);
    assert!(
        said.contains("\nSome tests were mapped with `--package=shop --features=slow`, so run it"),
        "{said}"
    );
    pluck(&["itall", "--test", "wrong"]);
    let (_, said) = pluck(&["callers", "checkout::cancel"]);
    assert!(said.contains(waits), "{said}");
    assert_eq!(started(&said), ["tests/wrong.rs"], "{said}");

    // It leaves the map when it is gone, and so does a feature that is.
    change("tests/wrong.rs", slow, "");
    let (_, said) = pluck(&["callers", "checkout::cancel"]);
    assert!(said.contains("\n0 tests call shop::checkout::cancel. The map is current"), "{said}");
    change("tests/wrong.rs", "#[checks(checkout::refund)]", &format!("{slow}#[checks(checkout::refund)]"));
    change("Cargo.toml", "slow = []", "default = [\"slow\"]\nslow = []");
    fs::remove_file(MAP).unwrap();
    pluck(&["itall", "--workspace"]);
    change("Cargo.toml", "default = [\"slow\"]\n", "");
    let (_, said) = pluck(&["callers", "checkout::cancel"]);
    assert!(said.contains("\n0 tests call shop::checkout::cancel.\n"), "{said}");
    change("tests/wrong.rs", slow, "");

    // So does a file that a plain build no longer has, and the answer says so.
    let needs = "[[test]]\nname = \"wrong\"\nrequired-features = [\"slow\"]\n\n";
    change("Cargo.toml", "[features]", &format!("{needs}[features]"));
    let (_, said) = pluck(&["callers", "checkout::refund"]);
    assert!(said.contains("\n0 tests call shop::checkout::refund.\n"), "{said}");
    assert!(said.contains(" keeps them out of a plain build: tests/wrong.rs."), "{said}");
    change("Cargo.toml", needs, "");
    change("Cargo.toml", "[features]\nslow = []\n\n", "");

    // Cargo shares the features of the crates that it builds together.
    let (plain, extra) = ("{ path = \"bank\" }", "{ path = \"bank\", features = [\"extra\"] }");
    change("Cargo.toml", plain, extra);
    change("bank/Cargo.toml", "till = []", "till = []\nextra = []");
    let closes =
        "    #[cfg(feature = \"extra\")]\n    #[test]\n    fn closes() {\n        super::open(0);\n    }\n\n";
    let takes = "    #[test]\n    fn takes_no_more";
    change("bank/src/lib.rs", takes, &format!("{closes}{takes}"));
    // It refuses the name of a test that lacks a feature, also in a crate that nobody asked about.
    let same_name = Path::new(SHOP).join("bank/tests");
    fs::create_dir(&same_name).unwrap();
    fs::write(same_name.join("right.rs"), "").unwrap();
    let needs = "\n[[test]]\nname = \"right\"\nrequired-features = [\"till\"]\n";
    change("bank/Cargo.toml", "\n[[bin]]", &format!("{needs}\n[[bin]]"));
    pluck(&["itall", "--workspace"]);
    change("bank/src/lib.rs", "fn closes()", "// Changed.\n    fn closes()");
    let (_, said) = pluck(&["callers", "bank::open"]);
    assert!(said.contains("\n  bank/src/lib.rs tests::closes\n"), "{said}");
    assert!(said.contains("\n  tests/right.rs an_empty_cart_costs_nothing\n"), "{said}");
    // It has no tests, so once it has run there is nothing more to say about it.
    assert!(said.contains(" keeps them out of a plain build: bank/tests/right.rs."), "{said}");
    pluck(&["itall", "-p", "bank", "--features", "till"]);
    let (_, said) = pluck(&["callers", "bank::open"]);
    assert!(!said.contains(" keeps them out of a plain build"), "{said}");
    fs::remove_dir_all(same_name).unwrap();
    change("bank/Cargo.toml", needs, "");
    change("bank/src/lib.rs", "// Changed.\n    ", "");
    change("bank/src/lib.rs", closes, "");
    change("bank/Cargo.toml", "\nextra = []", "");
    change("Cargo.toml", extra, plain);

    // With the older resolver, cargo uses these options for the package that it is started for.
    change("Cargo.toml", "[workspace]\n", "[workspace]\nresolver = \"1\"\n");
    change("bank/Cargo.toml", "till = []", "default = [\"extra\"]\nextra = []\ntill = []");
    change("bank/src/lib.rs", takes, &format!("{closes}{takes}"));
    for (asked, left) in [
        (vec!["itall", "-p", "bank", "--no-default-features"], "// One.\n    "),
        (vec!["itall", "--manifest-path", "bank/Cargo.toml", "--features", "extra"], "// Two.\n    "),
    ] {
        fs::remove_file(MAP).unwrap();
        pluck(&asked);
        change("bank/src/lib.rs", "fn closes()", &format!("{left}fn closes()"));
        let (_, said) = pluck(&["callers", "bank::open"]);
        assert!(said.contains("\n1 test calls bank::open.\n  bank/src/lib.rs tests::closes\n"), "{said}");
        change("bank/src/lib.rs", left, "");
    }
    // With the newer one it makes no difference, so the map has no path that can go out of date.
    change("Cargo.toml", "resolver = \"1\"\n", "");
    fs::remove_file(MAP).unwrap();
    pluck(&["itall", "--manifest-path", "bank/Cargo.toml", "--features", "extra"]);
    let map = fs::read_to_string(MAP).unwrap();
    assert!(map.contains("--features=extra") && !map.contains("--manifest-path"), "{map}");
    change("bank/src/lib.rs", closes, "");
    change("bank/Cargo.toml", "default = [\"extra\"]\nextra = []\ntill = []", "till = []");
    pluck(&["itall", "--workspace"]);

    // Options that no longer work are named, since they came from the map.
    change("Cargo.toml", "[workspace]", "[profile.ci]\ninherits = \"dev\"\n\n[workspace]");
    pluck(&["itall", "--test", "wrong", "--profile", "ci"]);
    change("Cargo.toml", "[profile.ci]\ninherits = \"dev\"\n\n", "");
    change("tests/wrong.rs", "fn pays_back()", "// Changed.\nfn pays_back()");
    let (good, said) = pluck(&["callers", "checkout::refund"]);
    assert!(!good && said.contains("--profile=ci") && said.contains("remove"), "{said}");
    // The other builds of the file still answer, also when they are up to date by then.
    let (_, said) = pluck(&["callers", "checkout::refund"]);
    assert!(
        said.contains("\n  tests/wrong.rs pays_back (labeled)\n") && !said.contains("is current"),
        "{said}"
    );
    change("tests/wrong.rs", "// Changed.\n", "");
    fs::remove_file(MAP).unwrap();
    let (_, said) = pluck(&["callers", "checkout::refund"]);
    assert!(said.contains(&refunds.replace("wrong.rs refunds", "wrong.rs pays_back")), "{said}");

    // S4: a test file that did not call it changed, and does now.
    change(
        "tests/right.rs",
        "    assert_eq!(cart::total(&[]), 0);",
        "    checkout::refund(cart::total(&[]));",
    );
    let (good, said) = pluck(&["callers", "checkout::refund"]);
    assert!(good && started(&said).is_empty() && !said.contains("The map is current"), "{said}");
    let named = "\n1 other test file changed since the map was saved and may call it too: tests/right.rs.\n";
    assert!(said.contains(named), "{said}");
    change(
        "tests/right.rs",
        "    checkout::refund(cart::total(&[]));",
        "    assert_eq!(cart::total(&[]), 0);",
    );

    // S3: code that the test file runs changed, in another crate.
    change("bank/src/lib.rs", "balance.saturating_sub(amount)", "balance - amount.min(balance)");
    let (_, said) = pluck(&["callers", "bank::take"]);
    let takes = "\n3 tests call bank::take.\n  bank/src/lib.rs tests::takes_no_more_than_there_is\n";
    assert!(said.contains(takes), "{said}");
    assert!(!started(&said).contains(&"tests/wrong.rs"), "{said}");
    change("tests/wrong.rs", "fn pays_back()", "fn refunds()");

    // The same when it is a file that tests share, which cargo takes for one more test file.
    let shared = Path::new(SHOP).join("tests/shared.rs");
    fs::write(&shared, "").unwrap();
    change("tests/right.rs", "// Made by", "mod shared;\n\n// Made by");
    pluck(&["itall", "--workspace", "--", "--include-ignored"]);
    fs::write(&shared, "// Changed.").unwrap();
    let (_, said) = pluck(&["callers", "bank::open"]);
    assert_eq!(started(&said), ["tests/right.rs"], "{said}");
    fs::remove_file(shared).unwrap();
    change("tests/right.rs", "mod shared;\n\n", "");

    // What a run leaves out stays in the map, and the answer says that it may be old.
    change("tests/right.rs", "fn not_now() {}", "fn not_now() {\n    checkout::cancel();\n}");
    pluck(&["itall", "--workspace", "--", "--include-ignored"]);
    change("tests/right.rs", "// Made by", "// Made  by");
    let (_, said) = pluck(&["callers", "checkout::cancel"]);
    assert!(said.contains("\n1 test calls shop::checkout::cancel.\n  tests/right.rs not_now\n"), "{said}");
    assert!(said.contains("\nNot every test ran in these"), "{said}");
    change("tests/right.rs", "fn not_now() {\n    checkout::cancel();\n}", "fn not_now() {}");
    change("tests/right.rs", "// Made  by", "// Made by");

    // Another function of the same name, which no test calls, is not kept quiet.
    change("bank/src/lib.rs", "pub fn open", "pub fn refund() {}\n\npub fn open");
    let (_, said) = pluck(&["callers", "refund"]);
    assert!(said.contains(" shop::checkout::refund."), "{said}");
    assert!(said.contains("\nThere may be another refund, which is not in the map."), "{said}");
    let (_, said) = pluck(&["callers", "bank::refund"]);
    assert!(said.contains("\n0 tests call bank::refund.") && !said.contains("another"), "{said}");

    // A project may say which crates cargo takes, since not every one can be built everywhere.
    let other = Path::new(SHOP).join("other");
    fs::create_dir_all(other.join("src")).unwrap();
    fs::write(other.join("Cargo.toml"), "[package]\nname = \"other\"\nedition = \"2021\"\n").unwrap();
    fs::write(
        other.join("src/lib.rs"),
        "pub fn far() {}\npub fn refund() {}\ncompile_error!(\"not here\");\n",
    )
    .unwrap();
    let (members, fewer) =
        ("members = [\"bank\"]", "members = [\"bank\", \"other\"]\ndefault-members = [\".\"]");
    // One that was mapped before it was left out keeps its tests.
    pluck(&["itall", "--workspace"]);
    change("Cargo.toml", members, fewer);
    change("bank/src/lib.rs", "fn takes_no_more", "// Changed.\n    fn takes_no_more");
    let (_, said) = pluck(&["callers", "bank::take"]);
    assert!(said.contains("\n  bank/src/lib.rs tests::takes_no_more_than_there_is\n"), "{said}");
    change("bank/src/lib.rs", "// Changed.\n    ", "");
    // What the answer advises brings it up to date.
    pluck(&["itall", "-p", "bank"]);
    let (_, said) = pluck(&["callers", "checkout::cancel"]);
    assert!(!said.contains("bank/src/lib.rs"), "{said}");
    // A word is for `cargo test`, which runs the tests with that name.
    let (_, said) = pluck(&["callers", "checkout::refund", "empty_cart"]);
    assert!(said.contains("\nTests that call shop::checkout::refund: 0\n"), "{said}");
    fs::remove_file(MAP).unwrap();
    let (_, said) = pluck(&["callers", "refund"]);
    assert!(said.contains("\n1 test calls shop::checkout::refund.\n"), "{said}");
    assert!(said.contains("\nThere may be another refund, which is not in the map."), "{said}");
    assert!(said.contains(" may call it too: bank/src/lib.rs, other/src/lib.rs.\n"), "{said}");
    assert!(!said.contains("--workspace"), "{said}");
    // A crate that is left out has no other plain build than its own.
    pluck(&["itall", "-p", "bank"]);
    let (_, said) = pluck(&["callers", "checkout::refund"]);
    assert!(!said.contains("were mapped only with"), "{said}");
    let (good, said) = pluck(&["callers", "other::far"]);
    assert!(!good && said.contains("cargo pluck callers other::far -p"), "{said}");
    change("Cargo.toml", fewer, members);
    fs::remove_dir_all(other).unwrap();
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

    let first = |said: String| {
        assert!(said.contains("cargo pluck refused 3:\n"), "{said}");
        let right = "whose tests are in tests/right.rs. It belongs there.";
        assert_eq!(said.matches(right).count(), 2, "{said}");
    };
    git(&["init", "-q"], "");
    git(&["commit", "-qm", "nothing", "--allow-empty"], "2019-01-01T12:00:00Z");
    git(&["add", "tests/right.rs"], "");
    git(&["commit", "-qm", "right"], "2020-01-01T12:00:00Z");
    // A file that is not committed yet is the second one, also in a clone with no history.
    in_a_shallow_clone(|| {
        first(pluck(&["check", "--one-file"]).1);
        git(&["add", "tests/wrong.rs"], "");
        first(pluck(&["check", "--one-file"]).1);
    });
    git(&["add", "tests/wrong.rs"], "");
    git(&["commit", "-qm", "wrong"], "2021-01-01T12:00:00Z");
    // OSS-31 S2, and then S1.
    first(pluck(&["check", "--one-file"]).1);
    in_a_shallow_clone(|| {
        let (good, said) = pluck(&["check", "--one-file"]);
        assert!(!good && !said.contains("It belongs there."), "{said}");
        for one in ["shop::checkout::refund", "\n    tests/right.rs\n", "\n    tests/wrong.rs\n"] {
            assert!(said.contains(one), "{said}");
        }
        assert!(said.contains("git fetch --unshallow"), "{said}");
        // It needs no history to see that a label is missing.
        assert!(said.contains(bare), "{said}");
    });

    let (good, said) = pluck(&["check", "--write-old-tests"]);
    assert!(good && said.contains("Tests written to pluck_old_tests.txt: 11."), "{said}");
    let (good, said) = pluck(&["check", "--write-old-tests"]);
    assert!(!good && said.contains("is already written"), "{said}");
    let (good, said) = pluck(&["check", "--one-file"]);
    assert!(good && said.contains("\nTests checked: 11\n"), "{said}");
    in_a_shallow_clone(|| {
        let (good, said) = pluck(&["check", "--one-file"]);
        assert!(good, "{said}");
    });

    let new = "#[test]\nfn bare() {}\n\n\
               #[pluck_rust::checks(shop::cart::total)]\n#[test]\nfn elsewhere() {}\n";
    fs::write(Path::new(SHOP).join("tests/new.rs"), new).unwrap();
    let (good, said) = pluck(&["check"]);
    assert!(!good && said.contains("cargo pluck refused 1:\n\n  tests/new.rs bare\n"), "{said}");
    let second = "\n  tests/new.rs elsewhere\n    tests/new.rs:4 checks shop::cart::total, \
                  whose tests are in tests/right.rs. It belongs there.\n";
    let refuses_both = || {
        let (_, said) = pluck(&["check", "--one-file"]);
        assert!(said.contains("cargo pluck refused 2:\n") && said.contains(second), "{said}");
    };
    refuses_both();
    // An old test needs no date, so a clone with no history will do.
    git(&["add", "tests/new.rs"], "");
    git(&["commit", "-qm", "new"], "2022-01-01T12:00:00Z");
    in_a_shallow_clone(refuses_both);
}

// The shop with only its last commit, for a while.
fn in_a_shallow_clone(check: impl FnOnce()) {
    let part = concat!(env!("CARGO_TARGET_TMPDIR"), "/part");
    let _ = fs::remove_dir_all(part);
    git(&["clone", "-q", "--depth", "1", &format!("file://{SHOP}"), part], "");
    let (whole, now) = (Path::new(part).join("whole"), Path::new(SHOP).join(".git"));
    fs::rename(&now, &whole).unwrap();
    fs::rename(Path::new(part).join(".git"), &now).unwrap();
    check();
    fs::remove_dir_all(&now).unwrap();
    fs::rename(whole, now).unwrap();
}

fn git(args: &[&str], date: &str) {
    let who = ["user.name=Made", "user.email=made@example.com", "core.hooksPath=/dev/null"];
    let who = who.iter().chain(&["commit.gpgsign=false"]).flat_map(|one| ["-c", one]);
    let mut command = Command::new("git");
    command.args(who).args(args).env("GIT_AUTHOR_DATE", date).env("GIT_COMMITTER_DATE", date);
    let (good, said) = run(&mut command);
    assert!(good, "{said}");
}
