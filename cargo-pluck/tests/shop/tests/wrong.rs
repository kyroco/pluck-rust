use pluck_rust::checks;
use shop::{cart, checkout};

#[checks(checkout::refund)]
#[test]
fn never_refunds() {
    assert_eq!(cart::total(&[1]), 1);
}

// Beside the test above, and it does call the function that one names.
#[checks(checkout::refund)]
#[test]
fn refunds() {
    assert_eq!(checkout::refund(1), 1);
}

#[checks(str::len)]
#[test]
fn names_a_function_of_the_language() {
    assert_eq!("a".len(), 1);
}
