//! Functions a message calls as `:name`, and the values they produce.

#[cfg(feature = "datetime")]
pub mod datetime;
#[cfg(feature = "dimension")]
pub mod dimension;
pub mod number;
pub mod string;

use std::collections::HashMap;
use std::fmt;

use icu_normalizer::ComposingNormalizerBorrowed;

use crate::error::Mf2Error;
use crate::format::Direction;
use crate::value::Mf2Value;

/// What a function is told beyond its operand and options.
pub struct Mf2Context<'a> {
    /// The locale being formatted for, as a BCP 47 tag such as `en`, `fr-CA` or `zh-Hant`.
    ///
    /// It is given for each call and not held by the resolver, because an interface can change language while it runs.
    pub locale: &'a str,
    /// The direction asked for by the `u:dir` option of the expression, when it has one.
    pub direction: Option<Direction>,
    /// The time zone dates and times are shown in when the message names none, as the resolver was given it.
    pub time_zone: Option<&'a str>,
    errors: &'a mut Vec<Mf2Error>,
}

impl<'a> Mf2Context<'a> {
    /// A context for `locale` that collects reported errors in `errors`.
    pub fn new(locale: &'a str, errors: &'a mut Vec<Mf2Error>) -> Self {
        Self {
            locale,
            direction: None,
            time_zone: None,
            errors,
        }
    }

    /// Reports an error that does not stop the function from producing a value, such as an option it had to ignore.
    pub fn report(&mut self, error: Mf2Error) {
        self.errors.push(error);
    }
}

/// A function a message calls as `:name`.
pub trait Mf2Function: Send + Sync {
    /// Resolves an expression that uses this function.
    ///
    /// `operand` is absent for an expression such as `{:name}`.
    /// An error makes the expression a fallback: it is shown as its source, such as `{$count}`, and the error is listed beside the text.
    fn call(
        &self,
        operand: Option<&dyn ResolvedValue>,
        options: &Options,
        context: &mut Mf2Context<'_>,
    ) -> Result<Box<dyn ResolvedValue>, Mf2Error>;
}

/// What an expression resolves to.
///
/// [`ResolvedText`] covers a function that only produces text.
pub trait ResolvedValue: fmt::Debug {
    /// The plain value, as a later function sees it when this is its operand or the value of one of its options.
    fn value(&self) -> Mf2Value;

    /// The options a later function inherits when this is its operand.
    fn options(&self) -> &Options {
        Options::empty()
    }

    /// The text shown for this value.
    ///
    /// An error makes the placeholder a fallback.
    fn format(&self) -> Result<String, Mf2Error>;

    /// The direction of that text.
    fn direction(&self) -> Direction {
        Direction::Unknown
    }

    /// How this value chooses a `.match` variant, when it can.
    fn selector(&self) -> Option<&dyn Selector> {
        None
    }
}

/// How a resolved value chooses among the keys of `.match` variants.
pub trait Selector {
    /// Whether `key` matches the value.
    ///
    /// `key` is in Unicode Normalization Form C.
    /// An error counts as no match and is listed beside the text.
    fn matches(&self, key: &str) -> Result<bool, Mf2Error>;

    /// Whether `key` is a better match than `other`, when both match.
    fn better_than(&self, _key: &str, _other: &str) -> bool {
        false
    }
}

/// The value of one option, after a variable has been replaced by its value.
#[derive(Debug, Clone, PartialEq)]
pub struct OptionValue {
    pub value: Mf2Value,
    /// Whether the message gave the value as a literal, not through a variable or an operand.
    pub literal: bool,
}

/// The options of one function call, by name.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Options {
    entries: Vec<(String, OptionValue)>,
}

static NO_OPTIONS: Options = Options::new();

impl Options {
    pub const fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    /// A shared set of no options.
    pub fn empty() -> &'static Self {
        &NO_OPTIONS
    }

    pub fn get(&self, name: &str) -> Option<&OptionValue> {
        self.entries
            .iter()
            .find(|(entry, _)| entry == name)
            .map(|(_, value)| value)
    }

    /// Sets an option, replacing one of the same name.
    pub fn set(&mut self, name: &str, value: OptionValue) {
        match self.entries.iter_mut().find(|(entry, _)| entry == name) {
            Some((_, existing)) => *existing = value,
            None => self.entries.push((name.to_owned(), value)),
        }
    }

    pub fn remove(&mut self, name: &str) -> Option<OptionValue> {
        let index = self.entries.iter().position(|(entry, _)| entry == name)?;

        Some(self.entries.remove(index).1)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &OptionValue)> {
        self.entries
            .iter()
            .map(|(name, value)| (name.as_str(), value))
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }
}

/// A resolved value that is a piece of text.
///
/// As an operand or an option of a later function it is a string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedText {
    text: String,
    selectable: bool,
}

impl ResolvedText {
    /// A value shown as `text` that cannot choose a `.match` variant.
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            selectable: false,
        }
    }

    /// Lets the value choose the variant whose key is the same text.
    pub fn selectable(mut self) -> Self {
        self.selectable = true;

        self
    }
}

impl ResolvedValue for ResolvedText {
    fn value(&self) -> Mf2Value {
        Mf2Value::String(self.text.clone())
    }

    fn format(&self) -> Result<String, Mf2Error> {
        Ok(self.text.clone())
    }

    fn selector(&self) -> Option<&dyn Selector> {
        if self.selectable {
            return Some(self);
        }

        None
    }
}

impl Selector for ResolvedText {
    fn matches(&self, key: &str) -> Result<bool, Mf2Error> {
        let text = ComposingNormalizerBorrowed::new_nfc().normalize(&self.text);

        Ok(text == key)
    }
}

/// The functions a resolver can call, by name.
pub struct FunctionRegistry {
    functions: HashMap<String, Box<dyn Mf2Function>>,
}

impl FunctionRegistry {
    /// A registry with no functions.
    pub fn new() -> Self {
        Self {
            functions: HashMap::new(),
        }
    }

    /// A registry with the functions of the specification.
    ///
    /// `:number`, `:integer`, `:offset` and `:string` are always there.
    /// `:percent`, `:currency` and `:unit` need the `dimension` feature, which is on by default.
    /// `:date`, `:time` and `:datetime` need the `datetime` feature, which is off by default because they are drafts in the specification.
    pub fn with_defaults() -> Self {
        let mut registry = Self::new();
        registry.register("number", Box::new(number::NumberFunction));
        registry.register("integer", Box::new(number::IntegerFunction));
        registry.register("offset", Box::new(number::OffsetFunction));
        registry.register("string", Box::new(string::StringFunction));

        #[cfg(feature = "dimension")]
        {
            registry.register("percent", Box::new(dimension::PercentFunction));
            registry.register("currency", Box::new(dimension::CurrencyFunction));
            registry.register("unit", Box::new(dimension::UnitFunction));
        }

        #[cfg(feature = "datetime")]
        {
            registry.register("date", Box::new(datetime::DateFunction));
            registry.register("time", Box::new(datetime::TimeFunction));
            registry.register("datetime", Box::new(datetime::DateTimeFunction));
        }

        registry
    }

    /// Registers a function under `name`, which has no `:` in front and may have a namespace, as in `app:money`.
    pub fn register(&mut self, name: &str, function: Box<dyn Mf2Function>) {
        self.functions.insert(name.to_owned(), function);
    }

    pub fn get(&self, name: &str) -> Option<&dyn Mf2Function> {
        self.functions.get(name).map(|function| function.as_ref())
    }
}

impl Default for FunctionRegistry {
    fn default() -> Self {
        Self::with_defaults()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_set_replaces() {
        let mut options = Options::new();

        for value in ["1", "2"] {
            options.set(
                "digits",
                OptionValue {
                    value: value.into(),
                    literal: true,
                },
            );
        }

        assert_eq!(options.len(), 1);
        assert_eq!(options.get("digits").unwrap().value, Mf2Value::from("2"));
        assert!(options.remove("digits").is_some());
        assert!(options.is_empty());
    }

    #[test]
    fn resolved_text_selector() {
        let text = ResolvedText::new("D\u{0323}\u{0307}").selectable();
        let selector = text.selector().unwrap();

        assert_eq!(selector.matches("\u{1E0C}\u{0307}"), Ok(true));
        assert_eq!(selector.matches("other"), Ok(false));
        assert!(ResolvedText::new("x").selector().is_none());
    }
}
