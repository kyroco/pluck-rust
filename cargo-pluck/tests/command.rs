//! Runs the built command on the small project beside this file.

use std::{fs, process::Command};

const BUILT: &str = concat!(env!("CARGO_TARGET_TMPDIR"), "/shop");

fn pluck(args: &[&str]) -> (bool, String) {
    run(Command::new(env!("CARGO_BIN_EXE_cargo-pluck")).arg("pluck").args(args))
}

fn run(command: &mut Command) -> (bool, String) {
    let shop = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/shop");
    let out = command.current_dir(shop).env("CARGO_TARGET_DIR", BUILT).output().unwrap();
    let said = String::from_utf8(out.stdout).unwrap();
    (out.status.success(), said + &String::from_utf8_lossy(&out.stderr))
}

// One test, since the runs share a build folder and would only wait for each other.
#[test]
fn the_shop() {
    let (built, said) = run(Command::new(env!("CARGO")).arg("build"));
    assert!(built, "{said}");
    let program = format!("{BUILT}/debug/shop{}", std::env::consts::EXE_SUFFIX);
    let before = fs::read(&program).unwrap();

    let (good, said) = pluck(&[]);
    assert!(before == fs::read(&program).unwrap(), "the shop's own program is not the one cargo built");
    assert!(!good, "{said}");
    assert!(said.contains("\n10 tests, 0 failed, 8 labeled\n"), "{said}");
    assert!(said.contains("tests/wrong.rs never_refunds\n  tests/wrong.rs:4\n"), "{said}");
    assert!(said.contains("labeled as checking shop::checkout::refund, and never ran it."), "{said}");
    assert!(said.contains("core::str::len, and cargo pluck can't follow that one"), "{said}");
    assert_eq!(said.matches("This test is labeled").count(), 2, "{said}");

    let (good, said) = pluck(&["callers", "cart::total", "--test", "right"]);
    assert!(good, "{said}");
    let callers = "\nTests that call shop::cart::total: 4\n  \
                   tests/right.rs an_empty_cart_costs_nothing (labeled)\n  \
                   tests/right.rs another_thread_counts (labeled)\n  \
                   tests/right.rs the_receipt_says_what_you_paid\n  \
                   tests/right.rs the_shops_own_program_counts\n";
    assert!(said.contains(callers), "{said}");

    let (_, said) = pluck(&["itall"]);
    assert!(said.contains("cargo pluck mapped 10 functions and 10 tests."), "{said}");
    assert!(said.contains("no test in this run calls: 1\n  shop::checkout::cancel\n"), "{said}");
    assert!(said.contains("the same functions: 2, in 1 group."), "{said}");
    assert!(said.contains("  2 tests run shop::cart::rounded, shop::cart::total\n"), "{said}");

    let (good, said) = pluck(&["callers", "cart::gone"]);
    assert!(!good && said.contains("this project has no function cart::gone"), "{said}");

    let (good, said) = pluck(&["--test", "right", "--", "receipt"]);
    assert!(good && said.contains("\n1 test, 0 failed, 0 labeled\n"), "{said}");
}
