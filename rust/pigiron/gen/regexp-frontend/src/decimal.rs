use std::cmp::Ordering;

use super::matcher::Feature;
use super::parser::Parser;
use super::{Error, Event, Meter};

const REPEAT_OVERFLOW: u32 = 65_536;

pub(super) struct Decimal {
    start: usize,
    end: usize,
    capped: u32,
}

impl Decimal {
    fn digits<'a>(&self, source: &'a [u32]) -> &'a [u32] {
        &source[self.start..self.end]
    }
}

pub(super) struct Quantifier {
    pub(super) min: u32,
    pub(super) max: Option<u32>,
    pub(super) lazy: bool,
}

// req: REFRONT-DECIMAL-1, REFRONT-WORK-1
fn compare(left: &[u32], right: &[u32], meter: &mut Meter<'_>) -> Result<Ordering, Error> {
    let lengths = left.len().cmp(&right.len());
    if lengths != Ordering::Equal {
        return Ok(lengths);
    }
    for index in 0..left.len() {
        meter.pay(Event::CompareDigit)?;
        let order = left[index].cmp(&right[index]);
        if order != Ordering::Equal {
            return Ok(order);
        }
    }
    Ok(Ordering::Equal)
}

// req: REFRONT-CONTROL-1, REFRONT-DECIMAL-1
pub(super) fn check_references(
    references: &[Decimal],
    mut captures: u32,
    source: &[u32],
    meter: &mut Meter<'_>,
) -> Result<(), Error> {
    let mut digits = [0; 10];
    let mut start = digits.len();
    while captures != 0 {
        start -= 1;
        digits[start] = u32::from(b'0') + captures % 10;
        captures /= 10;
    }
    for reference in references {
        meter.pay(Event::CheckReference)?;
        if compare(reference.digits(source), &digits[start..], meter)? == Ordering::Greater {
            return Err(Error::Pattern);
        }
    }
    Ok(())
}

impl Parser<'_, '_, '_> {
    // req: REFRONT-DECIMAL-1
    pub(super) fn decimal(&mut self) -> Result<Decimal, Error> {
        let first = self.pos;
        let mut significant = None;
        let mut capped = 0;
        while let Some(digit) = self.peek(0).and_then(|cp| cp.to_digit(10)) {
            self.consume()?;
            if digit != 0 && significant.is_none() {
                significant = Some(self.pos - 1);
            }
            capped = (capped * 10 + digit).min(REPEAT_OVERFLOW);
        }
        if self.pos == first {
            return Err(Error::Pattern);
        }
        Ok(Decimal {
            start: significant.unwrap_or(self.pos),
            end: self.pos,
            capped,
        })
    }

    // req: REFRONT-PATTERN-1, REFRONT-DECIMAL-1
    pub(super) fn quantifier(&mut self) -> Result<Quantifier, Error> {
        let offset = self.pos;
        let (min, max) = match self.consume()? {
            0x2A => (0, None),
            0x2B => (1, None),
            0x3F => (0, Some(1)),
            0x7B => self.repeat_bounds()?,
            _ => unreachable!("the caller recognized a quantifier"),
        };
        if min == REPEAT_OVERFLOW || max == Some(REPEAT_OVERFLOW) {
            self.defer(offset, Feature::RepeatBound);
        }
        let lazy = self.optional('?')?;
        Ok(Quantifier { min, max, lazy })
    }

    fn repeat_bounds(&mut self) -> Result<(u32, Option<u32>), Error> {
        let min = self.decimal()?;
        if !self.optional(',')? {
            self.require('}')?;
            return Ok((min.capped, Some(min.capped)));
        }

        let max = if self.peek(0) == Some('}') {
            None
        } else {
            Some(self.decimal()?)
        };
        self.require('}')?;
        let Some(max) = max else {
            return Ok((min.capped, None));
        };
        if compare(min.digits(self.source), max.digits(self.source), self.meter)?
            == Ordering::Greater
        {
            return Err(Error::Pattern);
        }
        Ok((min.capped, Some(max.capped)))
    }
}
