//! A parser and formatter for [MessageFormat 2](https://www.unicode.org/reports/tr35/tr35-messageFormat.html).
//!
//! [`parse`] turns source text into a [`Message`], and an [`Mf2Resolver`] formats it with values for a locale.
//! Numbers, currencies, dates and plural rules come from ICU4X, so they are right for every locale in CLDR.
//!
//! # Cargo features
//!
//!
//! - `dimension`, on by default, adds `:percent`, `:currency` and `:unit`.
//!   They use `icu_experimental`, whose interface is not stable yet.
//! - `datetime`, off by default, adds `:date`, `:time` and `:datetime`.
//!   They are drafts in the specification, so their options can still change with it.
//!
//! # Example
//!
//! ```
//! use mf2_rs::prelude::*;
//! use std::collections::HashMap;
//!
//! let message = parse(
//!     ".input {$count :number}
//!      .match $count
//!      one {{{$count} file}}
//!      *   {{{$count} files}}",
//! )
//! .unwrap();
//!
//! let resolver = Mf2Resolver::new();
//! let mut variables = HashMap::new();
//! variables.insert("count".to_owned(), Mf2Value::from(1200));
//!
//! let formatted = resolver.format_in(&message, &variables, "en");
//! assert_eq!(formatted.to_string(), "1,200 files");
//! assert!(formatted.errors.is_empty());
//! ```

pub mod ast;
pub mod error;
pub mod format;
pub mod functions;
mod locale;
mod parser;
pub mod resolver;
mod validate;
pub mod value;

pub use ast::Message;
pub use error::Mf2Error;
pub use format::{BidiIsolation, Direction, FormattedPart, FormattedParts};
pub use functions::{
    FunctionRegistry, Mf2Context, Mf2Function, OptionValue, Options, ResolvedText, ResolvedValue,
    Selector,
};
pub use resolver::Mf2Resolver;
pub use value::Mf2Value;

/// Parses a message.
///
/// The error is a syntax error when the source is not well-formed, and otherwise the first rule of the specification the message breaks, such as a `.match` with no catch-all variant.
pub fn parse(source: &str) -> Result<Message, Mf2Error> {
    let message = parser::parse(source)?;
    validate::validate(&message)?;

    Ok(message)
}

pub mod prelude {
    pub use crate::Message;
    pub use crate::error::Mf2Error;
    pub use crate::format::{BidiIsolation, FormattedPart, FormattedParts};
    pub use crate::functions::{FunctionRegistry, Mf2Function};
    pub use crate::parse;
    pub use crate::resolver::Mf2Resolver;
    pub use crate::value::Mf2Value;
}
