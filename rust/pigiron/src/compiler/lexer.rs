use crate::syntax::{
    identifier_part, identifier_start, identifier_unit, line_terminator, whitespace,
};

use std::{cell::RefCell, rc::Rc};

use super::bigint_literal::{BigIntLiteral, SourceBudget};
use super::CompileError::{self, ClassSyntax, SourceLimit, Syntax, Unsupported};

#[derive(Clone, Debug)]
pub(super) enum Token {
    End,
    Name(String, bool),
    PrivateName(String),
    // Terminal lexical error, deferred so an earlier unsupported token can win.
    InvalidPrivateName,
    LexicalError(CompileError),
    Number(f64),
    BigInt(Rc<BigIntLiteral>),
    String(Vec<u16>),
    Punct(&'static str),
    // None records a terminal lexical error at this template boundary.
    TemplateStart(Option<TemplateToken>),
    TemplateResume(Option<TemplateToken>),
}

#[derive(Clone, Debug)]
pub(super) struct TemplateToken {
    pub cooked: Option<Vec<u16>>,
    pub raw: Vec<u16>,
    pub tail: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DirectiveToken {
    Other,
    Semicolon,
    String,
    UseStrict,
}

#[derive(Clone, Debug)]
pub(super) struct Lexeme {
    pub token: Token,
    pub line_break: bool,
    pub directive_token: DirectiveToken,
    pub start: usize,
    pub end: usize,
}

#[derive(Clone)]
pub(super) struct Lexer<'a> {
    rest: &'a str,
    source_len: usize,
    bigints: Option<Rc<RefCell<SourceBudget>>>,
    templates: bool,
    interpolations: Vec<usize>,
    private_identifiers: bool,
    certify_string_literals: bool,
    script_hashbang: bool,
}

impl<'a> Lexer<'a> {
    pub fn new(rest: &'a str) -> Self {
        Self {
            rest,
            source_len: rest.len(),
            bigints: None,
            templates: false,
            interpolations: Vec::new(),
            private_identifiers: false,
            certify_string_literals: false,
            script_hashbang: false,
        }
    }

    pub(super) fn with_private_identifiers(mut self, enabled: bool) -> Self {
        self.private_identifiers = enabled;
        self
    }

    pub(super) fn with_script_hashbang(mut self, enabled: bool) -> Self {
        self.script_hashbang = enabled;
        self
    }

    pub(super) fn with_string_literal_diagnostics(mut self, enabled: bool) -> Self {
        self.certify_string_literals = enabled;
        self
    }

    pub(super) fn with_bigint(mut self, enabled: bool) -> Self {
        self.bigints = enabled.then(Rc::default);
        self
    }

    pub(super) fn bigint_name(&self, literal: &BigIntLiteral) -> Result<Vec<u16>, CompileError> {
        self.bigints
            .as_ref()
            .expect("BigInt token requires the source budget")
            .borrow_mut()
            .static_name(literal)
    }

    pub(super) fn with_templates(mut self, enabled: bool) -> Self {
        self.templates = enabled;
        self
    }

    pub(super) fn lexeme(&mut self) -> Result<Lexeme, CompileError> {
        let trivia = self.trivia();
        let start = self.rest;
        let (line_break, token) = match (trivia, self.peek()) {
            (Err(Syntax), _) if !self.interpolations.is_empty() => {
                (false, Token::TemplateResume(None))
            }
            (Err(error), _) => return Err(error),
            (Ok(line_break), Some('`')) if self.templates => {
                self.take();
                let segment = self.template();
                if segment.as_ref().is_some_and(|segment| !segment.tail) {
                    self.interpolations.push(0);
                }
                (line_break, Token::TemplateStart(segment))
            }
            (Ok(line_break), Some('}')) if self.interpolations.last() == Some(&0) => {
                self.take();
                let segment = self.template();
                if segment.as_ref().is_some_and(|segment| segment.tail) {
                    self.interpolations.pop();
                }
                (line_break, Token::TemplateResume(segment))
            }
            (Ok(line_break), None) if !self.interpolations.is_empty() => {
                (line_break, Token::TemplateResume(None))
            }
            (Ok(line_break), _) => {
                let token = match self.token(self.templates, start.len() == self.source_len) {
                    Ok(token) => token,
                    Err(ClassSyntax) => Token::InvalidPrivateName,
                    Err(Syntax) if !self.interpolations.is_empty() => Token::TemplateResume(None),
                    Err(error) => return Err(error),
                };
                if let Some(depth) = self.interpolations.last_mut() {
                    match token {
                        Token::Punct("{") => *depth += 1,
                        Token::Punct("}") => *depth -= 1,
                        _ => {}
                    }
                }
                (line_break, token)
            }
        };
        let directive_token = match token {
            Token::String(_)
                if matches!(
                    &start[..start.len() - self.rest.len()],
                    r#""use strict""# | "'use strict'"
                ) =>
            {
                DirectiveToken::UseStrict
            }
            Token::String(_) => DirectiveToken::String,
            Token::Punct(";") => DirectiveToken::Semicolon,
            _ => DirectiveToken::Other,
        };
        Ok(Lexeme {
            token,
            line_break,
            directive_token,
            start: self.source_len - start.len(),
            end: self.source_len - self.rest.len(),
        })
    }

    // A slash cannot alter template interpolation nesting. Skip its verified
    // spelling in one step so its opaque body never enters the template lexer.
    pub(super) fn finish_regexp(&mut self, suffix: &'a str) {
        self.rest = suffix;
    }

    pub fn tokenize(mut self, templates: bool) -> Result<Vec<Lexeme>, CompileError> {
        self.templates = templates;
        let mut tokens = Vec::new();
        loop {
            let lexeme = self.lexeme()?;
            let done = matches!(lexeme.token, Token::End);
            let terminal_error = matches!(
                lexeme.token,
                Token::TemplateStart(None)
                    | Token::TemplateResume(None)
                    | Token::InvalidPrivateName
            );
            tokens.push(lexeme);
            if done {
                return Ok(tokens);
            }
            if tokens.len() >= 8192 {
                return Err(SourceLimit);
            }
            // The parser can encounter an earlier unsupported expression, e.g.
            // a RegExp containing a backtick, before these lexical errors.
            if terminal_error {
                tokens.push(Lexeme {
                    token: Token::End,
                    line_break: false,
                    directive_token: DirectiveToken::Other,
                    start: self.source_len,
                    end: self.source_len,
                });
                return Ok(tokens);
            }
        }
    }

    fn peek(&self) -> Option<char> {
        self.rest.chars().next()
    }

    fn take(&mut self) -> Option<char> {
        let ch = self.peek()?;
        self.rest = &self.rest[ch.len_utf8()..];
        Some(ch)
    }

    fn eat(&mut self, text: &str) -> bool {
        if let Some(rest) = self.rest.strip_prefix(text) {
            self.rest = rest;
            true
        } else {
            false
        }
    }

    fn trivia(&mut self) -> Result<bool, CompileError> {
        let mut line_break = false;
        loop {
            if (self.script_hashbang && self.rest.len() == self.source_len && self.eat("#!"))
                || self.eat("//")
            {
                self.rest = self.rest.trim_start_matches(|ch| !line_terminator(ch));
            } else if self.eat("/*") {
                let (comment, rest) = self.rest.split_once("*/").ok_or(Syntax)?;
                line_break |= comment.chars().any(line_terminator);
                self.rest = rest;
            } else if let Some(ch) = self
                .peek()
                .filter(|ch| whitespace(*ch) || line_terminator(*ch))
            {
                line_break |= line_terminator(ch);
                self.take();
            } else {
                return Ok(line_break);
            }
        }
    }

    fn token(
        &mut self,
        template_profile: bool,
        at_script_start: bool,
    ) -> Result<Token, CompileError> {
        let Some(ch) = self.peek() else {
            return Ok(Token::End);
        };
        if identifier_start(ch) || ch == '\\' {
            return self.name();
        }
        if ch.is_ascii_digit()
            || (ch == '.' && self.rest.as_bytes().get(1).is_some_and(u8::is_ascii_digit))
        {
            return self.number().map_err(|error| match error {
                Syntax if self.bigints.is_some() => CompileError::NumericLiteralSyntax,
                _ => error,
            });
        }
        if matches!(ch, '\'' | '"') {
            self.take();
            return self
                .string(ch)
                .map(Token::String)
                .map_err(|error| match error {
                    Syntax if self.certify_string_literals => CompileError::StringLiteralSyntax,
                    _ => error,
                });
        }
        if ch == '`' {
            return Err(Unsupported);
        }
        for punct in [
            ">>>=", "**=", "<<=", ">>=", "&&=", "||=", "??=", "...", "===", "!==", ">>>", "=>",
            "==", "!=", "<=", ">=", "&&", "||", "??", "?.", "**", "++", "--", "+=", "-=", "*=",
            "/=", "%=", "&=", "^=", "|=", "<<", ">>", "(", ")", "[", "]", "{", "}", ".", ",", ":",
            ";", "?", "+", "-", "*", "/", "%", "=", "!", "<", ">", "~", "&", "|", "^",
        ] {
            if template_profile
                && punct == "?."
                && self.rest.starts_with(punct)
                && self.rest.as_bytes().get(2).is_some_and(u8::is_ascii_digit)
            {
                continue;
            }
            if self.eat(punct) {
                return Ok(Token::Punct(punct));
            }
        }
        if ch == '#' {
            if self.script_hashbang && self.rest.starts_with("#!") {
                return Err(CompileError::HashbangSyntax);
            }
            if !self.private_identifiers || at_script_start && self.rest.starts_with("#!") {
                return Err(Unsupported);
            }
            self.take();
            let Token::Name(name, _) = self.name().map_err(|_| ClassSyntax)? else {
                unreachable!("identifier lexer produces an identifier");
            };
            if name.is_empty() {
                return Err(ClassSyntax);
            }
            return Ok(Token::PrivateName(format!("#{name}")));
        }
        Err(Syntax)
    }

    fn name(&mut self) -> Result<Token, CompileError> {
        let mut name = String::new();
        let mut escaped = false;
        while let Some(ch) = self.peek() {
            let part = if name.is_empty() {
                identifier_start
            } else {
                identifier_part
            };
            if ch == '\\' {
                let (unit, len) = identifier_unit(self.rest).ok_or(Syntax)?;
                if !part(unit) {
                    return Err(if self.private_identifiers && unit == '#' {
                        ClassSyntax
                    } else {
                        Syntax
                    });
                }
                self.rest = &self.rest[len..];
                name.push(unit);
                escaped = true;
            } else if part(ch) {
                self.take();
                name.push(ch);
            } else {
                break;
            }
        }
        Ok(Token::Name(name, escaped))
    }

    fn digits(&mut self, radix: u32) -> Result<usize, CompileError> {
        let mut count = 0;
        while self.peek().is_some_and(|ch| ch.is_digit(radix)) {
            self.take();
            count += 1;
            if self.eat("_") && !self.peek().is_some_and(|ch| ch.is_digit(radix)) {
                return Err(Syntax);
            }
        }
        Ok(count)
    }

    fn number(&mut self) -> Result<Token, CompileError> {
        let start = self.rest;
        let mut radix = 10;
        if self.eat("0x") || self.eat("0X") {
            radix = 16;
        } else if self.eat("0b") || self.eat("0B") {
            radix = 2;
        } else if self.eat("0o") || self.eat("0O") {
            radix = 8;
        }
        if radix == 10 {
            if self.rest.starts_with('0')
                && self
                    .rest
                    .as_bytes()
                    .get(1)
                    .is_some_and(|&ch| ch.is_ascii_digit() || ch == b'_')
            {
                return Err(Syntax);
            }
            self.digits(10)?;
            if self.eat(".") {
                self.digits(10)?;
            }
            if (self.eat("e") || self.eat("E")) && {
                let _ = self.eat("+") || self.eat("-");
                self.digits(10)? == 0
            } {
                return Err(Syntax);
            }
        } else if self.digits(radix)? == 0 {
            return Err(Syntax);
        }
        let digits = &start[..start.len() - self.rest.len()];
        if let (Some(budget), Some(tail)) = (&self.bigints, self.rest.strip_prefix('n')) {
            if radix == 10 && digits.contains(['.', 'e', 'E'])
                || tail
                    .chars()
                    .next()
                    .is_some_and(|ch| identifier_start(ch) || ch.is_ascii_digit() || ch == '\\')
            {
                return Err(Syntax);
            }
            let offset = self.source_len - start.len();
            let literal = budget.borrow_mut().literal(offset, digits, radix)?;
            self.rest = tail;
            return Ok(Token::BigInt(literal));
        }
        if self
            .peek()
            .is_some_and(|ch| identifier_start(ch) || ch.is_ascii_digit() || ch == '\\')
        {
            if self
                .rest
                .strip_prefix('n')
                .is_some_and(|tail| !tail.chars().next().is_some_and(identifier_part))
                && (radix != 10 || !digits.contains(['.', 'e', 'E']))
            {
                return Err(Unsupported);
            }
            return Err(Syntax);
        }
        let digits = digits.replace('_', "");
        if radix == 10 {
            return digits.parse::<f64>().map(Token::Number).map_err(|_| Syntax);
        }
        // A bounded u64 conversion would reject legal large integer literals. Accumulate their
        // bits and round once, retaining guard and sticky bits past the binary64 significand.
        let width = radix.trailing_zeros();
        let mut top = 0_u64;
        let mut bit_count = 0_i32;
        let mut sticky = false;
        for ch in digits[2..].chars() {
            let digit = ch.to_digit(radix).ok_or(Syntax)?;
            for bit in (0..width).rev() {
                let bit = (digit >> bit) & 1;
                if bit_count == 0 && bit == 0 {
                    continue;
                }
                bit_count += 1;
                if bit_count <= 54 {
                    top = (top << 1) | u64::from(bit);
                } else {
                    sticky |= bit == 1;
                }
            }
        }
        let number = if bit_count <= 53 {
            top as f64
        } else if bit_count > 1024 {
            f64::INFINITY
        } else {
            let significand = top >> 1;
            let round = top & 1 != 0 && (sticky || significand & 1 != 0);
            (significand + u64::from(round)) as f64 * 2_f64.powi(bit_count - 53)
        };
        Ok(Token::Number(number))
    }

    fn hex(&mut self, count: u32) -> Result<u32, CompileError> {
        let mut value = 0;
        for _ in 0..count {
            value = (value << 4) | self.take().and_then(|ch| ch.to_digit(16)).ok_or(Syntax)?;
        }
        Ok(value)
    }

    // The escape grammar consumes only the recognized prefix of an invalid
    // escape, so a following substitution or closing backtick remains visible.
    fn template_escape(&mut self) -> Result<Option<u32>, ()> {
        fn hex_digit(lexer: &mut Lexer<'_>) -> Option<u32> {
            let digit = lexer.peek()?.to_digit(16)?;
            lexer.take();
            Some(digit)
        }

        let value = match self.take().ok_or(())? {
            'n' => 10,
            'r' => 13,
            't' => 9,
            'b' => 8,
            'f' => 12,
            'v' => 11,
            '0' if !self.peek().is_some_and(|ch| ch.is_ascii_digit()) => 0,
            '0'..='9' => return Err(()),
            '\r' => {
                self.eat("\n");
                return Ok(None);
            }
            ch if line_terminator(ch) => return Ok(None),
            'u' if self.eat("{") => {
                let mut value = hex_digit(self).ok_or(())?;
                while let Some(digit) = hex_digit(self) {
                    value = value.saturating_mul(16).saturating_add(digit);
                }
                if value > 0x10ffff || !self.eat("}") {
                    return Err(());
                }
                value
            }
            kind @ ('x' | 'u') => {
                let mut value = 0;
                for _ in 0..if kind == 'x' { 2 } else { 4 } {
                    value = (value << 4) | hex_digit(self).ok_or(())?;
                }
                value
            }
            ch => u32::from(ch),
        };
        Ok(Some(value))
    }

    fn template(&mut self) -> Option<TemplateToken> {
        let start = self.rest;
        let mut cooked = Some(Vec::new());
        loop {
            let end = self.rest;
            let tail = self.eat("`");
            if tail || self.eat("${") {
                let raw = start[..start.len() - end.len()]
                    .replace("\r\n", "\n")
                    .replace('\r', "\n")
                    .encode_utf16()
                    .collect();
                return Some(TemplateToken { cooked, raw, tail });
            }
            let value = match self.take()? {
                '\\' => self.template_escape(),
                '\r' => {
                    self.eat("\n");
                    Ok(Some(10))
                }
                ch => Ok(Some(u32::from(ch))),
            };
            match value {
                Ok(Some(value)) => {
                    if let Some(units) = &mut cooked {
                        Self::push_utf16(units, value);
                    }
                }
                Ok(None) => {}
                Err(()) => cooked = None,
            }
        }
    }

    fn push_utf16(units: &mut Vec<u16>, unit: u32) {
        if unit <= 0xffff {
            units.push(unit as u16);
        } else {
            let adjusted = unit - 0x10000;
            units.push((0xd800 | (adjusted >> 10)) as u16);
            units.push((0xdc00 | (adjusted & 0x3ff)) as u16);
        }
    }

    fn string(&mut self, quote: char) -> Result<Vec<u16>, CompileError> {
        let mut units = Vec::new();
        loop {
            let unit = match self.take().ok_or(Syntax)? {
                ch if ch == quote => return Ok(units),
                '\n' | '\r' => return Err(Syntax),
                '\\' => match self.take().ok_or(Syntax)? {
                    'n' => 10,
                    'r' => 13,
                    't' => 9,
                    'b' => 8,
                    'f' => 12,
                    'v' => 11,
                    '0' if !self.peek().is_some_and(|ch| ch.is_ascii_digit()) => 0,
                    '0'..='9' => return Err(Syntax),
                    'x' => self.hex(2)?,
                    'u' if self.eat("{") => {
                        let mut value = 0_u32;
                        let mut digits = 0;
                        while !self.eat("}") {
                            value = value.checked_mul(16).ok_or(Syntax)? | self.hex(1)?;
                            if value > 0x10ffff {
                                return Err(Syntax);
                            }
                            digits += 1;
                        }
                        if digits == 0 {
                            return Err(Syntax);
                        }
                        value
                    }
                    'u' => self.hex(4)?,
                    '\r' => {
                        self.eat("\n");
                        continue;
                    }
                    ch if line_terminator(ch) => continue,
                    ch => u32::from(ch),
                },
                ch => u32::from(ch),
            };
            Self::push_utf16(&mut units, unit);
        }
    }
}
