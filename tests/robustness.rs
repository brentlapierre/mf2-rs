//! Broken input must give an error or a fallback, never a panic.
//!
//! Every message of the working group's suite is cut short at each character, and has each character removed and doubled.
//! Whatever still parses is formatted.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use mf2_rs::{Mf2Resolver, Mf2Value};
use serde_json::Value;

fn collect_sources(folder: &Path, sources: &mut Vec<String>) {
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();

        if path.is_dir() {
            collect_sources(&path, sources);

            continue;
        }

        let file: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();

        for test in file["tests"].as_array().unwrap() {
            sources.push(test["src"].as_str().unwrap().to_owned());
        }
    }
}

fn parse_and_format(resolver: &Mf2Resolver, variables: &HashMap<String, Mf2Value>, source: &str) {
    if let Ok(message) = mf2_rs::parse(source) {
        for locale in ["en", "ar", "not a locale"] {
            let _ = resolver.format_in(&message, variables, locale).to_string();
        }
    }
}

#[test]
fn mutated_messages() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/message-format-wg/tests");
    let mut all = Vec::new();
    collect_sources(&root, &mut all);

    let resolver = Mf2Resolver::new();
    let variables = HashMap::from([
        ("x".to_owned(), Mf2Value::from(1)),
        ("foo".to_owned(), Mf2Value::from("text")),
        ("bar".to_owned(), Mf2Value::from(f64::NAN)),
        ("var".to_owned(), Mf2Value::from(-0.5)),
    ]);
    let mut count = 0;

    for source in &all {
        parse_and_format(&resolver, &variables, source);

        for (index, character) in source.char_indices() {
            let after = index + character.len_utf8();
            let cut = &source[..index];
            let removed = format!("{cut}{}", &source[after..]);
            let doubled = format!("{}{character}{}", &source[..after], &source[after..]);

            for mutated in [cut, &removed, &doubled] {
                parse_and_format(&resolver, &variables, mutated);
                count += 1;
            }
        }
    }

    assert!(count > 10_000, "only {count} inputs were tried");
}

#[test]
fn extreme_numbers() {
    let resolver = Mf2Resolver::new();
    let message = mf2_rs::parse(
        "{$n :number} {$n :integer} {$n :offset add=99} {$n :number maximumSignificantDigits=1 minimumIntegerDigits=99}",
    )
    .unwrap();

    for value in [
        Mf2Value::from(i64::MIN),
        Mf2Value::from(u64::MAX),
        Mf2Value::Integer(i128::MAX),
        Mf2Value::Integer(i128::MIN),
        Mf2Value::from(f64::MAX),
        Mf2Value::from(f64::MIN_POSITIVE),
        Mf2Value::from(f64::INFINITY),
        Mf2Value::from(-0.0),
        Mf2Value::from("1e99999"),
        Mf2Value::from("-1e-99999"),
        Mf2Value::from("9".repeat(5000)),
    ] {
        let variables = HashMap::from([("n".to_owned(), value)]);
        let _ = resolver.format(&message, &variables).to_string();
    }
}

/// Writes every message of the suite into the folders the fuzz targets start from.
///
/// It is not a test of the crate, so it only runs when asked for: `cargo test --test robustness seed_fuzz_corpus -- --ignored`.
#[test]
#[ignore = "writes files for the fuzzer"]
fn seed_fuzz_corpus() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut all = Vec::new();
    collect_sources(&root.join("tests/message-format-wg/tests"), &mut all);

    // The `format` target reads two bytes of settings before the message.
    for (target, prefix) in [("parse", ""), ("format", "\0\0")] {
        let folder = root.join("fuzz/corpus").join(target);
        fs::create_dir_all(&folder).unwrap();

        for (index, source) in all.iter().enumerate() {
            fs::write(
                folder.join(format!("suite-{index:03}")),
                format!("{prefix}{source}"),
            )
            .unwrap();
        }
    }
}
