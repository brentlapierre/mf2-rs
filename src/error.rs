use std::fmt;

/// An error found while parsing or formatting a message.
///
/// The names are those of the MessageFormat 2 specification.
/// [`parse`](crate::parse) returns the syntax and data model errors.
/// Formatting never fails: it lists the other errors beside the text, in [`FormattedParts::errors`](crate::FormattedParts::errors).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Mf2Error {
    /// The source is not a well-formed message.
    Syntax {
        message: String,
        /// The byte offset in the source where parsing stopped.
        position: usize,
    },
    /// A variant has a different number of keys than the `.match` has selectors.
    VariantKeyMismatch { selectors: usize, keys: usize },
    /// No variant has only catch-all keys.
    MissingFallbackVariant,
    /// A selector does not lead back to a declaration that has a function.
    MissingSelectorAnnotation(String),
    /// A variable is declared twice, or declared after it was used by an earlier declaration.
    DuplicateDeclaration(String),
    /// An option is given twice in one expression or markup.
    DuplicateOptionName(String),
    /// Two variants have the same keys.
    DuplicateVariant,
    /// A variable has no value.
    UnresolvedVariable(String),
    /// A function is not in the registry.
    UnknownFunction(String),
    /// A selector cannot be used to choose a variant.
    BadSelector(String),
    /// A function was given an operand it cannot use.
    BadOperand { function: String, message: String },
    /// A function was given an option it cannot use.
    BadOption {
        function: String,
        option: String,
        message: String,
    },
    /// A variant key is not one the selector's function understands.
    BadVariantKey { function: String, key: String },
    /// A function was asked for something it does not do.
    UnsupportedOperation { function: String, message: String },
    /// A function failed for a reason of its own.
    Function { function: String, message: String },
}

impl fmt::Display for Mf2Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax { message, position } => {
                write!(f, "syntax error at byte {position}: {message}")
            }
            Self::VariantKeyMismatch { selectors, keys } => {
                write!(f, "a variant has {keys} keys for {selectors} selectors")
            }
            Self::MissingFallbackVariant => {
                write!(f, "no variant has only catch-all keys")
            }
            Self::MissingSelectorAnnotation(name) => {
                write!(f, "selector ${name} has no function")
            }
            Self::DuplicateDeclaration(name) => {
                write!(f, "variable ${name} is declared more than once")
            }
            Self::DuplicateOptionName(name) => {
                write!(f, "option {name} is given more than once")
            }
            Self::DuplicateVariant => write!(f, "two variants have the same keys"),
            Self::UnresolvedVariable(name) => write!(f, "unresolved variable: ${name}"),
            Self::UnknownFunction(name) => write!(f, "unknown function: :{name}"),
            Self::BadSelector(name) => write!(f, "${name} cannot be used as a selector"),
            Self::BadOperand { function, message } => {
                write!(f, "bad operand for :{function}: {message}")
            }
            Self::BadOption {
                function,
                option,
                message,
            } => {
                write!(f, "bad option {option} for :{function}: {message}")
            }
            Self::BadVariantKey { function, key } => {
                write!(f, "bad variant key for :{function}: {key}")
            }
            Self::UnsupportedOperation { function, message } => {
                write!(f, "unsupported operation in :{function}: {message}")
            }
            Self::Function { function, message } => {
                write!(f, ":{function} failed: {message}")
            }
        }
    }
}

impl std::error::Error for Mf2Error {}
