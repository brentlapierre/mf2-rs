# Changelog

Each release lists what changed and, first, what breaks.
Versions follow semver: a breaking change bumps the major version, a new feature the minor, and a fix the patch.

## v1.0.1

- Update minimum supported Rust version to 1.88 and remove the rust-toolchain.toml file.

## v1.0.0

- A parser and formatter for Unicode MessageFormat 2 that follows the specification: its syntax, its data model rules, fallback values, pattern selection and the default handling of text direction.
- Every function of the specification: `:number`, `:integer`, `:offset`, `:string`, `:percent`, `:currency`, and the drafts `:unit`, `:date`, `:time` and `:datetime`.
- Digits, grouping, currency symbols and names, unit names, dates, time-zone names and plural categories come from ICU4X for every locale in CLDR.
- The Cargo feature `dimension` (percent, currency, unit) is on by default and can be turned off.
- The Cargo feature `datetime` (date, time, datetime) is off by default, because those functions are drafts in the specification and their options can still change.
- It passes all 462 tests of the working group's test suite.
