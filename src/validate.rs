//! The rules a well-formed message must also follow to be valid: the data model errors of the specification.

use std::collections::{HashMap, HashSet};

use crate::ast::*;
use crate::error::Mf2Error;

/// Checks a parsed message and returns the first rule it breaks.
pub(crate) fn validate(message: &Message) -> Result<(), Mf2Error> {
    match message {
        Message::Simple(pattern) => check_pattern(pattern),
        Message::Complex { declarations, body } => {
            check_declarations(declarations)?;

            match body {
                ComplexBody::Pattern(pattern) => check_pattern(pattern),
                ComplexBody::Matcher(matcher) => check_matcher(declarations, matcher),
            }
        }
    }
}

fn check_declarations(declarations: &[Declaration]) -> Result<(), Mf2Error> {
    // Every variable an earlier declaration bound or used.
    let mut seen: HashSet<&str> = HashSet::new();

    for declaration in declarations {
        let (bound, expression, used) = match declaration {
            Declaration::Input(expression) => {
                let Some(Operand::Variable(name)) = &expression.operand else {
                    // The parser only builds `.input` from a variable.
                    continue;
                };

                (name, expression, variables_of_function(expression))
            }
            Declaration::Local { name, expression } => {
                let mut used = variables_of_function(expression);

                if let Some(Operand::Variable(operand)) = &expression.operand {
                    used.push(operand);
                }

                (name, expression, used)
            }
        };

        if seen.contains(bound.as_str()) || used.contains(&bound.as_str()) {
            return Err(Mf2Error::DuplicateDeclaration(bound.clone()));
        }

        check_expression(expression)?;
        seen.insert(bound);
        seen.extend(used);
    }

    Ok(())
}

/// The variables used as option values by the function of `expression`.
fn variables_of_function(expression: &Expression) -> Vec<&str> {
    let Some(function) = &expression.function else {
        return Vec::new();
    };

    function
        .options
        .iter()
        .filter_map(|option| match &option.value {
            Operand::Variable(name) => Some(name.as_str()),
            Operand::Literal(_) => None,
        })
        .collect()
}

fn check_matcher(declarations: &[Declaration], matcher: &Matcher) -> Result<(), Mf2Error> {
    // Whether each declared variable leads back to a declaration with a function.
    let mut annotated: HashMap<&str, bool> = HashMap::new();

    for declaration in declarations {
        match declaration {
            Declaration::Input(expression) => {
                if let Some(Operand::Variable(name)) = &expression.operand {
                    annotated.insert(name, expression.function.is_some());
                }
            }
            Declaration::Local { name, expression } => {
                let through_operand = match &expression.operand {
                    Some(Operand::Variable(operand)) => {
                        annotated.get(operand.as_str()).copied().unwrap_or(false)
                    }
                    _ => false,
                };

                annotated.insert(name, expression.function.is_some() || through_operand);
            }
        }
    }

    for selector in &matcher.selectors {
        if !annotated.get(selector.as_str()).copied().unwrap_or(false) {
            return Err(Mf2Error::MissingSelectorAnnotation(selector.clone()));
        }
    }

    let mut has_fallback = false;

    for (index, variant) in matcher.variants.iter().enumerate() {
        if variant.keys.len() != matcher.selectors.len() {
            return Err(Mf2Error::VariantKeyMismatch {
                selectors: matcher.selectors.len(),
                keys: variant.keys.len(),
            });
        }

        if variant.keys.iter().all(|key| *key == VariantKey::Star) {
            has_fallback = true;
        }

        if matcher.variants[..index]
            .iter()
            .any(|earlier| earlier.keys == variant.keys)
        {
            return Err(Mf2Error::DuplicateVariant);
        }

        check_pattern(&variant.pattern)?;
    }

    if !has_fallback {
        return Err(Mf2Error::MissingFallbackVariant);
    }

    Ok(())
}

fn check_pattern(pattern: &Pattern) -> Result<(), Mf2Error> {
    for part in &pattern.parts {
        match part {
            PatternPart::Text(_) => {}
            PatternPart::Expression(expression) => check_expression(expression)?,
            PatternPart::Markup(markup) => check_options(&markup.options)?,
        }
    }

    Ok(())
}

fn check_expression(expression: &Expression) -> Result<(), Mf2Error> {
    match &expression.function {
        Some(function) => check_options(&function.options),
        None => Ok(()),
    }
}

fn check_options(options: &[FunctionOption]) -> Result<(), Mf2Error> {
    for (index, option) in options.iter().enumerate() {
        if options[..index]
            .iter()
            .any(|earlier| earlier.name == option.name)
        {
            return Err(Mf2Error::DuplicateOptionName(option.name.clone()));
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse;

    fn check(source: &str) -> Result<(), Mf2Error> {
        validate(&parse(source).unwrap())
    }

    #[test]
    fn variant_key_mismatch() {
        assert_eq!(
            check(".input {$a :string} .match $a * * {{x}}"),
            Err(Mf2Error::VariantKeyMismatch {
                selectors: 1,
                keys: 2,
            })
        );
    }

    #[test]
    fn missing_fallback_variant() {
        assert_eq!(
            check(".input {$a :string} .match $a one {{x}}"),
            Err(Mf2Error::MissingFallbackVariant)
        );
    }

    #[test]
    fn missing_selector_annotation() {
        assert_eq!(
            check(".input {$a} .match $a * {{x}}"),
            Err(Mf2Error::MissingSelectorAnnotation("a".into()))
        );
        assert_eq!(
            check(".match $a * {{x}}"),
            Err(Mf2Error::MissingSelectorAnnotation("a".into()))
        );
        assert_eq!(
            check(".input {$a :number} .local $b = {$a} .match $b * {{x}}"),
            Ok(())
        );
    }

    #[test]
    fn duplicate_declaration() {
        assert_eq!(
            check(".input {$a} .local $a = {1} {{x}}"),
            Err(Mf2Error::DuplicateDeclaration("a".into()))
        );
        assert_eq!(
            check(".local $a = {$b} .local $b = {1} {{x}}"),
            Err(Mf2Error::DuplicateDeclaration("b".into()))
        );
        assert_eq!(
            check(".local $a = {1 :number minimumFractionDigits=$a} {{x}}"),
            Err(Mf2Error::DuplicateDeclaration("a".into()))
        );
    }

    #[test]
    fn duplicate_option_name() {
        assert_eq!(
            check("{1 :number select=exact select=plural}"),
            Err(Mf2Error::DuplicateOptionName("select".into()))
        );
    }

    #[test]
    fn duplicate_variant() {
        assert_eq!(
            check(".input {$a :string} .match $a x {{1}} |x| {{2}} * {{3}}"),
            Err(Mf2Error::DuplicateVariant)
        );
        assert_eq!(
            check(".input {$a :string} .match $a |*| {{1}} * {{2}}"),
            Ok(())
        );
    }
}
