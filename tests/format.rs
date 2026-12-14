//! The crate used the way an application uses it: parse, format for a locale, and add a function.

use std::collections::HashMap;

use mf2_rs::prelude::*;
use mf2_rs::{Mf2Context, Options, ResolvedText, ResolvedValue};

fn format_in(locale: &str, source: &str, variables: &[(&str, Mf2Value)]) -> FormattedParts {
    let message = parse(source).unwrap();
    let variables: HashMap<String, Mf2Value> = variables
        .iter()
        .map(|(name, value)| ((*name).to_owned(), value.clone()))
        .collect();

    Mf2Resolver::new()
        .with_bidi_isolation(BidiIsolation::None)
        .format_in(&message, &variables, locale)
}

fn text(locale: &str, source: &str, variables: &[(&str, Mf2Value)]) -> String {
    let formatted = format_in(locale, source, variables);

    assert_eq!(formatted.errors, []);

    formatted.to_string()
}

const FILES: &str = "\
.input {$count :number}
.match $count
0   {{No files}}
one {{{$count} file}}
*   {{{$count} files}}";

#[test]
fn plural_english() {
    assert_eq!(text("en", FILES, &[("count", 0.into())]), "No files");
    assert_eq!(text("en", FILES, &[("count", 1.into())]), "1 file");
    assert_eq!(text("en", FILES, &[("count", 1200.into())]), "1,200 files");
}

#[test]
fn plural_french() {
    assert_eq!(text("fr-CA", FILES, &[("count", 1.5.into())]), "1,5 file");
    assert_eq!(
        text("fr-CA", FILES, &[("count", 1200.into())]),
        "1\u{A0}200 files"
    );
}

#[test]
fn plural_french_many() {
    let source = "\
.input {$count :number}
.match $count
one  {{{$count} octet}}
many {{{$count} d'octets}}
*    {{{$count} octets}}";

    assert_eq!(text("fr", source, &[("count", 1.into())]), "1 octet");
    assert_eq!(text("fr", source, &[("count", 2.into())]), "2 octets");
    assert_eq!(
        text("fr", source, &[("count", 1_000_000.into())]),
        "1\u{202F}000\u{202F}000 d'octets"
    );
}

#[test]
fn string_selection() {
    let source = "\
.input {$kind :string}
.match $kind
file   {{A file}}
folder {{A folder}}
*      {{Something else}}";

    assert_eq!(text("en", source, &[("kind", "folder".into())]), "A folder");
    assert_eq!(
        text("en", source, &[("kind", "link".into())]),
        "Something else"
    );
}

#[test]
fn unannotated_number() {
    assert_eq!(text("en", "{$size} MB", &[("size", 1.5.into())]), "1.5 MB");
    assert_eq!(text("fr", "{$size} Mo", &[("size", 1.5.into())]), "1,5 Mo");
}

#[test]
fn escaped_braces() {
    assert_eq!(text("en", r"Use \{name\} here", &[]), "Use {name} here");
}

#[test]
fn local_variable_reuse() {
    let source =
        ".local $shown = {$count :number minimumFractionDigits=2}\n{{{$shown} and {$shown}}}";

    assert_eq!(text("en", source, &[("count", 2.into())]), "2.00 and 2.00");
}

#[test]
fn unused_declaration() {
    assert_eq!(
        text("en", ".input {$missing :number}\n{{fine}}", &[]),
        "fine"
    );
}

#[test]
fn fallback_and_errors() {
    let formatted = format_in(
        "en",
        "{$user} has {$count :number} files",
        &[("count", "many".into())],
    );

    assert_eq!(formatted.to_string(), "{$user} has {$count} files");
    assert_eq!(formatted.errors.len(), 2);
    assert_eq!(
        formatted.errors[0],
        Mf2Error::UnresolvedVariable("user".into())
    );
    assert_eq!(
        formatted.errors[0].to_string(),
        "unresolved variable: $user"
    );
    assert!(matches!(formatted.errors[1], Mf2Error::BadOperand { .. }));
}

#[test]
fn parse_errors() {
    assert!(matches!(
        parse("{$name"),
        Err(Mf2Error::Syntax { position: 6, .. })
    ));
    assert_eq!(
        parse(".input {$count :number}\n.match $count\none {{one}}"),
        Err(Mf2Error::MissingFallbackVariant)
    );
    assert_eq!(
        parse(".match $count\none {{one}}\n* {{other}}"),
        Err(Mf2Error::MissingSelectorAnnotation("count".into()))
    );
}

/// Shows text in capitals.
struct UpperFunction;

impl Mf2Function for UpperFunction {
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

#[test]
fn custom_function() {
    let mut registry = FunctionRegistry::with_defaults();
    registry.register("app:upper", Box::new(UpperFunction));

    let resolver = Mf2Resolver::with_registry(registry).with_bidi_isolation(BidiIsolation::None);
    let message = parse("Hello, {$name :app:upper}! {:app:upper}").unwrap();
    let variables = HashMap::from([("name".to_owned(), Mf2Value::from("world"))]);
    let formatted = resolver.format(&message, &variables);

    assert_eq!(formatted.to_string(), "Hello, WORLD! {:app:upper}");
    assert!(matches!(
        formatted.errors[..],
        [Mf2Error::BadOperand { .. }]
    ));
}

#[test]
fn markup_parts() {
    let formatted = format_in(
        "en",
        "Read the {#link href=$url}guide{/link}.",
        &[("url", "https://example.com".into())],
    );

    assert_eq!(formatted.to_string(), "Read the guide.");
    assert_eq!(
        formatted.parts,
        [
            FormattedPart::Text("Read the ".into()),
            FormattedPart::MarkupOpen {
                name: "link".into(),
                options: vec![("href".into(), "https://example.com".into())],
                id: None,
            },
            FormattedPart::Text("guide".into()),
            FormattedPart::MarkupClose {
                name: "link".into(),
                options: vec![],
                id: None,
            },
            FormattedPart::Text(".".into()),
        ]
    );
}

#[test]
fn default_bidi_isolation() {
    let message = parse("Hello, {$name}!").unwrap();
    let variables = HashMap::from([("name".to_owned(), Mf2Value::from("World"))]);

    assert_eq!(
        Mf2Resolver::new().format(&message, &variables).to_string(),
        "Hello, \u{2068}World\u{2069}!"
    );
}

#[cfg(all(feature = "dimension", feature = "datetime"))]
#[test]
fn price_and_date() {
    let message = parse("{$price :currency currency=CAD} by {$due :date length=long}").unwrap();
    let variables = HashMap::from([
        ("price".to_owned(), Mf2Value::from(1234.5)),
        ("due".to_owned(), Mf2Value::from("2006-01-02")),
    ]);
    let resolver = Mf2Resolver::new().with_bidi_isolation(BidiIsolation::None);
    let show = |locale: &str| {
        let formatted = resolver.format_in(&message, &variables, locale);

        assert!(formatted.errors.is_empty(), "{:?}", formatted.errors);

        formatted.to_string()
    };

    assert_eq!(show("en-CA"), "$1,234.50 by January 2, 2006");
    assert_eq!(show("fr-CA"), "1\u{a0}234,50\u{a0}$ by 2 janvier 2006");
}

#[cfg(feature = "dimension")]
#[test]
fn currency_displays() {
    let resolver = Mf2Resolver::new().with_bidi_isolation(BidiIsolation::None);
    let show = |options: &str, amount: f64| {
        let message = parse(&format!("{{$n :currency currency=CAD {options}}}")).unwrap();
        let variables = HashMap::from([("n".to_owned(), Mf2Value::from(amount))]);
        let formatted = resolver.format_in(&message, &variables, "en-US");

        assert!(formatted.errors.is_empty(), "{:?}", formatted.errors);

        formatted.to_string()
    };

    for (options, positive, negative) in [
        ("", "CA$1,234.50", "-CA$5.00"),
        ("currencyDisplay=narrowSymbol", "$1,234.50", "-$5.00"),
        (
            "currencyDisplay=code",
            "CAD\u{a0}1,234.50",
            "-CAD\u{a0}5.00",
        ),
        (
            "currencyDisplay=name",
            "1,234.50 Canadian dollars",
            "-5.00 Canadian dollars",
        ),
        ("currencySign=accounting", "CA$1,234.50", "(CA$5.00)"),
    ] {
        assert_eq!(show(options, 1234.5), positive, "{options}");
        assert_eq!(show(options, -5.0), negative, "{options}");
    }
}

#[cfg(not(feature = "dimension"))]
#[test]
fn function_left_out() {
    let message = parse("{$n :percent}").unwrap();
    let variables = HashMap::from([("n".to_owned(), Mf2Value::from(0.5))]);
    let formatted = Mf2Resolver::new()
        .with_bidi_isolation(BidiIsolation::None)
        .format(&message, &variables);

    assert_eq!(formatted.to_plain_text(), "{$n}");
    assert_eq!(
        formatted.errors,
        [Mf2Error::UnknownFunction("percent".into())]
    );
}
