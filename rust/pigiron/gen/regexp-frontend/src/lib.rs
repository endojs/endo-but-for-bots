#![forbid(unsafe_code)]

use pigiron_regexp_matcher as matcher;

mod decimal;
mod escape;
mod parser;
mod scan;
mod tree;

pub use scan::scan_slash;
pub use tree::Admitted;

const SOURCE_LIMIT: usize = 1_048_576;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Units {
    pub start: u32,
    pub end: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Literal {
    pub body: Units,
    pub flags: Units,
    pub end: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slash {
    Comment,
    Division { end: u32 },
    Literal(Literal),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Goal {
    Div,
    RegExp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unchecked {
    NamedCapture,
    NamedReference,
    Property,
    UnicodeSets,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resource {
    Fuel,
    Source,
    Depth,
    Program,
    Allocation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Boundary,
    Lexical,
    Flags,
    Pattern,
    Unchecked(Unchecked),
    Deferred(matcher::Feature),
    Resource(Resource),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Lex,
    Flag,
    Decode,
    Consume,
    CompareDigit,
    CheckReference,
    Emit,
    Project,
}

pub trait IdentifierContinue16 {
    fn id_continue(&self, cp: u32) -> bool;
}

pub struct Meter<'a> {
    initial: u64,
    remaining: u64,
    trace: Option<&'a mut [Event]>,
}

impl<'a> Meter<'a> {
    pub fn new(fuel: u64, trace: Option<&'a mut [Event]>) -> Self {
        Self {
            initial: fuel,
            remaining: fuel,
            trace,
        }
    }

    pub fn spent(&self) -> u64 {
        self.initial - self.remaining
    }

    pub fn remaining(&self) -> u64 {
        self.remaining
    }

    // req: REFRONT-WORK-1
    fn pay(&mut self, event: Event) -> Result<(), Error> {
        if self.remaining == 0 {
            return Err(Error::Resource(Resource::Fuel));
        }
        let index = usize::try_from(self.spent()).ok();
        self.remaining -= 1;
        if let Some((trace, index)) = self.trace.as_deref_mut().zip(index)
            && let Some(slot) = trace.get_mut(index)
        {
            *slot = event;
        }
        Ok(())
    }
}

// req: REFRONT-LIMIT-1
fn push<T>(items: &mut Vec<T>, item: T, limit: usize) -> Result<(), Error> {
    debug_assert!(items.len() < limit);
    if items.len() == items.capacity() {
        let capacity = (items.capacity() * 2).max(1).min(limit);
        items
            .try_reserve_exact(capacity - items.len())
            .map_err(|_| Error::Resource(Resource::Allocation))?;
    }
    items.push(item);
    Ok(())
}

fn is_lead(cp: u32) -> bool {
    (0xD800..=0xDBFF).contains(&cp)
}

fn is_trail(cp: u32) -> bool {
    (0xDC00..=0xDFFF).contains(&cp)
}

fn pair(lead: u32, trail: u32) -> u32 {
    0x10000 + ((lead - 0xD800) << 10) + (trail - 0xDC00)
}

fn raw_code_point(units: &[u16], index: usize) -> (u32, usize) {
    let first = u32::from(units[index]);
    if is_lead(first)
        && let Some(trail) = units.get(index + 1).copied().map(u32::from)
        && is_trail(trail)
    {
        return (pair(first, trail), 2);
    }
    (first, 1)
}

// req: REFRONT-FLAGS-1, REFRONT-LIMIT-1
pub fn admit(
    body: &[u16],
    flags: &[u16],
    ids: &dyn IdentifierContinue16,
    meter: &mut Meter<'_>,
) -> Result<Admitted, Error> {
    if body.len() > SOURCE_LIMIT || flags.len() > SOURCE_LIMIT {
        return Err(Error::Resource(Resource::Source));
    }
    let mut mask = 0;
    for &unit in flags {
        meter.pay(Event::Flag)?;
        let bit = match char::from_u32(u32::from(unit)) {
            Some('d') => 0x01,
            Some('g') => 0x02,
            Some('i') => 0x04,
            Some('m') => 0x08,
            Some('s') => 0x10,
            Some('u') => 0x20,
            Some('v') => 0x40,
            Some('y') => 0x80,
            _ => return Err(Error::Flags),
        };
        if mask & bit != 0 || (mask & 0x60 != 0 && bit & 0x60 != 0) {
            return Err(Error::Flags);
        }
        mask |= bit;
    }
    if mask & 0x40 != 0 {
        return Err(Error::Unchecked(Unchecked::UnicodeSets));
    }
    let options = matcher::Options {
        mode: if mask & 0x20 == 0 {
            matcher::Mode::Unit
        } else {
            matcher::Mode::Unicode
        },
        i: mask & 0x04 != 0,
        m: mask & 0x08 != 0,
        s: mask & 0x10 != 0,
    };

    // req: REFRONT-PATTERN-1
    let mut prepared = Vec::new();
    let mut pos = 0;
    while pos < body.len() {
        meter.pay(Event::Decode)?;
        let (cp, width) = if options.mode == matcher::Mode::Unicode {
            raw_code_point(body, pos)
        } else {
            (u32::from(body[pos]), 1)
        };
        push(&mut prepared, cp, body.len())?;
        pos += width;
    }
    parser::parse(&prepared, mask, options, ids, meter)
}
