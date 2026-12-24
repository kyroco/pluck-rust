# Pluck for Rust

A test names the function it is there to check. `cargo pluck` fails the test if that function never runs, and shows which tests already run a function before you or an AI agent write another one.

This is the Rust sibling of [Pluck for Elixir](https://github.com/kyroco/pluck). It is not published yet.

- [Name the function a test checks](#name-the-function-a-test-checks)
- [Find the tests that call a function](#find-the-tests-that-call-a-function)
- [Map every function to its tests](#map-every-function-to-its-tests)
- [How it works](#how-it-works)
- [Limits](#limits)

The examples are from the small shop in [`cargo-pluck/tests/shop`](cargo-pluck/tests/shop), and the output is real.

## Name the function a test checks

Put `#[checks(...)]` above the test:

```rust
use pluck_rust::checks;
use shop::{cart, checkout};

#[checks(cart::total)]
#[test]
fn an_empty_cart_costs_nothing() {
    assert_eq!(cart::total(&[]), 0);
}
```

The label is ordinary Rust, so a test that names a function that doesn't exist doesn't compile. `cargo pluck` runs the tests and catches the other mistake, a function that exists but never runs:

```rust
#[checks(checkout::refund)]
#[test]
fn never_refunds() {
    assert_eq!(cart::total(&[1]), 1);
}
```

```text
tests/wrong.rs never_refunds
  tests/wrong.rs:4
  This test is labeled as checking shop::checkout::refund, and never ran it.
```

It doesn't matter how the test gets there. A call from another thread counts, and so does one in a program of your project that the test starts.

Methods, trait methods and generic functions are written the way Rust writes them. A test that checks several functions names them all:

```rust
#[checks(Basket::add, <Basket as Weigh>::weight, dearest::<u32>)]
```

A unit test can name a private function, such as `#[checks(super::rounded)]`.

## Find the tests that call a function

This works for tests without a label too. Give the function's whole name or the end of it:

```sh
cargo pluck callers cart::total --test right
```

```text
Tests that call shop::cart::total: 4
  tests/right.rs an_empty_cart_costs_nothing (labeled)
  tests/right.rs another_thread_counts (labeled)
  tests/right.rs the_receipt_says_what_you_paid
  tests/right.rs the_shops_own_program_counts
```

The last two never mention `cart::total`. One calls `checkout::receipt`, and the other starts the shop's own program.

## Map every function to its tests

```sh
cargo pluck itall
```

```text
cargo pluck mapped 10 functions and 10 tests.

Functions that no test in this run calls: 1
  shop::checkout::cancel

Tests that run exactly the same functions: 2, in 1 group. They may repeat each other or check different things, so read them before you change one
  2 tests run shop::cart::rounded, shop::cart::total
    tests/right.rs another_thread_counts
    tests/wrong.rs never_refunds
```

Both lists are places to look, and not verdicts. The whole map goes to `target/pluck/itall.txt`, with one function and one test on each line, so an agent can search it.

Everything after the command goes to `cargo test`, such as `-p shop`, or `-- total` for the tests with that word in their name. In a workspace, a function that no test calls in one crate may be called by another crate's tests, so map the whole workspace before you believe it.

## How it works

`cargo pluck` runs `cargo test` with two changes:

- Your own crates are compiled with `-Cinstrument-coverage`, which makes a program count the functions it runs. The crates you depend on are left as they are, so they aren't compiled again.
- Each test runs in a process of its own, so what ran can only have run for that test.

## Limits

A label proves that a test runs the function. It doesn't prove that the test checks the right thing.

- Plain `cargo test` only checks that the function exists. Run `cargo pluck` to check the labels.
- Only your project's own functions can be labeled and mapped.
- A test in `tests/` can't name a function of a program, because Rust doesn't let it see one. It can name those of a library.
- A process that is killed or aborts writes nothing down, so what it ran doesn't count.
- Tests in the documentation don't run.
- `cargo pluck` replaces a `runner` or `RUSTC_WORKSPACE_WRAPPER` of your own while it runs.
- It reads what Rust 1.95 and 1.100 write down, and refuses a format it doesn't know. It has only been tried on a Mac.
