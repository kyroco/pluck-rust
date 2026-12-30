# Changelog

## 0.6.1 "Guzheng"

- `cargo pluck check --one-file` stops when a clone has too little git history to tell which file a function's tests belong in, and says how to fetch the rest. It used to name a file anyway, and it could be the wrong one.

## 0.6.0 "Fandyr"

There is no 0.5.0 for Rust. The number and name are again those of the [Pluck for Elixir](https://github.com/kyroco/pluck) that this version matches.

- New: a saved map of what each test calls, in `target/pluck/map.jsonl`, with one line of JSON for each test file. It stays between runs, and has the format that Pluck for Elixir uses.
- `cargo pluck callers` answers from the map. It runs only the test files that call the function and changed since, or whose code did, and it names other test files that may call the function by now. With no map yet it runs all the tests, as before, and saves one.
- `cargo pluck itall` with some of the tests changes only their part of the map. It used to replace the whole map.
- The map keeps apart what each build of a test file found: its features, profile, target and `RUSTFLAGS`. `callers` runs a changed file again in each of them.

## 0.4.0 "Dulcimer"

The first version. Its number and name are those of the [Pluck for Elixir](https://github.com/kyroco/pluck) that it matches.

- `#[checks(cart::total)]` names the function a test checks, and `cargo pluck` fails the test if that function never runs.
- `#[unlabeled("reason")]` says why a test names no function.
- `cargo pluck tests` lists the tests labeled for a function, a type or a module. With no name it shows the functions with the most tests, and the tests with no label. It runs none of them.
- `cargo pluck callers` lists the tests that call a function, labeled or not.
- `cargo pluck itall` maps every function of the project to the tests that call it.
- `cargo pluck check` refuses new tests with neither a label nor a reason and, with `--one-file`, new tests that are not in one file with the others of their function.
