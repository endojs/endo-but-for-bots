#![forbid(unsafe_code)]

use std::mem;

pub use pigiron_regexp_matcher_properties_v3::{
    Canonicalize16, ClassMember, Error, Event, Feature, Member, Mode, Options, PropertyId,
    Resource, Set, Span,
};
pub use pigiron_regexp_modifier_prefix::Modifiers;
use pigiron_regexp_modifier_prefix::ScopedFlags;
use pigiron_regexp_property_data::contains;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Term<'a> {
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
        members: &'a [ClassMember],
    },
    Begin,
    End,
    WordBoundary {
        negate: bool,
    },
    Deferred(Feature),
    LookAhead {
        negate: bool,
    },
    Backreference {
        slot: u32,
    },
    Scope(Modifiers),
}

// req: REMSCOPE-LIMIT-1
const MAX_TERMS: usize = 1024;
const MAX_MEMBERS: usize = 1024;
const MAX_CAPTURES: usize = 64;
const MAX_UNITS: usize = 1_048_576;
const MAX_REPEAT_BOUND: u32 = 65_535;

// req: REMSCOPE-SCRATCH-1
const MAX_CHOICES: usize = 4096;
const MAX_ACTIONS: usize = 2049;
const MAX_FRAMES: usize = 1024;

type Captures = [Option<Span>; MAX_CAPTURES];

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

    // req: REMSCOPE-WORK-1
    fn debit(&mut self, event: Event) -> Result<(), Error> {
        if self.remaining == 0 {
            return Err(Error::Resource(Resource::Fuel));
        }
        let index = usize::try_from(self.spent()).ok();
        self.remaining -= 1;
        if let Some(entry) = index.and_then(|index| self.trace.as_deref_mut()?.get_mut(index)) {
            *entry = event;
        }
        Ok(())
    }
}

// req: REMSCOPE-STORAGE-1, REMSCOPE-TERMINATE-1
fn reserve<T>(buffer: &mut Vec<T>, additional: usize) -> Result<(), Error> {
    buffer
        .try_reserve(additional)
        .map_err(|_| Error::Resource(Resource::Allocation))
}

pub struct Input {
    entries: Vec<Character>,
    source_len: u32,
    mode: Mode,
}

struct Character {
    value: u32,
    offset: u32,
}

impl Input {
    pub fn len(&self) -> u32 {
        self.entries.len() as u32
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn unit_offset(&self, boundary: u32) -> Option<u32> {
        if boundary == self.len() {
            Some(self.source_len)
        } else {
            self.entries
                .get(boundary as usize)
                .map(|entry| entry.offset)
        }
    }

    fn value(&self, position: u32) -> Option<u32> {
        self.entries.get(position as usize).map(|entry| entry.value)
    }
}

// req: REMSCOPE-UTF16-1, REMSCOPE-LIMIT-1, REMSCOPE-STORAGE-1
pub fn prepare(units: &[u16], mode: Mode, meter: &mut Meter<'_>) -> Result<Input, Error> {
    if units.len() > MAX_UNITS {
        return Err(Error::Resource(Resource::Input));
    }

    let mut entries = Vec::new();
    let mut offset = 0;
    while offset < units.len() {
        meter.debit(Event::Decode)?;
        let high = u32::from(units[offset]);
        let mut value = high;
        let mut width = 1;
        if mode == Mode::Unicode && (0xd800..=0xdbff).contains(&high) {
            if let Some(low @ 0xdc00..=0xdfff) = units.get(offset + 1).copied() {
                value = 0x10000 + ((high - 0xd800) << 10) + (u32::from(low) - 0xdc00);
                width = 2;
            }
        }
        reserve(&mut entries, 1)?;
        entries.push(Character {
            value,
            offset: offset as u32,
        });
        offset += width;
    }

    Ok(Input {
        entries,
        source_len: units.len() as u32,
        mode,
    })
}

#[derive(Debug)]
pub struct Matched {
    span: Span,
    captures: Captures,
    count: usize,
}

impl Matched {
    pub fn span(&self) -> Span {
        self.span
    }

    pub fn captures(&self) -> &[Option<Span>] {
        &self.captures[..self.count]
    }
}

pub struct Program {
    nodes: Vec<Node>,
    mode: Mode,
    captures: usize,
}

struct Node {
    op: Op,
    flags: ScopedFlags,
    end: usize,
    capture_end: usize,
}

enum Op {
    Empty,
    Seq,
    Alt,
    Capture(usize),
    Repeat {
        min: u32,
        max: Option<u32>,
        lazy: bool,
        first_capture: usize,
    },
    Literal(u32),
    Dot,
    Class {
        negate: bool,
        members: Vec<ClassMember>,
    },
    Begin,
    End,
    WordBoundary(bool),
    LookAhead(bool),
    Backreference(usize),
    Scope,
}

fn arity(term: Term<'_>) -> u8 {
    match term {
        Term::Seq | Term::Alt => 2,
        Term::Capture | Term::Repeat { .. } | Term::LookAhead { .. } | Term::Scope(_) => 1,
        _ => 0,
    }
}

// req: REMSCOPE-PARSE-1, REMSCOPE-LIMIT-1, REMSCOPE-TERMINATE-1
fn validate(terms: &[Term<'_>], mode: Mode, meter: &mut Meter<'_>) -> Result<usize, Error> {
    if terms.len() > MAX_TERMS {
        return Err(Error::Resource(Resource::Program));
    }
    if terms.is_empty() {
        return Err(Error::InvalidProgram);
    }

    let limit = if mode == Mode::Unit { 0xffff } else { 0x10ffff };
    let mut slots = 1;
    let mut captures = 0;
    let mut deferred = None;
    let mut references = [0; MAX_TERMS];
    let mut reference_count = 0;
    for term in terms {
        meter.debit(Event::ValidateTerm)?;
        if slots == 0 {
            return Err(Error::InvalidProgram);
        }
        slots = slots - 1 + usize::from(arity(*term));
        match *term {
            Term::Capture => {
                captures += 1;
                if captures > MAX_CAPTURES {
                    return Err(Error::Resource(Resource::Program));
                }
            }
            Term::Literal(value) if value > limit => return Err(Error::InvalidProgram),
            Term::Repeat { min, max, .. } => {
                if max.is_some_and(|max| min > max) {
                    return Err(Error::InvalidProgram);
                }
                if max.unwrap_or(min) > MAX_REPEAT_BOUND {
                    deferred.get_or_insert(Feature::RepeatBound);
                }
            }
            Term::Class { members, .. } => {
                if members.len() > MAX_MEMBERS {
                    return Err(Error::Resource(Resource::Program));
                }
                for member in members {
                    meter.debit(Event::ValidateMember)?;
                    match member {
                        ClassMember::Range(first, last) if first > last || *last > limit => {
                            return Err(Error::InvalidProgram);
                        }
                        ClassMember::Property { .. } if mode == Mode::Unit => {
                            return Err(Error::InvalidProgram);
                        }
                        _ => {}
                    }
                }
            }
            Term::Backreference { slot } => {
                references[reference_count] = slot;
                reference_count += 1;
            }
            Term::Deferred(feature) => {
                deferred.get_or_insert(feature);
            }
            _ => {}
        }
    }
    if slots != 0 {
        return Err(Error::InvalidProgram);
    }
    for &slot in &references[..reference_count] {
        meter.debit(Event::ValidateReference)?;
        if slot >= captures as u32 {
            return Err(Error::InvalidProgram);
        }
    }
    if let Some(feature) = deferred {
        return Err(Error::Deferred(feature));
    }
    Ok(captures)
}

struct Parent {
    index: usize,
    remaining: u8,
    child_flags: ScopedFlags,
}

// req: REMSCOPE-BUILD-1, REMSCOPE-SCOPE-1, REMSCOPE-PROPERTY-1, REMSCOPE-STORAGE-1
pub fn compile(
    terms: &[Term<'_>],
    options: Options,
    meter: &mut Meter<'_>,
) -> Result<Program, Error> {
    let captures = validate(terms, options.mode, meter)?;
    let root_flags = ScopedFlags {
        i: options.i,
        m: options.m,
        s: options.s,
    };
    let mut nodes: Vec<Node> = Vec::new();
    let mut parents: Vec<Parent> = Vec::new();
    let mut next_capture = 0;
    for (index, term) in terms.iter().enumerate() {
        meter.debit(Event::BuildTerm)?;
        let term = *term;
        let flags = match parents.last_mut() {
            Some(parent) => {
                parent.remaining -= 1;
                parent.child_flags
            }
            None => root_flags,
        };
        let child_flags = match term {
            Term::Scope(modifiers) => modifiers.apply(flags),
            _ => flags,
        };
        reserve(&mut nodes, 1)?;
        let op = match term {
            Term::Empty => Op::Empty,
            Term::Seq => Op::Seq,
            Term::Alt => Op::Alt,
            Term::Capture => {
                let slot = next_capture;
                next_capture += 1;
                Op::Capture(slot)
            }
            Term::Repeat { min, max, lazy } => Op::Repeat {
                min,
                max,
                lazy,
                first_capture: next_capture,
            },
            Term::Literal(value) => Op::Literal(value),
            Term::Dot => Op::Dot,
            Term::Class { negate, members } => {
                let mut owned = Vec::new();
                for member in members {
                    meter.debit(Event::BuildMember)?;
                    reserve(&mut owned, 1)?;
                    owned.push(*member);
                }
                Op::Class {
                    negate,
                    members: owned,
                }
            }
            Term::Begin => Op::Begin,
            Term::End => Op::End,
            Term::WordBoundary { negate } => Op::WordBoundary(negate),
            Term::LookAhead { negate } => Op::LookAhead(negate),
            Term::Backreference { slot } => Op::Backreference(slot as usize),
            Term::Scope(_) => Op::Scope,
            Term::Deferred(_) => unreachable!("deferred terms fail validation"),
        };
        let end = index + 1;
        nodes.push(Node {
            op,
            flags,
            end,
            capture_end: next_capture,
        });

        let remaining = arity(term);
        if remaining != 0 {
            reserve(&mut parents, 1)?;
            parents.push(Parent {
                index,
                remaining,
                child_flags,
            });
        } else {
            // Close each ancestor whose final child ended at this leaf.
            while parents.last().is_some_and(|parent| parent.remaining == 0) {
                let parent = &mut nodes[parents.pop().expect("parent remains").index];
                parent.end = end;
                parent.capture_end = next_capture;
            }
        }
    }
    Ok(Program {
        nodes,
        mode: options.mode,
        captures,
    })
}

#[derive(Clone, Copy)]
enum Action {
    Right(usize),
    Save {
        slot: usize,
        start: u32,
    },
    Progress {
        index: usize,
        completed: u32,
        start: u32,
    },
}

#[derive(Clone, Copy)]
enum Control {
    Visit(usize),
    Continue,
    Fail,
    Decide { index: usize, completed: u32 },
    Enter { index: usize, completed: u32 },
}

struct Path {
    cursor: u32,
    captures: Captures,
    actions: Vec<Action>,
}

struct Choice {
    path: Path,
    next: Control,
}

// Parent frames are carried separately from choices. Every choice made inside
// a frame is consumed or discarded before that frame can be removed.
struct Frame {
    parent: Path,
    barrier: usize,
    negate: bool,
}

struct Runner<'p, 'm, 'trace> {
    program: &'p Program,
    input: &'p Input,
    case: &'p dyn Canonicalize16,
    meter: &'m mut Meter<'trace>,
    path: Path,
    choices: Vec<Choice>,
    frames: Vec<Frame>,
    suspended_actions: usize,
}

impl Runner<'_, '_, '_> {
    // req: REMSCOPE-SCRATCH-1, REMSCOPE-STORAGE-1
    fn push_action(&mut self, action: Action) -> Result<(), Error> {
        if self.suspended_actions + self.path.actions.len() == MAX_ACTIONS {
            return Err(Error::Resource(Resource::Scratch));
        }
        reserve(&mut self.path.actions, 1)?;
        self.path.actions.push(action);
        Ok(())
    }

    // req: REMSCOPE-ORDER-1, REMSCOPE-SCRATCH-1, REMSCOPE-STORAGE-1
    fn fork(&mut self, next: Control) -> Result<(), Error> {
        self.meter.debit(Event::Fork)?;
        if self.choices.len() == MAX_CHOICES {
            return Err(Error::Resource(Resource::Scratch));
        }
        reserve(&mut self.choices, 1)?;
        let mut actions = Vec::new();
        actions
            .try_reserve_exact(self.path.actions.len())
            .map_err(|_| Error::Resource(Resource::Allocation))?;
        actions.extend_from_slice(&self.path.actions);
        let path = Path {
            actions,
            ..self.path
        };
        self.choices.push(Choice { path, next });
        Ok(())
    }

    // req: REMSCOPE-ASSERTION-1, REMSCOPE-SCRATCH-1, REMSCOPE-STORAGE-1
    fn look_enter(&mut self, negate: bool) -> Result<(), Error> {
        self.meter.debit(Event::LookEnter)?;
        if self.frames.len() == MAX_FRAMES {
            return Err(Error::Resource(Resource::Scratch));
        }
        reserve(&mut self.frames, 1)?;
        self.suspended_actions += self.path.actions.len();
        let parent = Path {
            actions: mem::take(&mut self.path.actions),
            ..self.path
        };
        self.frames.push(Frame {
            parent,
            barrier: self.choices.len(),
            negate,
        });
        Ok(())
    }

    // req: REMSCOPE-ORDER-1, REMSCOPE-ASSERTION-1
    fn barrier(&self) -> usize {
        self.frames.last().map_or(0, |frame| frame.barrier)
    }

    // req: REMSCOPE-ASSERTION-1, REMSCOPE-TERMINATE-1
    fn look_resolve(&mut self, passed: bool) -> Result<Control, Error> {
        if passed {
            let barrier = self.barrier();
            while self.choices.len() > barrier {
                self.meter.debit(Event::LookDiscard)?;
                self.choices.pop();
            }
            self.meter.debit(Event::LookPass)?;
        } else {
            self.meter.debit(Event::LookFail)?;
        }

        let Frame { parent, negate, .. } = self.frames.pop().expect("active assertion");
        self.suspended_actions -= parent.actions.len();
        let child_captures = self.path.captures;
        self.path = parent;
        if passed && !negate {
            self.path.captures = child_captures;
        }
        Ok(if passed != negate {
            Control::Continue
        } else {
            Control::Fail
        })
    }

    // req: REMSCOPE-ORDER-1, REMSCOPE-STORAGE-1, REMSCOPE-TERMINATE-1
    fn run(&mut self, start: u32) -> Result<Option<Matched>, Error> {
        let mut next = Control::Visit(0);
        loop {
            next = match next {
                Control::Visit(index) => self.visit(index)?,
                Control::Decide { index, completed } => self.decide(index, completed)?,
                Control::Enter { index, completed } => self.enter(index, completed)?,
                Control::Continue => match self.path.actions.pop() {
                    Some(action) => self.continue_with(action)?,
                    None if !self.frames.is_empty() => self.look_resolve(true)?,
                    None => {
                        self.meter.debit(Event::Accept)?;
                        let mut captures = [None; MAX_CAPTURES];
                        for (slot, emitted) in
                            captures[..self.program.captures].iter_mut().enumerate()
                        {
                            self.meter.debit(Event::Emit)?;
                            *emitted = self.path.captures[slot];
                        }
                        return Ok(Some(Matched {
                            span: Span {
                                start,
                                end: self.path.cursor,
                            },
                            captures,
                            count: self.program.captures,
                        }));
                    }
                },
                Control::Fail => {
                    if self.choices.len() > self.barrier() {
                        self.meter.debit(Event::Resume)?;
                        let Choice { path, next } = self.choices.pop().expect("local choice");
                        self.path = path;
                        next
                    } else if self.frames.is_empty() {
                        return Ok(None);
                    } else {
                        self.look_resolve(false)?
                    }
                }
            };
        }
    }

    // req: REMSCOPE-CAPTURE-1, REMSCOPE-REPEAT-1, REMSCOPE-LIMIT-1
    fn continue_with(&mut self, action: Action) -> Result<Control, Error> {
        Ok(match action {
            Action::Right(index) => Control::Visit(index),
            Action::Save { slot, start } => {
                self.meter.debit(Event::Save)?;
                self.path.captures[slot] = Some(Span {
                    start,
                    end: self.path.cursor,
                });
                Control::Continue
            }
            Action::Progress {
                index,
                completed,
                start,
            } => {
                self.meter.debit(Event::Progress)?;
                let (min, max) = self.repeat_bounds(index);
                if start == self.path.cursor && completed >= min {
                    Control::Fail
                } else {
                    let completed = if max.is_some() || completed < min {
                        completed + 1
                    } else {
                        completed
                    };
                    Control::Decide { index, completed }
                }
            }
        })
    }

    fn repeat_bounds(&self, index: usize) -> (u32, Option<u32>) {
        match self.program.nodes[index].op {
            Op::Repeat { min, max, .. } => (min, max),
            _ => unreachable!("repeat action targets Repeat"),
        }
    }

    // req: REMSCOPE-REPEAT-1
    fn decide(&mut self, index: usize, completed: u32) -> Result<Control, Error> {
        self.meter.debit(Event::Repeat)?;
        let node = &self.program.nodes[index];
        let Op::Repeat { min, max, lazy, .. } = node.op else {
            unreachable!("repeat decision targets Repeat");
        };
        let can_exit = completed >= min;
        let can_enter = max.is_none_or(|max| completed < max);
        let enter = Control::Enter { index, completed };
        Ok(match (can_enter, can_exit) {
            (true, true) if lazy => {
                self.fork(enter)?;
                Control::Continue
            }
            (true, true) => {
                self.fork(Control::Continue)?;
                enter
            }
            (true, false) => enter,
            (false, true) => Control::Continue,
            (false, false) => unreachable!("validated repeat bounds"),
        })
    }

    // req: REMSCOPE-REPEAT-1, REMSCOPE-CAPTURE-1, REMSCOPE-SCRATCH-1
    fn enter(&mut self, index: usize, completed: u32) -> Result<Control, Error> {
        self.meter.debit(Event::Enter)?;
        let node = &self.program.nodes[index];
        let Op::Repeat { first_capture, .. } = node.op else {
            unreachable!("iteration entry targets Repeat");
        };
        for slot in first_capture..node.capture_end {
            self.meter.debit(Event::Clear)?;
            self.path.captures[slot] = None;
        }
        self.push_action(Action::Progress {
            index,
            completed,
            start: self.path.cursor,
        })?;
        Ok(Control::Visit(index + 1))
    }

    // req: REMSCOPE-ORDER-1, REMSCOPE-SCOPE-2, REMSCOPE-CAPTURE-1
    fn visit(&mut self, index: usize) -> Result<Control, Error> {
        self.meter.debit(Event::Visit)?;
        let node = &self.program.nodes[index];
        let child = index + 1;
        Ok(match node.op {
            Op::Empty => Control::Continue,
            Op::Seq => {
                self.push_action(Action::Right(self.program.nodes[child].end))?;
                Control::Visit(child)
            }
            Op::Alt => {
                self.fork(Control::Visit(self.program.nodes[child].end))?;
                Control::Visit(child)
            }
            Op::Capture(slot) => {
                self.push_action(Action::Save {
                    slot,
                    start: self.path.cursor,
                })?;
                Control::Visit(child)
            }
            Op::Scope => Control::Visit(child),
            Op::Repeat { .. } => Control::Decide {
                index,
                completed: 0,
            },
            Op::LookAhead(negate) => {
                self.look_enter(negate)?;
                Control::Visit(child)
            }
            Op::Backreference(slot) => self.reference(slot, node.flags)?,
            Op::Begin | Op::End | Op::WordBoundary(_) => {
                if self.assertion(node)? {
                    Control::Continue
                } else {
                    Control::Fail
                }
            }
            Op::Literal(_) | Op::Dot | Op::Class { .. } => self.consume(node)?,
        })
    }

    // req: REMSCOPE-REFERENCE-1, REMSCOPE-CASE-1, REMSCOPE-TERMINATE-1
    fn reference(&mut self, slot: usize, flags: ScopedFlags) -> Result<Control, Error> {
        self.meter.debit(Event::RefSlot)?;
        let Some(span) = self.path.captures[slot] else {
            return Ok(Control::Continue);
        };
        let length = span.end - span.start;
        if length > self.input.len() - self.path.cursor {
            return Ok(Control::Fail);
        }
        for offset in 0..length {
            self.meter.debit(Event::RefPair)?;
            let captured = self.input.entries[(span.start + offset) as usize].value;
            let candidate = self.input.entries[(self.path.cursor + offset) as usize].value;
            if !self.equal(captured, candidate, flags) {
                return Ok(Control::Fail);
            }
        }
        self.path.cursor += length;
        Ok(Control::Continue)
    }

    // req: REMSCOPE-ATOM-1, REMSCOPE-CASE-1
    fn consume(&mut self, node: &Node) -> Result<Control, Error> {
        self.meter.debit(Event::Read)?;
        let Some(value) = self.input.value(self.path.cursor) else {
            return Ok(Control::Fail);
        };
        let matched = match &node.op {
            Op::Literal(literal) => {
                self.meter.debit(Event::Compare)?;
                self.equal(value, *literal, node.flags)
            }
            Op::Dot => node.flags.s || !line_terminator(value),
            Op::Class { negate, members } => self.class(members, value, node.flags)? != *negate,
            _ => unreachable!("consuming operation"),
        };
        if matched {
            self.path.cursor += 1;
            Ok(Control::Continue)
        } else {
            Ok(Control::Fail)
        }
    }

    // req: REMSCOPE-CASE-1
    fn equal(&self, first: u32, second: u32, flags: ScopedFlags) -> bool {
        if flags.i {
            let first = self.case.canonicalize(self.program.mode, first);
            let second = self.case.canonicalize(self.program.mode, second);
            first == second
        } else {
            first == second
        }
    }

    // req: REMSCOPE-ATOM-1, REMSCOPE-PROPERTY-1, REMSCOPE-PROPERTYWORK-1
    fn class(
        &mut self,
        members: &[ClassMember],
        value: u32,
        flags: ScopedFlags,
    ) -> Result<bool, Error> {
        for member in members {
            self.meter.debit(Event::Member)?;
            let hit = match *member {
                ClassMember::Range(first, last) => {
                    self.candidates(value, flags, |value| (first..=last).contains(&value))?
                }
                ClassMember::Property { property, negate } => {
                    self.candidates(value, flags, |value| contains(property, value) != negate)?
                }
                ClassMember::Set(set) => self.in_set(set, value, flags),
                ClassMember::NotSet(set) => !self.in_set(set, value, flags),
            };
            if hit {
                return Ok(true);
            }
        }
        Ok(false)
    }

    // req: REMSCOPE-ATOM-1, REMSCOPE-CASE-1, REMSCOPE-PROPERTYWORK-1
    fn candidates(
        &mut self,
        value: u32,
        flags: ScopedFlags,
        mut matches: impl FnMut(u32) -> bool,
    ) -> Result<bool, Error> {
        let mut candidates = [value; 4];
        let count = if flags.i {
            self.meter.debit(Event::Variants)?;
            self.case
                .variants(self.program.mode, value, &mut candidates)
        } else {
            1
        };
        for &candidate in &candidates[..count] {
            self.meter.debit(Event::Candidate)?;
            if matches(candidate) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    // req: REMSCOPE-SET-1, REMSCOPE-CASE-1
    fn in_set(&self, set: Set, value: u32, flags: ScopedFlags) -> bool {
        match set {
            Set::Digit => matches!(value, 0x30..=0x39),
            Set::Space => matches!(
                value,
                0x09..=0x0d | 0x20 | 0xa0 | 0x1680 | 0x2000..=0x200a |
                    0x2028 | 0x2029 | 0x202f | 0x205f | 0x3000 | 0xfeff
            ),
            Set::Word => {
                ascii_word(value)
                    || (flags.i
                        && self.program.mode == Mode::Unicode
                        && ascii_word(self.case.canonicalize(self.program.mode, value)))
            }
        }
    }

    // req: REMSCOPE-ASSERT-1, REMSCOPE-SET-1
    fn assertion(&mut self, node: &Node) -> Result<bool, Error> {
        let cursor = self.path.cursor;
        let flags = node.flags;
        match node.op {
            Op::Begin if cursor == 0 => Ok(true),
            Op::End if cursor == self.input.len() => Ok(true),
            Op::Begin | Op::End if !flags.m => Ok(false),
            Op::Begin | Op::End => {
                self.meter.debit(Event::Read)?;
                let index = if matches!(node.op, Op::Begin) {
                    cursor - 1
                } else {
                    cursor
                };
                Ok(self.input.value(index).is_some_and(line_terminator))
            }
            Op::WordBoundary(negate) => {
                self.meter.debit(Event::Read)?;
                let before = cursor
                    .checked_sub(1)
                    .and_then(|index| self.input.value(index))
                    .is_some_and(|value| self.in_set(Set::Word, value, flags));
                self.meter.debit(Event::Read)?;
                let after = self
                    .input
                    .value(cursor)
                    .is_some_and(|value| self.in_set(Set::Word, value, flags));
                Ok((before != after) != negate)
            }
            _ => unreachable!("simple assertion operation"),
        }
    }
}

fn ascii_word(value: u32) -> bool {
    matches!(value, 0x30..=0x39 | 0x41..=0x5a | 0x5f | 0x61..=0x7a)
}

fn line_terminator(value: u32) -> bool {
    matches!(value, 0x0a | 0x0d | 0x2028 | 0x2029)
}

// req: REMSCOPE-UTF16-1
fn validate_boundary(program: &Program, input: &Input, start: u32) -> Result<(), Error> {
    if program.mode != input.mode || start > input.len() {
        Err(Error::Boundary)
    } else {
        Ok(())
    }
}

// req: REMSCOPE-ORDER-1, REMSCOPE-UTF16-1, REMSCOPE-TERMINATE-1
pub fn attempt(
    program: &Program,
    input: &Input,
    start: u32,
    canonicalize: &dyn Canonicalize16,
    meter: &mut Meter<'_>,
) -> Result<Option<Matched>, Error> {
    validate_boundary(program, input, start)?;
    meter.debit(Event::Start)?;
    let mut captures = [None; MAX_CAPTURES];
    for capture in &mut captures[..program.captures] {
        meter.debit(Event::Init)?;
        *capture = None;
    }
    let path = Path {
        cursor: start,
        captures,
        actions: Vec::new(),
    };
    Runner {
        program,
        input,
        case: canonicalize,
        meter,
        path,
        choices: Vec::new(),
        frames: Vec::new(),
        suspended_actions: 0,
    }
    .run(start)
}

// req: REMSCOPE-ORDER-1, REMSCOPE-UTF16-1, REMSCOPE-TERMINATE-1
pub fn search(
    program: &Program,
    input: &Input,
    start: u32,
    canonicalize: &dyn Canonicalize16,
    meter: &mut Meter<'_>,
) -> Result<Option<Matched>, Error> {
    validate_boundary(program, input, start)?;
    for boundary in start..=input.len() {
        if let Some(matched) = attempt(program, input, boundary, canonicalize, meter)? {
            return Ok(Some(matched));
        }
    }
    Ok(None)
}
