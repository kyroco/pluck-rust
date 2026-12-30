# Pluck for Rust

Pluck identifies and tracks which tests check which function in a Rust project. It was built for projects that use agentic flows, and it is just as useful for development teams.

It exists because AI agents tend to add unnecessary tests and duplicate tests, and have no real way to tell whether a particular function has already been tested.

With Pluck, a test names the function it checks, and `cargo pluck` fails it if it never runs that function. The name can be trusted, so an agent or a developer can look up the tests for a function before writing another one.

This is the Rust sibling of [Pluck for Elixir](https://github.com/kyroco/pluck).

## Contents

- [Quick look](#quick-look)
- [Installation](#installation)
- [Using Pluck with AI agents](#using-pluck-with-ai-agents)
- [Label a test](#label-a-test)
  - [Choose the function to name](#choose-the-function-to-name)
  - [Methods, traits and generic functions](#methods-traits-and-generic-functions)
  - [Tests with no function to name](#tests-with-no-function-to-name)
- [List the tests for a function](#list-the-tests-for-a-function)
- [See where repeats hide](#see-where-repeats-hide)
- [Find the tests that call a function](#find-the-tests-that-call-a-function)
- [Map every function to its tests](#map-every-function-to-its-tests)
  - [The saved map](#the-saved-map)
- [Refuse new tests with no label](#refuse-new-tests-with-no-label)
- [How it works](#how-it-works)
- [Limits](#limits)
- [License](#license)

## Quick look

```rust
use pluck_rust::checks;
use shop::cart;

#[checks(cart::total)]
#[test]
fn an_empty_cart_costs_nothing() {
    assert_eq!(cart::total(&[]), 0);
}
```

| To do this | Use |
| -- | -- |
| Name the function a test checks | `#[checks(cart::total)]` |
| Say why a test names none | `#[unlabeled("reads the config files")]` |
| Run the tests, and fail one that never runs the function it names | `cargo pluck` |
| List the tests that check a function | `cargo pluck tests cart::total` |
| See which functions have the most tests | `cargo pluck tests` |
| List every test that calls a function, labeled or not, from a saved map | `cargo pluck callers cart::total` |
| Map every function in the project to the tests that call it | `cargo pluck itall` |
| Refuse new tests with no label or reason | `cargo pluck check` |

The examples below are from the small shop in [`cargo-pluck/tests/shop`](cargo-pluck/tests/shop), and the output is real.

Pluck is below version 1.0, and its interface may still change.

## Installation

Pluck needs Rust 1.95 or later. It has two parts: the command, and a small crate with the labels.

```sh
cargo install cargo-pluck
cargo add --dev pluck-rust
```

The crate called `pluck`, without `-rust`, is somebody else's and does something different.

`pluck-rust` is a development dependency only, so nothing of it is in the program you ship.

## Using Pluck with AI agents

An agent only looks for existing tests if its instructions tell it to. Add something like this to the file your agent reads, such as `AGENTS.md` or `CLAUDE.md`:

```markdown
Before you write a test for a function:

1. Run `cargo pluck tests module::function` to list the tests that check it.
2. If none are labeled, run `cargo pluck callers module::function`, read the tests it lists,
   and label the ones that are there to check the function.
3. Write a new test only for behavior that none of them covers. Label it.
4. In a label, name the function that makes the decision, even a private one, and not one that
   only passes its input along. The test should fail if the function you name is wrong.
5. If there is no function to name, write `#[unlabeled("why")]` above the test instead.
6. Run `cargo pluck` to check the labels.
```

Instructions are easy to skip, so let `cargo pluck check` [refuse new tests](#refuse-new-tests-with-no-label) that ignore them.

## Label a test

Put `#[checks(...)]` above the test. It is ordinary Rust, so a test that names a function that doesn't exist doesn't compile. `cargo pluck` runs the tests and catches the other mistake, a function that exists but never runs:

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

### Choose the function to name

Name the function that makes the decision the test is about, not the one that leads to it, and not one that only passes its input along. Ask whether the test would fail if that function were wrong. Pluck can't answer that for you, because all of those functions run.

Go by what the test's name promises. If that label then fails, look at the test before you change the label: it may pass without ever reaching the function it is named after.

The decision is often made in a private function. A unit test can name it, as in `#[checks(super::rounded)]`.

### Methods, traits and generic functions

They are written the way Rust writes them. A test that checks several functions names them all:

```rust
#[checks(Basket::add, <Basket as Weigh>::weight, dearest::<u32>)]
```

### Tests with no function to name

Some tests check a file, a setting or a database rule. Say why, so that nobody has to look again:

```rust
#[unlabeled("writes a file, and calls no function")]
#[test]
fn leaves_a_trace() {
```

A test that has both a label and a reason doesn't compile.

## List the tests for a function

`cargo pluck tests` lists the tests labeled for a function, and runs none of them:

```sh
cargo pluck tests cart::total
```

```text
Tests labeled as checking shop::cart::total: 2
  tests/right.rs an_empty_cart_costs_nothing
  tests/right.rs another_thread_counts
```

Give the whole name or the end of it. A module or a type, such as `cargo pluck tests cart`, lists the tests for everything in it.

When there are none, it says what to do next:

```text
No test is labeled as checking checkout::cancel. That means nobody has looked yet, not that nothing tests it. To list the tests that call a function, labeled or not:

    cargo pluck callers checkout::cancel
```

## See where repeats hide

With no function, `cargo pluck tests` shows where your tests are. It doesn't run them either:

```text
Tests: 11. They name 9 functions. 1 says why it names none, and 1 has neither.

Functions with the most tests, where repeats hide
  shop::checkout::refund: 3 tests in 2 files
  shop::cart::total: 2 tests in 1 file
  <shop::Basket as shop::Weigh>::heavy: 1 test in 1 file
  <shop::Basket as shop::Weigh>::weight: 1 test in 1 file
  core::str::len: 1 test in 1 file
  shop::Basket::add: 1 test in 1 file
  shop::cart::rounded: 1 test in 1 file
  shop::checkout::receipt: 1 test in 1 file
  shop::dearest: 1 test in 1 file

All of them, and the tests with no label: target/pluck/tests.txt
```

Many tests for one function can be right, so read them before you remove one. The screen shows the first 10 functions. The file has them all, and also lists the tests with a reason and the tests with neither.

## Find the tests that call a function

`cargo pluck callers` lists the tests that call a function, labeled or not. It needs no changes to the tests, so it works on an existing project from the first day:

```sh
cargo pluck callers cart::total
```

```text
5 tests call shop::cart::total. The map is current.
  tests/right.rs an_empty_cart_costs_nothing (labeled)
  tests/right.rs another_thread_counts (labeled)
  tests/right.rs the_receipt_says_what_you_paid
  tests/right.rs the_shops_own_program_counts
  tests/wrong.rs never_refunds
```

Two of the tests in `tests/right.rs` never mention `cart::total`. One calls `checkout::receipt`, and the other starts the shop's own program.

The answer comes from [the saved map](#the-saved-map). The first time there is no map, so all the tests of the workspace run and it is saved. If your workspace sets `default-members`, only their tests run, and the test files of the other crates are named. For a function of another crate, name that crate too: `cargo pluck callers tools::clean -p tools`. After that, only the test files that call the function and are out of date run again. A file is out of date when it changed, or when code that its tests can run did.

A test file that didn't call the function may do so since you changed it. It isn't run, and it is named:

```text
2 tests call shop::checkout::receipt.
  tests/right.rs the_receipt_says_what_you_paid
  tests/right.rs the_shops_own_program_counts (labeled)

1 other test file changed since the map was saved and may call it too: tests/wrong.rs.

`cargo pluck itall --workspace` brings the whole map up to date.
```

An ignored test is in the map once you ran `cargo pluck itall -- --include-ignored`. When its file is out of date, the answer keeps it and says that not every test ran.

To run the tests each time, and only some of them, say which: `cargo pluck callers cart::total --test right`. That neither reads the map nor changes it.

## Map every function to its tests

```sh
cargo pluck itall
```

```text
cargo pluck mapped 12 functions and 11 tests.

Functions that no test in this run calls: 1
  shop::checkout::cancel

Tests that run exactly the same functions: 2, in 1 group. They may repeat each other or check different things, so read them before you change one
  2 tests run shop::cart::rounded, shop::cart::total
    tests/right.rs another_thread_counts
    tests/wrong.rs never_refunds

The whole map, with one function and one test on each line: target/pluck/itall.txt
```

Both lists are places to look, and not verdicts. An agent can search the file with the whole map.

In a workspace, a function that no test calls in one crate may be called by another crate's tests, so map the whole workspace before you believe it.

### The saved map

The map stays between runs, in `target/pluck/map.jsonl`. Your build folder isn't in git, so neither is the map. A run of some tests changes only their part of it, so you can keep it up to date a few files at a time:

```sh
cargo pluck itall --test right
```

It has one line of JSON for each test file, in the format that Pluck for Elixir uses too, so a tool can read it. This is one line, folded here:

```json
{"file":"tests/wrong.rs","fingerprint":"ffe5619edef81bd4","setup_all":[],
 "labels":{"never_refunds":["shop::checkout::refund"],"refunds":["shop::checkout::refund"]},
 "tests":{"never_refunds":["shop::cart::rounded","shop::cart::total"],"refunds":["shop::checkout::refund"]}}
```

- `file` is the test program's own file. The unit tests of a library are all under its `src/lib.rs`, whatever file they are in.
- `fingerprint` changes when the test file does, or code that its tests can run, or the features in a `Cargo.toml` of the project. It is empty when only some of the file's tests have run, or when one was left out and what it called is old.
- `tests` has the functions that each test calls, in every crate of the project, and `labels` those that it names.
- `builds` is there when some of the tests were built in another way than a plain run of the whole project builds them, such as with `--features=slow` or `RUSTFLAGS`. It has the fingerprint, the tests and the labels of each build, and the fields beside it hold them all together. In a workspace with features it also says which packages were built together, because cargo shares features between them.
- `setup_all` is always empty. Rust has no such thing: what tests share, such as a `LazyLock`, runs again for each test that needs it, and counts for that test.

The code that a test can run is its own crate, and your project's crates that this one depends on. A change to any `.rs` file in them makes the test file out of date, even a comment. So does a change to a file that tests share, such as `tests/common.rs` or `tests/common/mod.rs`. A change to anything else, such as a setting, a template, SQL or a new version of a dependency, doesn't show.

Plain `cargo test` doesn't touch the map. `cargo pluck itall` runs what `cargo test` would, and updates that part of it. In a workspace, add `--workspace` for all of it.

## Refuse new tests with no label

`cargo pluck check` refuses a test that has neither a label nor a reason. It runs none of the tests. Existing tests are exempt once you record them. Do that when you turn the check on, and commit the file it writes:

```sh
cargo pluck check --write-old-tests
```

From then on, run the check:

```sh
cargo pluck check
```

You don't need a new tool to make sure that it runs. Put it beside `cargo clippy`, wherever you run that already: in CI, in a git hook, or among the commands your AI agent runs before it hands its work in. It compiles the tests the way `cargo test` does, so it adds little to a place that runs them anyway.

It can make sure that a label is there, and `cargo pluck` that the function runs. Neither can tell whether it is the best function to name, so have a reviewer read the labels.

Duplicate tests are easier to spot when every test for a function is in the same file. Add `--one-file` to enforce that too:

```text
cargo pluck refused 2:

  tests/right.rs the_receipt_says_what_you_paid
    names no function. Put #[checks(...)] above it, or #[unlabeled("why")] if there is none to name.

  tests/right.rs not_now
    tests/right.rs:39 checks shop::checkout::refund, whose tests are in tests/wrong.rs. It belongs there.
```

The file it names is the one that has an old test for the function. If there is none, it is the file that had a test for it first, according to `git blame`, and if git can't tell, the file with the most of them.

CI services and cloud agents often work in a shallow clone, which has only part of the history. When that is too little to tell which file was first, the check stops and says so. Run `git fetch --unshallow` there, or in GitHub Actions set `fetch-depth: 0` on `actions/checkout`.

A test is identified by its test program and its name. An old test that is renamed or moved counts as new.

## How it works

`cargo pluck` starts each of your test programs through itself. Everything after a command, and after the function that `callers` or `tests` looks for, goes to `cargo test`, such as `-p shop`, or `-- total` for the tests with that word in their name.

- **Labels:** a label adds a small function to the test program, which Rust runs when the program starts. It writes the label down when `cargo pluck` asks for it, and does nothing otherwise. That is how the labels can be read without running a test.
- **Calls:** `cargo pluck`, `callers` and `itall` compile your own crates with `-Cinstrument-coverage`, which makes a program count the functions it runs. The crates you depend on are left as they are, so they aren't compiled again. Each test runs in a process of its own, so what ran can only have run for that test.

Rust requires the word `unsafe` to add a function to a program's start, so the code that a label writes for you has it once. It is in your test programs only. A crate with `#![forbid(unsafe_code)]` can use labels, and the shop in the examples does.

## Limits

A label proves that a test runs the function. It doesn't prove that the test checks the right thing.

- Plain `cargo test` only checks that the function exists. Run `cargo pluck` to check the labels.
- Only your project's own functions can be followed and mapped.
- A test that only some builds have, such as one that needs `--features`, is in the map when you ran `cargo pluck itall` with them. `callers` runs a changed file again in each build that it was mapped with: the features, the profile, the target, and what was set in `RUSTFLAGS`, `CARGO_PROFILE_...` and the like. It says so when a file was not mapped with a plain build. To forget a build, delete `target/pluck/map.jsonl` and map again. A change to a setting in `.cargo/config.toml`, or to the version of Rust, isn't seen.
- A label names a function, and not the values it was called with.
- A test in `tests/` can't name a function of a program, because Rust doesn't let it see one. It can name those of a library.
- A process that is killed or aborts writes nothing down, so what it ran doesn't count.
- Tests in the documentation don't run.
- A test program with a harness of its own counts as one test, and may run even when it is only asked to list its tests.
- `cargo pluck` replaces a `runner` of your own while it runs, and a `RUSTC_WORKSPACE_WRAPPER` while it counts calls.
- It reads what Rust 1.95 and 1.100 write down about calls, and refuses a format it doesn't know. It has not been tried on Windows.

## License

Apache License 2.0. See [LICENSE](LICENSE).
