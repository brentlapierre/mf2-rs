//! The parsed form of a message.
//!
//! The shapes follow the data model of the MessageFormat 2 specification.
//! Variable names and variant keys are stored in Unicode Normalization Form C, as the specification compares them.

/// A parsed message.
#[derive(Debug, Clone, PartialEq)]
pub enum Message {
    /// A message that is one pattern and nothing else.
    Simple(Pattern),
    /// A message with declarations, a quoted pattern or a `.match`.
    Complex {
        declarations: Vec<Declaration>,
        body: ComplexBody,
    },
}

/// What follows the declarations of a complex message.
#[derive(Debug, Clone, PartialEq)]
pub enum ComplexBody {
    /// A quoted pattern, `{{…}}`.
    Pattern(Pattern),
    /// A `.match` with its variants.
    Matcher(Matcher),
}

/// A `.match`: the variables it selects on, and the variants to choose from.
#[derive(Debug, Clone, PartialEq)]
pub struct Matcher {
    /// The names of the selector variables, without the `$`.
    pub selectors: Vec<String>,
    pub variants: Vec<Variant>,
}

/// One variant of a `.match`: one key for each selector, and the pattern used when they match.
#[derive(Debug, Clone, PartialEq)]
pub struct Variant {
    pub keys: Vec<VariantKey>,
    pub pattern: Pattern,
}

/// A key of a variant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VariantKey {
    /// A literal key such as `one`, `1` or `|two words|`.
    Literal(String),
    /// The catch-all key, `*`.
    Star,
}

/// A sequence of text, expressions and markup.
#[derive(Debug, Clone, PartialEq)]
pub struct Pattern {
    pub parts: Vec<PatternPart>,
}

/// One part of a pattern.
#[derive(Debug, Clone, PartialEq)]
pub enum PatternPart {
    /// Literal text, with escapes already replaced by the characters they stand for.
    Text(String),
    /// A placeholder that stands for a value, `{…}`.
    Expression(Expression),
    /// A markup placeholder, `{#…}`, `{#…/}` or `{/…}`.
    Markup(Markup),
}

/// An expression: an operand, a function, or both.
///
/// The parser never produces an expression with neither.
#[derive(Debug, Clone, PartialEq)]
pub struct Expression {
    pub operand: Option<Operand>,
    pub function: Option<Function>,
    pub attributes: Vec<Attribute>,
}

/// A literal or a variable, used as an operand or as the value of an option.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Operand {
    /// A literal, quoted or not, with escapes already replaced.
    Literal(String),
    /// A variable, by name, without the `$`.
    Variable(String),
}

/// A function and its options, `:name option=value`.
#[derive(Debug, Clone, PartialEq)]
pub struct Function {
    /// The name without the `:`, with its namespace if it has one, such as `number` or `ns:name`.
    pub name: String,
    pub options: Vec<FunctionOption>,
}

/// One option of a function or of markup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FunctionOption {
    pub name: String,
    pub value: Operand,
}

/// An attribute, `@name` or `@name=value`.
///
/// Attributes are kept for tools that read a message and have no effect on formatting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attribute {
    pub name: String,
    pub value: Option<String>,
}

/// A declaration at the start of a complex message.
#[derive(Debug, Clone, PartialEq)]
pub enum Declaration {
    /// `.input {$name :function}`.
    ///
    /// The operand of the expression is always a variable.
    Input(Expression),
    /// `.local $name = {expression}`.
    Local {
        name: String,
        expression: Expression,
    },
}

/// A markup placeholder.
#[derive(Debug, Clone, PartialEq)]
pub struct Markup {
    pub kind: MarkupKind,
    /// The name with its namespace if it has one, such as `b` or `html:b`.
    pub name: String,
    pub options: Vec<FunctionOption>,
    pub attributes: Vec<Attribute>,
}

/// Which of the three forms a markup placeholder takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkupKind {
    /// `{#name}`.
    Open,
    /// `{#name/}`.
    Standalone,
    /// `{/name}`.
    Close,
}
