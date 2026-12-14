# Contributing

## Building and testing

The crate builds on stable Rust; the oldest supported version is the `rust-version` in `Cargo.toml` (1.88).

```sh
cargo fmt --all --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets --all-features
cargo test --doc --all-features
```

CI runs the same four commands, and a pull request needs all of them to pass.
It also runs the linter and the tests with the Cargo features turned off:

```sh
cargo clippy --all-targets --no-default-features -- -D warnings
cargo test --all-targets --no-default-features
```

Use `--all-features` when working on dates and times: the `datetime` feature is off by default, so a plain `cargo test` leaves them out.

Code for `:percent`, `:currency` and `:unit` belongs behind the `dimension` feature, and code for dates and times behind `datetime`.

## Tests

- Unit tests sit beside the code they test, in a `tests` module at the end of the file.
- `tests/format.rs` uses the crate the way an application does.
- `tests/conformance.rs` runs the test suite of the Unicode MessageFormat working group, which is copied into `tests/message-format-wg`.
- `tests/robustness.rs` checks that broken input gives an error or a fallback and never a panic.

Name a test after what it covers, such as `fraction_digits` or `unresolved_variable`, not as a sentence.

A change to how messages are parsed or formatted needs the conformance test to keep passing.
Where the specification and a test of the suite disagree with a change, the specification and the suite win.

## Fuzzing

`fuzz/` holds two targets for [cargo-fuzz](https://github.com/rust-fuzz/cargo-fuzz): `parse` gives the parser any text, and `format` also formats what parses, with a locale and values chosen by the input.
Neither may panic, overflow the stack or hang.

```sh
cargo install cargo-fuzz --version 0.13.2 --locked
cargo test --test robustness seed_fuzz_corpus -- --ignored
cargo +nightly fuzz run parse -- -max_total_time=300 -dict=fuzz/mf2.dict
cargo +nightly fuzz run format -- -max_total_time=300 -dict=fuzz/mf2.dict
```

The second command writes the messages of the test suite to `fuzz/corpus`, where the fuzzer starts from them.
Fuzzing needs the nightly toolchain, and Linux or macOS: on Windows, run it in WSL.
The `Fuzz` workflow runs both targets for ten minutes every week.

When a target fails, the input is written to `fuzz/artifacts`.
Fix the cause, and add the input to a test in `tests/robustness.rs` or beside the code, so that it stays fixed.

## Updating the test suite

`tests/message-format-wg/SOURCE.md` names the commit the files were copied from.
To update, copy the same files from a newer commit, change the commit in that file, and run `cargo test --test conformance`.
The files are under the Unicode licence in that folder and are not changed here.

## Style

- `cargo fmt` decides the layout.
- Comments say what the reader cannot see in the code, one sentence per line.
- Names are the ones the specification uses: selector, variant, operand, option, fallback.
- A new dependency needs a reason in the pull request, and a permissive licence such as MIT, Apache-2.0 or Unicode-3.0.

## Releases

1. Add a `## vX.Y.Z` section to `CHANGELOG.md`, breaking changes first.
2. Set the same version in `Cargo.toml`.
3. Merge to `main`, then tag the merged commit `vX.Y.Z` and push the tag.

The release workflow checks that the tag, the version and the changelog agree, runs CI on the tagged commit, and publishes a GitHub release with that changelog section as its notes.

## Licence

This crate is licensed under MIT or Apache-2.0, at the choice of whoever uses it.

By submitting a contribution, you agree that it is licensed under those same two licences, with no other terms or conditions.
A contribution offered under any other terms is not accepted, and a pull request may not change the licence files or the `license` field in `Cargo.toml`.

You also confirm that the contribution is your own work, or that you have the right to submit it under those licences.
