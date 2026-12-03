use super::matcher::{Member, Set};
use super::parser::Parser;
use super::{Error, Unchecked, is_lead, is_trail, pair};

pub(super) enum Escape {
    Character(u32),
    Member(Member),
    Boundary(bool),
    Reference,
}

impl Parser<'_, '_, '_> {
    // req: REFRONT-ESCAPE-1, REFRONT-CLASS-1, REFRONT-CONTROL-1, REFRONT-UNCHECKED-1
    pub(super) fn escape(&mut self, offset: usize, in_class: bool) -> Result<Escape, Error> {
        let marker = self.peek(0);
        let cp = match marker {
            Some('f') => 0x0C,
            Some('n') => 0x0A,
            Some('r') => 0x0D,
            Some('t') => 0x09,
            Some('v') => 0x0B,
            Some('b') if in_class => 0x08,
            Some('b' | 'B') if !in_class => {
                let negate = self.consume()? == u32::from(b'B');
                return Ok(Escape::Boundary(negate));
            }
            Some('B') => return Err(Error::Pattern),
            Some('d' | 'D' | 'w' | 'W' | 's' | 'S') => {
                return self.set_escape();
            }
            Some('c') => {
                self.consume()?;
                if !self.peek(0).is_some_and(|cp| cp.is_ascii_alphabetic()) {
                    return Err(Error::Pattern);
                }
                return Ok(Escape::Character(self.consume()? % 32));
            }
            Some('0') => {
                self.consume()?;
                if self.peek(0).is_some_and(|cp| cp.is_ascii_digit()) {
                    return Err(Error::Pattern);
                }
                return Ok(Escape::Character(0));
            }
            Some('1'..='9') if !in_class => {
                let reference = self.decimal()?;
                self.reference(offset, reference)?;
                return Ok(Escape::Reference);
            }
            Some('1'..='9') => return Err(Error::Pattern),
            Some('x') => {
                self.consume()?;
                return Ok(Escape::Character(self.hex(2)?));
            }
            Some('u') => {
                self.consume()?;
                return Ok(Escape::Character(self.unicode_escape()?));
            }
            Some('k') if !in_class => {
                self.consume()?;
                self.require('<')?;
                return Err(Error::Unchecked(Unchecked::NamedReference));
            }
            Some('p' | 'P') if self.unicode => {
                self.consume()?;
                self.require('{')?;
                return Err(Error::Unchecked(Unchecked::Property));
            }
            _ => self.identity_escape(in_class)?,
        };
        self.consume()?;
        Ok(Escape::Character(cp))
    }

    fn set_escape(&mut self) -> Result<Escape, Error> {
        let marker = self.consume()? as u8;
        let set = match marker.to_ascii_lowercase() {
            b'd' => Set::Digit,
            b'w' => Set::Word,
            b's' => Set::Space,
            _ => unreachable!("the caller recognized a class escape"),
        };
        let member = if marker.is_ascii_uppercase() {
            Member::NotSet(set)
        } else {
            Member::Set(set)
        };
        Ok(Escape::Member(member))
    }

    fn identity_escape(&self, in_class: bool) -> Result<u32, Error> {
        let cp = *self.source.get(self.pos).ok_or(Error::Pattern)?;
        let allowed = if self.unicode {
            matches!(
                self.peek(0),
                Some(
                    '^' | '$'
                        | '\\'
                        | '.'
                        | '*'
                        | '+'
                        | '?'
                        | '('
                        | ')'
                        | '['
                        | ']'
                        | '{'
                        | '}'
                        | '|'
                        | '/'
                )
            ) || (in_class && self.peek(0) == Some('-'))
        } else {
            !self.ids.id_continue(cp)
        };
        if allowed { Ok(cp) } else { Err(Error::Pattern) }
    }

    fn hex(&mut self, count: usize) -> Result<u32, Error> {
        let mut value = 0;
        for _ in 0..count {
            let digit = self
                .peek(0)
                .and_then(|cp| cp.to_digit(16))
                .ok_or(Error::Pattern)?;
            self.consume()?;
            value = value * 16 + digit;
        }
        Ok(value)
    }

    // req: REFRONT-ESCAPE-1, REFRONT-WORK-1
    fn unicode_escape(&mut self) -> Result<u32, Error> {
        if self.unicode && self.optional('{')? {
            return self.brace_escape();
        }
        let lead = self.hex(4)?;
        if self.unicode
            && is_lead(lead)
            && let Some(trail) = self.trailing_escape()
        {
            for _ in 0..6 {
                self.consume()?;
            }
            return Ok(pair(lead, trail));
        }
        Ok(lead)
    }

    fn trailing_escape(&self) -> Option<u32> {
        if self.peek(0) != Some('\\') || self.peek(1) != Some('u') {
            return None;
        }
        let mut value = 0;
        for offset in 2..6 {
            value = value * 16 + self.peek(offset)?.to_digit(16)?;
        }
        is_trail(value).then_some(value)
    }

    // req: REFRONT-DECIMAL-1
    fn brace_escape(&mut self) -> Result<u32, Error> {
        let start = self.pos;
        let mut value = 0;
        while let Some(digit) = self.peek(0).and_then(|cp| cp.to_digit(16)) {
            self.consume()?;
            value = (value * 16 + digit).min(0x110000);
        }
        // The CodePoint production constrains the hex run itself.
        if self.pos == start || value == 0x110000 {
            return Err(Error::Pattern);
        }
        self.require('}')?;
        Ok(value)
    }
}
