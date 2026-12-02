//! Strict Script admission for the expression statements in the parse slice.

mod identifier_data;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ParseStatus {
    ValidSubset,
    SyntaxError,
    Unsupported,
}

const MAX_NESTING: u8 = 64;

#[derive(Clone, Copy, PartialEq)]
enum Token<'a> {
    End,
    Word(&'a str),
    Literal,
    Dot,
    LeftParen,
    RightParen,
    LeftBracket,
    RightBracket,
    Comma,
    Semicolon,
}

type Parsed<T> = Result<T, ()>;

#[derive(Clone, Copy)]
struct Lexeme<'a> {
    token: Token<'a>,
    after_line_break: bool,
}

struct Lexer<'a> {
    rest: &'a str,
}

impl<'a> Lexer<'a> {
    fn eat(&mut self, prefix: &str) -> bool {
        if let Some(rest) = self.rest.strip_prefix(prefix) {
            self.rest = rest;
            true
        } else {
            false
        }
    }

    fn peek(&self) -> Option<char> {
        self.rest.chars().next()
    }

    fn next_char(&mut self) -> Option<char> {
        let next = self.peek()?;
        self.rest = &self.rest[next.len_utf8()..];
        Some(next)
    }

    fn skip_trivia(&mut self) -> Parsed<bool> {
        let mut after_line_break = false;
        loop {
            if self.eat("//") {
                while self.peek().is_some_and(|ch| !line_terminator(ch)) {
                    self.next_char();
                }
            } else if self.eat("/*") {
                let (comment, rest) = self.rest.split_once("*/").ok_or(())?;
                self.rest = rest;
                after_line_break |= comment.chars().any(line_terminator);
            } else if let Some(ch) = self
                .peek()
                .filter(|ch| whitespace(*ch) || line_terminator(*ch))
            {
                self.next_char();
                after_line_break |= line_terminator(ch);
            } else {
                return Ok(after_line_break);
            }
        }
    }

    fn next(&mut self) -> Parsed<Lexeme<'a>> {
        let after_line_break = self.skip_trivia()?;
        let start = self.rest;
        let token = match self.peek() {
            None => Token::End,
            Some(ch) if identifier_start(ch) || ch == '\\' => {
                let (first, len) = identifier_unit(self.rest).ok_or(())?;
                if !identifier_start(first) {
                    return Err(());
                }
                self.rest = &self.rest[len..];
                while let Some((part, len)) = identifier_unit(self.rest) {
                    if !identifier_part(part) {
                        break;
                    }
                    self.rest = &self.rest[len..];
                }
                Token::Word(&start[..start.len() - self.rest.len()])
            }
            Some(ch) if ch.is_ascii_digit() || (ch == '.' && followed_by_digit(start, 1)) => {
                self.number()?;
                Token::Literal
            }
            Some(ch @ ('"' | '\'')) => {
                self.next_char();
                self.string(ch)?;
                Token::Literal
            }
            Some(ch) => {
                self.next_char();
                match ch {
                    '.' => Token::Dot,
                    '(' => Token::LeftParen,
                    ')' => Token::RightParen,
                    '[' => Token::LeftBracket,
                    ']' => Token::RightBracket,
                    ',' => Token::Comma,
                    ';' => Token::Semicolon,
                    _ => return Err(()),
                }
            }
        };
        Ok(Lexeme {
            token,
            after_line_break,
        })
    }

    fn number(&mut self) -> Parsed<()> {
        if self.eat("0x") || self.eat("0X") {
            self.digits(16)
        } else if self.eat("0o") || self.eat("0O") {
            self.digits(8)
        } else if self.eat("0b") || self.eat("0B") {
            self.digits(2)
        } else {
            if self.eat(".") {
                self.digits(10)?;
            } else {
                if self.eat("0") {
                    if self
                        .peek()
                        .is_some_and(|ch| ch.is_ascii_digit() || ch == '_')
                    {
                        return Err(());
                    }
                } else {
                    self.digits(10)?;
                }
                if self.eat(".") && followed_by_digit(self.rest, 0) {
                    self.digits(10)?;
                }
            }
            if self.eat("e") || self.eat("E") {
                if !self.eat("+") {
                    self.eat("-");
                }
                self.digits(10)?;
            }
            Ok(())
        }?;
        if self.peek().is_some_and(identifier_part) {
            return Err(());
        }
        Ok(())
    }

    fn digits(&mut self, radix: u32) -> Parsed<()> {
        loop {
            self.next_char().filter(|ch| ch.is_digit(radix)).ok_or(())?;
            while self.peek().is_some_and(|ch| ch.is_digit(radix)) {
                self.next_char();
            }
            if !self.eat("_") {
                return Ok(());
            }
        }
    }

    fn string(&mut self, quote: char) -> Parsed<()> {
        loop {
            let ch = self.next_char().ok_or(())?;
            if ch == quote {
                return Ok(());
            }
            if matches!(ch, '\r' | '\n') {
                return Err(());
            }
            if ch == '\\' {
                self.string_escape()?;
            }
        }
    }

    fn string_escape(&mut self) -> Parsed<()> {
        match self.next_char().ok_or(())? {
            '\r' => {
                self.eat("\n");
            }
            '0' if !followed_by_digit(self.rest, 0) => {}
            '0'..='9' => return Err(()),
            'x' => self.hex_escape(2)?,
            'u' if self.eat("{") => {
                let mut value = self.next_char().and_then(|ch| ch.to_digit(16)).ok_or(())?;
                while let Some(digit) = self.peek().and_then(|ch| ch.to_digit(16)) {
                    self.next_char();
                    value = value * 16 + digit;
                    if value > 0x10ffff {
                        return Err(());
                    }
                }
                if !self.eat("}") {
                    return Err(());
                }
            }
            'u' => self.hex_escape(4)?,
            _ => {}
        }
        Ok(())
    }

    fn hex_escape(&mut self, count: u8) -> Parsed<()> {
        for _ in 0..count {
            self.next_char().filter(char::is_ascii_hexdigit).ok_or(())?;
        }
        Ok(())
    }
}

fn followed_by_digit(source: &str, offset: usize) -> bool {
    source
        .as_bytes()
        .get(offset)
        .is_some_and(u8::is_ascii_digit)
}

fn contains(ranges: &[(u32, u32)], ch: char) -> bool {
    let cp = u32::from(ch);
    let pos = ranges.partition_point(|&(_, last)| last < cp);
    ranges.get(pos).is_some_and(|&(first, _)| first <= cp)
}

pub(crate) fn identifier_start(ch: char) -> bool {
    matches!(ch, '$' | '_') || contains(identifier_data::START, ch)
}

pub(crate) fn identifier_part(ch: char) -> bool {
    identifier_start(ch)
        || matches!(ch, '\u{200c}' | '\u{200d}')
        || contains(identifier_data::CONTINUE_ONLY, ch)
}

pub(crate) fn identifier_unit(source: &str) -> Option<(char, usize)> {
    let ch = source.chars().next()?;
    if ch != '\\' {
        return Some((ch, ch.len_utf8()));
    }
    let rest = source.strip_prefix("\\u")?;
    let (digits, length) = if let Some(braced) = rest.strip_prefix('{') {
        let end = braced.find('}')?;
        (&braced[..end], 4 + end)
    } else {
        (rest.get(..4)?, 6)
    };
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let cp = u32::from_str_radix(digits, 16).ok()?;
    Some((char::from_u32(cp)?, length))
}

pub(crate) fn line_terminator(ch: char) -> bool {
    matches!(ch, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

pub(crate) fn whitespace(ch: char) -> bool {
    matches!(
        ch,
        '\t' | '\u{000b}' | '\u{000c}' | ' ' | '\u{00a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}'
    )
}

#[derive(Clone, Copy, PartialEq)]
enum Expression {
    IdentifierReference,
    Other,
}

fn word_expression(word: &str) -> Parsed<Expression> {
    if word.contains('\\') {
        let mut normalized = String::new();
        let mut rest = word;
        while !rest.is_empty() {
            let (ch, width) = identifier_unit(rest).ok_or(())?;
            normalized.push(ch);
            rest = &rest[width..];
        }
        return match word_expression(&normalized)? {
            Expression::IdentifierReference => Ok(Expression::IdentifierReference),
            Expression::Other => Err(()),
        };
    }
    match word {
        "this" | "true" | "false" | "null" => Ok(Expression::Other),
        "break" | "case" | "catch" | "class" | "const" | "continue" | "debugger" | "default"
        | "do" | "else" | "enum" | "export" | "extends" | "finally" | "for" | "function" | "if"
        | "implements" | "import" | "in" | "instanceof" | "interface" | "let" | "new"
        | "package" | "private" | "protected" | "public" | "return" | "static" | "super"
        | "switch" | "throw" | "try" | "typeof" | "var" | "void" | "while" | "with" | "yield"
        | "delete" => Err(()),
        _ => Ok(Expression::IdentifierReference),
    }
}

struct Parser<'a> {
    lexer: Lexer<'a>,
    lookahead: Lexeme<'a>,
    strict_delete_error: bool,
}

impl<'a> Parser<'a> {
    fn bump(&mut self) -> Parsed<Token<'a>> {
        let token = self.lookahead.token;
        self.lookahead = self.lexer.next()?;
        Ok(token)
    }

    fn eat(&mut self, token: Token<'a>) -> Parsed<bool> {
        if self.lookahead.token == token {
            self.bump()?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    fn require(&mut self, token: Token<'a>) -> Parsed<()> {
        self.eat(token)?.then_some(()).ok_or(())
    }

    fn script(&mut self) -> Parsed<ParseStatus> {
        while self.lookahead.token != Token::End {
            if self.eat(Token::Semicolon)? {
                continue;
            }
            self.expression(0)?;
            if !self.eat(Token::Semicolon)?
                && self.lookahead.token != Token::End
                && !self.lookahead.after_line_break
            {
                return Err(());
            }
        }
        Ok(if self.strict_delete_error {
            ParseStatus::SyntaxError
        } else {
            ParseStatus::ValidSubset
        })
    }

    fn expression(&mut self, nesting: u8) -> Parsed<Expression> {
        if nesting >= MAX_NESTING {
            return Err(());
        }
        if self.eat(Token::Word("delete"))? {
            if self.expression(nesting + 1)? == Expression::IdentifierReference {
                self.strict_delete_error = true;
            }
            return Ok(Expression::Other);
        }

        let mut expression = match self.bump()? {
            Token::Word(word) => word_expression(word)?,
            Token::Literal => Expression::Other,
            Token::LeftParen => {
                let inner = self.expression(nesting + 1)?;
                self.require(Token::RightParen)?;
                inner
            }
            _ => return Err(()),
        };
        loop {
            if self.eat(Token::Dot)? {
                if !matches!(self.bump()?, Token::Word(_)) {
                    return Err(());
                }
            } else if self.eat(Token::LeftBracket)? {
                self.expression(nesting + 1)?;
                self.require(Token::RightBracket)?;
            } else if self.eat(Token::LeftParen)? {
                self.arguments(nesting + 1)?;
            } else {
                return Ok(expression);
            }
            expression = Expression::Other;
        }
    }

    fn arguments(&mut self, nesting: u8) -> Parsed<()> {
        while self.lookahead.token != Token::RightParen {
            self.expression(nesting)?;
            if !self.eat(Token::Comma)? {
                break;
            }
        }
        self.require(Token::RightParen)
    }
}

fn parse_script(source: &str) -> Parsed<ParseStatus> {
    let mut lexer = Lexer { rest: source };
    let lookahead = lexer.next()?;
    Parser {
        lexer,
        lookahead,
        strict_delete_error: false,
    }
    .script()
}

/// Classify a Script under the strict parse slice.
// req: LANG-PROFILE-1
pub fn classify_script(source: &str) -> ParseStatus {
    parse_script(source).unwrap_or(ParseStatus::Unsupported)
}
