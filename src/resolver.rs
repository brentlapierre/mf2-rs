//! The resolver: a parsed message and its values to formatted parts.

use std::collections::HashMap;
use std::rc::Rc;

use icu_normalizer::ComposingNormalizerBorrowed;

use crate::ast::*;
use crate::error::Mf2Error;
use crate::format::{BidiIsolation, Direction, FormattedPart, FormattedParts};
use crate::functions::number::ResolvedNumber;
use crate::functions::{
    FunctionRegistry, Mf2Context, OptionValue, Options, ResolvedText, ResolvedValue, Selector,
};
use crate::locale;
use crate::value::Mf2Value;

const LEFT_TO_RIGHT_ISOLATE: char = '\u{2066}';
const RIGHT_TO_LEFT_ISOLATE: char = '\u{2067}';
const FIRST_STRONG_ISOLATE: char = '\u{2068}';
const POP_DIRECTIONAL_ISOLATE: char = '\u{2069}';

/// Formats parsed messages.
pub struct Mf2Resolver {
    registry: FunctionRegistry,
    bidi_isolation: BidiIsolation,
    time_zone: Option<String>,
}

impl Mf2Resolver {
    /// A resolver with the functions of the specification that this crate provides.
    ///
    /// [`FunctionRegistry::with_defaults`] lists them.
    pub fn new() -> Self {
        Self::with_registry(FunctionRegistry::with_defaults())
    }

    /// A resolver with the functions of `registry`.
    pub fn with_registry(registry: FunctionRegistry) -> Self {
        Self {
            registry,
            bidi_isolation: BidiIsolation::default(),
            time_zone: None,
        }
    }

    /// Sets the time zone that dates and times are shown in when a message names none.
    ///
    /// `time_zone` is a name from the time-zone database such as `America/Toronto`, `UTC`, or an offset such as `-05:00`.
    /// With no time zone set, a date and time is shown as it was given.
    /// Only the date and time functions of the `datetime` feature use it.
    pub fn with_time_zone(mut self, time_zone: impl Into<String>) -> Self {
        self.time_zone = Some(time_zone.into());

        self
    }

    /// Sets how formatted values are kept from disturbing the direction of the text around them.
    pub fn with_bidi_isolation(mut self, bidi_isolation: BidiIsolation) -> Self {
        self.bidi_isolation = bidi_isolation;

        self
    }

    /// Formats a message in English.
    ///
    /// Text for users should go through [`format_in`](Self::format_in): English plural rules and digit grouping are wrong for other languages.
    pub fn format(
        &self,
        message: &Message,
        variables: &HashMap<String, Mf2Value>,
    ) -> FormattedParts {
        self.format_in(message, variables, "en")
    }

    /// Formats a message for `locale`, a BCP 47 tag such as `en`, `fr-CA` or `zh-Hant`.
    ///
    /// This always produces text.
    /// A placeholder that cannot be resolved is shown as its source, such as `{$name}`, and the cause is in [`FormattedParts::errors`].
    pub fn format_in(
        &self,
        message: &Message,
        variables: &HashMap<String, Mf2Value>,
        locale: &str,
    ) -> FormattedParts {
        let mut run = Run {
            resolver: self,
            variables,
            locale,
            message_direction: locale::direction(&locale::parse(locale)),
            normalizer: ComposingNormalizerBorrowed::new_nfc(),
            scope: HashMap::new(),
            errors: Vec::new(),
        };

        let pattern = match message {
            Message::Simple(pattern) => pattern,
            Message::Complex { declarations, body } => {
                for declaration in declarations {
                    run.declare(declaration);
                }

                match body {
                    ComplexBody::Pattern(pattern) => pattern,
                    ComplexBody::Matcher(matcher) => run.select(matcher),
                }
            }
        };

        let parts = run.format_pattern(pattern);

        FormattedParts {
            parts,
            errors: run.errors,
        }
    }
}

impl Default for Mf2Resolver {
    fn default() -> Self {
        Self::new()
    }
}

/// A resolved value with what the `u:` options of its expression said about it.
#[derive(Debug, Clone)]
struct Bound {
    value: Rc<dyn ResolvedValue>,
    /// The direction set by `u:dir`, which also asks for the value to be isolated.
    direction: Option<Direction>,
    id: Option<String>,
}

impl Bound {
    fn plain(value: impl ResolvedValue + 'static) -> Self {
        Self {
            value: Rc::new(value),
            direction: None,
            id: None,
        }
    }
}

/// A declared variable.
///
/// A declaration is resolved when the variable is first used, so one that is never used reports nothing.
enum Declared<'a> {
    Waiting(&'a Expression),
    /// The resolved value, or nothing when the declaration failed.
    Resolved(Option<Bound>),
}

/// What an expression resolved to.
enum Resolved {
    Value(Bound),
    /// The expression failed, and is shown as this source between braces.
    Fallback(String),
}

/// A selector that matches no key.
struct NoMatch;

impl Selector for NoMatch {
    fn matches(&self, _key: &str) -> Result<bool, Mf2Error> {
        Ok(false)
    }
}

/// The state of formatting one message once.
struct Run<'a> {
    resolver: &'a Mf2Resolver,
    variables: &'a HashMap<String, Mf2Value>,
    locale: &'a str,
    message_direction: Direction,
    normalizer: ComposingNormalizerBorrowed<'static>,
    /// The declared variables.
    scope: HashMap<&'a str, Declared<'a>>,
    errors: Vec<Mf2Error>,
}

impl<'a> Run<'a> {
    fn declare(&mut self, declaration: &'a Declaration) {
        let (name, expression) = match declaration {
            Declaration::Input(expression) => match &expression.operand {
                Some(Operand::Variable(name)) => (name, expression),
                // The parser only builds `.input` from a variable.
                _ => return,
            },
            Declaration::Local { name, expression } => (name, expression),
        };

        self.scope.insert(name, Declared::Waiting(expression));
    }

    /// Looks a variable up among the declared ones and then among the values given to the message.
    ///
    /// Nothing is returned for a variable that has no value or whose declaration failed.
    fn variable(&mut self, name: &str) -> Option<Bound> {
        if let Some((key, declared)) = self.scope.remove_entry(name) {
            let bound = match declared {
                Declared::Resolved(bound) => bound,
                // The variable is out of the scope while its declaration is resolved, so that `.input {$name :function}` reads the value given to the message.
                Declared::Waiting(expression) => match self.resolve(expression) {
                    Resolved::Value(bound) => Some(bound),
                    Resolved::Fallback(_) => None,
                },
            };

            self.scope.insert(key, Declared::Resolved(bound.clone()));

            return bound;
        }

        let value = self.variables.get(name).or_else(|| {
            // Names in a message are in normal form, and the caller's may not be.
            self.variables
                .iter()
                .find(|(given, _)| self.normalizer.normalize(given) == name)
                .map(|(_, value)| value)
        });

        let Some(value) = value else {
            self.errors
                .push(Mf2Error::UnresolvedVariable(name.to_owned()));

            return None;
        };

        Some(match ResolvedNumber::plain(value, self.locale) {
            Some(number) => Bound::plain(number),
            None => Bound::plain(ResolvedText::new(value.as_display())),
        })
    }

    fn resolve(&mut self, expression: &Expression) -> Resolved {
        let source = fallback_source(expression);

        let operand = match &expression.operand {
            None => None,
            Some(Operand::Literal(literal)) => {
                Some(Bound::plain(ResolvedText::new(literal.as_str())))
            }
            Some(Operand::Variable(name)) => match self.variable(name) {
                Some(bound) => Some(bound),
                None => {
                    if let Some(function) = &expression.function {
                        self.errors
                            .push(match self.resolver.registry.get(&function.name) {
                                Some(_) => Mf2Error::BadOperand {
                                    function: function.name.clone(),
                                    message: format!("${name} has no value"),
                                },
                                None => Mf2Error::UnknownFunction(function.name.clone()),
                            });
                    }

                    return Resolved::Fallback(source);
                }
            },
        };

        let Some(function) = &expression.function else {
            return match operand {
                Some(bound) => Resolved::Value(bound),
                // The parser never builds an expression with neither an operand nor a function.
                None => Resolved::Fallback(source),
            };
        };

        let Some(handler) = self.resolver.registry.get(&function.name) else {
            self.errors
                .push(Mf2Error::UnknownFunction(function.name.clone()));

            return Resolved::Fallback(source);
        };

        let mut options = self.options(&function.name, &function.options);
        let direction = self.direction_option(&function.name, &mut options);
        let id = options
            .remove("u:id")
            .map(|option| option.value.as_display());

        let mut context = Mf2Context::new(self.locale, &mut self.errors);
        context.direction = direction;
        context.time_zone = self.resolver.time_zone.as_deref();

        let operand_value = operand.as_ref().map(|bound| bound.value.as_ref());

        match handler.call(operand_value, &options, &mut context) {
            Ok(value) => Resolved::Value(Bound {
                value: Rc::from(value),
                direction,
                id,
            }),
            Err(error) => {
                self.errors.push(error);

                Resolved::Fallback(source)
            }
        }
    }

    /// Replaces the variables among `options` by their values.
    ///
    /// An option whose variable has no value is left out and reported.
    fn options(&mut self, owner: &str, options: &[FunctionOption]) -> Options {
        let mut resolved = Options::new();

        for option in options {
            let value = match &option.value {
                Operand::Literal(literal) => OptionValue {
                    value: Mf2Value::String(literal.clone()),
                    literal: true,
                },
                Operand::Variable(name) => match self.variable(name) {
                    Some(bound) => OptionValue {
                        value: bound.value.value(),
                        literal: false,
                    },
                    None => {
                        self.errors.push(Mf2Error::BadOption {
                            function: owner.to_owned(),
                            option: option.name.clone(),
                            message: format!("${name} has no value"),
                        });

                        continue;
                    }
                },
            };

            resolved.set(&option.name, value);
        }

        resolved
    }

    /// Takes `u:dir` out of `options` and reads it.
    ///
    /// `inherit`, which is also the default, sets no direction.
    fn direction_option(&mut self, owner: &str, options: &mut Options) -> Option<Direction> {
        let option = options.remove("u:dir")?;

        match option.value.as_display().as_str() {
            "ltr" => Some(Direction::Ltr),
            "rtl" => Some(Direction::Rtl),
            "auto" => Some(Direction::Unknown),
            "inherit" => None,
            other => {
                self.errors.push(Mf2Error::BadOption {
                    function: owner.to_owned(),
                    option: "u:dir".into(),
                    message: format!("`{other}` is not one of ltr, rtl, auto and inherit"),
                });

                None
            }
        }
    }

    /// Chooses the pattern of the best variant, as the specification's pattern selection does.
    fn select(&mut self, matcher: &'a Matcher) -> &'a Pattern {
        let bounds: Vec<Option<Bound>> = matcher
            .selectors
            .iter()
            .map(|name| {
                let bound = self
                    .variable(name)
                    .filter(|bound| bound.value.selector().is_some());

                if bound.is_none() {
                    self.errors.push(Mf2Error::BadSelector(name.clone()));
                }

                bound
            })
            .collect();

        let selectors: Vec<&dyn Selector> = bounds
            .iter()
            .map(|bound| {
                bound
                    .as_ref()
                    .and_then(|bound| bound.value.selector())
                    .unwrap_or(&NoMatch)
            })
            .collect();

        let mut errors = Vec::new();
        let mut failed = vec![false; selectors.len()];
        let mut best: Option<&Variant> = None;

        for variant in &matcher.variants {
            let matches =
                variant
                    .keys
                    .iter()
                    .zip(&selectors)
                    .enumerate()
                    .all(|(index, (key, selector))| match key {
                        VariantKey::Star => true,
                        VariantKey::Literal(key) => match selector.matches(key) {
                            Ok(matches) => matches,
                            Err(error @ Mf2Error::BadVariantKey { .. }) => {
                                errors.push(error);

                                false
                            }
                            Err(_) => {
                                failed[index] = true;

                                false
                            }
                        },
                    });

            if !matches {
                continue;
            }

            let is_better = match best {
                None => true,
                Some(best) => is_better_variant(&selectors, &variant.keys, &best.keys),
            };

            if is_better {
                best = Some(variant);
            }
        }

        self.errors.append(&mut errors);

        for (name, failed) in matcher.selectors.iter().zip(failed) {
            if failed {
                self.errors.push(Mf2Error::BadSelector(name.clone()));
            }
        }

        match best {
            Some(variant) => &variant.pattern,
            // A valid message has a variant with only catch-all keys, which always matches.
            None => &matcher.variants[matcher.variants.len() - 1].pattern,
        }
    }

    fn format_pattern(&mut self, pattern: &Pattern) -> Vec<FormattedPart> {
        let mut parts = Vec::new();

        for part in &pattern.parts {
            match part {
                PatternPart::Text(text) => parts.push(FormattedPart::Text(text.clone())),
                PatternPart::Markup(markup) => parts.push(self.format_markup(markup)),
                PatternPart::Expression(expression) => {
                    self.format_expression(expression, &mut parts);
                }
            }
        }

        parts
    }

    fn format_expression(&mut self, expression: &Expression, parts: &mut Vec<FormattedPart>) {
        let formatted = match self.resolve(expression) {
            Resolved::Fallback(source) => Err(source),
            Resolved::Value(bound) => match bound.value.format() {
                Ok(text) => Ok((text, bound)),
                Err(error) => {
                    self.errors.push(error);

                    Err(fallback_source(expression))
                }
            },
        };

        let (part, direction, is_isolated) = match formatted {
            Ok((text, bound)) => {
                let direction = bound.direction.unwrap_or_else(|| bound.value.direction());

                (
                    FormattedPart::Expression {
                        text,
                        direction,
                        id: bound.id,
                    },
                    direction,
                    bound.direction.is_some(),
                )
            }
            Err(source) => (
                FormattedPart::Fallback { source },
                Direction::Unknown,
                false,
            ),
        };

        let opening = match (self.resolver.bidi_isolation, direction) {
            (BidiIsolation::None, _) => None,
            (BidiIsolation::Default, Direction::Ltr) => {
                let needs_isolate = is_isolated || self.message_direction != Direction::Ltr;

                needs_isolate.then_some(LEFT_TO_RIGHT_ISOLATE)
            }
            (BidiIsolation::Default, Direction::Rtl) => Some(RIGHT_TO_LEFT_ISOLATE),
            (BidiIsolation::Default, Direction::Unknown) => Some(FIRST_STRONG_ISOLATE),
        };

        match opening {
            Some(opening) => {
                parts.push(FormattedPart::Isolate(opening));
                parts.push(part);
                parts.push(FormattedPart::Isolate(POP_DIRECTIONAL_ISOLATE));
            }
            None => parts.push(part),
        }
    }

    fn format_markup(&mut self, markup: &Markup) -> FormattedPart {
        let mut options = self.options(&markup.name, &markup.options);

        if options.remove("u:dir").is_some() {
            self.errors.push(Mf2Error::BadOption {
                function: markup.name.clone(),
                option: "u:dir".into(),
                message: "markup has no direction".into(),
            });
        }

        let id = options
            .remove("u:id")
            .map(|option| option.value.as_display());
        let name = markup.name.clone();
        let options = options
            .iter()
            .map(|(name, option)| (name.to_owned(), option.value.as_display()))
            .collect();

        match markup.kind {
            MarkupKind::Open => FormattedPart::MarkupOpen { name, options, id },
            MarkupKind::Standalone => FormattedPart::MarkupStandalone { name, options, id },
            MarkupKind::Close => FormattedPart::MarkupClose { name, options, id },
        }
    }
}

/// Whether `keys` is a better match than `best`, when both match: the specification's `SelectorsCompare`.
fn is_better_variant(
    selectors: &[&dyn Selector],
    keys: &[VariantKey],
    best: &[VariantKey],
) -> bool {
    for ((key, other), selector) in keys.iter().zip(best).zip(selectors) {
        match (key, other) {
            (VariantKey::Star, VariantKey::Star) => {}
            (VariantKey::Star, VariantKey::Literal(_)) => return false,
            (VariantKey::Literal(_), VariantKey::Star) => return true,
            (VariantKey::Literal(key), VariantKey::Literal(other)) => {
                if key != other {
                    return selector.better_than(key, other);
                }
            }
        }
    }

    false
}

/// How an expression is shown when it cannot be resolved.
fn fallback_source(expression: &Expression) -> String {
    match (&expression.operand, &expression.function) {
        (Some(Operand::Variable(name)), _) => format!("${name}"),
        (Some(Operand::Literal(literal)), _) => {
            format!("|{}|", literal.replace('\\', r"\\").replace('|', r"\|"))
        }
        (None, Some(function)) => format!(":{}", function.name),
        (None, None) => "\u{FFFD}".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn format_in(locale: &str, source: &str, variables: &[(&str, Mf2Value)]) -> FormattedParts {
        let message = crate::parse(source).unwrap();
        let variables = variables
            .iter()
            .map(|(name, value)| ((*name).to_owned(), value.clone()))
            .collect();

        Mf2Resolver::new()
            .with_bidi_isolation(BidiIsolation::None)
            .format_in(&message, &variables, locale)
    }

    fn text(source: &str, variables: &[(&str, Mf2Value)]) -> String {
        let formatted = format_in("en", source, variables);

        assert_eq!(formatted.errors, []);

        formatted.to_string()
    }

    #[test]
    fn text_and_variables() {
        assert_eq!(text("Hello, world!", &[]), "Hello, world!");
        assert_eq!(
            text("Hello, {$name}!", &[("name", "World".into())]),
            "Hello, World!"
        );
        assert_eq!(text("", &[]), "");
    }

    #[test]
    fn literals() {
        assert_eq!(text("{1.5}", &[]), "1.5");
        assert_eq!(text("{|John Doe|}", &[]), "John Doe");
    }

    #[test]
    fn unresolved_variable() {
        let formatted = format_in("en", "Hello, {$name}!", &[]);

        assert_eq!(formatted.to_string(), "Hello, {$name}!");
        assert_eq!(
            formatted.errors,
            [Mf2Error::UnresolvedVariable("name".into())]
        );
    }

    #[test]
    fn unknown_function() {
        let formatted = format_in("en", "{|a\\|b| :shout} {:now}", &[]);

        assert_eq!(formatted.to_string(), "{|a\\|b|} {:now}");
        assert_eq!(
            formatted.errors,
            [
                Mf2Error::UnknownFunction("shout".into()),
                Mf2Error::UnknownFunction("now".into()),
            ]
        );
    }

    #[test]
    fn failed_declaration() {
        let formatted = format_in("en", ".local $x = {abc :number} {{{$x}}}", &[]);

        assert_eq!(formatted.to_string(), "{$x}");
        assert!(matches!(
            formatted.errors[..],
            [Mf2Error::BadOperand { .. }]
        ));
    }

    #[test]
    fn declarations() {
        assert_eq!(
            text(
                ".input {$count :number minimumFractionDigits=1}\n.local $next = {$count :offset add=1}\n{{{$count} then {$next}}}",
                &[("count", 5.into())]
            ),
            "5.0 then 6.0"
        );
    }

    #[test]
    fn plural_selection_by_locale() {
        let source =
            ".input {$count :number}\n.match $count\none {{{$count} file}}\n* {{{$count} files}}";

        assert_eq!(text(source, &[("count", 1.into())]), "1 file");
        assert_eq!(text(source, &[("count", 5.into())]), "5 files");
        assert_eq!(
            format_in("fr", source, &[("count", 0.into())]).to_string(),
            "0 file"
        );
        assert_eq!(
            format_in("zh", source, &[("count", 1.into())]).to_string(),
            "1 files"
        );
    }

    #[test]
    fn exact_key_preferred() {
        let source =
            ".input {$count :integer}\n.match $count\none {{one}}\n1 {{exactly one}}\n* {{other}}";

        assert_eq!(text(source, &[("count", 1.into())]), "exactly one");
    }

    #[test]
    fn multiple_selectors() {
        let source = ".input {$a :string}\n.input {$b :string}\n.match $a $b\nx * {{x any}}\nx y {{x y}}\n* * {{any}}";

        assert_eq!(text(source, &[("a", "x".into()), ("b", "y".into())]), "x y");
        assert_eq!(
            text(source, &[("a", "x".into()), ("b", "z".into())]),
            "x any"
        );
        assert_eq!(text(source, &[("a", "q".into()), ("b", "y".into())]), "any");
    }

    #[test]
    fn unresolved_selector() {
        let source = ".input {$count :number}\n.match $count\none {{one}}\n* {{other}}";
        let formatted = format_in("en", source, &[]);

        assert_eq!(formatted.to_string(), "other");
        assert!(
            formatted
                .errors
                .contains(&Mf2Error::BadSelector("count".into()))
        );
    }

    #[test]
    fn markup_parts() {
        let formatted = format_in("en", "Click {#b u:id=first}here{/b} {#br/}", &[]);

        assert_eq!(formatted.to_string(), "Click here ");
        assert_eq!(
            formatted.parts[1],
            FormattedPart::MarkupOpen {
                name: "b".into(),
                options: vec![],
                id: Some("first".into()),
            }
        );
        assert!(matches!(
            formatted.parts[3],
            FormattedPart::MarkupClose { .. }
        ));
        assert!(matches!(
            formatted.parts[5],
            FormattedPart::MarkupStandalone { .. }
        ));
    }

    #[test]
    fn default_bidi_isolation() {
        let message = crate::parse("{$name} has {$count :number}").unwrap();
        let variables = HashMap::from([
            ("name".to_owned(), Mf2Value::from("Ada")),
            ("count".to_owned(), Mf2Value::from(3)),
        ]);
        let resolver = Mf2Resolver::new();

        assert_eq!(
            resolver.format_in(&message, &variables, "en").to_string(),
            "\u{2068}Ada\u{2069} has 3"
        );
        assert_eq!(
            resolver.format_in(&message, &variables, "ar").to_string(),
            "\u{2068}Ada\u{2069} has \u{2067}3\u{2069}"
        );
    }

    #[test]
    fn direction_option() {
        let message = crate::parse("{$name :string u:dir=ltr}").unwrap();
        let variables = HashMap::from([("name".to_owned(), Mf2Value::from("Ada"))]);

        assert_eq!(
            Mf2Resolver::new().format(&message, &variables).to_string(),
            "\u{2066}Ada\u{2069}"
        );
    }
}
