use crate::error::Mf2Error;
use crate::functions::{Mf2Context, Mf2Function, Options, ResolvedText, ResolvedValue};

/// The `:string` function.
///
/// It shows a value as plain text, and in `.match` it chooses the variant whose key is that text.
pub struct StringFunction;

impl Mf2Function for StringFunction {
    fn call(
        &self,
        operand: Option<&dyn ResolvedValue>,
        _options: &Options,
        _context: &mut Mf2Context<'_>,
    ) -> Result<Box<dyn ResolvedValue>, Mf2Error> {
        let Some(operand) = operand else {
            return Err(Mf2Error::BadOperand {
                function: "string".into(),
                message: "there is no value to show".into(),
            });
        };

        Ok(Box::new(
            ResolvedText::new(operand.value().as_display()).selectable(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value::Mf2Value;

    fn call(operand: Option<&dyn ResolvedValue>) -> Result<Box<dyn ResolvedValue>, Mf2Error> {
        let mut errors = Vec::new();

        StringFunction.call(
            operand,
            Options::empty(),
            &mut Mf2Context::new("en", &mut errors),
        )
    }

    #[test]
    fn format() {
        let value = call(Some(&ResolvedText::new("hello"))).unwrap();

        assert_eq!(value.format().unwrap(), "hello");
        assert_eq!(value.value(), Mf2Value::from("hello"));
    }

    #[test]
    fn select() {
        let value = call(Some(&ResolvedText::new("yes"))).unwrap();
        let selector = value.selector().unwrap();

        assert_eq!(selector.matches("yes"), Ok(true));
        assert_eq!(selector.matches("no"), Ok(false));
    }

    #[test]
    fn missing_operand() {
        assert!(matches!(call(None), Err(Mf2Error::BadOperand { .. })));
    }
}
