#![forbid(unsafe_code)]

const MAX_TERMS: usize = 1024;
const MAX_CAPTURES: usize = 64;
const MAX_MEMBERS: usize = 1024;
const MAX_INPUT_UNITS: usize = 1_048_576;
const MAX_CHOICES: usize = 4096;
const MAX_CONTINUATION: usize = 2049;
const MAX_REPEAT_BOUND: u32 = 65535;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Unit,
    Unicode,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    pub mode: Mode,
    pub i: bool,
    pub m: bool,
    pub s: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Set {
    Digit,
    Word,
    Space,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Member {
    Range(u32, u32),
    Set(Set),
    NotSet(Set),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feature {
    Backreference,
    NamedGroup,
    Lookaround,
    Modifiers,
    Property,
    UnicodeSets,
    RepeatBound,
}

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
        members: &'a [Member],
    },
    Begin,
    End,
    WordBoundary {
        negate: bool,
    },
    Deferred(Feature),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resource {
    Fuel,
    Input,
    Program,
    Scratch,
    Allocation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    InvalidProgram,
    Boundary,
    Deferred(Feature),
    Resource(Resource),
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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub start: u32,
    pub end: u32,
}

type Captures = [Option<Span>; MAX_CAPTURES];

pub struct Program {
    options: Options,
    terms: Vec<Instruction>,
    captures: usize,
}

pub struct Input {
    mode: Mode,
    characters: Vec<Character>,
    units: u32,
}

pub struct Matched {
    span: Span,
    captures: Captures,
    capture_count: usize,
}

pub struct Meter<'a> {
    fuel: u64,
    remaining: u64,
    trace: Option<&'a mut [Event]>,
}

pub trait Canonicalize16 {
    fn canonicalize(&self, mode: Mode, ch: u32) -> u32;
    fn variants(&self, mode: Mode, ch: u32, out: &mut [u32; 4]) -> usize;
}

// req: REMATCH-WORK-1
impl<'a> Meter<'a> {
    pub fn new(fuel: u64, trace: Option<&'a mut [Event]>) -> Self {
        Self {
            fuel,
            remaining: fuel,
            trace,
        }
    }

    pub fn spent(&self) -> u64 {
        self.fuel - self.remaining
    }

    pub fn remaining(&self) -> u64 {
        self.remaining
    }

    fn pay(&mut self, event: Event) -> Result<(), Error> {
        if self.remaining == 0 {
            return Err(Error::Resource(Resource::Fuel));
        }
        let index = usize::try_from(self.spent()).ok();
        self.remaining -= 1;
        if let Some(slot) = self
            .trace
            .as_deref_mut()
            .and_then(|trace| trace.get_mut(index?))
        {
            *slot = event;
        }
        Ok(())
    }
}

// req: REMATCH-UTF16-1
impl Input {
    pub fn len(&self) -> u32 {
        self.characters.len() as u32
    }

    pub fn is_empty(&self) -> bool {
        self.characters.is_empty()
    }

    pub fn unit_offset(&self, boundary: u32) -> Option<u32> {
        if boundary == self.len() {
            Some(self.units)
        } else {
            self.characters
                .get(boundary as usize)
                .map(|character| character.unit)
        }
    }

    fn read(&self, boundary: u32) -> Option<u32> {
        self.characters
            .get(boundary as usize)
            .map(|character| character.value)
    }
}

impl Matched {
    pub fn span(&self) -> Span {
        self.span
    }

    pub fn captures(&self) -> &[Option<Span>] {
        &self.captures[..self.capture_count]
    }
}

struct Character {
    value: u32,
    unit: u32,
}

struct Instruction {
    op: Op,
    end: usize,
    captures_end: usize,
}

enum Op {
    Empty,
    Seq,
    Alt,
    Capture(usize),
    Repeat(Quantifier),
    Literal(u32),
    Dot,
    Class { negate: bool, members: Vec<Member> },
    Begin,
    End,
    WordBoundary { negate: bool },
}

#[derive(Clone, Copy)]
struct Quantifier {
    min: u32,
    max: Option<u32>,
    lazy: bool,
    captures_start: usize,
}

fn children(term: Term<'_>) -> usize {
    match term {
        Term::Seq | Term::Alt => 2,
        Term::Capture | Term::Repeat { .. } => 1,
        _ => 0,
    }
}

// The caller pays for the append before requesting storage.
fn append<T>(items: &mut Vec<T>, item: T) -> Result<(), Error> {
    // req: REMATCH-SCRATCH-1
    items
        .try_reserve(1)
        .map_err(|_| Error::Resource(Resource::Allocation))?;
    items.push(item);
    Ok(())
}

// req: REMATCH-PARSE-1, REMATCH-LIMIT-1
fn validate(terms: &[Term<'_>], mode: Mode, meter: &mut Meter<'_>) -> Result<(), Error> {
    if terms.len() > MAX_TERMS {
        return Err(Error::Resource(Resource::Program));
    }
    let domain_end = match mode {
        Mode::Unit => 0xffff,
        Mode::Unicode => 0x10ffff,
    };
    let mut pending = 1;
    let mut captures = 0;
    let mut deferred = None;
    for term in terms {
        meter.pay(Event::ValidateTerm)?;
        let term = *term;
        if pending == 0 {
            return Err(Error::InvalidProgram);
        }
        pending = pending - 1 + children(term);
        match term {
            Term::Capture => {
                captures += 1;
                if captures > MAX_CAPTURES {
                    return Err(Error::Resource(Resource::Program));
                }
            }
            Term::Repeat { min, max, .. } => {
                if max.is_some_and(|max| min > max) {
                    return Err(Error::InvalidProgram);
                }
                if min > MAX_REPEAT_BOUND || max.is_some_and(|max| max > MAX_REPEAT_BOUND) {
                    deferred.get_or_insert(Feature::RepeatBound);
                }
            }
            Term::Literal(value) if value > domain_end => return Err(Error::InvalidProgram),
            Term::Class { members, .. } => {
                if members.len() > MAX_MEMBERS {
                    return Err(Error::Resource(Resource::Program));
                }
                for member in members {
                    meter.pay(Event::ValidateMember)?;
                    if let Member::Range(lo, hi) = *member
                        && (lo > hi || hi > domain_end)
                    {
                        return Err(Error::InvalidProgram);
                    }
                }
            }
            Term::Deferred(feature) => {
                deferred.get_or_insert(feature);
            }
            _ => {}
        }
    }
    if pending != 0 {
        return Err(Error::InvalidProgram);
    }
    if let Some(feature) = deferred {
        return Err(Error::Deferred(feature));
    }
    Ok(())
}

#[derive(Clone, Copy)]
struct OpenTerm {
    index: usize,
    children_left: usize,
}

// req: REMATCH-BUILD-1
pub fn compile(
    terms: &[Term<'_>],
    options: Options,
    meter: &mut Meter<'_>,
) -> Result<Program, Error> {
    validate(terms, options.mode, meter)?;
    let mut instructions = Vec::new();
    let mut captures = 0;
    let mut depth = 0;
    let mut open = [OpenTerm {
        index: 0,
        children_left: 0,
    }; MAX_TERMS];

    for (index, term) in terms.iter().enumerate() {
        meter.pay(Event::BuildTerm)?;
        let term = *term;
        let op = match term {
            Term::Empty => Op::Empty,
            Term::Seq => Op::Seq,
            Term::Alt => Op::Alt,
            Term::Capture => {
                let slot = captures;
                captures += 1;
                Op::Capture(slot)
            }
            Term::Repeat { min, max, lazy } => Op::Repeat(Quantifier {
                min,
                max,
                lazy,
                captures_start: captures,
            }),
            Term::Literal(value) => Op::Literal(value),
            Term::Dot => Op::Dot,
            Term::Class { negate, .. } => Op::Class {
                negate,
                members: Vec::new(),
            },
            Term::Begin => Op::Begin,
            Term::End => Op::End,
            Term::WordBoundary { negate } => Op::WordBoundary { negate },
            Term::Deferred(_) => unreachable!("validation excludes deferred terms"),
        };
        let end = index + 1;
        append(
            &mut instructions,
            Instruction {
                op,
                end,
                captures_end: captures,
            },
        )?;
        if let Term::Class { members, .. } = term {
            let Op::Class { members: owned, .. } = &mut instructions[index].op else {
                unreachable!("the instruction was just built as a class");
            };
            for member in members {
                meter.pay(Event::BuildMember)?;
                append(owned, *member)?;
            }
        }

        let arity = children(term);
        if arity != 0 {
            open[depth] = OpenTerm {
                index,
                children_left: arity,
            };
            depth += 1;
        } else {
            // A finished child can also finish its rightmost ancestors.
            while depth != 0 {
                let parent = &mut open[depth - 1];
                parent.children_left -= 1;
                if parent.children_left != 0 {
                    break;
                }
                let instruction = &mut instructions[parent.index];
                instruction.end = end;
                instruction.captures_end = captures;
                depth -= 1;
            }
        }
    }
    Ok(Program {
        options,
        terms: instructions,
        captures,
    })
}

// req: REMATCH-UTF16-1, REMATCH-LIMIT-1
pub fn prepare(units: &[u16], mode: Mode, meter: &mut Meter<'_>) -> Result<Input, Error> {
    if units.len() > MAX_INPUT_UNITS {
        return Err(Error::Resource(Resource::Input));
    }
    let mut characters = Vec::new();
    let mut offset = 0;
    while offset < units.len() {
        meter.pay(Event::Decode)?;
        let high = u32::from(units[offset]);
        let mut value = high;
        let mut width = 1;
        if mode == Mode::Unicode
            && (0xd800..=0xdbff).contains(&high)
            && let Some(&low) = units.get(offset + 1)
            && (0xdc00..=0xdfff).contains(&low)
        {
            value = 0x10000 + ((high - 0xd800) << 10) + (u32::from(low) - 0xdc00);
            width = 2;
        }
        append(
            &mut characters,
            Character {
                value,
                unit: offset as u32,
            },
        )?;
        offset += width;
    }
    Ok(Input {
        mode,
        characters,
        units: offset as u32,
    })
}

#[derive(Clone, Copy)]
enum Action {
    Visit(usize),
    Save { slot: usize, start: u32 },
    Decide { term: usize, count: u32 },
    Enter { term: usize, count: u32 },
    Progress { term: usize, count: u32, start: u32 },
    Continue,
    Reject,
}

#[derive(Clone, Copy, Default)]
struct Continuation {
    head: Option<usize>,
    depth: usize,
}

enum Link {
    Live {
        action: Action,
        tail: Option<usize>,
        owners: usize,
    },
    Free {
        next: Option<usize>,
    },
}

// Each state owns a reference to its head, and each live link owns a
// reference to its tail. Reclaim unreachable links iteratively for reuse.
#[derive(Default)]
struct Continuations {
    links: Vec<Link>,
    free: Option<usize>,
}

// req: REMATCH-SCRATCH-1
impl Continuations {
    fn retain(&mut self, index: Option<usize>) {
        if let Some(index) = index {
            let Link::Live { owners, .. } = &mut self.links[index] else {
                unreachable!("a held reference points to a live link");
            };
            *owners += 1;
        }
    }

    fn push(&mut self, stack: &mut Continuation, action: Action) -> Result<(), Error> {
        if stack.depth == MAX_CONTINUATION {
            return Err(Error::Resource(Resource::Scratch));
        }
        let link = Link::Live {
            action,
            tail: stack.head,
            owners: 1,
        };
        let index = if let Some(index) = self.free {
            let Link::Free { next } = self.links[index] else {
                unreachable!("the free list contains only free links");
            };
            self.free = next;
            self.links[index] = link;
            index
        } else {
            let index = self.links.len();
            append(&mut self.links, link)?;
            index
        };
        stack.head = Some(index);
        stack.depth += 1;
        Ok(())
    }

    fn pop(&mut self, stack: &mut Continuation) -> Option<Action> {
        let index = stack.head?;
        let Link::Live {
            action,
            tail,
            ref mut owners,
        } = self.links[index]
        else {
            unreachable!("a held reference points to a live link");
        };

        if *owners == 1 {
            // Transfer the link's existing tail reference to the active state.
            self.recycle(index);
        } else {
            *owners -= 1;
            self.retain(tail);
        }
        stack.head = tail;
        stack.depth -= 1;
        Some(action)
    }

    fn release(&mut self, mut head: Option<usize>) {
        while let Some(index) = head {
            let Link::Live {
                tail,
                ref mut owners,
                ..
            } = self.links[index]
            else {
                unreachable!("a held reference points to a live link");
            };
            if *owners > 1 {
                *owners -= 1;
                break;
            }
            self.recycle(index);
            head = tail;
        }
    }

    fn recycle(&mut self, index: usize) {
        self.links[index] = Link::Free { next: self.free };
        self.free = Some(index);
    }
}

#[derive(Clone, Copy)]
struct State {
    cursor: u32,
    captures: Captures,
    continuation: Continuation,
}

struct Choice {
    action: Action,
    state: State,
}

struct Attempt<'a> {
    program: &'a Program,
    input: &'a Input,
    canonicalize: &'a dyn Canonicalize16,
    start: u32,
    state: State,
    choices: Vec<Choice>,
    continuations: Continuations,
}

// req: REMATCH-ORDER-1, REMATCH-CAPTURE-1, REMATCH-SCRATCH-1
impl Attempt<'_> {
    fn fork(&mut self, action: Action, meter: &mut Meter<'_>) -> Result<(), Error> {
        meter.pay(Event::Fork)?;
        if self.choices.len() == MAX_CHOICES {
            return Err(Error::Resource(Resource::Scratch));
        }
        append(
            &mut self.choices,
            Choice {
                action,
                state: self.state,
            },
        )?;
        self.continuations.retain(self.state.continuation.head);
        Ok(())
    }

    fn run(mut self, meter: &mut Meter<'_>) -> Result<Option<Matched>, Error> {
        let mut action = Action::Visit(0);
        loop {
            action = match action {
                Action::Visit(term) => self.visit(term, meter)?,
                Action::Save { slot, start } => {
                    meter.pay(Event::Save)?;
                    self.state.captures[slot] = Some(Span {
                        start,
                        end: self.state.cursor,
                    });
                    Action::Continue
                }
                Action::Decide { term, count } => self.decide(term, count, meter)?,
                Action::Enter { term, count } => self.enter(term, count, meter)?,
                Action::Progress { term, count, start } => {
                    self.progress(term, count, start, meter)?
                }
                Action::Continue => {
                    if let Some(next) = self.continuations.pop(&mut self.state.continuation) {
                        next
                    } else {
                        return self.accept(meter).map(Some);
                    }
                }
                Action::Reject => {
                    if self.choices.is_empty() {
                        return Ok(None);
                    }
                    meter.pay(Event::Resume)?;
                    let choice = self.choices.pop().expect("a saved choice is present");
                    self.continuations.release(self.state.continuation.head);
                    self.state = choice.state;
                    choice.action
                }
            };
        }
    }

    fn visit(&mut self, index: usize, meter: &mut Meter<'_>) -> Result<Action, Error> {
        meter.pay(Event::Visit)?;
        let next = match self.program.terms[index].op {
            Op::Empty => Action::Continue,
            Op::Seq => {
                let right = self.program.terms[index + 1].end;
                self.continuations
                    .push(&mut self.state.continuation, Action::Visit(right))?;
                Action::Visit(index + 1)
            }
            Op::Alt => {
                let right = self.program.terms[index + 1].end;
                self.fork(Action::Visit(right), meter)?;
                Action::Visit(index + 1)
            }
            Op::Capture(slot) => {
                let close = Action::Save {
                    slot,
                    start: self.state.cursor,
                };
                self.continuations
                    .push(&mut self.state.continuation, close)?;
                Action::Visit(index + 1)
            }
            Op::Repeat(_) => Action::Decide {
                term: index,
                count: 0,
            },
            Op::Literal(_) | Op::Dot | Op::Class { .. } => {
                if self.consume(&self.program.terms[index].op, meter)? {
                    self.state.cursor += 1;
                    Action::Continue
                } else {
                    Action::Reject
                }
            }
            Op::Begin | Op::End | Op::WordBoundary { .. } => {
                if self.assertion(&self.program.terms[index].op, meter)? {
                    Action::Continue
                } else {
                    Action::Reject
                }
            }
        };
        Ok(next)
    }

    fn accept(&self, meter: &mut Meter<'_>) -> Result<Matched, Error> {
        meter.pay(Event::Accept)?;
        let mut captures = [None; MAX_CAPTURES];
        for (slot, capture) in captures[..self.program.captures].iter_mut().enumerate() {
            meter.pay(Event::Emit)?;
            *capture = self.state.captures[slot];
        }
        Ok(Matched {
            span: Span {
                start: self.start,
                end: self.state.cursor,
            },
            captures,
            capture_count: self.program.captures,
        })
    }

    fn quantifier(&self, term: usize) -> Quantifier {
        let Op::Repeat(quantifier) = self.program.terms[term].op else {
            unreachable!("repetition actions refer only to repeat instructions");
        };
        quantifier
    }

    // req: REMATCH-REPEAT-1
    fn decide(&mut self, term: usize, count: u32, meter: &mut Meter<'_>) -> Result<Action, Error> {
        meter.pay(Event::Repeat)?;
        let quantifier = self.quantifier(term);
        let enter = Action::Enter { term, count };
        if count < quantifier.min {
            return Ok(enter);
        }
        if quantifier.max == Some(count) {
            return Ok(Action::Continue);
        }
        if quantifier.lazy {
            self.fork(enter, meter)?;
            Ok(Action::Continue)
        } else {
            self.fork(Action::Continue, meter)?;
            Ok(enter)
        }
    }

    // req: REMATCH-REPEAT-1, REMATCH-CAPTURE-1
    fn enter(&mut self, term: usize, count: u32, meter: &mut Meter<'_>) -> Result<Action, Error> {
        meter.pay(Event::Enter)?;
        let quantifier = self.quantifier(term);
        let captures_end = self.program.terms[term].captures_end;
        for slot in quantifier.captures_start..captures_end {
            meter.pay(Event::Clear)?;
            self.state.captures[slot] = None;
        }
        let close = Action::Progress {
            term,
            count,
            start: self.state.cursor,
        };
        self.continuations
            .push(&mut self.state.continuation, close)?;
        Ok(Action::Visit(term + 1))
    }

    // req: REMATCH-REPEAT-1, REMATCH-LIMIT-1
    fn progress(
        &self,
        term: usize,
        count: u32,
        start: u32,
        meter: &mut Meter<'_>,
    ) -> Result<Action, Error> {
        meter.pay(Event::Progress)?;
        let quantifier = self.quantifier(term);
        if start == self.state.cursor && count >= quantifier.min {
            return Ok(Action::Reject);
        }
        let count = if quantifier.max.is_none() && count >= quantifier.min {
            count
        } else {
            count + 1
        };
        Ok(Action::Decide { term, count })
    }
}

fn line_terminator(ch: u32) -> bool {
    matches!(ch, 0x000a | 0x000d | 0x2028 | 0x2029)
}

fn ascii_word(ch: u32) -> bool {
    matches!(ch, 0x30..=0x39 | 0x41..=0x5a | 0x5f | 0x61..=0x7a)
}

impl Attempt<'_> {
    // req: REMATCH-ATOM-1, REMATCH-CASE-1
    fn consume(&self, op: &Op, meter: &mut Meter<'_>) -> Result<bool, Error> {
        meter.pay(Event::Read)?;
        let Some(ch) = self.input.read(self.state.cursor) else {
            return Ok(false);
        };
        let options = self.program.options;
        match op {
            Op::Literal(value) => {
                meter.pay(Event::Compare)?;
                if options.i {
                    let subject = self.canonicalize.canonicalize(options.mode, ch);
                    let pattern = self.canonicalize.canonicalize(options.mode, *value);
                    Ok(subject == pattern)
                } else {
                    Ok(ch == *value)
                }
            }
            Op::Dot => Ok(options.s || !line_terminator(ch)),
            Op::Class { negate, members } => {
                for member in members {
                    meter.pay(Event::Member)?;
                    if self.test_member(ch, *member, meter)? {
                        return Ok(!negate);
                    }
                }
                Ok(*negate)
            }
            _ => unreachable!("only consuming instructions read a subject character here"),
        }
    }

    // req: REMATCH-ATOM-1, REMATCH-CASE-1
    fn test_member(&self, ch: u32, member: Member, meter: &mut Meter<'_>) -> Result<bool, Error> {
        match member {
            Member::Range(lo, hi) => {
                let options = self.program.options;
                let mut variants = [ch; 4];
                let count = if options.i {
                    meter.pay(Event::Variants)?;
                    self.canonicalize.variants(options.mode, ch, &mut variants)
                } else {
                    1
                };
                for candidate in &variants[..count] {
                    meter.pay(Event::Candidate)?;
                    if (lo..=hi).contains(candidate) {
                        return Ok(true);
                    }
                }
                Ok(false)
            }
            Member::Set(set) => Ok(self.test_set(ch, set)),
            Member::NotSet(set) => Ok(!self.test_set(ch, set)),
        }
    }

    // req: REMATCH-SET-1, REMATCH-CASE-1
    fn test_set(&self, ch: u32, set: Set) -> bool {
        match set {
            Set::Digit => (0x30..=0x39).contains(&ch),
            Set::Word => {
                let options = self.program.options;
                ascii_word(ch)
                    || (options.i
                        && options.mode == Mode::Unicode
                        && ascii_word(self.canonicalize.canonicalize(options.mode, ch)))
            }
            Set::Space => matches!(ch,
                0x0009..=0x000d | 0x0020 | 0x00a0 | 0x1680 | 0x2000..=0x200a
                | 0x2028 | 0x2029 | 0x202f | 0x205f | 0x3000 | 0xfeff
            ),
        }
    }

    // req: REMATCH-ASSERT-1
    fn assertion(&self, op: &Op, meter: &mut Meter<'_>) -> Result<bool, Error> {
        let cursor = self.state.cursor;
        match op {
            Op::Begin if cursor == 0 => Ok(true),
            Op::End if cursor == self.input.len() => Ok(true),
            Op::Begin | Op::End if !self.program.options.m => Ok(false),
            Op::Begin => {
                meter.pay(Event::Read)?;
                Ok(self.input.read(cursor - 1).is_some_and(line_terminator))
            }
            Op::End => {
                meter.pay(Event::Read)?;
                Ok(self.input.read(cursor).is_some_and(line_terminator))
            }
            Op::WordBoundary { negate } => {
                meter.pay(Event::Read)?;
                let left = cursor
                    .checked_sub(1)
                    .and_then(|before| self.input.read(before))
                    .is_some_and(|ch| self.test_set(ch, Set::Word));
                meter.pay(Event::Read)?;
                let right = self
                    .input
                    .read(cursor)
                    .is_some_and(|ch| self.test_set(ch, Set::Word));
                Ok((left == right) == *negate)
            }
            _ => unreachable!("only assertion instructions enter this predicate"),
        }
    }
}

// req: REMATCH-UTF16-1
fn check_boundary(program: &Program, input: &Input, start: u32) -> Result<(), Error> {
    if program.options.mode != input.mode || start > input.len() {
        return Err(Error::Boundary);
    }
    Ok(())
}

// req: REMATCH-ORDER-1
fn attempt_at(
    program: &Program,
    input: &Input,
    start: u32,
    canonicalize: &dyn Canonicalize16,
    meter: &mut Meter<'_>,
) -> Result<Option<Matched>, Error> {
    meter.pay(Event::Start)?;
    let mut state = State {
        cursor: start,
        captures: [None; MAX_CAPTURES],
        continuation: Continuation::default(),
    };
    for capture in &mut state.captures[..program.captures] {
        meter.pay(Event::Init)?;
        *capture = None;
    }
    Attempt {
        program,
        input,
        canonicalize,
        start,
        state,
        choices: Vec::new(),
        continuations: Continuations::default(),
    }
    .run(meter)
}

pub fn attempt(
    program: &Program,
    input: &Input,
    start: u32,
    canonicalize: &dyn Canonicalize16,
    meter: &mut Meter<'_>,
) -> Result<Option<Matched>, Error> {
    check_boundary(program, input, start)?;
    attempt_at(program, input, start, canonicalize, meter)
}

// req: REMATCH-ORDER-1
pub fn search(
    program: &Program,
    input: &Input,
    start: u32,
    canonicalize: &dyn Canonicalize16,
    meter: &mut Meter<'_>,
) -> Result<Option<Matched>, Error> {
    check_boundary(program, input, start)?;
    for start in start..=input.len() {
        if let Some(matched) = attempt_at(program, input, start, canonicalize, meter)? {
            return Ok(Some(matched));
        }
    }
    Ok(None)
}
