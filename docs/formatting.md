# Formatting

An `Mf2Resolver` formats a parsed message with values, for a locale.

```rust
use mf2_rs::prelude::*;
use std::collections::HashMap;

let message = parse("{$name} has {$count :number} files")?;
let resolver = Mf2Resolver::new();

let mut variables = HashMap::new();
variables.insert("name".to_owned(), Mf2Value::from("Ada"));
variables.insert("count".to_owned(), Mf2Value::from(1200));

let formatted = resolver.format_in(&message, &variables, "fr-CA");
println!("{formatted}");
```

- `format_in(&message, &variables, locale)` takes a BCP 47 tag such as `en`, `fr-CA` or `zh-Hant`.
  The locale is given for each call, so one resolver serves every language.
- `format(&message, &variables)` is `format_in` with `en`.
- A resolver holds no state between calls and can be shared between threads.

## Values

`Mf2Value` is what a message is given.

| Variant          | From                             |
| ---------------- | -------------------------------- |
| `String(String)` | `&str`, `String`                 |
| `Integer(i128)`  | every integer type, kept exactly |
| `Number(f64)`    | `f32`, `f64`                     |

A number given with no function is written for the locale, as `:number` writes it.
A string that reads as a number, such as `"12.50"`, can be the operand of a number function and keeps its digits exactly.

A date or time is a string in ISO 8601 form, such as `2006-01-02`, `2006-01-02T15:04:05` or `2006-01-02T15:04:05.250-05:00`.
`Mf2Value::from` also takes a `std::time::SystemTime`, and stores it as that text in UTC.

## Time zones

This applies to the date and time functions, which need the `datetime` feature.

A date and time is shown in the first of these that is there:

1. The `timeZone` option of the expression.
2. The time zone of the resolver: `Mf2Resolver::new().with_time_zone("America/Toronto")`.
3. The offset the value came with, or none.

A zone is a name from the time-zone database, `UTC`, or an offset such as `-05:00`.
A value with an offset, or one that ends in `Z`, is moved to the zone.
A value with no offset is taken to be on the clock of the zone already.
The names come from the system's time-zone database, and on Windows from a copy built into the program.

## The result

Formatting always produces text and never returns an error.

```rust
pub struct FormattedParts {
    pub parts: Vec<FormattedPart>,
    pub errors: Vec<Mf2Error>,
}
```

`to_string()` gives the message as one string.
A placeholder that could not be resolved is shown as its source between braces, such as `{$name}`, and the cause is in `errors`.
Whether to show that text, log the errors or fall back to another language is the caller's decision.

`parts` is for a caller that builds something other than a string.

| Part                                            | Is                                                                           |
| ----------------------------------------------- | ---------------------------------------------------------------------------- |
| `Text(String)`                                  | Literal text of the pattern                                                  |
| `Expression { text, direction, id }`            | The formatted value of a placeholder, with the `u:id` option when it has one |
| `Fallback { source }`                           | A placeholder that failed                                                    |
| `Isolate(char)`                                 | An isolate character around a value                                          |
| `MarkupOpen`, `MarkupStandalone`, `MarkupClose` | Markup, with its name, options and `u:id`                                    |

Markup adds nothing to the string.
An application turns the markup parts into its own elements, such as a link or bold text.

## Text direction

A value put into a sentence can change how the text around it is ordered when the two read in different directions.
By default the resolver follows the specification's default strategy: a value is wrapped in Unicode isolate characters (U+2066 to U+2069) unless both it and the message are known to read left to right.

- A number in a left-to-right locale is not wrapped.
- A string is wrapped, because its direction is not known.
- `{$name :string u:dir=ltr}` sets the direction, with `ltr`, `rtl` or `auto`.

The characters are invisible.
A caller that compares strings exactly, or that shows text where they are not wanted, turns them off:

```rust
let resolver = Mf2Resolver::new().with_bidi_isolation(BidiIsolation::None);
```

## Selection

`.match` chooses the best variant as the specification describes.
A key that matches exactly beats a plural category, which beats `*`, wherever the variants are written.
With several selectors the first one counts most.

A selector that cannot be used, because it has no value or its function cannot select, matches only `*` and reports `BadSelector`.

## Declarations

A declaration is resolved when its variable is first used, and once.
One that is never used reports nothing, even when its value is missing.
