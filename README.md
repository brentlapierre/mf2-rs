# mf2-rs

A parser and formatter for [Unicode MessageFormat 2](https://www.unicode.org/reports/tr35/tr35-messageFormat.html) in Rust.

- Follows the specification: syntax, data model rules, fallback values, pattern selection and text direction.
- Numbers, currencies, dates, time zones and plural rules come from [ICU4X](https://github.com/unicode-org/icu4x), so they are right for every locale in CLDR.
- Formatting never fails: a placeholder that cannot be resolved is shown as its source, and the cause is listed beside the text.
- Passes all 462 tests of the working group's test suite, which runs with `cargo test --all-features`.
- The parser and the formatter are fuzzed.

```toml
[dependencies]
mf2-rs = "1.0"
```

## Example

```rust
use mf2_rs::prelude::*;
use std::collections::HashMap;

let message = parse(
    ".input {$count :number}
     .match $count
     one {{{$count} file}}
     *   {{{$count} files}}",
)
.unwrap();

let resolver = Mf2Resolver::new();
let mut variables = HashMap::new();
variables.insert("count".to_owned(), Mf2Value::from(1200));

assert_eq!(resolver.format_in(&message, &variables, "en").to_string(), "1,200 files");
assert_eq!(resolver.format_in(&message, &variables, "fr-CA").to_string(), "1\u{a0}200 files");
```

Parse a message once and keep the `Message`: it can be formatted any number of times, for any locale.

## What it provides

| Part of the specification                                                 | Here                                                                           |
| ------------------------------------------------------------------------- | ------------------------------------------------------------------------------ |
| Syntax, with `.input`, `.local`, `.match`, markup, attributes and escapes | Yes                                                                            |
| Data model errors, such as a `.match` with no catch-all variant           | Yes, from `parse`                                                              |
| Fallback values and the list of errors                                    | Yes                                                                            |
| Pattern selection with several selectors                                  | Yes                                                                            |
| Default bidirectional isolation, `u:dir` and `u:id`                       | Yes                                                                            |
| `:number`, `:integer`, `:offset`, `:string`                               | Yes                                                                            |
| `:percent`, `:currency`                                                   | Yes, with the `dimension` feature                                              |
| `:unit`, which is a draft                                                 | Yes, with the `dimension` feature, for length, mass, volume, duration and area |
| `:date`, `:time`, `:datetime`, which are drafts                           | Yes, with the `datetime` feature, which is off by default                      |
| Functions of your own                                                     | Yes, through `FunctionRegistry`                                                |

```rust
// `:date` needs the `datetime` feature.
let message = parse("{$price :currency currency=CAD} by {$due :date length=long}").unwrap();
// en-CA: $1,234.50 by January 2, 2006
// fr-CA: 1 234,50 $ by 2 janvier 2006
```

## Cargo features

| Feature     | By default | Adds                             | Brings in                                                  |
| ----------- | ---------- | -------------------------------- | ---------------------------------------------------------- |
| `dimension` | On         | `:percent`, `:currency`, `:unit` | `icu_experimental`, which ICU4X does not call stable yet   |
| `datetime`  | Off        | `:date`, `:time`, `:datetime`    | `icu_datetime`, and `jiff` for moving a time between zones |

The date and time functions are drafts in the specification: their options can still change, and this crate will change with them.
So they are left out unless you ask for them.

```toml
# With dates and times:
mf2-rs = { version = "1.0", features = ["datetime"] }

# With numbers and text only:
mf2-rs = { version = "1.0", default-features = false }
```

The crate depends on 35 crates with no feature, 52 by default, and 67 with both.
A message that calls a function that was left out shows the placeholder as its source and reports `UnknownFunction`.

## Things to know

- A value put into a message is wrapped in Unicode isolate characters unless both it and the message are known to read left to right, as the specification requires by default.
  They are invisible, and they keep a right-to-left name from reordering the text around it.
  `Mf2Resolver::with_bidi_isolation(BidiIsolation::None)` turns this off.
- A number given with no function, as in `{$count}`, is written for the locale, so 1200 is `1,200` in English.
  Give an identifier as a string to show its digits as they are.
- `.match` selects on a variable that a declaration gave a function, as in `.input {$count :number}`.
  The form of earlier drafts, `.match {$count :number}`, is a syntax error.
- A date or time is given as ISO 8601 text, such as `2006-01-02T15:04:05Z`, or as a `SystemTime`.
  It is shown in the time zone the message names, else the one set with `Mf2Resolver::with_time_zone`, else as it was given.
- `:unit` is a draft in the specification too, so its options can still change with it.

## Documentation

- [Parsing](docs/parsing.md): the syntax in short, and the parsed message.
- [Formatting](docs/formatting.md): the resolver, locales, parts, markup and text direction.
- [Functions](docs/functions.md): the functions provided, their options, and how to add one.
- [Errors](docs/errors.md): every error and when it is reported.

## Conformance

The test suite of the [Unicode MessageFormat working group](https://github.com/unicode-org/message-format-wg) is copied into `tests/message-format-wg`, at the commit named in `SOURCE.md` there.
`cargo test --test conformance` runs all of it and prints how many tests passed.
With a feature turned off, the tests for its functions are skipped and counted.

Two fuzz targets in `fuzz/` feed the parser and the formatter arbitrary input, and a workflow runs them every week.
[CONTRIBUTING.md](CONTRIBUTING.md) says how to run them.

## Licence

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.

A contribution is accepted only under those same two licences, as [CONTRIBUTING.md](CONTRIBUTING.md) says.

The files in `tests/message-format-wg` are the working group's, under the Unicode licence in that folder.
