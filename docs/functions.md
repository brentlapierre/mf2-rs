# Functions

A resolver made with `Mf2Resolver::new()` has the functions below.
Digits, grouping, decimal marks and plural categories come from ICU4X.

## `:number`

Shows a number the way the locale writes it.
The operand is a number, or a string that reads as one, such as `12.50` or `1.5e3`.

| Option                     | Values                                                                                             | Default      |
| -------------------------- | -------------------------------------------------------------------------------------------------- | ------------ |
| `select`                   | `plural`, `ordinal`, `exact`                                                                       | `plural`     |
| `signDisplay`              | `auto`, `always`, `exceptZero`, `negative`, `never`                                                | `auto`       |
| `useGrouping`              | `auto`, `always`, `never`, `min2`                                                                  | `auto`       |
| `minimumIntegerDigits`     | 0 to 99                                                                                            | 1            |
| `minimumFractionDigits`    | 0 to 99                                                                                            | 0            |
| `maximumFractionDigits`    | 0 to 99                                                                                            | 3            |
| `minimumSignificantDigits` | 1 to 99                                                                                            |              |
| `maximumSignificantDigits` | 1 to 99                                                                                            |              |
| `trailingZeroDisplay`      | `auto`, `stripIfInteger`                                                                           | `auto`       |
| `roundingPriority`         | `auto`, `morePrecision`, `lessPrecision`                                                           | `auto`       |
| `roundingIncrement`        | 1, 2, 5, 10, 20, 25, 50, 100, 200, 250, 500, 1000, 2000, 2500, 5000                                | 1            |
| `roundingMode`             | `ceil`, `floor`, `expand`, `trunc`, `halfCeil`, `halfFloor`, `halfExpand`, `halfTrunc`, `halfEven` | `halfExpand` |

An option whose value cannot be used is ignored and reported as `BadOption`.

In `.match`, a key that is a number matches that exact value, and `zero`, `one`, `two`, `few`, `many` and `other` match the plural category of the number in the locale.
The category is that of the number as it is shown, so `1.0` is `other` in English.
`select=ordinal` uses the categories of first, second, third; `select=exact` uses none.
`select` must be written as a literal.

## `:integer`

`:number` for whole numbers.
A fraction is dropped, not rounded, so 4.7 is `4`.
It takes `select`, `signDisplay`, `useGrouping`, `minimumIntegerDigits` and `maximumSignificantDigits`.

## `:offset`

Adds to or subtracts from a number: `{$count :offset subtract=1}`.
Exactly one of `add` and `subtract` is given, as a whole number from 0 to 99.

## `:string`

Shows a value as plain text.
In `.match` it chooses the variant whose key is that text.

## Inherited options

A value keeps the options it was resolved with, and a later number function starts from them.

```
.input {$count :number signDisplay=always}
{{{$count :offset add=1}}}
```

This shows `+2` for 1.

## `:percent`

Shows a fraction as a percentage: 0.25 is `25%`.
It needs the `dimension` feature.

It takes `signDisplay`, `useGrouping`, `minimumFractionDigits`, `maximumFractionDigits`, `minimumSignificantDigits`, `maximumSignificantDigits`, `trailingZeroDisplay`, `roundingPriority` and `roundingMode`, with the values `:number` gives them.
No fraction digits are shown unless an option asks for them.

In `.match` it chooses by the percentage and not the fraction, so `1` and `one` match 0.01.
The value it hands to a later function is still the fraction.

## `:currency`

Shows an amount of money.
It needs the `dimension` feature.

```
{$price :currency currency=CAD}
```

| Option                | Values                                            | Default                                                      |
| --------------------- | ------------------------------------------------- | ------------------------------------------------------------ |
| `currency`            | A three-letter code such as `USD`, in either case | Required                                                     |
| `currencyDisplay`     | `symbol`, `narrowSymbol`, `code`, `name`, `never` | `symbol`                                                     |
| `currencySign`        | `standard`, `accounting`                          | `standard`                                                   |
| `fractionDigits`      | `auto`, or 0 to 99                                | `auto`: what the currency uses, 2 for most and 0 for the yen |
| `trailingZeroDisplay` | `auto`, `stripIfInteger`                          | `auto`                                                       |

It also takes `useGrouping`, `minimumIntegerDigits`, `minimumSignificantDigits`, `maximumSignificantDigits`, `roundingPriority`, `roundingIncrement` and `roundingMode`.

| In `en-US`                     | 1234.5                      | -5                       |
| ------------------------------ | --------------------------- | ------------------------ |
| `currency=CAD`                 | `CA$1,234.50`               | `-CA$5.00`               |
| `currencyDisplay=narrowSymbol` | `$1,234.50`                 | `-$5.00`                 |
| `currencyDisplay=code`         | `CAD 1,234.50`              | `-CAD 5.00`              |
| `currencyDisplay=name`         | `1,234.50 Canadian dollars` | `-5.00 Canadian dollars` |
| `currencySign=accounting`      | `CA$1,234.50`               | `(CA$5.00)`              |

- A code is not checked against a list, because currencies are added and retired. One with no symbol in the locale is shown by its code.
- An amount with no `currency` reports `BadOperand`.
- A value that already is an amount, as in `.local $total = {$n :currency currency=EUR}`, keeps its currency, and a `currency` option on a later `:currency` is reported as `BadOption`.
- An amount does not choose a `.match` variant.

## `:unit`

Shows a measure.
It is a draft in the specification, and needs the `dimension` feature.

```
{$distance :unit unit=kilometer unitDisplay=long}
```

| Option        | Values                                                        | Default  |
| ------------- | ------------------------------------------------------------- | -------- |
| `unit`        | A CLDR unit identifier such as `kilometer`, `pound` or `hour` | Required |
| `unitDisplay` | `short`, `narrow`, `long`                                     | `short`  |

It also takes `signDisplay`, `useGrouping`, the digit options, `roundingPriority`, `roundingIncrement` and `roundingMode`.

- Names are there for units of length, mass, volume, duration and area, which is what ICU4X has data for.
  Another unit, such as `kilometer-per-hour` or `celsius`, reports `UnsupportedOperation` and shows the placeholder as its source.
- `usage`, which would convert to the units a locale prefers, is not provided.
  It reports `UnsupportedOperation`, and the measure is shown in its own unit.

## `:date`

Shows the date of a date and time.
The date and time functions are drafts in the specification, so their options can still change.
For that reason they are behind the `datetime` feature, which is off by default:

```toml
mf2-rs = { version = "1.0", features = ["datetime"] }
```

Without it, a message that uses one shows the placeholder as its source and reports `UnknownFunction`.

The operand is ISO 8601 text: a date, or a date and time with an optional offset.
[Formatting](formatting.md#time-zones) says how the time zone is chosen.

| Option     | Values                                                                                                 | Default          |
| ---------- | ------------------------------------------------------------------------------------------------------ | ---------------- |
| `fields`   | `weekday`, `day-weekday`, `month-day`, `month-day-weekday`, `year-month-day`, `year-month-day-weekday` | `year-month-day` |
| `length`   | `long`, `medium`, `short`                                                                              | `medium`         |
| `timeZone` | `input`, `UTC`, a name such as `America/Toronto`, or an offset such as `-05:00`                        |                  |
| `calendar` | A calendar such as `gregory`, `buddhist`, `hebrew` or `japanese`                                       | The locale's     |

`{$due :date}` is `Jan 2, 2006` in English, and `{$due :date length=long}` is `2 janvier 2006` in French.

## `:time`

Shows the time of a date and time.

| Option                 | Values                     | Default               |
| ---------------------- | -------------------------- | --------------------- |
| `precision`            | `hour`, `minute`, `second` | `minute`              |
| `timeZoneStyle`        | `long`, `short`            | The zone is not shown |
| `hour12`               | `true`, `false`            | The locale's          |
| `timeZone`, `calendar` | As for `:date`             |                       |

With `timeZoneStyle`, a named zone is shown by name, as `EST` or `Eastern Standard Time`, and an offset as `GMT-5` or `GMT-05:00`.
A time with no zone and no offset is shown without one.

## `:datetime`

Shows a date and its time.

It takes `dateFields` and `dateLength`, which are the `fields` and `length` of `:date`, and `timePrecision`, which is the `precision` of `:time`.
It also takes `timeZoneStyle`, `hour12`, `timeZone` and `calendar`.

`{$sent :datetime}` is `Jan 2, 2006, 3:04 PM` in English.

For all three functions:

- `fields`, `length`, `precision`, `timeZoneStyle` and their `:datetime` names must be written as literals.
  Given through a variable they are ignored and reported as `BadOption`.
- `timeZone`, `hour12` and `calendar` pass on to a later date or time function, as in `.local $utc = {$sent :datetime timeZone=UTC}`.
- `timeZone=input` asks for the offset the value came with, and reports `BadOperand` when it has none.
- A zone that is not known reports `BadOption` and shows the placeholder as its source.

## Adding a function

A function implements `Mf2Function` and is registered under a name.
The specification asks for a namespace on functions it does not define, as in `app:upper`.

```rust
use mf2_rs::prelude::*;
use mf2_rs::{Mf2Context, Options, ResolvedText, ResolvedValue};

struct Upper;

impl Mf2Function for Upper {
    fn call(
        &self,
        operand: Option<&dyn ResolvedValue>,
        _options: &Options,
        _context: &mut Mf2Context<'_>,
    ) -> Result<Box<dyn ResolvedValue>, Mf2Error> {
        let Some(operand) = operand else {
            return Err(Mf2Error::BadOperand {
                function: "app:upper".into(),
                message: "there is no text".into(),
            });
        };

        Ok(Box::new(ResolvedText::new(
            operand.value().as_display().to_uppercase(),
        )))
    }
}

let mut registry = FunctionRegistry::with_defaults();
registry.register("app:upper", Box::new(Upper));

let resolver = Mf2Resolver::with_registry(registry);
```

- `operand.value()` is the plain value, and `operand.options()` the options an earlier function resolved it with.
- `options` holds the options of this call, with variables already replaced by their values.
  `OptionValue::literal` says whether the message wrote the value as a literal.
- `context.locale` is the locale being formatted for, and `context.time_zone` the time zone the resolver was given.
  `context.report(error)` lists an error without failing, for an option that had to be ignored.
- Returning an error makes the placeholder a fallback.

`ResolvedText::new(text)` is enough for a function that only produces text, and `.selectable()` lets it choose a variant by that text.
A function that needs more implements `ResolvedValue`: the value later functions see, the options they inherit, the text, its direction, and a `Selector` for `.match`.
