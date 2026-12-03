#![forbid(unsafe_code)]

use matcher::{ClassMember as Member, Feature, Mode, Options, Set, Term};
use pigiron_regexp_matcher_properties_v3 as matcher;
use pigiron_regexp_property_data::{resolve_lone, resolve_pair};
use std::cmp::Ordering;

const SOURCE_LIMIT: usize = 1_048_576;
const DEPTH_LIMIT: usize = 256;
const TERM_LIMIT: usize = 1024;
const MEMBER_LIMIT: usize = 1024;
const CAPTURE_LIMIT: u32 = 64;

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
    Deferred(Feature),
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
    ResolveProperty,
    Emit,
    Project,
}

pub trait IdentifierContinue16 {
    fn id_continue(&self, cp: u32) -> bool;
}

pub struct Meter<'a> {
    spent: u64,
    remaining: u64,
    trace: Option<&'a mut [Event]>,
}

impl<'a> Meter<'a> {
    pub fn new(fuel: u64, trace: Option<&'a mut [Event]>) -> Self {
        Self {
            spent: 0,
            remaining: fuel,
            trace,
        }
    }

    pub fn spent(&self) -> u64 {
        self.spent
    }
    pub fn remaining(&self) -> u64 {
        self.remaining
    }

    // req: REFPROP-WORK-1
    fn debit(&mut self, event: Event) -> Result<(), Error> {
        if self.remaining == 0 {
            return Err(Error::Resource(Resource::Fuel));
        }
        if let Ok(index) = usize::try_from(self.spent) {
            if let Some(cell) = self
                .trace
                .as_deref_mut()
                .and_then(|trace| trace.get_mut(index))
            {
                *cell = event;
            }
        }
        self.remaining -= 1;
        self.spent += 1;
        Ok(())
    }
}

// req: REFPROP-LIMIT-1
fn push<T>(values: &mut Vec<T>, value: T, limit: usize) -> Result<(), Error> {
    if values.len() == values.capacity() {
        let capacity = values.capacity().saturating_mul(2).clamp(1, limit);
        values
            .try_reserve_exact(capacity - values.len())
            .map_err(|_| Error::Resource(Resource::Allocation))?;
    }
    values.push(value);
    Ok(())
}

fn is_lead(cp: u32) -> bool {
    (0xd800..=0xdbff).contains(&cp)
}
fn is_trail(cp: u32) -> bool {
    (0xdc00..=0xdfff).contains(&cp)
}

fn pair(high: u32, low: u32) -> u32 {
    0x10000 + ((high - 0xd800) << 10) + (low - 0xdc00)
}

fn read_raw(source: &[u16], at: usize, pairs: bool) -> Option<(u32, usize)> {
    let cp = u32::from(*source.get(at)?);
    if pairs && is_lead(cp) {
        if let Some(low) = source
            .get(at + 1)
            .copied()
            .map(u32::from)
            .filter(|cp| is_trail(*cp))
        {
            return Some((pair(cp, low), at + 2));
        }
    }
    Some((cp, at + 1))
}

fn next_lex(next: usize, meter: &mut Meter<'_>) -> Result<usize, Error> {
    if next > SOURCE_LIMIT {
        return Err(Error::Resource(Resource::Source));
    }
    meter.debit(Event::Lex)?;
    Ok(next)
}

// req: REFPROP-GOAL-1, REFPROP-LEX-1, REFPROP-LIMIT-1
pub fn scan_slash(
    source: &[u16],
    goal: Goal,
    ids: &dyn IdentifierContinue16,
    meter: &mut Meter<'_>,
) -> Result<Slash, Error> {
    if source.first() != Some(&0x2f) {
        return Err(Error::Boundary);
    }
    if matches!(source.get(1), Some(0x2f | 0x2a)) {
        return Ok(Slash::Comment);
    }
    let mut pos = next_lex(1, meter)?;
    if goal == Goal::Div {
        if source.get(1) == Some(&0x3d) {
            pos = next_lex(2, meter)?;
        }
        return Ok(Slash::Division { end: pos as u32 });
    }

    let mut in_class = false;
    let mut escaped = false;
    let body_end = loop {
        let (cp, next) = read_raw(source, pos, true).ok_or(Error::Lexical)?;
        if matches!(cp, 0x0a | 0x0d | 0x2028 | 0x2029) {
            return Err(Error::Lexical);
        }
        let start = pos;
        pos = next_lex(next, meter)?;
        if escaped {
            escaped = false;
            continue;
        }
        match cp {
            0x5c => escaped = true,
            0x5b => in_class = true,
            0x5d => in_class = false,
            0x2f if !in_class => break start,
            _ => (),
        }
    };
    let flags_start = pos;
    while let Some((cp, next)) = read_raw(source, pos, true) {
        if cp == 0x5c || (cp != 0x24 && !ids.id_continue(cp)) {
            break;
        }
        pos = next_lex(next, meter)?;
    }
    Ok(Slash::Literal(Literal {
        body: Units {
            start: 1,
            end: body_end as u32,
        },
        flags: Units {
            start: flags_start as u32,
            end: pos as u32,
        },
        end: pos as u32,
    }))
}

// req: REFPROP-FLAGS-1
fn read_flags(flags: &[u16], meter: &mut Meter<'_>) -> Result<(u8, Options), Error> {
    let mut mask = 0;
    for &unit in flags {
        meter.debit(Event::Flag)?;
        let bit = match unit {
            0x64 => 0x01, // d
            0x67 => 0x02, // g
            0x69 => 0x04, // i
            0x6d => 0x08, // m
            0x73 => 0x10, // s
            0x75 => 0x20, // u
            0x76 => 0x40, // v
            0x79 => 0x80, // y
            _ => return Err(Error::Flags),
        };
        if mask & bit != 0 || bit & 0x60 != 0 && mask & 0x60 != 0 {
            return Err(Error::Flags);
        }
        mask |= bit;
    }
    if mask & 0x40 != 0 {
        return Err(Error::Unchecked(Unchecked::UnicodeSets));
    }
    Ok((
        mask,
        Options {
            mode: if mask & 0x20 != 0 {
                Mode::Unicode
            } else {
                Mode::Unit
            },
            i: mask & 4 != 0,
            m: mask & 8 != 0,
            s: mask & 0x10 != 0,
        },
    ))
}

#[derive(Clone, Copy)]
struct Repeat {
    min: u32,
    max: Option<u32>,
    lazy: bool,
}

// An arena represents the unprojected tree without recursive ownership.
type NodeId = usize;
const EMPTY: NodeId = usize::MAX;
const NODE_LIMIT: usize = SOURCE_LIMIT * 3;

enum Node {
    Seq(NodeId, NodeId),
    Alt(NodeId, NodeId),
    Capture(NodeId),
    LookAhead(bool, NodeId),
    Repeat(Repeat, NodeId),
    Literal(u32),
    Dot,
    Begin,
    End,
    WordBoundary(bool),
    Class(bool, Vec<Member>),
    Backreference(u32),
}

#[derive(Clone, Copy)]
enum Group {
    Plain,
    Capture,
    LookAhead(bool),
    LookBehind,
}

#[derive(Default)]
struct Branches {
    alternatives: Option<NodeId>,
    sequence: Option<NodeId>,
}

struct Frame {
    branches: Branches,
    group: Group,
}

#[derive(Clone, Copy)]
struct Digits {
    start: usize,
    end: usize,
    value: u32,
}

struct Parser<'source, 'meter, 'trace> {
    source: &'source [u32],
    body: &'source [u16],
    ids: &'source dyn IdentifierContinue16,
    meter: &'meter mut Meter<'trace>,
    pos: usize,
    unit_pos: usize,
    unicode: bool,
    nodes: Vec<Node>,
    frames: Vec<Frame>,
    root: Branches,
    captures: u32,
    references: Vec<Digits>,
    deferred: Option<(usize, Feature)>,
}

fn decimal(cp: u32) -> Option<u32> {
    (0x30..=0x39).contains(&cp).then(|| cp - 0x30)
}

fn hex(cp: u32) -> Option<u32> {
    match cp {
        0x30..=0x39 => Some(cp - 0x30),
        0x41..=0x46 => Some(cp - 0x41 + 10),
        0x61..=0x66 => Some(cp - 0x61 + 10),
        _ => None,
    }
}

fn syntax(cp: u32) -> bool {
    matches!(
        cp,
        0x5e | 0x24
            | 0x5c
            | 0x2e
            | 0x2a
            | 0x2b
            | 0x3f
            | 0x28
            | 0x29
            | 0x5b
            | 0x5d
            | 0x7b
            | 0x7d
            | 0x7c
    )
}

fn quantifier(cp: u32) -> bool {
    matches!(cp, 0x2a | 0x2b | 0x3f | 0x7b)
}

enum Escape {
    Char(u32),
    Set(Member),
    Boundary(bool),
    Reference(Digits),
}

impl Parser<'_, '_, '_> {
    fn peek(&self) -> Option<u32> {
        self.source.get(self.pos).copied()
    }

    // req: REFPROP-WORK-1
    fn consume(&mut self) -> Result<u32, Error> {
        let cp = self.peek().ok_or(Error::Pattern)?;
        self.meter.debit(Event::Consume)?;
        self.pos += 1;
        self.unit_pos += if cp > 0xffff { 2 } else { 1 };
        Ok(cp)
    }

    fn accept(&mut self, cp: u32) -> Result<bool, Error> {
        if self.peek() == Some(cp) {
            self.consume()?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    fn require(&mut self, cp: u32) -> Result<(), Error> {
        if !self.accept(cp)? {
            return Err(Error::Pattern);
        }
        Ok(())
    }

    fn node(&mut self, node: Node) -> Result<NodeId, Error> {
        let id = self.nodes.len();
        push(&mut self.nodes, node, NODE_LIMIT)?;
        Ok(id)
    }

    fn branches(&mut self) -> &mut Branches {
        self.frames
            .last_mut()
            .map_or(&mut self.root, |frame| &mut frame.branches)
    }

    // req: REFPROP-NORMAL-1
    fn append_atom(&mut self, node: NodeId) -> Result<(), Error> {
        let sequence = match self.branches().sequence {
            Some(left) => self.node(Node::Seq(left, node))?,
            None => node,
        };
        self.branches().sequence = Some(sequence);
        Ok(())
    }

    // req: REFPROP-NORMAL-1
    fn close_alternative(&mut self) -> Result<NodeId, Error> {
        let current = self.branches();
        let sequence = current.sequence.take().unwrap_or(EMPTY);
        match current.alternatives {
            Some(left) => self.node(Node::Alt(left, sequence)),
            None => Ok(sequence),
        }
    }

    fn defer(&mut self, offset: usize, feature: Feature) {
        if self.deferred.is_none_or(|(earlier, _)| offset < earlier) {
            self.deferred = Some((offset, feature));
        }
    }

    // req: REFPROP-CONTROL-1, REFPROP-REFERENCE-1, REFPROP-UNCHECKED-1, REFPROP-LIMIT-1
    fn open_group(&mut self) -> Result<(), Error> {
        let offset = self.pos;
        self.require(0x28)?;
        let group = if !self.accept(0x3f)? {
            Group::Capture
        } else {
            match self.peek() {
                Some(0x3a) => {
                    self.consume()?;
                    Group::Plain
                }
                Some(marker @ (0x3d | 0x21)) => {
                    self.consume()?;
                    Group::LookAhead(marker == 0x21)
                }
                Some(0x3c) => {
                    self.consume()?;
                    match self.peek() {
                        Some(0x3d | 0x21) => {
                            self.consume()?;
                            self.defer(offset, Feature::Lookaround);
                            Group::LookBehind
                        }
                        _ => return Err(Error::Unchecked(Unchecked::NamedCapture)),
                    }
                }
                Some(0x69 | 0x6d | 0x73 | 0x2d) => {
                    self.modifiers()?;
                    self.defer(offset, Feature::Modifiers);
                    Group::Plain
                }
                _ => return Err(Error::Pattern),
            }
        };
        if self.frames.len() == DEPTH_LIMIT {
            return Err(Error::Resource(Resource::Depth));
        }
        if matches!(group, Group::Capture) {
            self.captures += 1;
        }
        push(
            &mut self.frames,
            Frame {
                branches: Branches::default(),
                group,
            },
            DEPTH_LIMIT,
        )
    }

    // req: REFPROP-CONTROL-1
    fn modifiers(&mut self) -> Result<(), Error> {
        fn bit(cp: u32) -> Option<u8> {
            match cp {
                0x69 => Some(1), // i
                0x6d => Some(2), // m
                0x73 => Some(4), // s
                _ => None,
            }
        }

        let mut enabled = 0;
        let mut disabled = 0;
        let mut duplicate = false;
        while let Some(flag) = self.peek().and_then(bit) {
            self.consume()?;
            duplicate |= enabled & flag != 0;
            enabled |= flag;
        }
        let minus = self.accept(0x2d)?;
        if minus {
            while let Some(flag) = self.peek().and_then(bit) {
                self.consume()?;
                duplicate |= disabled & flag != 0;
                disabled |= flag;
            }
        }
        self.require(0x3a)?;
        if duplicate || enabled & disabled != 0 || minus && (enabled | disabled) == 0 {
            return Err(Error::Pattern);
        }
        Ok(())
    }

    // req: REFPROP-DECIMAL-1
    fn digits(&mut self, cap: u32) -> Result<Digits, Error> {
        let first = self.pos;
        let mut start = None;
        let mut value = 0;
        while let Some(digit) = self.peek().and_then(decimal) {
            self.consume()?;
            if digit != 0 && start.is_none() {
                start = Some(self.pos - 1);
            }
            value = (value * 10 + digit).min(cap);
        }
        if first == self.pos {
            return Err(Error::Pattern);
        }
        Ok(Digits {
            start: start.unwrap_or(self.pos),
            end: self.pos,
            value,
        })
    }

    // req: REFPROP-DECIMAL-1, REFPROP-WORK-1
    fn compare_digits(
        meter: &mut Meter<'_>,
        left: &[u32],
        right: &[u32],
    ) -> Result<Ordering, Error> {
        let length = left.len().cmp(&right.len());
        if length != Ordering::Equal {
            return Ok(length);
        }
        for index in 0..left.len() {
            meter.debit(Event::CompareDigit)?;
            let order = left[index].cmp(&right[index]);
            if order != Ordering::Equal {
                return Ok(order);
            }
        }
        Ok(Ordering::Equal)
    }

    // req: REFPROP-REFERENCE-1, REFPROP-DECIMAL-1
    fn check_references(&mut self) -> Result<(), Error> {
        // The source quota bounds the capture count to seven decimal digits.
        let mut decimal_count = [0; 7];
        let mut start = decimal_count.len();
        let mut count = self.captures;
        while count != 0 {
            start -= 1;
            decimal_count[start] = 0x30 + count % 10;
            count /= 10;
        }
        for index in 0..self.references.len() {
            self.meter.debit(Event::CheckReference)?;
            let digits = self.references[index];
            if Self::compare_digits(
                self.meter,
                &self.source[digits.start..digits.end],
                &decimal_count[start..],
            )? == Ordering::Greater
            {
                return Err(Error::Pattern);
            }
        }
        Ok(())
    }

    // req: REFPROP-PATTERN-1, REFPROP-DECIMAL-1
    fn finish_atom(&mut self, child: NodeId, assertion: bool) -> Result<(), Error> {
        let Some(cp) = self.peek().filter(|cp| quantifier(*cp)) else {
            return self.append_atom(child);
        };
        if assertion {
            return Err(Error::Pattern);
        }
        let offset = self.pos;
        self.consume()?;
        let (min, max) = match cp {
            0x2a => (0, None),
            0x2b => (1, None),
            0x3f => (0, Some(1)),
            _ => {
                let min = self.digits(65_536)?;
                let (max, range) = if self.accept(0x2c)? {
                    let max = if self.peek().and_then(decimal).is_some() {
                        Some(self.digits(65_536)?)
                    } else {
                        None
                    };
                    (max, true)
                } else {
                    (Some(min), false)
                };
                self.require(0x7d)?;
                if let Some(max) = max.filter(|_| range) {
                    if Self::compare_digits(
                        self.meter,
                        &self.source[min.start..min.end],
                        &self.source[max.start..max.end],
                    )? == Ordering::Greater
                    {
                        return Err(Error::Pattern);
                    }
                }
                let max = max.map(|bound| bound.value);
                if min.value == 65_536 || max == Some(65_536) {
                    self.defer(offset, Feature::RepeatBound);
                }
                (min.value, max)
            }
        };
        let lazy = self.accept(0x3f)?;
        let node = self.node(Node::Repeat(Repeat { min, max, lazy }, child))?;
        self.append_atom(node)
    }

    fn fixed_hex(&mut self, digits: usize) -> Result<u32, Error> {
        let mut value = 0;
        for _ in 0..digits {
            let digit = self.peek().and_then(hex).ok_or(Error::Pattern)?;
            self.consume()?;
            value = (value << 4) | digit;
        }
        Ok(value)
    }

    // req: REFPROP-ESCAPE-1, REFPROP-DECIMAL-1
    fn unicode_escape(&mut self) -> Result<u32, Error> {
        if self.unicode && self.accept(0x7b)? {
            let first = self.pos;
            let mut value = 0;
            while let Some(digit) = self.peek().and_then(hex) {
                self.consume()?;
                value = ((value << 4) | digit).min(0x110000);
            }
            if first == self.pos || value > 0x10ffff {
                return Err(Error::Pattern);
            }
            self.require(0x7d)?;
            return Ok(value);
        }

        let high = self.fixed_hex(4)?;
        if self.unicode && is_lead(high) {
            if let Some([0x5c, 0x75, a, b, c, d]) = self.source.get(self.pos..self.pos + 6) {
                if let (Some(a), Some(b), Some(c), Some(d)) = (hex(*a), hex(*b), hex(*c), hex(*d)) {
                    let low = (a << 12) | (b << 8) | (c << 4) | d;
                    if is_trail(low) {
                        for _ in 0..6 {
                            self.consume()?;
                        }
                        return Ok(pair(high, low));
                    }
                }
            }
        }
        Ok(high)
    }

    // req: REFPROP-TOKEN-1
    fn property_word(&mut self) -> Result<(std::ops::Range<usize>, bool), Error> {
        let start = self.unit_pos;
        let mut has_digit = false;
        while let Some(cp @ (0x30..=0x39 | 0x41..=0x5a | 0x5f | 0x61..=0x7a)) = self.peek() {
            self.consume()?;
            has_digit |= (0x30..=0x39).contains(&cp);
        }
        if start == self.unit_pos {
            return Err(Error::Pattern);
        }
        Ok((start..self.unit_pos, has_digit))
    }

    // req: REFPROP-TOKEN-1, REFPROP-ALIAS-WORK-1, REFPROP-OPERAND-1
    fn property_escape(&mut self, negate: bool) -> Result<Escape, Error> {
        self.require(0x7b)?;
        let (first, has_digit) = self.property_word()?;
        let value = if self.peek() == Some(0x3d) {
            if has_digit {
                return Err(Error::Pattern);
            }
            self.consume()?;
            Some(self.property_word()?.0)
        } else {
            None
        };
        self.require(0x7d)?;
        self.meter.debit(Event::ResolveProperty)?;
        let first = &self.body[first];
        let property = match value {
            Some(value) => resolve_pair(first, &self.body[value]),
            None => resolve_lone(first),
        }
        .ok_or(Error::Pattern)?;
        Ok(Escape::Set(Member::Property { property, negate }))
    }

    // req: REFPROP-ESCAPE-1, REFPROP-CLASS-1, REFPROP-REFERENCE-1, REFPROP-UNCHECKED-1
    fn escape(&mut self, in_class: bool) -> Result<Escape, Error> {
        self.require(0x5c)?;
        let marker = self.peek().ok_or(Error::Pattern)?;
        let short = match marker {
            0x66 => Some(0x0c), // f
            0x6e => Some(0x0a), // n
            0x72 => Some(0x0d), // r
            0x74 => Some(0x09), // t
            0x76 => Some(0x0b), // v
            0x62 if in_class => Some(0x08),
            _ => None,
        };
        if let Some(cp) = short {
            self.consume()?;
            return Ok(Escape::Char(cp));
        }
        let set = match marker {
            0x64 | 0x44 => Some(Set::Digit),
            0x77 | 0x57 => Some(Set::Word),
            0x73 | 0x53 => Some(Set::Space),
            _ => None,
        };
        if let Some(set) = set {
            self.consume()?;
            return Ok(Escape::Set(if marker < 0x61 {
                Member::NotSet(set)
            } else {
                Member::Set(set)
            }));
        }
        let cp = match marker {
            0x62 | 0x42 if !in_class => {
                self.consume()?;
                return Ok(Escape::Boundary(marker == 0x42));
            }
            0x42 if in_class => return Err(Error::Pattern),
            0x30 => {
                self.consume()?;
                if self.peek().and_then(decimal).is_some() {
                    return Err(Error::Pattern);
                }
                0
            }
            0x31..=0x39 if in_class => return Err(Error::Pattern),
            0x31..=0x39 => {
                let digits = self.digits(SOURCE_LIMIT as u32 + 1)?;
                return Ok(Escape::Reference(digits));
            }
            0x63 => {
                self.consume()?;
                let letter = self
                    .peek()
                    .filter(|cp| matches!(cp, 0x41..=0x5a | 0x61..=0x7a))
                    .ok_or(Error::Pattern)?;
                self.consume()?;
                letter % 32
            }
            0x78 => {
                self.consume()?;
                self.fixed_hex(2)?
            }
            0x75 => {
                self.consume()?;
                self.unicode_escape()?
            }
            0x6b if !in_class => {
                self.consume()?;
                self.require(0x3c)?;
                return Err(Error::Unchecked(Unchecked::NamedReference));
            }
            0x70 | 0x50 if self.unicode => {
                self.consume()?;
                return self.property_escape(marker == 0x50);
            }
            _ => {
                let valid = if self.unicode {
                    syntax(marker) || marker == 0x2f || in_class && marker == 0x2d
                } else {
                    !self.ids.id_continue(marker)
                };
                if !valid {
                    return Err(Error::Pattern);
                }
                self.consume()?
            }
        };
        Ok(Escape::Char(cp))
    }

    fn class_atom(&mut self) -> Result<ClassAtom, Error> {
        if self.peek() == Some(0x5c) {
            match self.escape(true)? {
                Escape::Char(cp) => Ok(ClassAtom::Char(cp)),
                Escape::Set(member) => Ok(ClassAtom::Set(member)),
                _ => Err(Error::Pattern),
            }
        } else {
            Ok(ClassAtom::Char(self.consume()?))
        }
    }

    // req: REFPROP-CLASS-1
    fn class(&mut self) -> Result<Node, Error> {
        self.require(0x5b)?;
        let negate = self.accept(0x5e)?;
        let mut members = Vec::new();
        let mut initial = true;
        while !self.accept(0x5d)? {
            let raw_dash = self.peek() == Some(0x2d);
            let start = self.class_atom()?;
            let member = if (initial || !raw_dash)
                && matches!(self.source.get(self.pos..self.pos + 2), Some([0x2d, next]) if *next != 0x5d)
            {
                self.consume()?;
                let end = self.class_atom()?;
                let (ClassAtom::Char(low), ClassAtom::Char(high)) = (start, end) else {
                    return Err(Error::Pattern);
                };
                if high < low {
                    return Err(Error::Pattern);
                }
                initial = true;
                Member::Range(low, high)
            } else {
                initial = false;
                match start {
                    ClassAtom::Char(cp) => Member::Range(cp, cp),
                    ClassAtom::Set(member) => member,
                }
            };
            push(&mut members, member, SOURCE_LIMIT)?;
        }
        Ok(Node::Class(negate, members))
    }

    // req: REFPROP-PATTERN-1, REFPROP-NORMAL-1
    fn parse(&mut self) -> Result<NodeId, Error> {
        while let Some(cp) = self.peek() {
            let (node, assertion) = match cp {
                0x28 => {
                    self.open_group()?;
                    continue;
                }
                0x29 if !self.frames.is_empty() => {
                    self.consume()?;
                    let child = self.close_alternative()?;
                    let frame = self.frames.pop().ok_or(Error::Pattern)?;
                    let (node, assertion) = match frame.group {
                        Group::Plain => (child, false),
                        Group::Capture => (self.node(Node::Capture(child))?, false),
                        Group::LookAhead(negate) => {
                            (self.node(Node::LookAhead(negate, child))?, true)
                        }
                        Group::LookBehind => (child, true),
                    };
                    self.finish_atom(node, assertion)?;
                    continue;
                }
                0x7c => {
                    self.consume()?;
                    let branch = self.close_alternative()?;
                    self.branches().alternatives = Some(branch);
                    continue;
                }
                0x5b => (self.class()?, false),
                0x5c => match self.escape(false)? {
                    Escape::Char(cp) => (Node::Literal(cp), false),
                    Escape::Boundary(negate) => (Node::WordBoundary(negate), true),
                    Escape::Reference(digits) => {
                        push(&mut self.references, digits, SOURCE_LIMIT)?;
                        (Node::Backreference(digits.value - 1), false)
                    }
                    Escape::Set(member) => {
                        let mut members = Vec::new();
                        push(&mut members, member, 1)?;
                        (Node::Class(false, members), false)
                    }
                },
                0x5e => {
                    self.consume()?;
                    (Node::Begin, true)
                }
                0x24 => {
                    self.consume()?;
                    (Node::End, true)
                }
                0x2e => {
                    self.consume()?;
                    (Node::Dot, false)
                }
                _ if syntax(cp) => return Err(Error::Pattern),
                _ => (Node::Literal(self.consume()?), false),
            };
            let child = self.node(node)?;
            self.finish_atom(child, assertion)?;
        }

        if !self.frames.is_empty() {
            return Err(Error::Pattern);
        }
        let root = self.close_alternative()?;
        self.check_references()?;
        if let Some((_, feature)) = self.deferred {
            return Err(Error::Deferred(feature));
        }
        Ok(root)
    }
}

enum ClassAtom {
    Char(u32),
    Set(Member),
}

enum OwnedTerm {
    Plain(Term<'static>),
    Class(bool, Vec<Member>),
}

pub struct Admitted {
    flags: u8,
    options: Options,
    captures: u32,
    terms: Vec<OwnedTerm>,
}

impl Admitted {
    pub fn flags(&self) -> u8 {
        self.flags
    }
    pub fn options(&self) -> Options {
        self.options
    }
    pub fn capture_count(&self) -> u32 {
        self.captures
    }

    // req: REFPROP-PROJECT-1
    pub fn terms<'a>(&'a self, meter: &mut Meter<'_>) -> Result<Vec<Term<'a>>, Error> {
        let mut terms = Vec::new();
        for index in 0..self.terms.len() {
            meter.debit(Event::Project)?;
            let term = match &self.terms[index] {
                OwnedTerm::Plain(tag) => *tag,
                OwnedTerm::Class(negate, members) => Term::Class {
                    negate: *negate,
                    members,
                },
            };
            push(&mut terms, term, TERM_LIMIT)?;
        }
        Ok(terms)
    }
}

// req: REFPROP-NORMAL-1, REFPROP-WORK-1, REFPROP-LIMIT-1
fn emit(root: NodeId, nodes: &[Node], meter: &mut Meter<'_>) -> Result<Vec<OwnedTerm>, Error> {
    let mut output = Vec::new();
    let mut siblings = Vec::new();
    let mut current = root;
    let mut captures = 0;
    loop {
        meter.debit(Event::Emit)?;
        if output.len() == TERM_LIMIT {
            return Err(Error::Resource(Resource::Program));
        }
        let (tag, child) = if current == EMPTY {
            (Term::Empty, None)
        } else {
            match &nodes[current] {
                Node::Seq(left, right) | Node::Alt(left, right) => {
                    let tag = if matches!(&nodes[current], Node::Seq(..)) {
                        Term::Seq
                    } else {
                        Term::Alt
                    };
                    push(&mut siblings, *right, TERM_LIMIT)?;
                    (tag, Some(*left))
                }
                Node::Capture(child) => {
                    captures += 1;
                    if captures > CAPTURE_LIMIT {
                        return Err(Error::Resource(Resource::Program));
                    }
                    (Term::Capture, Some(*child))
                }
                Node::LookAhead(negate, child) => {
                    (Term::LookAhead { negate: *negate }, Some(*child))
                }
                Node::Repeat(repeat, child) => (
                    Term::Repeat {
                        min: repeat.min,
                        max: repeat.max,
                        lazy: repeat.lazy,
                    },
                    Some(*child),
                ),
                Node::Literal(cp) => (Term::Literal(*cp), None),
                Node::Dot => (Term::Dot, None),
                Node::Begin => (Term::Begin, None),
                Node::End => (Term::End, None),
                Node::WordBoundary(negate) => (Term::WordBoundary { negate: *negate }, None),
                Node::Backreference(slot) => (Term::Backreference { slot: *slot }, None),
                Node::Class(negate, members) => {
                    let mut owned = Vec::new();
                    for index in 0..members.len() {
                        meter.debit(Event::Emit)?;
                        if index == MEMBER_LIMIT {
                            return Err(Error::Resource(Resource::Program));
                        }
                        push(&mut owned, members[index], MEMBER_LIMIT)?;
                    }
                    push(&mut output, OwnedTerm::Class(*negate, owned), TERM_LIMIT)?;
                    match siblings.pop() {
                        Some(next) => {
                            current = next;
                            continue;
                        }
                        None => return Ok(output),
                    }
                }
            }
        };
        push(&mut output, OwnedTerm::Plain(tag), TERM_LIMIT)?;
        match child.or_else(|| siblings.pop()) {
            Some(next) => current = next,
            None => return Ok(output),
        }
    }
}

// req: REFPROP-FLAGS-1, REFPROP-PATTERN-1, REFPROP-WORK-1, REFPROP-LIMIT-1
pub fn admit(
    body: &[u16],
    flags: &[u16],
    ids: &dyn IdentifierContinue16,
    meter: &mut Meter<'_>,
) -> Result<Admitted, Error> {
    if body.len() > SOURCE_LIMIT || flags.len() > SOURCE_LIMIT {
        return Err(Error::Resource(Resource::Source));
    }
    let (flags, options) = read_flags(flags, meter)?;
    let unicode = options.mode == Mode::Unicode;
    let mut source = Vec::new();
    let mut pos = 0;
    while pos < body.len() {
        meter.debit(Event::Decode)?;
        let (cp, next) = read_raw(body, pos, unicode).ok_or(Error::Pattern)?;
        push(&mut source, cp, SOURCE_LIMIT)?;
        pos = next;
    }
    let mut parser = Parser {
        source: &source,
        body,
        ids,
        meter,
        pos: 0,
        unit_pos: 0,
        unicode,
        nodes: Vec::new(),
        frames: Vec::new(),
        root: Branches::default(),
        captures: 0,
        references: Vec::new(),
        deferred: None,
    };
    let root = parser.parse()?;
    let terms = emit(root, &parser.nodes, parser.meter)?;
    Ok(Admitted {
        flags,
        options,
        captures: parser.captures,
        terms,
    })
}
