use crate::syntax::{
    identifier_part, identifier_start, identifier_unit, line_terminator, whitespace,
};

use super::CompileError::{self, SourceLimit, Syntax, Unsupported};

#[derive(Debug)]
pub(super) enum Token {
    End,
    Name(String, bool),
    Number(f64),
    String(Vec<u16>),
    Punct(&'static str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DirectiveToken {
    Other,
    Semicolon,
    String,
    UseStrict,
}

#[derive(Debug)]
pub(super) struct Lexeme {
    pub token: Token,
    pub line_break: bool,
    pub directive_token: DirectiveToken,
    pub start: usize,
    pub end: usize,
}

pub(super) struct Lexer<'a> {
    rest: &'a str,
}

impl<'a> Lexer<'a> {
    pub fn new(rest: &'a str) -> Self {
        Self { rest }
    }

    pub fn tokenize(mut self) -> Result<Vec<Lexeme>, CompileError> {
        let mut tokens = Vec::new();
        let source_len = self.rest.len();
        loop {
            let line_break = self.trivia()?;
            let start = self.rest;
            let token = self.token()?;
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
            let done = matches!(token, Token::End);
            tokens.push(Lexeme {
                token,
                line_break,
                directive_token,
                start: source_len - start.len(),
                end: source_len - self.rest.len(),
            });
            if done {
                return Ok(tokens);
            }
            if tokens.len() >= 8192 {
                return Err(SourceLimit);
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
            if self.eat("//") {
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

    fn token(&mut self) -> Result<Token, CompileError> {
        let Some(ch) = self.peek() else {
            return Ok(Token::End);
        };
        if identifier_start(ch) || ch == '\\' {
            return self.name();
        }
        if ch.is_ascii_digit()
            || (ch == '.' && self.rest.as_bytes().get(1).is_some_and(u8::is_ascii_digit))
        {
            return self.number();
        }
        if matches!(ch, '\'' | '"') {
            self.take();
            return self.string(ch).map(Token::String);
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
            if self.eat(punct) {
                return Ok(Token::Punct(punct));
            }
        }
        if ch == '#' {
            return Err(Unsupported);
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
                    return Err(Syntax);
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
            if unit <= 0xffff {
                units.push(unit as u16);
            } else {
                let adjusted = unit - 0x10000;
                units.push((0xd800 | (adjusted >> 10)) as u16);
                units.push((0xdc00 | (adjusted & 0x3ff)) as u16);
            }
        }
    }
}
