#![forbid(unsafe_code)]

use std::borrow::Cow;

use pigiron_fuel_balance::debit;

// req: JSONTEXT-INPUT-1
pub const MAX_INPUT_UNITS: usize = 65_536;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub start: u32,
    pub end: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    InputLimit,
    DepthLimit { offset: u32 },
    Syntax { offset: u32 },
    Fuel,
    Allocation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StringToken<'a> {
    raw: &'a [u16],
    decoded_len: u32,
    escaped: bool,
}

// req: JSONTEXT-STRING-1
impl<'a> StringToken<'a> {
    pub fn raw(self) -> &'a [u16] {
        self.raw
    }

    pub fn decoded_len(self) -> u32 {
        self.decoded_len
    }

    pub fn decode(self, remaining: &mut u64) -> Result<Cow<'a, [u16]>, Error> {
        if !self.escaped {
            return Ok(Cow::Borrowed(self.raw));
        }

        if !debit(remaining, self.raw.len() as u64) {
            return Err(Error::Fuel);
        }

        let mut decoded = Vec::new();
        decoded
            .try_reserve_exact(self.decoded_len as usize)
            .map_err(|_| Error::Allocation)?;

        // Only the scanner can construct a token, with all escapes validated.
        let mut units = self.raw.iter().copied();
        while let Some(unit) = units.next() {
            let decoded_unit = if unit == BACKSLASH {
                let escape = units.next().expect("validated escape");
                if escape == LOWER_U {
                    let mut value = 0;
                    for _ in 0..4 {
                        let digit = units
                            .next()
                            .and_then(hex_digit)
                            .expect("validated hex digit");
                        value = (value << 4) | digit;
                    }
                    value
                } else {
                    simple_escape(escape).expect("validated escape")
                }
            } else {
                unit
            };
            decoded.push(decoded_unit);
        }

        Ok(Cow::Owned(decoded))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind<'a> {
    StartObject,
    EndObject,
    StartArray,
    EndArray,
    MemberName(StringToken<'a>),
    String(StringToken<'a>),
    Number(&'a [u16]),
    True,
    False,
    Null,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event<'a> {
    pub span: Span,
    pub kind: Kind<'a>,
}

#[derive(Clone, Copy)]
enum Frame {
    ArrayFirst,
    ArrayValue,
    ArrayAfterValue,
    ObjectFirst,
    ObjectName,
    ObjectColon,
    ObjectValue,
    ObjectAfterValue,
}

pub struct Parser<'a> {
    input: &'a [u16],
    offset: usize,
    lookahead: Option<u16>,
    max_depth: u32,
    frames: Vec<Frame>,
    root_started: bool,
    terminal: Option<Result<(), Error>>,
}

const QUOTE: u16 = b'"' as u16;
const BACKSLASH: u16 = b'\\' as u16;
const LOWER_U: u16 = b'u' as u16;
const ZERO: u16 = b'0' as u16;
const ONE: u16 = b'1' as u16;
const NINE: u16 = b'9' as u16;
const MINUS: u16 = b'-' as u16;
const PLUS: u16 = b'+' as u16;
const POINT: u16 = b'.' as u16;
const LOWER_E: u16 = b'e' as u16;
const UPPER_E: u16 = b'E' as u16;
const COMMA: u16 = b',' as u16;
const COLON: u16 = b':' as u16;
const OPEN_ARRAY: u16 = b'[' as u16;
const CLOSE_ARRAY: u16 = b']' as u16;
const OPEN_OBJECT: u16 = b'{' as u16;
const CLOSE_OBJECT: u16 = b'}' as u16;
const LOWER_T: u16 = b't' as u16;
const LOWER_F: u16 = b'f' as u16;
const LOWER_N: u16 = b'n' as u16;

fn hex_digit(unit: u16) -> Option<u16> {
    match unit {
        0x30..=0x39 => Some(unit - 0x30),
        0x41..=0x46 => Some(unit - 0x41 + 10),
        0x61..=0x66 => Some(unit - 0x61 + 10),
        _ => None,
    }
}

fn simple_escape(unit: u16) -> Option<u16> {
    match unit {
        QUOTE | BACKSLASH | 0x2f => Some(unit),
        0x62 => Some(0x08), // b
        0x66 => Some(0x0c), // f
        0x6e => Some(0x0a), // n
        0x72 => Some(0x0d), // r
        0x74 => Some(0x09), // t
        _ => None,
    }
}

impl<'a> Parser<'a> {
    // req: JSONTEXT-INPUT-1
    pub fn new(input: &'a [u16], max_depth: u32) -> Result<Self, Error> {
        if input.len() > MAX_INPUT_UNITS {
            return Err(Error::InputLimit);
        }

        Ok(Self {
            input,
            offset: 0,
            lookahead: None,
            max_depth,
            frames: Vec::new(),
            root_started: false,
            terminal: None,
        })
    }

    // req: JSONTEXT-EVENTS-1
    pub fn advance(&mut self, remaining: &mut u64) -> Result<Option<Event<'a>>, Error> {
        if let Some(terminal) = self.terminal {
            return terminal.map(|()| None);
        }

        let result = self.advance_grammar(remaining);
        self.terminal = match result {
            Ok(Some(_)) => None,
            Ok(None) => Some(Ok(())),
            Err(error) => Some(Err(error)),
        };
        result
    }

    // req: JSONTEXT-FUEL-1
    fn peek(&mut self, remaining: &mut u64) -> Result<Option<u16>, Error> {
        if self.lookahead.is_none() && self.offset < self.input.len() {
            if !debit(remaining, 1) {
                return Err(Error::Fuel);
            }
            self.lookahead = Some(self.input[self.offset]);
        }
        Ok(self.lookahead)
    }

    fn consume(&mut self) {
        debug_assert!(self.lookahead.is_some());
        self.lookahead = None;
        self.offset += 1;
    }

    fn syntax(&self) -> Error {
        Error::Syntax {
            offset: self.offset as u32,
        }
    }

    fn event(&self, start: usize, kind: Kind<'a>) -> Event<'a> {
        Event {
            span: Span {
                start: start as u32,
                end: self.offset as u32,
            },
            kind,
        }
    }

    // req: JSONTEXT-INPUT-1, JSONTEXT-FUEL-1
    fn open(&mut self, frame: Frame) -> Result<(), Error> {
        if self.frames.len() == self.max_depth as usize {
            return Err(Error::DepthLimit {
                offset: self.offset as u32,
            });
        }
        self.frames.try_reserve(1).map_err(|_| Error::Allocation)?;
        self.frames.push(frame);
        self.consume();
        Ok(())
    }

    // req: JSONTEXT-EVENTS-1, JSONTEXT-INPUT-1
    fn close(&mut self, kind: Kind<'a>) -> Event<'a> {
        let start = self.offset;
        self.frames.pop();
        self.consume();
        self.event(start, kind)
    }

    // req: JSONTEXT-GRAMMAR-1, JSONTEXT-EVENTS-1
    fn advance_grammar(&mut self, remaining: &mut u64) -> Result<Option<Event<'a>>, Error> {
        loop {
            let unit = self.peek(remaining)?;
            if matches!(unit, Some(0x09 | 0x0a | 0x0d | 0x20)) {
                self.consume();
                continue;
            }

            let Some(frame) = self.frames.last_mut() else {
                if self.root_started {
                    return if unit.is_none() {
                        Ok(None)
                    } else {
                        Err(self.syntax())
                    };
                }
                self.root_started = true;
                return self.value(unit, remaining).map(Some);
            };

            match (*frame, unit) {
                (Frame::ArrayFirst | Frame::ArrayAfterValue, Some(CLOSE_ARRAY)) => {
                    return Ok(Some(self.close(Kind::EndArray)));
                }
                (Frame::ObjectFirst | Frame::ObjectAfterValue, Some(CLOSE_OBJECT)) => {
                    return Ok(Some(self.close(Kind::EndObject)));
                }
                (Frame::ArrayAfterValue, Some(COMMA)) => {
                    *frame = Frame::ArrayValue;
                    self.consume();
                }
                (Frame::ObjectAfterValue, Some(COMMA)) => {
                    *frame = Frame::ObjectName;
                    self.consume();
                }
                (Frame::ObjectColon, Some(COLON)) => {
                    *frame = Frame::ObjectValue;
                    self.consume();
                }
                (Frame::ObjectFirst | Frame::ObjectName, Some(QUOTE)) => {
                    *frame = Frame::ObjectColon;
                    let start = self.offset;
                    let token = self.string(remaining)?;
                    return Ok(Some(self.event(start, Kind::MemberName(token))));
                }
                (Frame::ArrayFirst | Frame::ArrayValue, _) => {
                    *frame = Frame::ArrayAfterValue;
                    return self.value(unit, remaining).map(Some);
                }
                (Frame::ObjectValue, _) => {
                    *frame = Frame::ObjectAfterValue;
                    return self.value(unit, remaining).map(Some);
                }
                _ => return Err(self.syntax()),
            }
        }
    }

    // req: JSONTEXT-GRAMMAR-1, JSONTEXT-EVENTS-1
    fn value(&mut self, unit: Option<u16>, remaining: &mut u64) -> Result<Event<'a>, Error> {
        let start = self.offset;
        let kind = match unit {
            Some(OPEN_OBJECT) => {
                self.open(Frame::ObjectFirst)?;
                Kind::StartObject
            }
            Some(OPEN_ARRAY) => {
                self.open(Frame::ArrayFirst)?;
                Kind::StartArray
            }
            Some(QUOTE) => Kind::String(self.string(remaining)?),
            Some(MINUS | ZERO..=NINE) => Kind::Number(self.number(remaining)?),
            Some(LOWER_T) => {
                self.literal(b"true", remaining)?;
                Kind::True
            }
            Some(LOWER_F) => {
                self.literal(b"false", remaining)?;
                Kind::False
            }
            Some(LOWER_N) => {
                self.literal(b"null", remaining)?;
                Kind::Null
            }
            _ => return Err(self.syntax()),
        };
        Ok(self.event(start, kind))
    }

    // req: JSONTEXT-GRAMMAR-1
    fn literal(&mut self, literal: &[u8], remaining: &mut u64) -> Result<(), Error> {
        for &expected in literal {
            if self.peek(remaining)? != Some(u16::from(expected)) {
                return Err(self.syntax());
            }
            self.consume();
        }
        Ok(())
    }

    // req: JSONTEXT-NUMBER-1, JSONTEXT-FUEL-1
    fn number(&mut self, remaining: &mut u64) -> Result<&'a [u16], Error> {
        let start = self.offset;
        if self.peek(remaining)? == Some(MINUS) {
            self.consume();
        }
        match self.peek(remaining)? {
            Some(ZERO) => {
                self.consume();
                if matches!(self.peek(remaining)?, Some(ZERO..=NINE)) {
                    return Err(self.syntax());
                }
            }
            Some(ONE..=NINE) => self.digits(remaining)?,
            _ => return Err(self.syntax()),
        }
        if self.peek(remaining)? == Some(POINT) {
            self.consume();
            self.digits(remaining)?;
        }
        if matches!(self.peek(remaining)?, Some(LOWER_E | UPPER_E)) {
            self.consume();
            if matches!(self.peek(remaining)?, Some(PLUS | MINUS)) {
                self.consume();
            }
            self.digits(remaining)?;
        }

        Ok(&self.input[start..self.offset])
    }

    // req: JSONTEXT-NUMBER-1
    fn digits(&mut self, remaining: &mut u64) -> Result<(), Error> {
        if !matches!(self.peek(remaining)?, Some(ZERO..=NINE)) {
            return Err(self.syntax());
        }
        loop {
            self.consume();
            if !matches!(self.peek(remaining)?, Some(ZERO..=NINE)) {
                return Ok(());
            }
        }
    }

    // req: JSONTEXT-STRING-1
    fn string(&mut self, remaining: &mut u64) -> Result<StringToken<'a>, Error> {
        self.consume();
        let start = self.offset;
        let mut decoded_len = 0;
        let mut escaped = false;

        loop {
            match self.peek(remaining)? {
                Some(QUOTE) => {
                    let raw = &self.input[start..self.offset];
                    self.consume();
                    return Ok(StringToken {
                        raw,
                        decoded_len,
                        escaped,
                    });
                }
                Some(BACKSLASH) => {
                    self.consume();
                    self.escape(remaining)?;
                    escaped = true;
                }
                Some(0x20..) => self.consume(),
                _ => return Err(self.syntax()),
            }
            decoded_len += 1;
        }
    }

    // req: JSONTEXT-STRING-1
    fn escape(&mut self, remaining: &mut u64) -> Result<(), Error> {
        match self.peek(remaining)? {
            Some(LOWER_U) => {
                self.consume();
                for _ in 0..4 {
                    if self.peek(remaining)?.and_then(hex_digit).is_none() {
                        return Err(self.syntax());
                    }
                    self.consume();
                }
            }
            Some(unit) if simple_escape(unit).is_some() => self.consume(),
            _ => return Err(self.syntax()),
        }
        Ok(())
    }
}
