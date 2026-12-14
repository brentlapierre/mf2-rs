//! Parses any text and formats the message it gives.
//!
//! The first two bytes of the input choose the locale and the values of the variables, and the rest is the message.
//! Formatting must produce text for every message, locale and value, and never panic.

#![no_main]

use std::collections::HashMap;
use std::sync::LazyLock;

use libfuzzer_sys::fuzz_target;
use mf2_rs::{Mf2Resolver, Mf2Value};

/// Locales with different digits, plural rules, text direction and calendars, and two that are not locales.
const LOCALES: [&str; 12] = [
    "en",
    "en-US",
    "fr-CA",
    "de",
    "ar-EG",
    "he",
    "ja",
    "hi-IN",
    "th-TH-u-ca-buddhist",
    "ru",
    "",
    "not a locale",
];

/// The names messages in the test suite and the documentation use for their variables.
const NAMES: [&str; 12] = [
    "n", "count", "x", "y", "var", "foo", "bar", "name", "d", "date", "price", "val",
];

/// Values of each kind a message can be given, with the awkward ones of each.
fn value(choice: u8) -> Mf2Value {
    match choice % 16 {
        0 => Mf2Value::from(0),
        1 => Mf2Value::from(1),
        2 => Mf2Value::from(-1),
        3 => Mf2Value::Integer(i128::MAX),
        4 => Mf2Value::Integer(i128::MIN),
        5 => Mf2Value::from(1.5),
        6 => Mf2Value::from(-0.0),
        7 => Mf2Value::from(f64::NAN),
        8 => Mf2Value::from(f64::INFINITY),
        9 => Mf2Value::from(1e300),
        10 => Mf2Value::from(5e-324),
        11 => Mf2Value::from("2006-01-02T15:04:06Z"),
        12 => Mf2Value::from("9999-12-31T23:59:59.999999999+14:00"),
        13 => Mf2Value::from("1e400"),
        14 => Mf2Value::from("\u{202e}\u{5d0}\u{0301} text"),
        _ => Mf2Value::from(""),
    }
}

static RESOLVERS: LazyLock<[Mf2Resolver; 2]> = LazyLock::new(|| {
    [
        Mf2Resolver::new(),
        Mf2Resolver::new().with_time_zone("America/Toronto"),
    ]
});

fuzz_target!(|data: &[u8]| {
    let Some((head, rest)) = data.split_first_chunk::<2>() else {
        return;
    };

    let Ok(source) = std::str::from_utf8(rest) else {
        return;
    };

    let Ok(message) = mf2_rs::parse(source) else {
        return;
    };

    let locale = LOCALES[usize::from(head[0]) % LOCALES.len()];
    let resolver = &RESOLVERS[usize::from(head[0] >> 7)];
    let variables: HashMap<String, Mf2Value> = NAMES
        .iter()
        .enumerate()
        .map(|(index, name)| {
            // Each variable gets a different value, so that one message sees several kinds at once.
            let choice = head[1].wrapping_add(u8::try_from(index).unwrap_or(0));

            ((*name).to_owned(), value(choice))
        })
        .collect();

    let formatted = resolver.format_in(&message, &variables, locale);
    let _ = formatted.to_string();
    let _ = formatted.to_plain_text();
});
