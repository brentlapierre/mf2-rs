use std::fmt;

use crate::error::Mf2Error;

/// The direction text is read in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Direction {
    /// Left to right.
    Ltr,
    /// Right to left.
    Rtl,
    /// Not known, so the text decides when it is shown.
    #[default]
    Unknown,
}

/// How a formatted value is kept from disturbing the direction of the text around it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BidiIsolation {
    /// The specification's default strategy.
    /// A value is wrapped in Unicode isolate characters unless both it and the message are known to read left to right.
    #[default]
    Default,
    /// Nothing is added.
    None,
}

/// One part of a formatted message.
#[derive(Debug, Clone, PartialEq)]
pub enum FormattedPart {
    /// Literal text of the pattern.
    Text(String),
    /// The formatted value of an expression.
    Expression {
        text: String,
        direction: Direction,
        /// The value of the `u:id` option, when the expression has one.
        id: Option<String>,
    },
    /// An expression that could not be resolved or formatted.
    ///
    /// As text it is the source between braces, such as `{$name}`.
    Fallback { source: String },
    /// A Unicode isolate character put around a value by [`BidiIsolation::Default`].
    Isolate(char),
    /// `{#name}`.
    MarkupOpen {
        name: String,
        options: Vec<(String, String)>,
        id: Option<String>,
    },
    /// `{#name/}`.
    MarkupStandalone {
        name: String,
        options: Vec<(String, String)>,
        id: Option<String>,
    },
    /// `{/name}`.
    MarkupClose {
        name: String,
        options: Vec<(String, String)>,
        id: Option<String>,
    },
}

/// A formatted message: its parts, and the errors met on the way.
///
/// Formatting always produces text.
/// A part that failed is a [`FormattedPart::Fallback`] and its cause is in `errors`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FormattedParts {
    pub parts: Vec<FormattedPart>,
    pub errors: Vec<Mf2Error>,
}

impl FormattedParts {
    /// The message as one string.
    ///
    /// Markup adds nothing to it.
    pub fn to_plain_text(&self) -> String {
        let mut out = String::new();

        for part in &self.parts {
            match part {
                FormattedPart::Text(text) | FormattedPart::Expression { text, .. } => {
                    out.push_str(text);
                }
                FormattedPart::Fallback { source } => {
                    out.push('{');
                    out.push_str(source);
                    out.push('}');
                }
                FormattedPart::Isolate(character) => out.push(*character),
                FormattedPart::MarkupOpen { .. }
                | FormattedPart::MarkupStandalone { .. }
                | FormattedPart::MarkupClose { .. } => {}
            }
        }

        out
    }

    /// Whether formatting met no error.
    pub fn is_clean(&self) -> bool {
        self.errors.is_empty()
    }
}

impl fmt::Display for FormattedParts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_plain_text())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text() {
        let parts = FormattedParts {
            parts: vec![
                FormattedPart::Text("hello ".into()),
                FormattedPart::Expression {
                    text: "world".into(),
                    direction: Direction::Unknown,
                    id: None,
                },
            ],
            errors: vec![],
        };

        assert_eq!(parts.to_plain_text(), "hello world");
        assert_eq!(parts.to_string(), "hello world");
        assert!(parts.is_clean());
    }

    #[test]
    fn plain_text_skips_markup() {
        let parts = FormattedParts {
            parts: vec![
                FormattedPart::Text("click ".into()),
                FormattedPart::MarkupOpen {
                    name: "bold".into(),
                    options: vec![],
                    id: None,
                },
                FormattedPart::Text("here".into()),
                FormattedPart::MarkupClose {
                    name: "bold".into(),
                    options: vec![],
                    id: None,
                },
            ],
            errors: vec![],
        };

        assert_eq!(parts.to_plain_text(), "click here");
    }

    #[test]
    fn plain_text_fallback() {
        let parts = FormattedParts {
            parts: vec![FormattedPart::Fallback {
                source: "$name".into(),
            }],
            errors: vec![Mf2Error::UnresolvedVariable("name".into())],
        };

        assert_eq!(parts.to_plain_text(), "{$name}");
        assert!(!parts.is_clean());
    }
}
