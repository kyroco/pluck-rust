#![forbid(unsafe_code)]

use pluck_rust::{checks, unlabeled};
use shop::{cart, checkout, dearest, Basket, Weigh};

// Made by whichever test needs it first.
static ACCOUNT: std::sync::LazyLock<u32> = std::sync::LazyLock::new(|| bank::open(3));

#[checks(cart::total)]
#[test]
fn an_empty_cart_costs_nothing() {
    assert_eq!(*ACCOUNT, 3);
    assert_eq!(cart::total(&[]), 0);
}

#[checks(cart::total)]
#[test]
fn another_thread_counts() {
    std::thread::spawn(|| cart::total(&[1])).join().unwrap();
}

#[test]
fn the_receipt_says_what_you_paid() {
    assert_eq!(*ACCOUNT, 3);
    assert_eq!(checkout::receipt(&[1, 2]), "You paid 3");
}

#[checks(checkout::receipt)]
#[test]
fn the_shops_own_program_counts() {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_shop")).output().unwrap();
    assert_eq!(String::from_utf8(out.stdout).unwrap(), "You paid 3\n");
}

#[checks(Basket::add, <Basket as Weigh>::weight, Basket::heavy, dearest::<u32>)]
#[test]
fn methods_and_generics() -> Result<(), String> {
    let mut basket = Basket(vec![]);
    basket.add(5);
    assert!(!basket.heavy());
    dearest(&basket.0).map(|_| ()).ok_or("empty".into())
}

#[checks(checkout::refund)]
#[test]
#[ignore]
fn not_now() {}

#[unlabeled("writes a file, and calls no function")]
#[test]
fn leaves_a_trace() {
    if let Some(file) = std::env::var_os("LEAVE_A_TRACE") {
        std::fs::write(file, "").unwrap();
    }
}
