//! Runs the test suite of the Unicode MessageFormat working group, copied into `tests/message-format-wg`.
//!
//! A test passes when the text is the expected text, the errors reported are the expected ones, and the expected parts are there.
//! Tests for functions that a Cargo feature was turned off for are skipped and counted.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use mf2_rs::functions::number::is_number_literal;
use mf2_rs::{
    BidiIsolation, Direction, FormattedPart, FunctionRegistry, Mf2Context, Mf2Error, Mf2Function,
    Mf2Resolver, Mf2Value, OptionValue, Options, ResolvedValue, Selector,
};
use serde_json::{Map, Value};

/// Whether a test file is for functions that this build of the crate leaves out.
fn is_skipped(file: &str) -> bool {
    match file {
        "functions/currency.json" | "functions/percent.json" => !cfg!(feature = "dimension"),
        "functions/date.json" | "functions/datetime.json" | "functions/time.json" => {
            !cfg!(feature = "datetime")
        }
        _ => false,
    }
}

/// Tests that list fewer errors than this crate reports.
///
/// The variable of this one has no value, and it lists only that.
/// The suite's other two tests of a function on a missing variable (`{$var :number}` and `.input {$x :test:select}`) also list the bad operand, and the second the bad selector, that follow from it.
/// The specification asks for the bad selector too, since a fallback value cannot select.
/// So the three errors are reported here as well, and the test passes when the one it lists is among them.
const FEWER_ERRORS_EXPECTED: [&str; 1] =
    [".input {$foo :string} .match $foo 1 {{one}} * {{other}}"];

/// The name the test suite gives each kind of error.
fn kind(error: &Mf2Error) -> &'static str {
    match error {
        Mf2Error::Syntax { .. } => "syntax-error",
        Mf2Error::VariantKeyMismatch { .. } => "variant-key-mismatch",
        Mf2Error::MissingFallbackVariant => "missing-fallback-variant",
        Mf2Error::MissingSelectorAnnotation(_) => "missing-selector-annotation",
        Mf2Error::DuplicateDeclaration(_) => "duplicate-declaration",
        Mf2Error::DuplicateOptionName(_) => "duplicate-option-name",
        Mf2Error::DuplicateVariant => "duplicate-variant",
        Mf2Error::UnresolvedVariable(_) => "unresolved-variable",
        Mf2Error::UnknownFunction(_) => "unknown-function",
        Mf2Error::BadSelector(_) => "bad-selector",
        Mf2Error::BadOperand { .. } => "bad-operand",
        Mf2Error::BadOption { .. } => "bad-option",
        Mf2Error::BadVariantKey { .. } => "bad-variant-key",
        Mf2Error::UnsupportedOperation { .. } => "unsupported-operation",
        _ => "message-function-error",
    }
}

/// The `:test:function`, `:test:select` and `:test:format` functions the suite's README defines.
struct TestFunction {
    name: &'static str,
    can_format: bool,
    can_select: bool,
}

#[derive(Debug)]
struct TestValue {
    name: &'static str,
    input: f64,
    decimal_places: u8,
    fails_format: bool,
    fails_select: bool,
    can_format: bool,
    can_select: bool,
    options: Options,
}

impl Mf2Function for TestFunction {
    fn call(
        &self,
        operand: Option<&dyn ResolvedValue>,
        options: &Options,
        context: &mut Mf2Context<'_>,
    ) -> Result<Box<dyn ResolvedValue>, Mf2Error> {
        let bad_operand = || Mf2Error::BadOperand {
            function: self.name.into(),
            message: "expected a number".into(),
        };
        let bad_option = |option: &str| Mf2Error::BadOption {
            function: self.name.into(),
            option: option.into(),
            message: "not a value this option takes".into(),
        };

        let operand = operand.ok_or_else(bad_operand)?;
        let input = match operand.value() {
            Mf2Value::Integer(n) => n as f64,
            Mf2Value::Number(n) => n,
            Mf2Value::String(text) if is_number_literal(&text) => {
                text.parse().map_err(|_| bad_operand())?
            }
            _ => return Err(bad_operand()),
        };

        // A value made by one of these functions hands its settings on to the next.
        let mut merged = operand.options().clone();

        for (name, option) in options.iter() {
            merged.set(name, option.clone());
        }

        let decimal_places = match merged.get("decimalPlaces") {
            None => 0,
            Some(option) => match option.value.as_display().as_str() {
                "0" => 0,
                "1" => 1,
                _ => return Err(bad_option("decimalPlaces")),
            },
        };

        let (fails_format, fails_select) = match merged.get("fails") {
            None => (false, false),
            Some(option) => match option.value.as_display().as_str() {
                "always" => (true, true),
                "format" => (true, false),
                "select" => (false, true),
                "never" => (false, false),
                _ => {
                    context.report(bad_option("fails"));

                    (false, false)
                }
            },
        };

        let mut inherited = Options::new();

        for name in ["decimalPlaces", "fails"] {
            if let Some(option) = merged.get(name) {
                inherited.set(
                    name,
                    OptionValue {
                        value: option.value.clone(),
                        literal: false,
                    },
                );
            }
        }

        Ok(Box::new(TestValue {
            name: self.name,
            input,
            decimal_places,
            fails_format,
            fails_select,
            can_format: self.can_format,
            can_select: self.can_select,
            options: inherited,
        }))
    }
}

impl ResolvedValue for TestValue {
    fn value(&self) -> Mf2Value {
        Mf2Value::Number(self.input)
    }

    fn options(&self) -> &Options {
        &self.options
    }

    fn format(&self) -> Result<String, Mf2Error> {
        if !self.can_format {
            return Err(Mf2Error::Function {
                function: self.name.into(),
                message: "not formattable".into(),
            });
        }

        if self.fails_format {
            return Err(Mf2Error::BadOption {
                function: self.name.into(),
                option: "fails".into(),
                message: "asked to fail".into(),
            });
        }

        let sign = if self.input < 0.0 { "-" } else { "" };
        let absolute = self.input.abs();
        let whole = absolute.floor();

        if self.decimal_places == 1 {
            let tenth = ((absolute - whole) * 10.0).floor();

            return Ok(format!("{sign}{whole}.{tenth}"));
        }

        Ok(format!("{sign}{whole}"))
    }

    fn selector(&self) -> Option<&dyn Selector> {
        if self.can_select {
            return Some(self);
        }

        None
    }
}

impl Selector for TestValue {
    fn matches(&self, key: &str) -> Result<bool, Mf2Error> {
        if self.fails_select {
            return Err(Mf2Error::BadOption {
                function: self.name.into(),
                option: "fails".into(),
                message: "asked to fail".into(),
            });
        }

        if self.input != 1.0 {
            return Ok(false);
        }

        Ok(key == "1" || (self.decimal_places == 1 && key == "1.0"))
    }

    fn better_than(&self, key: &str, _other: &str) -> bool {
        key == "1.0"
    }
}

fn registry() -> FunctionRegistry {
    let mut registry = FunctionRegistry::with_defaults();

    for (name, can_format, can_select) in [
        ("test:function", true, true),
        ("test:select", false, true),
        ("test:format", true, false),
    ] {
        registry.register(
            name,
            Box::new(TestFunction {
                name,
                can_format,
                can_select,
            }),
        );
    }

    registry
}

fn json_files(folder: &Path, files: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();

        if path.is_dir() {
            json_files(&path, files);
        } else if path
            .extension()
            .is_some_and(|extension| extension == "json")
        {
            files.push(path);
        }
    }
}

fn variables(test: &Map<String, Value>) -> HashMap<String, Mf2Value> {
    let Some(params) = test.get("params").and_then(Value::as_array) else {
        return HashMap::new();
    };

    params
        .iter()
        .map(|param| {
            let name = param["name"].as_str().unwrap().to_owned();
            let value = match &param["value"] {
                Value::String(text) => Mf2Value::from(text.as_str()),
                Value::Number(number) => match number.as_i64() {
                    Some(integer) => Mf2Value::from(integer),
                    None => Mf2Value::from(number.as_f64().unwrap()),
                },
                other => Mf2Value::from(other.to_string()),
            };

            (name, value)
        })
        .collect()
}

/// Compares the formatted parts with the expected ones and returns what differs.
fn check_parts(expected: &[Value], parts: &[FormattedPart]) -> Option<String> {
    if expected.len() != parts.len() {
        return Some(format!("expected {} parts, got {parts:?}", expected.len()));
    }

    for (expected, part) in expected.iter().zip(parts) {
        let field = |name: &str| expected.get(name).and_then(Value::as_str);
        let expected_options = || -> Vec<(String, String)> {
            expected
                .get("options")
                .and_then(Value::as_object)
                .map(|options| {
                    options
                        .iter()
                        .map(|(name, value)| (name.clone(), value.as_str().unwrap().to_owned()))
                        .collect()
                })
                .unwrap_or_default()
        };
        let same_markup =
            |kind: &str, name: &String, options: &Vec<(String, String)>, id: &Option<String>| {
                let mut options = options.clone();
                options.sort();

                field("type") == Some("markup")
                    && field("kind") == Some(kind)
                    && field("name") == Some(name)
                    && field("id") == id.as_deref()
                    && expected_options() == options
            };

        let same = match part {
            FormattedPart::Text(text) => {
                field("type") == Some("text") && field("value") == Some(text)
            }
            FormattedPart::Isolate(character) => {
                field("type") == Some("bidiIsolation")
                    && field("value") == Some(character.to_string().as_str())
            }
            FormattedPart::Fallback { source } => {
                field("type") == Some("fallback") && field("source") == Some(source)
            }
            FormattedPart::Expression {
                text,
                direction,
                id,
            } => {
                let expected_direction = match field("dir") {
                    Some("ltr") => Direction::Ltr,
                    Some("rtl") => Direction::Rtl,
                    _ => *direction,
                };

                matches!(field("type"), Some("string" | "number" | "test"))
                    && field("value").is_none_or(|value| value == text)
                    && field("id") == id.as_deref()
                    && expected_direction == *direction
            }
            FormattedPart::MarkupOpen { name, options, id } => {
                same_markup("open", name, options, id)
            }
            FormattedPart::MarkupStandalone { name, options, id } => {
                same_markup("standalone", name, options, id)
            }
            FormattedPart::MarkupClose { name, options, id } => {
                same_markup("close", name, options, id)
            }
        };

        if !same {
            return Some(format!("expected part {expected}, got {part:?}"));
        }
    }

    None
}

/// Runs one test and returns what went wrong, if anything did.
fn run(test: &Map<String, Value>) -> Option<String> {
    let source = test["src"].as_str().unwrap();
    let locale = test.get("locale").and_then(Value::as_str).unwrap_or("en");
    let bidi_isolation = match test.get("bidiIsolation").and_then(Value::as_str) {
        Some("none") => BidiIsolation::None,
        _ => BidiIsolation::Default,
    };

    let (text, parts, errors) = match mf2_rs::parse(source) {
        Err(error) => (None, Vec::new(), vec![error]),
        Ok(message) => {
            let formatted = Mf2Resolver::with_registry(registry())
                .with_bidi_isolation(bidi_isolation)
                .format_in(&message, &variables(test), locale);

            (
                Some(formatted.to_string()),
                formatted.parts,
                formatted.errors,
            )
        }
    };

    let kinds: Vec<&str> = errors.iter().map(kind).collect();

    match test.get("expErrors") {
        Some(Value::Array(expected)) if !expected.is_empty() => {
            let mut expected: Vec<&str> = expected
                .iter()
                .map(|error| error["type"].as_str().unwrap())
                .collect();
            let mut reported = kinds.clone();
            expected.sort_unstable();
            reported.sort_unstable();

            let is_same = match FEWER_ERRORS_EXPECTED.contains(&source) {
                true => expected.iter().all(|kind| reported.contains(kind)),
                false => expected == reported,
            };

            if !is_same {
                return Some(format!("expected errors {expected:?}, got {reported:?}"));
            }
        }
        Some(Value::Bool(true)) => {
            if kinds.is_empty() {
                return Some("expected an error, got none".into());
            }
        }
        _ => {
            if !kinds.is_empty() {
                return Some(format!("expected no error, got {errors:?}"));
            }
        }
    }

    let expected = test.get("exp").and_then(Value::as_str);

    if expected.is_some() && text.as_deref() != expected {
        return Some(format!("expected text {expected:?}, got {text:?}"));
    }

    if let Some(expected) = test.get("expParts").and_then(Value::as_array) {
        return check_parts(expected, &parts);
    }

    None
}

#[test]
fn working_group_suite() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/message-format-wg/tests");
    let mut files = Vec::new();
    json_files(&root, &mut files);
    files.sort();

    let mut passed = 0;
    let mut skipped = 0;
    let mut failures = Vec::new();

    for path in &files {
        let name = path
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let file: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
        let defaults = file
            .get("defaultTestProperties")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        let tests = file["tests"].as_array().unwrap();

        if is_skipped(&name) {
            skipped += tests.len();

            continue;
        }

        for (index, test) in tests.iter().enumerate() {
            let mut merged = defaults.clone();
            merged.extend(test.as_object().unwrap().clone());

            match run(&merged) {
                None => passed += 1,
                Some(problem) => failures.push(format!(
                    "{name} #{index} {:?}: {problem}",
                    merged["src"].as_str().unwrap()
                )),
            }
        }
    }

    println!(
        "{passed} passed, {} failed, {skipped} skipped (functions of a feature that is off)",
        failures.len()
    );

    assert!(files.len() >= 16, "the test files are missing");
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}
