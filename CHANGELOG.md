# Changelog

## 0.4.0 "Dulcimer"

The first version. Its number and name are those of the [Pluck for Elixir](https://github.com/kyroco/pluck) that it matches.

- `#[checks(cart::total)]` names the function a test checks, and `cargo pluck` fails the test if that function never runs.
- `#[unlabeled("reason")]` says why a test names no function.
- `cargo pluck tests` lists the tests labeled for a function, a type or a module. With no name it shows the functions with the most tests, and the tests with no label. It runs none of them.
- `cargo pluck callers` lists the tests that call a function, labeled or not.
- `cargo pluck itall` maps every function of the project to the tests that call it.
- `cargo pluck check` refuses new tests with neither a label nor a reason and, with `--one-file`, new tests that are not in one file with the others of their function.
