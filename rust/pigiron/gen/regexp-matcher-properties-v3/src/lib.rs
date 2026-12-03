#![forbid(unsafe_code)]

pub use pigiron_regexp_matcher_lookahead_v2::{
    Canonicalize16, Error, Feature, Mode, Options, Resource, Set, Span,
};
pub use pigiron_regexp_property_data::PropertyId;
use pigiron_regexp_property_data::contains;

// req: REMPROP-PROPERTY-1
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClassMember {
    Range(u32, u32),
    Set(Set),
    NotSet(Set),
    Property { property: PropertyId, negate: bool },
}
pub use ClassMember as Member;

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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    ValidateTerm,
    ValidateMember,
    BuildTerm,
    BuildMember,
    Decode,
    Start,
    Init,
    Visit,
    Read,
    Compare,
    Member,
    Variants,
    Candidate,
    Fork,
    Resume,
    Repeat,
    Enter,
    Progress,
    Clear,
    Save,
    Accept,
    Emit,
    ValidateReference,
    LookEnter,
    LookDiscard,
    LookPass,
    LookFail,
    RefSlot,
    RefPair,
}

const TERMS: usize = 1024;
const CAPTURES: usize = 64;
const MEMBERS: usize = 1024;
const UNITS: usize = 1_048_576;
const CHOICES: usize = 4096;
const ACTIONS: usize = 2049;
const FRAMES: usize = 1024;
const REPEAT_BOUND: u32 = 65535;

pub struct Meter<'a> {
    initial: u64,
    remaining: u64,
    trace: Option<&'a mut [Event]>,
    written: usize,
}

impl<'a> Meter<'a> {
    pub fn new(fuel: u64, trace: Option<&'a mut [Event]>) -> Self {
        Self {
            initial: fuel,
            remaining: fuel,
            trace,
            written: 0,
        }
    }

    pub fn spent(&self) -> u64 {
        self.initial - self.remaining
    }

    pub fn remaining(&self) -> u64 {
        self.remaining
    }

    // req: REMPROP-WORK-1
    fn debit(&mut self, event: Event) -> Result<(), Error> {
        if self.remaining == 0 {
            return Err(Error::Resource(Resource::Fuel));
        }
        self.remaining -= 1;
        if let Some(cell) = self
            .trace
            .as_deref_mut()
            .and_then(|trace| trace.get_mut(self.written))
        {
            *cell = event;
            self.written += 1;
        }
        Ok(())
    }
}

// req: REMPROP-STORAGE-1
fn reserve<T>(items: &mut Vec<T>, additional: usize) -> Result<(), Error> {
    items
        .try_reserve_exact(additional)
        .map_err(|_| Error::Resource(Resource::Allocation))
}

#[derive(Clone, Copy)]
struct Repetition {
    min: u32,
    max: Option<u32>,
    lazy: bool,
}

enum Op {
    Empty,
    Seq,
    Alt,
    Capture(usize),
    Repeat(Repetition),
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
}

struct Node {
    op: Op,
    end: usize,
    first_capture: usize,
    end_capture: usize,
}

pub struct Program {
    nodes: Vec<Node>,
    options: Options,
    capture_count: usize,
}

fn arity(term: Term<'_>) -> usize {
    match term {
        Term::Seq | Term::Alt => 2,
        Term::Capture | Term::Repeat { .. } | Term::LookAhead { .. } => 1,
        _ => 0,
    }
}

// req: REMPROP-PARSE-1, REMPROP-LIMIT-1, REMPROP-PROPERTY-1
fn validate(terms: &[Term<'_>], mode: Mode, meter: &mut Meter<'_>) -> Result<usize, Error> {
    if terms.len() > TERMS {
        return Err(Error::Resource(Resource::Program));
    }
    let domain_end = match mode {
        Mode::Unit => 0xFFFF,
        Mode::Unicode => 0x10FFFF,
    };
    let mut pending = 1;
    let mut captures = 0;
    let mut deferred = None;
    let mut references = [0; TERMS];
    let mut reference_count = 0;
    for term in terms {
        meter.debit(Event::ValidateTerm)?;
        let term = *term;
        if pending == 0 {
            return Err(Error::InvalidProgram);
        }
        pending = pending - 1 + arity(term);
        match term {
            Term::Capture => {
                captures += 1;
                if captures > CAPTURES {
                    return Err(Error::Resource(Resource::Program));
                }
            }
            Term::Literal(ch) if ch > domain_end => return Err(Error::InvalidProgram),
            Term::Class { members, .. } => {
                if members.len() > MEMBERS {
                    return Err(Error::Resource(Resource::Program));
                }
                for member in members {
                    meter.debit(Event::ValidateMember)?;
                    match *member {
                        ClassMember::Range(low, high) if low > high || high > domain_end => {
                            return Err(Error::InvalidProgram);
                        }
                        ClassMember::Property { .. } if mode == Mode::Unit => {
                            return Err(Error::InvalidProgram);
                        }
                        _ => {}
                    }
                }
            }
            Term::Repeat { min, max, .. } => {
                if max.is_some_and(|max| min > max) {
                    return Err(Error::InvalidProgram);
                }
                if min > REPEAT_BOUND || max.is_some_and(|max| max > REPEAT_BOUND) {
                    deferred.get_or_insert(Feature::RepeatBound);
                }
            }
            Term::Deferred(feature) => {
                deferred.get_or_insert(feature);
            }
            Term::Backreference { slot } => {
                references[reference_count] = slot;
                reference_count += 1;
            }
            _ => {}
        }
    }
    if pending != 0 {
        return Err(Error::InvalidProgram);
    }
    for slot in &references[..reference_count] {
        meter.debit(Event::ValidateReference)?;
        if *slot >= captures as u32 {
            return Err(Error::InvalidProgram);
        }
    }
    if let Some(feature) = deferred {
        return Err(Error::Deferred(feature));
    }
    Ok(captures)
}

// req: REMPROP-BUILD-1
pub fn compile(
    terms: &[Term<'_>],
    options: Options,
    meter: &mut Meter<'_>,
) -> Result<Program, Error> {
    let capture_count = validate(terms, options.mode, meter)?;
    let mut nodes = Vec::<Node>::new();
    let mut captures = 0;
    let mut parents = [(0, 0); TERMS];
    let mut depth = 0;
    for (index, term) in terms.iter().enumerate() {
        meter.debit(Event::BuildTerm)?;
        let term = *term;
        if index == 0 {
            reserve(&mut nodes, terms.len())?;
        }
        let first_capture = captures;
        let op = match term {
            Term::Empty => Op::Empty,
            Term::Seq => Op::Seq,
            Term::Alt => Op::Alt,
            Term::Capture => {
                captures += 1;
                Op::Capture(first_capture)
            }
            Term::Repeat { min, max, lazy } => Op::Repeat(Repetition { min, max, lazy }),
            Term::Literal(ch) => Op::Literal(ch),
            Term::Dot => Op::Dot,
            Term::Class { negate, members } => {
                let mut owned = Vec::new();
                for (index, member) in members.iter().enumerate() {
                    meter.debit(Event::BuildMember)?;
                    if index == 0 {
                        reserve(&mut owned, members.len())?;
                    }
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
            Term::Deferred(feature) => return Err(Error::Deferred(feature)),
        };
        let end = index + 1;
        nodes.push(Node {
            op,
            end,
            first_capture,
            end_capture: captures,
        });
        let children = arity(term);
        if children != 0 {
            parents[depth] = (index, children);
            depth += 1;
            continue;
        }
        while depth != 0 {
            let (parent, remaining) = &mut parents[depth - 1];
            *remaining -= 1;
            if *remaining != 0 {
                break;
            }
            nodes[*parent].end = end;
            nodes[*parent].end_capture = captures;
            depth -= 1;
        }
    }
    Ok(Program {
        nodes,
        options,
        capture_count,
    })
}

struct Character {
    value: u32,
    offset: u32,
}

pub struct Input {
    mode: Mode,
    chars: Vec<Character>,
    units: u32,
}

impl Input {
    pub fn len(&self) -> u32 {
        self.chars.len() as u32
    }

    pub fn is_empty(&self) -> bool {
        self.chars.is_empty()
    }

    // req: REMPROP-UTF16-1
    pub fn unit_offset(&self, boundary: u32) -> Option<u32> {
        if boundary == self.len() {
            return Some(self.units);
        }
        self.chars.get(boundary as usize).map(|ch| ch.offset)
    }

    fn value(&self, index: u32) -> Option<u32> {
        self.chars.get(index as usize).map(|ch| ch.value)
    }
}

// req: REMPROP-UTF16-1, REMPROP-LIMIT-1
pub fn prepare(units: &[u16], mode: Mode, meter: &mut Meter<'_>) -> Result<Input, Error> {
    if units.len() > UNITS {
        return Err(Error::Resource(Resource::Input));
    }
    let mut chars = Vec::new();
    let mut offset = 0;
    while offset < units.len() {
        meter.debit(Event::Decode)?;
        if offset == 0 {
            reserve(&mut chars, units.len())?;
        }
        let first = u32::from(units[offset]);
        let start = offset;
        offset += 1;
        let mut value = first;
        if mode == Mode::Unicode && (0xD800..=0xDBFF).contains(&first) {
            if let Some(&second) = units.get(offset) {
                let second = u32::from(second);
                if (0xDC00..=0xDFFF).contains(&second) {
                    value = 0x10000 + ((first - 0xD800) << 10) + (second - 0xDC00);
                    offset += 1;
                }
            }
        }
        chars.push(Character {
            value,
            offset: start as u32,
        });
    }
    Ok(Input {
        mode,
        chars,
        units: units.len() as u32,
    })
}

pub struct Matched {
    span: Span,
    captures: Vec<Option<Span>>,
}

impl Matched {
    pub fn span(&self) -> Span {
        self.span
    }

    pub fn captures(&self) -> &[Option<Span>] {
        &self.captures
    }
}

type Registers = [Option<Span>; CAPTURES];

#[derive(Clone, Copy)]
enum Action {
    Right(usize),
    Save {
        slot: usize,
        start: u32,
    },
    Close {
        index: usize,
        count: u32,
        start: u32,
    },
}

#[derive(Clone, Copy)]
enum Step {
    Visit(usize),
    Decide { index: usize, count: u32 },
    Enter { index: usize, count: u32 },
    Continue,
    Fail,
}

struct Choice {
    step: Step,
    cursor: u32,
    captures: Registers,
    actions: Vec<Action>,
}

struct Frame {
    negate: bool,
    cursor: u32,
    captures: Registers,
    base: usize,
    barrier: usize,
}

struct Run<'a> {
    program: &'a Program,
    input: &'a Input,
    provider: &'a dyn Canonicalize16,
    cursor: u32,
    captures: Registers,
    actions: Vec<Action>,
    choices: Vec<Choice>,
    frames: Vec<Frame>,
}

// req: REMPROP-SCRATCH-1, REMPROP-STORAGE-1
fn reserve_slot<T>(stack: &mut Vec<T>, limit: usize) -> Result<(), Error> {
    if stack.len() == limit {
        return Err(Error::Resource(Resource::Scratch));
    }
    if stack.len() == stack.capacity() {
        let next_capacity = (stack.len() * 2).clamp(1, limit);
        reserve(stack, next_capacity - stack.len())?;
    }
    Ok(())
}

impl Run<'_> {
    fn push_action(&mut self, action: Action) -> Result<(), Error> {
        reserve_slot(&mut self.actions, ACTIONS)?;
        self.actions.push(action);
        Ok(())
    }

    fn scope(&self) -> (usize, usize) {
        self.frames
            .last()
            .map_or((0, 0), |frame| (frame.base, frame.barrier))
    }

    // req: REMPROP-ORDER-1, REMPROP-SCRATCH-1, REMPROP-STORAGE-1
    fn fork(&mut self, step: Step, meter: &mut Meter<'_>) -> Result<(), Error> {
        meter.debit(Event::Fork)?;
        reserve_slot(&mut self.choices, CHOICES)?;
        let (base, _) = self.scope();
        // A live choice only needs its scope's suffix. Its ancestor frames
        // and the actions below this base cannot change while it is live.
        let suffix = &self.actions[base..];
        let mut actions = Vec::new();
        reserve(&mut actions, suffix.len())?;
        actions.extend_from_slice(suffix);
        self.choices.push(Choice {
            step,
            cursor: self.cursor,
            captures: self.captures,
            actions,
        });
        Ok(())
    }

    // req: REMPROP-ORDER-1, REMPROP-CAPTURE-1
    fn resume(&mut self, base: usize, meter: &mut Meter<'_>) -> Result<Step, Error> {
        meter.debit(Event::Resume)?;
        let choice = self.choices.pop().expect("a local choice exists");
        self.cursor = choice.cursor;
        self.captures = choice.captures;
        self.actions.truncate(base);
        // The vector's capacity has not shrunk since it held this suffix.
        self.actions.extend_from_slice(&choice.actions);
        Ok(choice.step)
    }

    // req: REMPROP-ASSERTION-1, REMPROP-SCRATCH-1
    fn look_enter(&mut self, negate: bool, meter: &mut Meter<'_>) -> Result<(), Error> {
        meter.debit(Event::LookEnter)?;
        reserve_slot(&mut self.frames, FRAMES)?;
        self.frames.push(Frame {
            negate,
            cursor: self.cursor,
            captures: self.captures,
            base: self.actions.len(),
            barrier: self.choices.len(),
        });
        Ok(())
    }

    // req: REMPROP-ASSERTION-1, REMPROP-STORAGE-1, REMPROP-TERMINATE-1
    fn look_resolve(&mut self, passed: bool, meter: &mut Meter<'_>) -> Result<Step, Error> {
        if passed {
            let (_, barrier) = self.scope();
            while self.choices.len() > barrier {
                meter.debit(Event::LookDiscard)?;
                self.choices.pop();
            }
            meter.debit(Event::LookPass)?;
        } else {
            meter.debit(Event::LookFail)?;
        }
        let frame = self.frames.pop().expect("an assertion frame exists");
        self.cursor = frame.cursor;
        self.actions.truncate(frame.base);
        if frame.negate || !passed {
            self.captures = frame.captures;
        }
        Ok(if passed != frame.negate {
            Step::Continue
        } else {
            Step::Fail
        })
    }

    // req: REMPROP-ATOM-1, REMPROP-CASE-1
    fn equal(&self, left: u32, right: u32) -> bool {
        let options = self.program.options;
        if options.i {
            let left = self.provider.canonicalize(options.mode, left);
            let right = self.provider.canonicalize(options.mode, right);
            left == right
        } else {
            left == right
        }
    }

    // req: REMPROP-SET-1, REMPROP-CASE-1
    fn in_set(&self, set: Set, ch: u32) -> bool {
        match set {
            Set::Digit => (0x30..=0x39).contains(&ch),
            Set::Space => matches!(
                ch,
                0x09..=0x0D | 0x20 | 0xA0 | 0x1680 | 0x2000..=0x200A |
                0x2028 | 0x2029 | 0x202F | 0x205F | 0x3000 | 0xFEFF
            ),
            Set::Word => {
                let options = self.program.options;
                ascii_word(ch)
                    || (options.i
                        && options.mode == Mode::Unicode
                        && ascii_word(self.provider.canonicalize(options.mode, ch)))
            }
        }
    }

    // req: REMPROP-ATOM-1, REMPROP-CASE-1, REMPROP-PROPERTYWORK-1
    fn any_candidate(
        &self,
        ch: u32,
        meter: &mut Meter<'_>,
        mut accepts: impl FnMut(u32) -> bool,
    ) -> Result<bool, Error> {
        let options = self.program.options;
        let mut variants = [ch; 4];
        let count = if options.i {
            meter.debit(Event::Variants)?;
            self.provider.variants(options.mode, ch, &mut variants)
        } else {
            1
        };
        for &candidate in &variants[..count] {
            meter.debit(Event::Candidate)?;
            if accepts(candidate) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    // req: REMPROP-ATOM-1, REMPROP-CASE-1, REMPROP-PROPERTY-1, REMPROP-PROPERTYWORK-1
    fn in_class(
        &self,
        ch: u32,
        members: &[ClassMember],
        meter: &mut Meter<'_>,
    ) -> Result<bool, Error> {
        for member in members {
            meter.debit(Event::Member)?;
            let hit = match *member {
                ClassMember::Set(set) => self.in_set(set, ch),
                ClassMember::NotSet(set) => !self.in_set(set, ch),
                ClassMember::Range(low, high) => {
                    self.any_candidate(ch, meter, |candidate| (low..=high).contains(&candidate))?
                }
                ClassMember::Property { property, negate } => {
                    self.any_candidate(ch, meter, |candidate| {
                        contains(property, candidate) != negate
                    })?
                }
            };
            if hit {
                return Ok(true);
            }
        }
        Ok(false)
    }

    // req: REMPROP-ATOM-1
    fn consume(&mut self, op: &Op, meter: &mut Meter<'_>) -> Result<Step, Error> {
        meter.debit(Event::Read)?;
        let Some(ch) = self.input.value(self.cursor) else {
            return Ok(Step::Fail);
        };
        let accepted = match op {
            Op::Literal(pattern) => {
                meter.debit(Event::Compare)?;
                self.equal(ch, *pattern)
            }
            Op::Dot => self.program.options.s || !line_terminator(ch),
            Op::Class { negate, members } => self.in_class(ch, members, meter)? != *negate,
            _ => unreachable!("only consuming opcodes are passed to consume"),
        };
        if accepted {
            self.cursor += 1;
        }
        Ok(predicate(accepted))
    }

    // req: REMPROP-ASSERT-1
    fn line_boundary(&self, begin: bool, meter: &mut Meter<'_>) -> Result<Step, Error> {
        let at_edge = if begin {
            self.cursor == 0
        } else {
            self.cursor == self.input.len()
        };
        if at_edge {
            return Ok(Step::Continue);
        }
        if !self.program.options.m {
            return Ok(Step::Fail);
        }
        meter.debit(Event::Read)?;
        let neighbor = if begin { self.cursor - 1 } else { self.cursor };
        Ok(predicate(
            self.input.value(neighbor).is_some_and(line_terminator),
        ))
    }

    // req: REMPROP-ASSERT-1
    fn word_boundary(&self, negate: bool, meter: &mut Meter<'_>) -> Result<Step, Error> {
        meter.debit(Event::Read)?;
        let before = self
            .cursor
            .checked_sub(1)
            .and_then(|index| self.input.value(index))
            .is_some_and(|ch| self.in_set(Set::Word, ch));
        meter.debit(Event::Read)?;
        let after = self
            .input
            .value(self.cursor)
            .is_some_and(|ch| self.in_set(Set::Word, ch));
        Ok(predicate((before != after) != negate))
    }

    // req: REMPROP-REFERENCE-1, REMPROP-CASE-1
    fn backreference(&mut self, slot: usize, meter: &mut Meter<'_>) -> Result<Step, Error> {
        meter.debit(Event::RefSlot)?;
        let Some(span) = self.captures[slot] else {
            return Ok(Step::Continue);
        };
        let length = span.end - span.start;
        if length > self.input.len() - self.cursor {
            return Ok(Step::Fail);
        }
        for offset in 0..length {
            meter.debit(Event::RefPair)?;
            let captured = self.input.chars[(span.start + offset) as usize].value;
            let candidate = self.input.chars[(self.cursor + offset) as usize].value;
            if !self.equal(captured, candidate) {
                return Ok(Step::Fail);
            }
        }
        self.cursor += length;
        Ok(Step::Continue)
    }

    // req: REMPROP-ORDER-1, REMPROP-CAPTURE-1
    fn visit(&mut self, index: usize, meter: &mut Meter<'_>) -> Result<Step, Error> {
        meter.debit(Event::Visit)?;
        let child = index + 1;
        match &self.program.nodes[index].op {
            Op::Empty => Ok(Step::Continue),
            Op::Seq => {
                self.push_action(Action::Right(self.program.nodes[child].end))?;
                Ok(Step::Visit(child))
            }
            Op::Alt => {
                self.fork(Step::Visit(self.program.nodes[child].end), meter)?;
                Ok(Step::Visit(child))
            }
            Op::Capture(slot) => {
                self.push_action(Action::Save {
                    slot: *slot,
                    start: self.cursor,
                })?;
                Ok(Step::Visit(child))
            }
            Op::Repeat(_) => Ok(Step::Decide { index, count: 0 }),
            op @ (Op::Literal(_) | Op::Dot | Op::Class { .. }) => self.consume(op, meter),
            Op::Begin => self.line_boundary(true, meter),
            Op::End => self.line_boundary(false, meter),
            Op::WordBoundary(negate) => self.word_boundary(*negate, meter),
            Op::LookAhead(negate) => {
                self.look_enter(*negate, meter)?;
                Ok(Step::Visit(child))
            }
            Op::Backreference(slot) => self.backreference(*slot, meter),
        }
    }

    fn repetition(&self, index: usize) -> Repetition {
        match self.program.nodes[index].op {
            Op::Repeat(bounds) => bounds,
            _ => unreachable!("iteration actions refer to Repeat"),
        }
    }

    // req: REMPROP-REPEAT-1
    fn decide(&mut self, index: usize, count: u32, meter: &mut Meter<'_>) -> Result<Step, Error> {
        meter.debit(Event::Repeat)?;
        let bounds = self.repetition(index);
        let enter = Step::Enter { index, count };
        let exit = Step::Continue;
        if bounds.max.is_some_and(|max| count >= max) {
            return Ok(exit);
        }
        if count < bounds.min {
            return Ok(enter);
        }
        let (first, second) = if bounds.lazy {
            (exit, enter)
        } else {
            (enter, exit)
        };
        self.fork(second, meter)?;
        Ok(first)
    }

    // req: REMPROP-REPEAT-1, REMPROP-CAPTURE-1, REMPROP-SCRATCH-1
    fn enter(&mut self, index: usize, count: u32, meter: &mut Meter<'_>) -> Result<Step, Error> {
        meter.debit(Event::Enter)?;
        self.push_action(Action::Close {
            index,
            count,
            start: self.cursor,
        })?;
        let child = &self.program.nodes[index + 1];
        for slot in child.first_capture..child.end_capture {
            meter.debit(Event::Clear)?;
            self.captures[slot] = None;
        }
        Ok(Step::Visit(index + 1))
    }

    // req: REMPROP-CAPTURE-1, REMPROP-REPEAT-1, REMPROP-LIMIT-1
    fn continue_action(&mut self, action: Action, meter: &mut Meter<'_>) -> Result<Step, Error> {
        match action {
            Action::Right(index) => Ok(Step::Visit(index)),
            Action::Save { slot, start } => {
                meter.debit(Event::Save)?;
                self.captures[slot] = Some(Span {
                    start,
                    end: self.cursor,
                });
                Ok(Step::Continue)
            }
            Action::Close {
                index,
                count,
                start,
            } => {
                meter.debit(Event::Progress)?;
                let bounds = self.repetition(index);
                if start == self.cursor && count >= bounds.min {
                    return Ok(Step::Fail);
                }
                let count = if bounds.max.is_some() || count < bounds.min {
                    count + 1
                } else {
                    count
                };
                Ok(Step::Decide { index, count })
            }
        }
    }
}

fn ascii_word(ch: u32) -> bool {
    matches!(ch, 0x30..=0x39 | 0x41..=0x5A | 0x5F | 0x61..=0x7A)
}

fn line_terminator(ch: u32) -> bool {
    matches!(ch, 0x0A | 0x0D | 0x2028 | 0x2029)
}

fn predicate(accepted: bool) -> Step {
    if accepted { Step::Continue } else { Step::Fail }
}

fn validate_boundary(program: &Program, input: &Input, start: u32) -> Result<(), Error> {
    if input.mode != program.options.mode || start > input.len() {
        return Err(Error::Boundary);
    }
    Ok(())
}

pub fn attempt(
    program: &Program,
    input: &Input,
    start: u32,
    canonicalize: &dyn Canonicalize16,
    meter: &mut Meter<'_>,
) -> Result<Option<Matched>, Error> {
    validate_boundary(program, input, start)?;
    run_attempt(program, input, start, canonicalize, meter)
}

// req: REMPROP-ORDER-1, REMPROP-TERMINATE-1
fn run_attempt(
    program: &Program,
    input: &Input,
    start: u32,
    canonicalize: &dyn Canonicalize16,
    meter: &mut Meter<'_>,
) -> Result<Option<Matched>, Error> {
    meter.debit(Event::Start)?;
    let mut run = Run {
        program,
        input,
        provider: canonicalize,
        cursor: start,
        captures: [None; CAPTURES],
        actions: Vec::new(),
        choices: Vec::new(),
        frames: Vec::new(),
    };
    for slot in &mut run.captures[..program.capture_count] {
        meter.debit(Event::Init)?;
        *slot = None;
    }
    let mut step = Step::Visit(0);
    loop {
        step = match step {
            Step::Visit(index) => run.visit(index, meter)?,
            Step::Decide { index, count } => run.decide(index, count, meter)?,
            Step::Enter { index, count } => run.enter(index, count, meter)?,
            Step::Continue => {
                let (base, _) = run.scope();
                if run.actions.len() > base {
                    let action = run.actions.pop().expect("a continuation action exists");
                    run.continue_action(action, meter)?
                } else if !run.frames.is_empty() {
                    run.look_resolve(true, meter)?
                } else {
                    meter.debit(Event::Accept)?;
                    run.choices.clear();
                    let mut captures = Vec::new();
                    for index in 0..program.capture_count {
                        meter.debit(Event::Emit)?;
                        if index == 0 {
                            reserve(&mut captures, program.capture_count)?;
                        }
                        captures.push(run.captures[index]);
                    }
                    return Ok(Some(Matched {
                        span: Span {
                            start,
                            end: run.cursor,
                        },
                        captures,
                    }));
                }
            }
            Step::Fail => {
                let (base, barrier) = run.scope();
                if run.choices.len() > barrier {
                    run.resume(base, meter)?
                } else if !run.frames.is_empty() {
                    run.look_resolve(false, meter)?
                } else {
                    return Ok(None);
                }
            }
        };
    }
}

// req: REMPROP-ORDER-1, REMPROP-UTF16-1, REMPROP-TERMINATE-1
pub fn search(
    program: &Program,
    input: &Input,
    start: u32,
    canonicalize: &dyn Canonicalize16,
    meter: &mut Meter<'_>,
) -> Result<Option<Matched>, Error> {
    validate_boundary(program, input, start)?;
    for cursor in start..=input.len() {
        if let Some(matched) = run_attempt(program, input, cursor, canonicalize, meter)? {
            return Ok(Some(matched));
        }
    }
    Ok(None)
}
