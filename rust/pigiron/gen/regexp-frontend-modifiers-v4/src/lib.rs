#![forbid(unsafe_code)]

use std::cmp::Ordering;

use pigiron_regexp_matcher_modifiers_v4 as matcher;
use pigiron_regexp_modifier_prefix::{PrefixError, parse_prefix};
use pigiron_regexp_property_data::{resolve_lone, resolve_pair};

use matcher::{ClassMember, Feature, Mode, Modifiers, Options, Set, Term};

const SOURCE_LIMIT: usize = 1_048_576;
const GROUP_LIMIT: usize = 256;
const PROGRAM_LIMIT: usize = 1024;
const CAPTURE_LIMIT: u32 = 64;
const ARENA_LIMIT: usize = 4 * SOURCE_LIMIT + 1;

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

    // req: REFSCOPE-WORK-1
    fn charge(&mut self, event: Event) -> Result<(), Error> {
        if self.remaining == 0 {
            return Err(Error::Resource(Resource::Fuel));
        }
        if let Some(trace) = self.trace.as_deref_mut()
            && let Ok(index) = usize::try_from(self.spent)
            && let Some(slot) = trace.get_mut(index)
        {
            *slot = event;
        }
        self.spent += 1;
        self.remaining -= 1;
        Ok(())
    }
}

// All callers prove that the next item lies within their operation's quota.
// Geometric growth without exceeding that quota keeps total copy work linear.
// req: REFSCOPE-LIMIT-1
fn push<T>(items: &mut Vec<T>, item: T, cap: usize) -> Result<(), Error> {
    debug_assert!(items.len() < cap);
    if items.len() == items.capacity() {
        let capacity = (items.len() * 2).max(1).min(cap);
        items
            .try_reserve_exact(capacity - items.len())
            .map_err(|_| Error::Resource(Resource::Allocation))?;
    }
    items.push(item);
    Ok(())
}

fn lead(cp: u32) -> bool {
    (0xd800..=0xdbff).contains(&cp)
}

fn trail(cp: u32) -> bool {
    (0xdc00..=0xdfff).contains(&cp)
}

fn pair(high: u32, low: u32) -> u32 {
    0x10000 + ((high - 0xd800) << 10) + (low - 0xdc00)
}

fn raw_point(source: &[u16], index: usize, mode: Mode) -> Option<(u32, usize)> {
    let first = u32::from(*source.get(index)?);
    if mode == Mode::Unicode
        && lead(first)
        && let Some(&second) = source.get(index + 1)
        && trail(u32::from(second))
    {
        return Some((pair(first, u32::from(second)), 2));
    }
    Some((first, 1))
}

fn line_terminator(cp: u32) -> bool {
    matches!(cp, 0x0a | 0x0d | 0x2028 | 0x2029)
}

// req: REFSCOPE-LEX-1, REFSCOPE-LIMIT-1
fn lex(index: &mut usize, width: usize, meter: &mut Meter<'_>) -> Result<(), Error> {
    if *index + width > SOURCE_LIMIT {
        return Err(Error::Resource(Resource::Source));
    }
    meter.charge(Event::Lex)?;
    *index += width;
    Ok(())
}

// req: REFSCOPE-GOAL-1, REFSCOPE-LEX-1
pub fn scan_slash(
    source: &[u16],
    goal: Goal,
    ids: &dyn IdentifierContinue16,
    meter: &mut Meter<'_>,
) -> Result<Slash, Error> {
    let slash = u16::from(b'/');
    if source.first() != Some(&slash) {
        return Err(Error::Boundary);
    }
    if source
        .get(1)
        .is_some_and(|&cp| cp == slash || cp == u16::from(b'*'))
    {
        return Ok(Slash::Comment);
    }

    let mut index = 0;
    lex(&mut index, 1, meter)?;
    if goal == Goal::Div {
        if source.get(1) == Some(&u16::from(b'=')) {
            lex(&mut index, 1, meter)?;
        }
        return Ok(Slash::Division { end: index as u32 });
    }

    let body_end;
    let mut in_class = false;
    let mut escaped = false;
    loop {
        let (cp, width) = raw_point(source, index, Mode::Unicode).ok_or(Error::Lexical)?;
        if line_terminator(cp) {
            return Err(Error::Lexical);
        }
        if !escaped && !in_class && cp == u32::from(b'/') {
            body_end = index as u32;
            lex(&mut index, width, meter)?;
            break;
        }
        if index == 1 && cp == u32::from(b'*') {
            return Err(Error::Lexical);
        }
        lex(&mut index, width, meter)?;
        if escaped {
            escaped = false;
            continue;
        }
        match ascii(cp) {
            Some(b'\\') => escaped = true,
            Some(b'[') => in_class = true,
            Some(b']') => in_class = false,
            _ => {}
        }
    }

    let flags_start = index as u32;
    while let Some((cp, width)) = raw_point(source, index, Mode::Unicode) {
        if cp == u32::from(b'\\') || (cp != u32::from(b'$') && !ids.id_continue(cp)) {
            break;
        }
        lex(&mut index, width, meter)?;
    }
    Ok(Slash::Literal(Literal {
        body: Units {
            start: 1,
            end: body_end,
        },
        flags: Units {
            start: flags_start,
            end: index as u32,
        },
        end: index as u32,
    }))
}

fn ascii(cp: u32) -> Option<u8> {
    u8::try_from(cp).ok().filter(u8::is_ascii)
}

// req: REFSCOPE-FLAGS-1, REFSCOPE-UNCHECKED-1
fn read_flags(flags: &[u16], meter: &mut Meter<'_>) -> Result<(u8, Options), Error> {
    let mut bits = 0;
    for &unit in flags {
        meter.charge(Event::Flag)?;
        let bit = match ascii(u32::from(unit)) {
            Some(b'd') => 0x01,
            Some(b'g') => 0x02,
            Some(b'i') => 0x04,
            Some(b'm') => 0x08,
            Some(b's') => 0x10,
            Some(b'u') => 0x20,
            Some(b'v') => 0x40,
            Some(b'y') => 0x80,
            _ => return Err(Error::Flags),
        };
        if bits & bit != 0 || (bits | bit) & 0x60 == 0x60 {
            return Err(Error::Flags);
        }
        bits |= bit;
    }
    if bits & 0x40 != 0 {
        return Err(Error::Unchecked(Unchecked::UnicodeSets));
    }
    Ok((
        bits,
        Options {
            mode: if bits & 0x20 == 0 {
                Mode::Unit
            } else {
                Mode::Unicode
            },
            i: bits & 0x04 != 0,
            m: bits & 0x08 != 0,
            s: bits & 0x10 != 0,
        },
    ))
}

#[derive(Clone, Copy)]
enum Tag {
    Empty,
    Seq,
    Alt,
    Capture,
    Repeat {
        min: u32,
        max: Option<u32>,
        lazy: bool,
    },
    Literal(u32),
    Dot,
    Class {
        negate: bool,
        members: usize,
    },
    Begin,
    End,
    WordBoundary {
        negate: bool,
    },
    LookAhead {
        negate: bool,
    },
    Backreference {
        slot: u32,
    },
    Scope(Modifiers),
}

impl Tag {
    fn project(self, classes: &[Vec<ClassMember>]) -> Term<'_> {
        match self {
            Self::Empty => Term::Empty,
            Self::Seq => Term::Seq,
            Self::Alt => Term::Alt,
            Self::Capture => Term::Capture,
            Self::Repeat { min, max, lazy } => Term::Repeat { min, max, lazy },
            Self::Literal(cp) => Term::Literal(cp),
            Self::Dot => Term::Dot,
            Self::Class { negate, members } => Term::Class {
                negate,
                members: &classes[members],
            },
            Self::Begin => Term::Begin,
            Self::End => Term::End,
            Self::WordBoundary { negate } => Term::WordBoundary { negate },
            Self::LookAhead { negate } => Term::LookAhead { negate },
            Self::Backreference { slot } => Term::Backreference { slot },
            Self::Scope(modifiers) => Term::Scope(modifiers),
        }
    }
}

pub struct Admitted {
    flags: u8,
    options: Options,
    capture_count: u32,
    terms: Vec<Tag>,
    classes: Vec<Vec<ClassMember>>,
}

impl Admitted {
    pub fn flags(&self) -> u8 {
        self.flags
    }

    pub fn options(&self) -> Options {
        self.options
    }

    pub fn capture_count(&self) -> u32 {
        self.capture_count
    }

    // req: REFSCOPE-PROJECT-1
    pub fn terms<'a>(&'a self, meter: &mut Meter<'_>) -> Result<Vec<Term<'a>>, Error> {
        let mut terms = Vec::new();
        for index in 0..self.terms.len() {
            meter.charge(Event::Project)?;
            push(
                &mut terms,
                self.terms[index].project(&self.classes),
                PROGRAM_LIMIT,
            )?;
        }
        Ok(terms)
    }
}

const EMPTY: usize = usize::MAX;

#[derive(Clone, Copy)]
enum Children {
    None,
    One(usize),
    Two(usize, usize),
}

#[derive(Clone, Copy)]
struct Node {
    tag: Tag,
    children: Children,
}

#[derive(Clone, Copy)]
enum Group {
    Outer,
    Capture,
    Plain,
    Ahead(bool),
    Behind,
    Scope(Modifiers),
}

struct Frame {
    group: Group,
    terms: Option<usize>,
    alternatives: Option<usize>,
}

impl Frame {
    fn new(group: Group) -> Self {
        Self {
            group,
            terms: None,
            alternatives: None,
        }
    }
}

// Keep the decoded index and the original UTF-16 coordinate together. A
// supplementary code point in this buffer always came from two raw units.
#[derive(Default)]
struct Cursor {
    index: usize,
    unit: usize,
}

impl Cursor {
    // req: REFSCOPE-CURSOR-1, REFSCOPE-ALIAS-WORK-1, REFSCOPE-WORK-1
    fn consume(&mut self, points: &[u32], meter: &mut Meter<'_>) -> Result<u32, Error> {
        let cp = *points.get(self.index).ok_or(Error::Pattern)?;
        meter.charge(Event::Consume)?;
        self.index += 1;
        self.unit += if cp <= 0xffff { 1 } else { 2 };
        Ok(cp)
    }
}

#[derive(Clone, Copy)]
struct Decimal {
    start: usize,
    end: usize,
    value: u32,
}

struct Reference {
    digits: Decimal,
    node: usize,
}

enum Atom {
    Character(u32),
    Set(ClassMember),
    Assertion(Tag),
    Reference(Decimal),
}

struct Parser<'source, 'meter, 'trace> {
    body: &'source [u16],
    points: Vec<u32>,
    cursor: Cursor,
    ids: &'source dyn IdentifierContinue16,
    meter: &'meter mut Meter<'trace>,
    mode: Mode,
    frames: Vec<Frame>,
    arena: Vec<Node>,
    classes: Vec<Vec<ClassMember>>,
    captures: u32,
    references: Vec<Reference>,
    deferred: Option<(usize, Feature)>,
}

fn digit(cp: u32) -> Option<u32> {
    (u32::from(b'0')..=u32::from(b'9'))
        .contains(&cp)
        .then(|| cp - u32::from(b'0'))
}

fn hex(cp: u32) -> Option<u32> {
    ascii(cp).and_then(|ch| char::from(ch).to_digit(16))
}

fn syntax(cp: u32) -> bool {
    ascii(cp).is_some_and(|ch| b"^$\\.*+?()[]{}|".contains(&ch))
}

fn quantifier(cp: Option<u8>) -> bool {
    matches!(cp, Some(b'*' | b'+' | b'?' | b'{'))
}

impl Parser<'_, '_, '_> {
    fn peek(&self) -> Option<u32> {
        self.points.get(self.cursor.index).copied()
    }

    fn marker(&self) -> Option<u8> {
        self.peek().and_then(ascii)
    }

    fn consume(&mut self) -> Result<u32, Error> {
        self.cursor.consume(&self.points, self.meter)
    }

    fn eat(&mut self, marker: u8) -> Result<bool, Error> {
        if self.marker() == Some(marker) {
            self.consume()?;
            return Ok(true);
        }
        Ok(false)
    }

    fn require(&mut self, marker: u8) -> Result<(), Error> {
        if self.eat(marker)? {
            return Ok(());
        }
        Err(Error::Pattern)
    }

    fn node(&mut self, tag: Tag, children: Children) -> Result<usize, Error> {
        let index = self.arena.len();
        push(&mut self.arena, Node { tag, children }, ARENA_LIMIT)?;
        Ok(index)
    }

    fn leaf(&mut self, tag: Tag) -> Result<usize, Error> {
        self.node(tag, Children::None)
    }

    fn unary(&mut self, tag: Tag, child: usize) -> Result<usize, Error> {
        self.node(tag, Children::One(child))
    }

    fn defer(&mut self, offset: usize, feature: Feature) {
        if self.deferred.is_none_or(|(first, _)| offset < first) {
            self.deferred = Some((offset, feature));
        }
    }

    // req: REFSCOPE-DECIMAL-1
    fn decimal(&mut self, cap: u32) -> Result<Decimal, Error> {
        let begin = self.cursor.index;
        let mut start = begin;
        let mut value = 0;
        while let Some(next) = self.peek().and_then(digit) {
            self.consume()?;
            value = (value * 10 + next).min(cap);
            if value == 0 {
                start = self.cursor.index;
            }
        }
        if begin == self.cursor.index {
            return Err(Error::Pattern);
        }
        Ok(Decimal {
            start,
            end: self.cursor.index,
            value,
        })
    }

    // req: REFSCOPE-DECIMAL-1, REFSCOPE-WORK-1
    fn compare(left: &[u32], rhs: &[u32], meter: &mut Meter<'_>) -> Result<Ordering, Error> {
        let lengths = left.len().cmp(&rhs.len());
        if lengths != Ordering::Equal {
            return Ok(lengths);
        }
        for index in 0..left.len() {
            meter.charge(Event::CompareDigit)?;
            let order = left[index].cmp(&rhs[index]);
            if order != Ordering::Equal {
                return Ok(order);
            }
        }
        Ok(Ordering::Equal)
    }

    // req: REFSCOPE-PATTERN-1, REFSCOPE-DECIMAL-1
    fn quantify(&mut self, atom: usize, assertion: bool) -> Result<usize, Error> {
        let marker = self.marker();
        if !quantifier(marker) {
            return Ok(atom);
        }
        if assertion {
            return Err(Error::Pattern);
        }
        let offset = self.cursor.unit;
        self.consume()?;
        let (min, max) = match marker {
            Some(b'*') => (0, None),
            Some(b'+') => (1, None),
            Some(b'?') => (0, Some(1)),
            _ => {
                let min = self.decimal(65_536)?;
                let mut compare = false;
                let max = if self.eat(b',')? {
                    if self.marker() == Some(b'}') {
                        None
                    } else {
                        compare = true;
                        Some(self.decimal(65_536)?)
                    }
                } else {
                    Some(min)
                };
                self.require(b'}')?;
                if let Some(max) = max {
                    if compare
                        && Self::compare(
                            &self.points[min.start..min.end],
                            &self.points[max.start..max.end],
                            self.meter,
                        )? == Ordering::Greater
                    {
                        return Err(Error::Pattern);
                    }
                }
                if min.value == 65_536 || max.is_some_and(|max| max.value == 65_536) {
                    self.defer(offset, Feature::RepeatBound);
                }
                (min.value, max.map(|max| max.value))
            }
        };
        let lazy = self.eat(b'?')?;
        self.unary(Tag::Repeat { min, max, lazy }, atom)
    }
}

impl Parser<'_, '_, '_> {
    fn fixed_hex(&mut self, length: usize) -> Result<u32, Error> {
        let mut value = 0;
        for _ in 0..length {
            let next = self.peek().and_then(hex).ok_or(Error::Pattern)?;
            self.consume()?;
            value = (value << 4) | next;
        }
        Ok(value)
    }

    // req: REFSCOPE-ESCAPE-1, REFSCOPE-DECIMAL-1
    fn unicode_escape(&mut self) -> Result<u32, Error> {
        if self.mode == Mode::Unicode && self.eat(b'{')? {
            let start = self.cursor.index;
            let mut value = 0;
            while let Some(digit) = self.peek().and_then(hex) {
                self.consume()?;
                value = ((value << 4) | digit).min(0x11_0000);
            }
            if start == self.cursor.index || value > 0x10_ffff {
                return Err(Error::Pattern);
            }
            self.require(b'}')?;
            return Ok(value);
        }
        let value = self.fixed_hex(4)?;
        if self.mode == Mode::Unicode && lead(value) {
            let index = self.cursor.index;
            if let Some([slash, marker, a, b, c, d]) = self.points.get(index..index + 6)
                && *slash == u32::from(b'\\')
                && *marker == u32::from(b'u')
                && let (Some(a), Some(b), Some(c), Some(d)) = (hex(*a), hex(*b), hex(*c), hex(*d))
            {
                let low = a << 12 | b << 8 | c << 4 | d;
                if trail(low) {
                    for _ in 0..6 {
                        self.consume()?;
                    }
                    return Ok(pair(value, low));
                }
            }
        }
        Ok(value)
    }

    // req: REFSCOPE-TOKEN-1
    fn property_run(&mut self) -> Result<(std::ops::Range<usize>, bool), Error> {
        let start = self.cursor.unit;
        let mut has_digit = false;
        while let Some(ch) = self
            .marker()
            .filter(|ch| ch.is_ascii_alphanumeric() || *ch == b'_')
        {
            self.consume()?;
            has_digit |= ch.is_ascii_digit();
        }
        if start == self.cursor.unit {
            return Err(Error::Pattern);
        }
        Ok((start..self.cursor.unit, has_digit))
    }

    // req: REFSCOPE-TOKEN-1, REFSCOPE-OPERAND-1, REFSCOPE-ALIAS-WORK-1
    fn property(&mut self, negate: bool) -> Result<Atom, Error> {
        self.require(b'{')?;
        let (first, has_digit) = self.property_run()?;
        let second = if self.marker() == Some(b'=') {
            if has_digit {
                return Err(Error::Pattern);
            }
            self.consume()?;
            Some(self.property_run()?.0)
        } else {
            None
        };
        self.require(b'}')?;
        self.meter.charge(Event::ResolveProperty)?;
        let property = match second {
            Some(value) => resolve_pair(&self.body[first], &self.body[value]),
            None => resolve_lone(&self.body[first]),
        }
        .ok_or(Error::Pattern)?;
        Ok(Atom::Set(ClassMember::Property { property, negate }))
    }

    // req: REFSCOPE-ESCAPE-1, REFSCOPE-CLASS-1, REFSCOPE-REFERENCE-1, REFSCOPE-UNCHECKED-1
    fn escape(&mut self, in_class: bool) -> Result<Atom, Error> {
        self.consume()?;
        let cp = self.peek().ok_or(Error::Pattern)?;
        let marker = ascii(cp);
        let control = match marker {
            Some(b'f') => Some(0x0c),
            Some(b'n') => Some(0x0a),
            Some(b'r') => Some(0x0d),
            Some(b't') => Some(0x09),
            Some(b'v') => Some(0x0b),
            Some(b'b') if in_class => Some(0x08),
            _ => None,
        };
        if let Some(value) = control {
            self.consume()?;
            return Ok(Atom::Character(value));
        }
        match marker {
            Some(b'b' | b'B') if !in_class => {
                self.consume()?;
                return Ok(Atom::Assertion(Tag::WordBoundary {
                    negate: marker == Some(b'B'),
                }));
            }
            Some(b'B') => return Err(Error::Pattern),
            Some(b'0') => {
                self.consume()?;
                if self.peek().and_then(digit).is_some() {
                    return Err(Error::Pattern);
                }
                return Ok(Atom::Character(0));
            }
            Some(b'1'..=b'9') => {
                if in_class {
                    return Err(Error::Pattern);
                }
                return Ok(Atom::Reference(self.decimal(SOURCE_LIMIT as u32 + 1)?));
            }
            Some(b'k') if !in_class => {
                self.consume()?;
                self.require(b'<')?;
                return Err(Error::Unchecked(Unchecked::NamedReference));
            }
            Some(b'c') => {
                self.consume()?;
                let ch = self
                    .marker()
                    .filter(u8::is_ascii_alphabetic)
                    .ok_or(Error::Pattern)?;
                self.consume()?;
                return Ok(Atom::Character(u32::from(ch % 32)));
            }
            Some(b'x') => {
                self.consume()?;
                return Ok(Atom::Character(self.fixed_hex(2)?));
            }
            Some(b'u') => {
                self.consume()?;
                return Ok(Atom::Character(self.unicode_escape()?));
            }
            Some(b'p' | b'P') if self.mode == Mode::Unicode => {
                self.consume()?;
                return self.property(marker == Some(b'P'));
            }
            Some(b'd' | b'D' | b'w' | b'W' | b's' | b'S') => {
                let ch = self.consume()? as u8;
                let set = match ch.to_ascii_lowercase() {
                    b'd' => Set::Digit,
                    b'w' => Set::Word,
                    _ => Set::Space,
                };
                let member = if ch.is_ascii_uppercase() {
                    ClassMember::NotSet(set)
                } else {
                    ClassMember::Set(set)
                };
                return Ok(Atom::Set(member));
            }
            _ => {}
        }

        let identity = match self.mode {
            Mode::Unit => !self.ids.id_continue(cp),
            Mode::Unicode => {
                syntax(cp) || marker == Some(b'/') || (in_class && marker == Some(b'-'))
            }
        };
        if !identity {
            return Err(Error::Pattern);
        }
        self.consume()?;
        Ok(Atom::Character(cp))
    }

    fn bracket_atom(&mut self) -> Result<ClassMember, Error> {
        if self.marker() == Some(b'\\') {
            return match self.escape(true)? {
                Atom::Character(cp) => Ok(ClassMember::Range(cp, cp)),
                Atom::Set(member) => Ok(member),
                _ => Err(Error::Pattern),
            };
        }
        let cp = self.consume()?;
        Ok(ClassMember::Range(cp, cp))
    }

    fn class_node(&mut self, negate: bool, values: Vec<ClassMember>) -> Result<usize, Error> {
        let members = self.classes.len();
        push(&mut self.classes, values, SOURCE_LIMIT)?;
        self.leaf(Tag::Class { negate, members })
    }

    // req: REFSCOPE-CLASS-1, REFSCOPE-OPERAND-1
    fn bracket(&mut self) -> Result<usize, Error> {
        self.consume()?;
        let negate = self.eat(b'^')?;
        let mut members = Vec::new();
        let mut first = true;
        while !self.eat(b']')? {
            let raw_dash = self.marker() == Some(b'-');
            let start = self.bracket_atom()?;
            let range = (first || !raw_dash)
                && self.marker() == Some(b'-')
                && self
                    .points
                    .get(self.cursor.index + 1)
                    .is_some_and(|&cp| cp != u32::from(b']'));
            let member = if range {
                self.consume()?;
                let end = self.bracket_atom()?;
                match (start, end) {
                    (ClassMember::Range(lo, _), ClassMember::Range(hi, _)) if lo <= hi => {
                        ClassMember::Range(lo, hi)
                    }
                    _ => return Err(Error::Pattern),
                }
            } else {
                start
            };
            push(&mut members, member, SOURCE_LIMIT)?;
            first = range;
        }
        self.class_node(negate, members)
    }

    // req: REFSCOPE-CONTROL-1, REFSCOPE-OPENER-1, REFSCOPE-CURSOR-1, REFSCOPE-UNCHECKED-1, REFSCOPE-REFERENCE-1
    fn open_group(&mut self) -> Result<(), Error> {
        let offset = self.cursor.unit;
        self.consume()?;
        let group = if self.eat(b'?')? {
            let start = self.cursor.index;
            let prefix = parse_prefix(&self.points[start..], || {
                self.cursor.consume(&self.points, self.meter).map(|_| ())
            })
            .map_err(|err| match err {
                PrefixError::Pattern => Error::Pattern,
                PrefixError::Charge(err) => err,
            })?;
            if let Some(prefix) = prefix {
                debug_assert_eq!(self.cursor.index, start + prefix.body_start);
                Group::Scope(prefix.modifiers)
            } else {
                match self.marker() {
                    Some(b':') => {
                        self.consume()?;
                        Group::Plain
                    }
                    Some(b'=' | b'!') => {
                        let negate = self.consume()? == u32::from(b'!');
                        Group::Ahead(negate)
                    }
                    Some(b'<') => {
                        self.consume()?;
                        if !matches!(self.marker(), Some(b'=' | b'!')) {
                            return Err(Error::Unchecked(Unchecked::NamedCapture));
                        }
                        self.consume()?;
                        self.defer(offset, Feature::Lookaround);
                        Group::Behind
                    }
                    _ => return Err(Error::Pattern),
                }
            }
        } else {
            Group::Capture
        };
        // req: REFSCOPE-LIMIT-1
        if self.frames.len() > GROUP_LIMIT {
            return Err(Error::Resource(Resource::Depth));
        }
        if matches!(group, Group::Capture) {
            self.captures += 1;
        }
        push(&mut self.frames, Frame::new(group), GROUP_LIMIT + 1)
    }

    // req: REFSCOPE-REFERENCE-1, REFSCOPE-OPERAND-1
    fn escaped_node(&mut self) -> Result<(usize, bool), Error> {
        let (index, assertion) = match self.escape(false)? {
            Atom::Character(cp) => (self.leaf(Tag::Literal(cp))?, false),
            Atom::Assertion(tag) => (self.leaf(tag)?, true),
            Atom::Reference(digits) => {
                let node = self.leaf(Tag::Backreference { slot: 0 })?;
                push(
                    &mut self.references,
                    Reference { digits, node },
                    SOURCE_LIMIT,
                )?;
                (node, false)
            }
            Atom::Set(member) => {
                let mut members = Vec::new();
                push(&mut members, member, 1)?;
                (self.class_node(false, members)?, false)
            }
        };
        Ok((index, assertion))
    }

    // Fold each immediate list left to right while its frame is active.
    // A stripped child is added as one item, irrespective of its root tag.
    // req: REFSCOPE-NORMAL-1
    fn append(&mut self, atom: usize) -> Result<(), Error> {
        let first = self.frames.last().unwrap().terms;
        let root = match first {
            Some(first) => self.node(Tag::Seq, Children::Two(first, atom))?,
            None => atom,
        };
        self.frames.last_mut().unwrap().terms = Some(root);
        Ok(())
    }

    fn alternative(&mut self) -> Result<usize, Error> {
        let frame = self.frames.last_mut().unwrap();
        let next = frame.terms.take().unwrap_or(EMPTY);
        match frame.alternatives {
            Some(first) => self.node(Tag::Alt, Children::Two(first, next)),
            None => Ok(next),
        }
    }

    // req: REFSCOPE-CONTROL-1, REFSCOPE-NORMAL-1
    fn close_group(&mut self) -> Result<(), Error> {
        self.consume()?;
        let child = self.alternative()?;
        let frame = self.frames.pop().unwrap();
        let (node, assertion) = match frame.group {
            Group::Capture => (self.unary(Tag::Capture, child)?, false),
            Group::Plain => (child, false),
            Group::Ahead(negate) => (self.unary(Tag::LookAhead { negate }, child)?, true),
            Group::Behind => (child, true),
            Group::Scope(modifiers) => (self.unary(Tag::Scope(modifiers), child)?, false),
            Group::Outer => unreachable!("outer frame is never closed as a group"),
        };
        let atom = self.quantify(node, assertion)?;
        self.append(atom)
    }

    // req: REFSCOPE-PATTERN-1, REFSCOPE-WORK-1, REFSCOPE-LIMIT-1
    fn grammar(&mut self) -> Result<usize, Error> {
        // Empty input has no Decode or Consume action, and needs no frame.
        if self.points.is_empty() {
            return Ok(EMPTY);
        }
        push(&mut self.frames, Frame::new(Group::Outer), GROUP_LIMIT + 1)?;
        while self.peek().is_some() {
            let (atom, assertion) = match self.marker() {
                Some(b'(') => {
                    self.open_group()?;
                    continue;
                }
                Some(b')') if self.frames.len() > 1 => {
                    self.close_group()?;
                    continue;
                }
                Some(b'|') => {
                    self.consume()?;
                    let prior = self.alternative()?;
                    self.frames.last_mut().unwrap().alternatives = Some(prior);
                    continue;
                }
                Some(b'[') => (self.bracket()?, false),
                Some(b'\\') => self.escaped_node()?,
                Some(b'.') => {
                    self.consume()?;
                    (self.leaf(Tag::Dot)?, false)
                }
                Some(b'^') => {
                    self.consume()?;
                    (self.leaf(Tag::Begin)?, true)
                }
                Some(b'$') => {
                    self.consume()?;
                    (self.leaf(Tag::End)?, true)
                }
                _ => {
                    if self.peek().is_some_and(syntax) {
                        return Err(Error::Pattern);
                    }
                    let cp = self.consume()?;
                    (self.leaf(Tag::Literal(cp))?, false)
                }
            };
            let atom = self.quantify(atom, assertion)?;
            self.append(atom)?;
        }
        if self.frames.len() != 1 {
            return Err(Error::Pattern);
        }
        self.alternative()
    }

    // req: REFSCOPE-REFERENCE-1, REFSCOPE-DECIMAL-1, REFSCOPE-NORMAL-1
    fn check_references(&mut self) -> Result<(), Error> {
        // Seven digits suffice for any capture count under the source quota.
        let mut digits = [0; 7];
        let mut start = digits.len();
        let mut value = self.captures;
        while value != 0 {
            start -= 1;
            digits[start] = u32::from(b'0') + value % 10;
            value /= 10;
        }
        for reference in &self.references {
            self.meter.charge(Event::CheckReference)?;
            let number = reference.digits;
            let order = Self::compare(
                &self.points[number.start..number.end],
                &digits[start..],
                self.meter,
            )?;
            if order == Ordering::Greater {
                return Err(Error::Pattern);
            }
            self.arena[reference.node].tag = Tag::Backreference {
                slot: number.value - 1,
            };
        }
        Ok(())
    }

    // req: REFSCOPE-NORMAL-1, REFSCOPE-WORK-1, REFSCOPE-LIMIT-1
    fn emit(self, root: usize, flags: u8, options: Options) -> Result<Admitted, Error> {
        let mut result = Admitted {
            flags,
            options,
            capture_count: self.captures,
            terms: Vec::new(),
            classes: Vec::new(),
        };
        let mut captures = 0;
        // Each already visited binary term can leave at most one additional
        // pending node. An over-limit visit returns before pushing children.
        let mut pending = [EMPTY; PROGRAM_LIMIT + 1];
        pending[0] = root;
        let mut depth = 1;
        while depth != 0 {
            self.meter.charge(Event::Emit)?;
            if result.terms.len() == PROGRAM_LIMIT {
                return Err(Error::Resource(Resource::Program));
            }
            depth -= 1;
            let index = pending[depth];
            let (tag, children) = if index == EMPTY {
                (Tag::Empty, Children::None)
            } else {
                let node = self.arena[index];
                (node.tag, node.children)
            };
            if matches!(tag, Tag::Capture) {
                captures += 1;
                if captures > CAPTURE_LIMIT {
                    return Err(Error::Resource(Resource::Program));
                }
            }
            if let Tag::Class { negate, members } = tag {
                let values = &self.classes[members];
                let members = result.classes.len();
                push(
                    &mut result.terms,
                    Tag::Class { negate, members },
                    PROGRAM_LIMIT,
                )?;
                push(&mut result.classes, Vec::new(), PROGRAM_LIMIT)?;
                let emitted = &mut result.classes[members];
                for index in 0..values.len() {
                    self.meter.charge(Event::Emit)?;
                    if index == PROGRAM_LIMIT {
                        return Err(Error::Resource(Resource::Program));
                    }
                    push(emitted, values[index], PROGRAM_LIMIT)?;
                }
            } else {
                push(&mut result.terms, tag, PROGRAM_LIMIT)?;
            }
            match children {
                Children::None => {}
                Children::One(child) => {
                    pending[depth] = child;
                    depth += 1;
                }
                Children::Two(left, right) => {
                    pending[depth] = right;
                    pending[depth + 1] = left;
                    depth += 2;
                }
            }
        }
        Ok(result)
    }
}

// req: REFSCOPE-FLAGS-1, REFSCOPE-PATTERN-1, REFSCOPE-NORMAL-1, REFSCOPE-LIMIT-1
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
    let mut points = Vec::new();
    let mut unit = 0;
    while let Some((point, width)) = raw_point(body, unit, options.mode) {
        meter.charge(Event::Decode)?;
        push(&mut points, point, body.len())?;
        unit += width;
    }
    let mut parser = Parser {
        body,
        points,
        cursor: Cursor::default(),
        ids,
        meter,
        mode: options.mode,
        frames: Vec::new(),
        arena: Vec::new(),
        classes: Vec::new(),
        captures: 0,
        references: Vec::new(),
        deferred: None,
    };
    let root = parser.grammar()?;
    parser.check_references()?;
    if let Some((_, feature)) = parser.deferred {
        return Err(Error::Deferred(feature));
    }
    parser.emit(root, flags, options)
}
