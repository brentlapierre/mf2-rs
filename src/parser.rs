//! The parser: source text to a [`Message`], following the grammar of the specification (`message.abnf`).

use icu_normalizer::ComposingNormalizerBorrowed;

use crate::ast::*;
use crate::error::Mf2Error;

/// Parses a message, without checking the rules that span the whole message.
///
/// Those are checked by [`crate::validate::validate`].
pub(crate) fn parse(source: &str) -> Result<Message, Mf2Error> {
    let mut parser = Parser {
        source,
        position: 0,
        normalizer: ComposingNormalizerBorrowed::new_nfc(),
    };

    parser.message()
}

/// Whether `character` is whitespace in the grammar (`ws`).
fn is_space(character: char) -> bool {
    matches!(character, ' ' | '\t' | '\r' | '\n' | '\u{3000}')
}

/// Whether `character` is a bidirectional mark or isolate that the grammar lets through (`bidi`).
fn is_bidi(character: char) -> bool {
    matches!(
        character,
        '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{2066}'..='\u{2069}'
    )
}

/// Whether `character` can start a name (`name-start`).
fn is_name_start(character: char) -> bool {
    let code = u32::from(character);

    if code >= 0x10000 {
        // Every plane above the first allows all but its last two code points.
        return code & 0xFFFF <= 0xFFFD;
    }

    matches!(
        code,
        0x41..=0x5A
            | 0x61..=0x7A
            | 0x2B
            | 0x5F
            | 0xA1..=0x61B
            | 0x61D..=0x167F
            | 0x1681..=0x1FFF
            | 0x200B..=0x200D
            | 0x2010..=0x2027
            | 0x2030..=0x205E
            | 0x2060..=0x2065
            | 0x206A..=0x2FFF
            | 0x3001..=0xD7FF
            | 0xE000..=0xFDCF
            | 0xFDF0..=0xFFFD
    )
}

/// Whether `character` can continue a name or be part of an unquoted literal (`name-char`).
fn is_name_char(character: char) -> bool {
    is_name_start(character) || character.is_ascii_digit() || character == '-' || character == '.'
}

/// Whether `character` can start a literal, quoted or not.
fn starts_literal(character: char) -> bool {
    character == '|' || is_name_char(character)
}

struct Parser<'a> {
    source: &'a str,
    /// A byte offset into `source`, always on a character boundary.
    position: usize,
    normalizer: ComposingNormalizerBorrowed<'static>,
}

impl Parser<'_> {
    fn rest(&self) -> &str {
        &self.source[self.position..]
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn bump(&mut self) -> Option<char> {
        let character = self.peek()?;
        self.position += character.len_utf8();

        Some(character)
    }

    fn eat(&mut self, expected: char) -> bool {
        if self.peek() == Some(expected) {
            self.position += expected.len_utf8();

            return true;
        }

        false
    }

    fn eat_str(&mut self, expected: &str) -> bool {
        if self.rest().starts_with(expected) {
            self.position += expected.len();

            return true;
        }

        false
    }

    fn error(&self, message: impl Into<String>) -> Mf2Error {
        Mf2Error::Syntax {
            message: message.into(),
            position: self.position,
        }
    }

    fn expect(&mut self, expected: char) -> Result<(), Mf2Error> {
        if self.eat(expected) {
            return Ok(());
        }

        Err(self.unexpected(&format!("expected `{expected}`")))
    }

    fn unexpected(&self, wanted: &str) -> Mf2Error {
        match self.peek() {
            Some(found) => self.error(format!("{wanted}, found `{found}`")),
            None => self.error(format!("{wanted}, found the end of the message")),
        }
    }

    /// Skips optional whitespace and bidirectional marks (`o`).
    ///
    /// Returns whether any whitespace was among them, which is what required whitespace (`s`) asks for.
    fn skip_space(&mut self) -> bool {
        let mut found_space = false;

        while let Some(character) = self.peek() {
            if is_space(character) {
                found_space = true;
            } else if !is_bidi(character) {
                break;
            }

            self.position += character.len_utf8();
        }

        found_space
    }

    fn normalized(&self, text: &str) -> String {
        self.normalizer.normalize(text).into_owned()
    }

    fn message(&mut self) -> Result<Message, Mf2Error> {
        self.skip_space();

        if self.rest().starts_with('.') || self.rest().starts_with("{{") {
            return self.complex_message();
        }

        // In a simple message the leading whitespace is part of the text.
        self.position = 0;
        let pattern = self.pattern()?;

        if self.peek().is_some() {
            return Err(self.unexpected("expected text or a placeholder"));
        }

        Ok(Message::Simple(pattern))
    }

    fn complex_message(&mut self) -> Result<Message, Mf2Error> {
        let mut declarations = Vec::new();

        loop {
            self.skip_space();

            if self.eat_str(".input") {
                declarations.push(self.input_declaration()?);
            } else if self.eat_str(".local") {
                declarations.push(self.local_declaration()?);
            } else {
                break;
            }
        }

        let body = if self.eat_str(".match") {
            ComplexBody::Matcher(self.matcher()?)
        } else if self.rest().starts_with("{{") {
            ComplexBody::Pattern(self.quoted_pattern()?)
        } else {
            return Err(self.unexpected("expected `.input`, `.local`, `.match` or `{{`"));
        };

        self.skip_space();

        if self.peek().is_some() {
            return Err(self.unexpected("expected the end of the message"));
        }

        Ok(Message::Complex { declarations, body })
    }

    fn input_declaration(&mut self) -> Result<Declaration, Mf2Error> {
        self.skip_space();

        if self.peek() != Some('{') {
            return Err(self.unexpected("expected `{` after `.input`"));
        }

        let start = self.position;

        match self.placeholder()? {
            PatternPart::Expression(
                expression @ Expression {
                    operand: Some(Operand::Variable(_)),
                    ..
                },
            ) => Ok(Declaration::Input(expression)),
            _ => {
                self.position = start;

                Err(self.error("`.input` takes a variable, as in `.input {$name}`"))
            }
        }
    }

    fn local_declaration(&mut self) -> Result<Declaration, Mf2Error> {
        if !self.skip_space() {
            return Err(self.unexpected("expected whitespace after `.local`"));
        }

        let name = self.variable()?;
        self.skip_space();
        self.expect('=')?;
        self.skip_space();

        if self.peek() != Some('{') {
            return Err(self.unexpected("expected `{` after `=`"));
        }

        let start = self.position;

        match self.placeholder()? {
            PatternPart::Expression(expression) => Ok(Declaration::Local { name, expression }),
            _ => {
                self.position = start;

                Err(self.error("`.local` takes an expression, not markup"))
            }
        }
    }

    fn matcher(&mut self) -> Result<Matcher, Mf2Error> {
        let mut selectors = Vec::new();
        let mut found_space;

        loop {
            found_space = self.skip_space();

            if self.peek() != Some('$') {
                break;
            }

            if !found_space {
                return Err(self.error("expected whitespace before a selector"));
            }

            selectors.push(self.variable()?);
        }

        if selectors.is_empty() {
            return Err(self.unexpected("expected a selector such as `$count` after `.match`"));
        }

        if !found_space {
            return Err(self.unexpected("expected whitespace after the selectors"));
        }

        let mut variants = vec![self.variant()?];

        loop {
            self.skip_space();

            if self.peek().is_none() {
                break;
            }

            variants.push(self.variant()?);
        }

        Ok(Matcher {
            selectors,
            variants,
        })
    }

    fn variant(&mut self) -> Result<Variant, Mf2Error> {
        let mut keys = vec![self.key()?];

        loop {
            let found_space = self.skip_space();

            if self.rest().starts_with("{{") {
                break;
            }

            if !found_space {
                return Err(self.unexpected("expected whitespace or `{{` after a key"));
            }

            keys.push(self.key()?);
        }

        let pattern = self.quoted_pattern()?;

        Ok(Variant { keys, pattern })
    }

    fn key(&mut self) -> Result<VariantKey, Mf2Error> {
        if self.eat('*') {
            return Ok(VariantKey::Star);
        }

        if !self.peek().is_some_and(starts_literal) {
            return Err(self.unexpected("expected a variant key"));
        }

        let literal = self.literal()?;

        Ok(VariantKey::Literal(self.normalized(&literal)))
    }

    fn quoted_pattern(&mut self) -> Result<Pattern, Mf2Error> {
        if !self.eat_str("{{") {
            return Err(self.unexpected("expected `{{`"));
        }

        let pattern = self.pattern()?;

        if !self.eat_str("}}") {
            return Err(self.unexpected("expected `}}`"));
        }

        Ok(pattern)
    }

    /// Parses text and placeholders up to the end of the message or a `}` that is not part of a placeholder.
    fn pattern(&mut self) -> Result<Pattern, Mf2Error> {
        let mut parts = Vec::new();
        let mut text = String::new();

        loop {
            match self.peek() {
                None | Some('}') => break,
                Some('{') => {
                    if !text.is_empty() {
                        parts.push(PatternPart::Text(std::mem::take(&mut text)));
                    }

                    parts.push(self.placeholder()?);
                }
                Some('\\') => text.push(self.escape()?),
                Some('\0') => return Err(self.error("a message cannot contain a null character")),
                Some(character) => {
                    text.push(character);
                    self.position += character.len_utf8();
                }
            }
        }

        if !text.is_empty() {
            parts.push(PatternPart::Text(text));
        }

        Ok(Pattern { parts })
    }

    /// Parses `\\`, `\{`, `\|` or `\}` and returns the character it stands for.
    fn escape(&mut self) -> Result<char, Mf2Error> {
        self.expect('\\')?;

        match self.peek() {
            Some(character @ ('\\' | '{' | '|' | '}')) => {
                self.position += 1;

                Ok(character)
            }
            _ => Err(self.unexpected("expected `\\`, `{`, `|` or `}` after a backslash")),
        }
    }

    /// Parses an expression or markup, from its `{` to its `}`.
    fn placeholder(&mut self) -> Result<PatternPart, Mf2Error> {
        self.expect('{')?;
        self.skip_space();

        let operand = match self.peek() {
            Some('#') => {
                self.position += 1;

                return self.markup(MarkupKind::Open).map(PatternPart::Markup);
            }
            Some('/') => {
                self.position += 1;

                return self.markup(MarkupKind::Close).map(PatternPart::Markup);
            }
            Some('$') => Some(Operand::Variable(self.variable()?)),
            Some(':') => None,
            Some(character) if starts_literal(character) => Some(Operand::Literal(self.literal()?)),
            _ => return Err(self.unexpected("expected a variable, a literal or a function")),
        };

        let mut function = None;
        let mut attributes = Vec::new();

        loop {
            let found_space = self.skip_space();

            match self.peek() {
                Some('}') => {
                    self.position += 1;

                    break;
                }
                Some(':') if function.is_none() && attributes.is_empty() => {
                    if operand.is_some() && !found_space {
                        return Err(self.error("expected whitespace before a function"));
                    }

                    function = Some(self.function()?);
                }
                Some('@') => {
                    if !found_space {
                        return Err(self.error("expected whitespace before an attribute"));
                    }

                    attributes.push(self.attribute()?);
                }
                _ => return Err(self.unexpected("expected `}`")),
            }
        }

        Ok(PatternPart::Expression(Expression {
            operand,
            function,
            attributes,
        }))
    }

    fn function(&mut self) -> Result<Function, Mf2Error> {
        self.expect(':')?;

        let name = self.identifier()?;
        let options = self.options()?;

        Ok(Function { name, options })
    }

    /// Parses the options that follow the name of a function or of markup.
    ///
    /// Stops before the whitespace that precedes anything that is not an option.
    fn options(&mut self) -> Result<Vec<FunctionOption>, Mf2Error> {
        let mut options = Vec::new();

        loop {
            let start = self.position;
            let found_space = self.skip_space();
            let starts_option = self
                .peek()
                .is_some_and(|character| is_name_start(character) || is_bidi(character));

            if !found_space || !starts_option {
                self.position = start;

                return Ok(options);
            }

            let name = self.identifier()?;
            self.skip_space();
            self.expect('=')?;
            self.skip_space();

            let value = match self.peek() {
                Some('$') => Operand::Variable(self.variable()?),
                Some(character) if starts_literal(character) => Operand::Literal(self.literal()?),
                _ => return Err(self.unexpected("expected a literal or a variable after `=`")),
            };

            options.push(FunctionOption { name, value });
        }
    }

    fn attribute(&mut self) -> Result<Attribute, Mf2Error> {
        self.expect('@')?;

        let name = self.identifier()?;
        let start = self.position;
        self.skip_space();

        if !self.eat('=') {
            self.position = start;

            return Ok(Attribute { name, value: None });
        }

        self.skip_space();

        if !self.peek().is_some_and(starts_literal) {
            return Err(self.unexpected("expected a literal after `=`"));
        }

        Ok(Attribute {
            name,
            value: Some(self.literal()?),
        })
    }

    /// Parses markup, from after its `#` or `/` to its `}`.
    fn markup(&mut self, mut kind: MarkupKind) -> Result<Markup, Mf2Error> {
        let name = self.identifier()?;
        let options = self.options()?;
        let mut attributes = Vec::new();

        loop {
            let found_space = self.skip_space();

            match self.peek() {
                Some('}') => {
                    self.position += 1;

                    break;
                }
                Some('/') if kind == MarkupKind::Open => {
                    self.position += 1;
                    self.expect('}')?;
                    kind = MarkupKind::Standalone;

                    break;
                }
                Some('@') => {
                    if !found_space {
                        return Err(self.error("expected whitespace before an attribute"));
                    }

                    attributes.push(self.attribute()?);
                }
                _ => return Err(self.unexpected("expected `}`")),
            }
        }

        Ok(Markup {
            kind,
            name,
            options,
            attributes,
        })
    }

    /// Parses `$name` and returns the name.
    fn variable(&mut self) -> Result<String, Mf2Error> {
        self.expect('$')?;

        self.name()
    }

    /// Parses a name, with or without a namespace.
    fn identifier(&mut self) -> Result<String, Mf2Error> {
        let mut identifier = self.name()?;

        if self.eat(':') {
            identifier.push(':');
            identifier.push_str(&self.name()?);
        }

        Ok(identifier)
    }

    /// Parses a name.
    ///
    /// A name may have one bidirectional mark on each side, which is not part of it.
    fn name(&mut self) -> Result<String, Mf2Error> {
        if self.peek().is_some_and(is_bidi) {
            self.bump();
        }

        let start = self.position;

        if !self.peek().is_some_and(is_name_start) {
            return Err(self.unexpected("expected a name"));
        }

        while self.peek().is_some_and(is_name_char) {
            self.bump();
        }

        let name = self.normalized(&self.source[start..self.position]);

        if self.peek().is_some_and(is_bidi) {
            self.bump();
        }

        Ok(name)
    }

    /// Parses a quoted or an unquoted literal and returns its value.
    fn literal(&mut self) -> Result<String, Mf2Error> {
        if !self.eat('|') {
            let start = self.position;

            while self.peek().is_some_and(is_name_char) {
                self.bump();
            }

            if start == self.position {
                return Err(self.unexpected("expected a literal"));
            }

            return Ok(self.source[start..self.position].to_owned());
        }

        let mut value = String::new();

        loop {
            match self.peek() {
                Some('|') => {
                    self.position += 1;

                    return Ok(value);
                }
                Some('\\') => value.push(self.escape()?),
                Some('\0') => return Err(self.error("a message cannot contain a null character")),
                Some(character) => {
                    value.push(character);
                    self.position += character.len_utf8();
                }
                None => return Err(self.error("a quoted literal is not closed with `|`")),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn simple(source: &str) -> Vec<PatternPart> {
        match parse(source).unwrap() {
            Message::Simple(pattern) => pattern.parts,
            other => panic!("expected a simple message, got {other:?}"),
        }
    }

    fn expression(part: &PatternPart) -> &Expression {
        match part {
            PatternPart::Expression(expression) => expression,
            other => panic!("expected an expression, got {other:?}"),
        }
    }

    fn position_of_error(source: &str) -> usize {
        match parse(source) {
            Err(Mf2Error::Syntax { position, .. }) => position,
            other => panic!("expected a syntax error, got {other:?}"),
        }
    }

    #[test]
    fn empty_message() {
        assert!(simple("").is_empty());
    }

    #[test]
    fn leading_whitespace() {
        assert_eq!(simple("  hi"), [PatternPart::Text("  hi".into())]);
    }

    #[test]
    fn escapes() {
        assert_eq!(
            simple(r"a \{ b \} c \\ d \| e"),
            [PatternPart::Text(r"a { b } c \ d | e".into())]
        );
        assert_eq!(position_of_error(r"a \n"), 3);
    }

    #[test]
    fn unescaped_closing_brace() {
        assert_eq!(position_of_error("a } b"), 2);
    }

    #[test]
    fn expression_parts() {
        let parts = simple("{$count :number minimumFractionDigits=2 select=$how @note=|for a b|}");
        let expression = expression(&parts[0]);
        let function = expression.function.as_ref().unwrap();

        assert_eq!(expression.operand, Some(Operand::Variable("count".into())));
        assert_eq!(function.name, "number");
        assert_eq!(
            function.options,
            [
                FunctionOption {
                    name: "minimumFractionDigits".into(),
                    value: Operand::Literal("2".into()),
                },
                FunctionOption {
                    name: "select".into(),
                    value: Operand::Variable("how".into()),
                },
            ]
        );
        assert_eq!(
            expression.attributes,
            [Attribute {
                name: "note".into(),
                value: Some("for a b".into()),
            }]
        );
    }

    #[test]
    fn quoted_literal() {
        let parts = simple(r"{|a \| b|}");

        assert_eq!(
            expression(&parts[0]).operand,
            Some(Operand::Literal("a | b".into()))
        );
    }

    #[test]
    fn function_whitespace() {
        assert_eq!(position_of_error("{$count:number}"), 7);
        assert!(parse("{:number}").is_ok());
    }

    #[test]
    fn markup_kinds() {
        let parts = simple("{#b}{#img src=|a.png|/}{/b}");
        let kinds: Vec<MarkupKind> = parts
            .iter()
            .map(|part| match part {
                PatternPart::Markup(markup) => markup.kind,
                other => panic!("expected markup, got {other:?}"),
            })
            .collect();

        assert_eq!(
            kinds,
            [MarkupKind::Open, MarkupKind::Standalone, MarkupKind::Close]
        );
    }

    #[test]
    fn quoted_pattern() {
        assert_eq!(
            parse("{{hello}}").unwrap(),
            Message::Complex {
                declarations: vec![],
                body: ComplexBody::Pattern(Pattern {
                    parts: vec![PatternPart::Text("hello".into())],
                }),
            }
        );
    }

    #[test]
    fn matcher() {
        let source = ".input {$count :number}\n.match $count\none {{one}}\n* {{many}}";

        match parse(source).unwrap() {
            Message::Complex {
                declarations,
                body: ComplexBody::Matcher(matcher),
            } => {
                assert_eq!(declarations.len(), 1);
                assert_eq!(matcher.selectors, ["count"]);
                assert_eq!(
                    matcher.variants[0].keys,
                    [VariantKey::Literal("one".into())]
                );
                assert_eq!(matcher.variants[1].keys, [VariantKey::Star]);
            }
            other => panic!("expected a matcher, got {other:?}"),
        }
    }

    #[test]
    fn match_on_expression_rejected() {
        assert_eq!(position_of_error(".match {$count :number}\n* {{x}}"), 7);
    }

    #[test]
    fn unknown_keyword() {
        assert_eq!(position_of_error(".unknown {{x}}"), 0);
    }

    #[test]
    fn name_normalization() {
        let parts = simple("{$D\u{0323}\u{0307}}");

        assert_eq!(
            expression(&parts[0]).operand,
            Some(Operand::Variable("\u{1E0C}\u{0307}".into()))
        );
    }
}
