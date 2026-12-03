#![forbid(unsafe_code)]

use std::cell::RefCell;

use pigiron_regexp_matcher::{
    attempt, compile, prepare, search, Canonicalize16, Error, Event, Feature, Input, Matched,
    Member, Meter, Mode, Options, Program, Resource, Set, Span, Term,
};
use Event::*;
use Term::{Alt, Begin, Capture, Class, Deferred, Dot, Empty, End, Literal, Seq, WordBoundary};

type Verdict = Result<(), &'static str>;

fn check(condition: bool) -> Verdict {
    if condition {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

fn span(start: u32, end: u32) -> Span {
    Span { start, end }
}

fn literal(ch: u8) -> Term<'static> {
    Literal(u32::from(ch))
}

fn repeat(min: u32, max: Option<u32>, lazy: bool) -> Term<'static> {
    Term::Repeat { min, max, lazy }
}

fn options(mode: Mode) -> Options {
    Options {
        mode,
        i: false,
        m: false,
        s: false,
    }
}

fn program(terms: &[Term<'_>], opts: Options) -> Result<Program, &'static str> {
    compile(terms, opts, &mut Meter::new(1_000_000, None)).map_err(|_| "unexpected compile failure")
}

fn input(units: &[u16], mode: Mode) -> Result<Input, &'static str> {
    prepare(units, mode, &mut Meter::new(2_000_000, None)).map_err(|_| "unexpected prepare failure")
}

struct Identity;

impl Canonicalize16 for Identity {
    fn canonicalize(&self, _mode: Mode, ch: u32) -> u32 {
        ch
    }

    fn variants(&self, _mode: Mode, ch: u32, out: &mut [u32; 4]) -> usize {
        out[0] = ch;
        1
    }
}

type Run = fn(
    &Program,
    &Input,
    u32,
    &dyn Canonicalize16,
    &mut Meter<'_>,
) -> Result<Option<Matched>, Error>;
type Outcome<'a> = Result<Option<(Span, &'a [Option<Span>])>, Error>;

fn outcome(result: Result<Option<Matched>, Error>, expected: Outcome<'_>) -> Verdict {
    match (result, expected) {
        (Ok(Some(found)), Ok(Some((whole, captures)))) => {
            check(found.span() == whole && found.captures() == captures)
        }
        (Ok(None), Ok(None)) => Ok(()),
        (Err(actual), Err(expected)) => check(actual == expected),
        _ => Err("specgraph assertion"),
    }
}

fn trace(fuel: u64, events: &[Event], op: impl FnOnce(&mut Meter<'_>) -> Verdict) -> Verdict {
    let mut buf: Vec<_> = events
        .iter()
        .map(|event| if *event == Emit { Start } else { Emit })
        .collect();
    buf.push(Emit);
    let (spent, remaining, verdict) = {
        let mut meter = Meter::new(fuel, Some(&mut buf));
        check(meter.spent() == 0 && meter.remaining() == fuel)?;
        let verdict = op(&mut meter);
        (meter.spent(), meter.remaining(), verdict)
    };
    verdict?;
    check(spent == events.len() as u64 && remaining == fuel - spent)?;
    check(&buf[..events.len()] == events && buf[events.len()] == Emit)
}

fn exact(
    run: Run,
    program: &Program,
    input: &Input,
    start: u32,
    provider: &dyn Canonicalize16,
    events: &[Event],
    expected: Outcome<'_>,
) -> Verdict {
    for n in 0..=events.len() {
        let verdict = if n < events.len() {
            Err(Error::Resource(Resource::Fuel))
        } else {
            expected
        };
        trace(n as u64, &events[..n], |meter| {
            outcome(run(program, input, start, provider, meter), verdict)
        })?;
    }
    Ok(())
}

fn anchored(
    terms: &[Term<'_>],
    units: &[u16],
    start: u32,
    opts: Options,
    expected: Outcome<'_>,
) -> Verdict {
    let program = program(terms, opts)?;
    let input = input(units, opts.mode)?;
    outcome(
        attempt(
            &program,
            &input,
            start,
            &Identity,
            &mut Meter::new(100_000, None),
        ),
        expected,
    )
}

fn units(ascii: &str) -> Vec<u16> {
    ascii.encode_utf16().collect()
}

fn invalid(terms: &[Term<'_>], error: Error, events: &[Event]) -> Verdict {
    trace(events.len() as u64, events, |meter| {
        check(compile(terms, options(Mode::Unit), meter).err() == Some(error))
    })
}

// check: REMATCH-PARSE-1, REMATCH-LIMIT-1
#[test]
fn validate_in_prefix_order() -> Result<(), &'static str> {
    use Error::InvalidProgram;
    invalid(&[], InvalidProgram, &[])?;
    invalid(&[Empty, Empty], InvalidProgram, &[ValidateTerm; 2])?;
    invalid(&[Seq, Empty], InvalidProgram, &[ValidateTerm; 2])?;
    invalid(&[Capture], InvalidProgram, &[ValidateTerm])?;
    invalid(
        &[repeat(2, Some(1), false), Empty],
        InvalidProgram,
        &[ValidateTerm],
    )?;
    for branch in [Seq, Alt] {
        invalid(
            &[branch, Deferred(Feature::Property), Literal(0x10000)],
            InvalidProgram,
            &[ValidateTerm; 3],
        )?;
        invalid(
            &[branch, Deferred(Feature::Property), Empty],
            Error::Deferred(Feature::Property),
            &[ValidateTerm; 3],
        )?;
    }
    invalid(
        &[repeat(65_536, None, false), Deferred(Feature::Lookaround)],
        Error::Deferred(Feature::RepeatBound),
        &[ValidateTerm; 2],
    )?;
    invalid(
        &[
            Seq,
            Deferred(Feature::NamedGroup),
            repeat(0, Some(65_536), true),
            Empty,
        ],
        Error::Deferred(Feature::NamedGroup),
        &[ValidateTerm; 4],
    )?;
    for feature in [
        Feature::Backreference,
        Feature::NamedGroup,
        Feature::Lookaround,
        Feature::Modifiers,
        Feature::Property,
        Feature::UnicodeSets,
        Feature::RepeatBound,
    ] {
        invalid(
            &[Deferred(feature)],
            Error::Deferred(feature),
            &[ValidateTerm],
        )?;
    }
    for bad in [
        Member::Range(2, 1),
        Member::Range(0, 0x10000),
        Member::Range(0x10000, 0x10001),
    ] {
        invalid(
            &[Class {
                negate: false,
                members: &[Member::Set(Set::Word), bad],
            }],
            InvalidProgram,
            &[ValidateTerm, ValidateMember, ValidateMember],
        )?;
    }
    let unicode = options(Mode::Unicode);
    for bad in [
        Literal(0x110000),
        Class {
            negate: false,
            members: &[Member::Range(0x10ffff, 0x110000)],
        },
    ] {
        check(compile(&[bad], unicode, &mut Meter::new(10, None)).err() == Some(InvalidProgram))?;
    }
    program(&[Literal(0x10ffff)], unicode)?;
    program(&[Literal(0xffff)], options(Mode::Unit))?;
    program(&[repeat(65_535, Some(65_535), false), Empty], unicode)?;
    Ok(())
}

// check: REMATCH-LIMIT-1, REMATCH-BUILD-1
#[test]
fn exact_program_admission_limits() -> Result<(), &'static str> {
    let failure = Error::Resource(Resource::Program);
    invalid(&[Empty; 1025], failure, &[])?;
    let mut captures = vec![Capture; 65];
    captures.push(Literal(0x10000));
    invalid(&captures, failure, &[ValidateTerm; 65])?;
    captures.truncate(64);
    captures.push(Empty);
    program(&captures, options(Mode::Unit))?;
    let too_many = [Member::Range(2, 1); 1025];
    invalid(
        &[
            Seq,
            Class {
                negate: false,
                members: &too_many,
            },
            Literal(0x10000),
        ],
        failure,
        &[ValidateTerm; 2],
    )?;
    let members = [Member::Range(0, 0xffff); 1024];
    let terms = [Class {
        negate: false,
        members: &members,
    }];
    let mut events = vec![ValidateTerm];
    events.extend([ValidateMember; 1024]);
    events.push(BuildTerm);
    events.extend([BuildMember; 1024]);
    trace(2050, &events, |meter| {
        check(compile(&terms, options(Mode::Unit), meter).is_ok())
    })?;

    let mut terms = vec![repeat(1, Some(1), false); 1023];
    terms.push(Empty);
    let mut events = vec![ValidateTerm; 1024];
    events.extend([BuildTerm; 1024]);
    trace(2048, &events, |meter| {
        check(compile(&terms, options(Mode::Unit), meter).is_ok())
    })?;
    anchored(
        &terms,
        &[],
        0,
        options(Mode::Unit),
        Ok(Some((span(0, 0), &[]))),
    )
}

// check: REMATCH-BUILD-1, REMATCH-WORK-1
#[test]
fn compile_ledger_and_owned_sources() -> Result<(), &'static str> {
    let events = [
        ValidateTerm,
        ValidateTerm,
        ValidateMember,
        ValidateMember,
        ValidateTerm,
        BuildTerm,
        BuildTerm,
        BuildMember,
        BuildMember,
        BuildTerm,
    ];
    let opts = options(Mode::Unit);
    let owned = {
        let members = vec![Member::Range(1, 2), Member::Set(Set::Word)];
        let terms = vec![
            Seq,
            Class {
                negate: false,
                members: &members,
            },
            Empty,
        ];
        for n in 0..events.len() {
            trace(n as u64, &events[..n], |meter| {
                check(compile(&terms, opts, meter).err() == Some(Error::Resource(Resource::Fuel)))
            })?;
        }
        trace(events.len() as u64, &events, |meter| {
            check(compile(&terms, opts, meter).is_ok())
        })?;
        program(&terms, opts)?
    };
    let matched = {
        let text = vec![1];
        let prepared = input(&text, Mode::Unit)?;
        attempt(&owned, &prepared, 0, &Identity, &mut Meter::new(20, None))
    };
    outcome(matched, Ok(Some((span(0, 1), &[]))))
}

// check: REMATCH-UTF16-1, REMATCH-LIMIT-1, REMATCH-WORK-1
#[test]
fn decode_and_character_boundaries() -> Result<(), &'static str> {
    let sample = [0xd83d, 0xde00, 0xd800];
    for (mode, offsets) in [
        (Mode::Unit, &[0, 1, 2, 3][..]),
        (Mode::Unicode, &[0, 2, 3][..]),
    ] {
        let len = offsets.len() - 1;
        for n in 0..len {
            trace(n as u64, &vec![Decode; n], |meter| {
                check(prepare(&sample, mode, meter).err() == Some(Error::Resource(Resource::Fuel)))
            })?;
        }
        trace(len as u64, &vec![Decode; len], |meter| {
            check(prepare(&sample, mode, meter).is_ok())
        })?;
        let prepared = input(&sample, mode)?;
        check(prepared.len() == len as u32 && !prepared.is_empty())?;
        for (boundary, offset) in offsets.iter().enumerate() {
            check(prepared.unit_offset(boundary as u32) == Some(*offset))?;
        }
        check(prepared.unit_offset(len as u32 + 1).is_none())?;
        check(prepared.unit_offset(u32::MAX).is_none())?;
        let empty = input(&[], mode)?;
        check(empty.is_empty() && empty.len() == 0 && empty.unit_offset(0) == Some(0))?;
    }
    let unicode = options(Mode::Unicode);
    anchored(&[Dot], &sample, 1, unicode, Ok(Some((span(1, 2), &[]))))?;
    anchored(&[Dot], &sample, 2, unicode, Ok(None))?;
    anchored(&[Dot], &sample, 3, unicode, Err(Error::Boundary))?;
    anchored(
        &[Capture, Literal(0x1f600)],
        &sample,
        0,
        unicode,
        Ok(Some((span(0, 1), &[Some(span(0, 1))]))),
    )?;
    anchored(
        &[Literal(0xd800)],
        &sample,
        1,
        unicode,
        Ok(Some((span(1, 2), &[]))),
    )?;
    anchored(
        &[Seq, Literal(0xdc00), Literal(0xd800)],
        &[0xdc00, 0xd800],
        0,
        unicode,
        Ok(Some((span(0, 2), &[]))),
    )?;
    let dot = program(&[Dot], unicode)?;
    let unit = input(&sample, Mode::Unit)?;
    let chars = input(&sample, Mode::Unicode)?;
    for run in [attempt as Run, search as Run] {
        for (prepared, start) in [(&unit, 0), (&chars, 3)] {
            trace(0, &[], |meter| {
                outcome(
                    run(&dot, prepared, start, &Identity, meter),
                    Err(Error::Boundary),
                )
            })?;
        }
    }
    let mut limit = vec![0x61; 1_048_576];
    let admitted = input(&limit, Mode::Unit)?;
    check(admitted.len() == 1_048_576 && admitted.unit_offset(1_048_576) == Some(1_048_576))?;
    limit.push(0x61);
    trace(0, &[], |meter| {
        check(prepare(&limit, Mode::Unicode, meter).err() == Some(Error::Resource(Resource::Input)))
    })
}

// check: REMATCH-ORDER-1, REMATCH-WORK-1
#[test]
fn search_order_and_exact_fuel_prefixes() -> Result<(), &'static str> {
    let opts = options(Mode::Unit);
    let pattern = program(&[literal(b'b')], opts)?;
    let prepared = input(&units("ab"), opts.mode)?;
    exact(
        search,
        &pattern,
        &prepared,
        0,
        &Identity,
        &[
            Start, Visit, Read, Compare, Start, Visit, Read, Compare, Accept,
        ],
        Ok(Some((span(1, 2), &[]))),
    )?;
    exact(
        attempt,
        &pattern,
        &prepared,
        2,
        &Identity,
        &[Start, Visit, Read],
        Ok(None),
    )?;
    let missing = program(&[literal(b'c')], opts)?;
    exact(
        search,
        &missing,
        &prepared,
        0,
        &Identity,
        &[
            Start, Visit, Read, Compare, Start, Visit, Read, Compare, Start, Visit, Read,
        ],
        Ok(None),
    )?;
    let branch = program(&[Alt, Empty, literal(b'b')], opts)?;
    exact(
        attempt,
        &branch,
        &prepared,
        1,
        &Identity,
        &[Start, Visit, Fork, Visit, Accept],
        Ok(Some((span(1, 1), &[]))),
    )
}

// check: REMATCH-CAPTURE-1, REMATCH-ORDER-1, REMATCH-REPEAT-1, REMATCH-WORK-1
#[test]
fn capture_restoration_on_alternatives_and_failed_iterations() -> Result<(), &'static str> {
    let opts = options(Mode::Unit);
    let p = program(
        &[
            Seq,
            Capture,
            Alt,
            literal(b'a'),
            Seq,
            literal(b'a'),
            literal(b'a'),
            literal(b'b'),
        ],
        opts,
    )?;
    let ab = input(&units("aab"), opts.mode)?;
    exact(
        attempt,
        &p,
        &ab,
        0,
        &Identity,
        &[
            Start, Init, Visit, Visit, Visit, Fork, Visit, Read, Compare, Save, Visit, Read,
            Compare, Resume, Visit, Visit, Read, Compare, Visit, Read, Compare, Save, Visit, Read,
            Compare, Accept, Emit,
        ],
        Ok(Some((span(0, 3), &[Some(span(0, 2))]))),
    )?;
    anchored(
        &[
            repeat(1, None, false),
            Capture,
            Alt,
            literal(b'a'),
            Capture,
            literal(b'b'),
        ],
        &units("ba"),
        0,
        opts,
        Ok(Some((span(0, 2), &[Some(span(1, 2)), None]))),
    )?;
    anchored(
        &[
            Alt,
            Seq,
            Capture,
            literal(b'a'),
            literal(b'c'),
            Seq,
            literal(b'a'),
            literal(b'b'),
        ],
        &units("ab"),
        0,
        opts,
        Ok(Some((span(0, 2), &[None]))),
    )?;
    anchored(
        &[
            Seq,
            repeat(1, None, false),
            Capture,
            literal(b'a'),
            literal(b'a'),
        ],
        &units("aaa"),
        0,
        opts,
        Ok(Some((span(0, 3), &[Some(span(1, 2))]))),
    )?;
    let p = program(&[repeat(0, None, false), Capture, Empty], opts)?;
    let empty = input(&[], opts.mode)?;
    exact(
        attempt,
        &p,
        &empty,
        0,
        &Identity,
        &[
            Start, Init, Visit, Repeat, Fork, Enter, Clear, Visit, Visit, Save, Progress, Resume,
            Accept, Emit,
        ],
        Ok(Some((span(0, 0), &[None]))),
    )
}

// check: REMATCH-CAPTURE-1, REMATCH-REPEAT-1
#[test]
fn nested_nullable_iteration_progress_and_bounds() -> Result<(), &'static str> {
    let opts = options(Mode::Unit);
    for lazy in [false, true] {
        anchored(
            &[repeat(1, None, lazy), Capture, Empty],
            &[],
            0,
            opts,
            Ok(Some((span(0, 0), &[Some(span(0, 0))]))),
        )?;
        anchored(
            &[repeat(0, Some(0), lazy), Capture, literal(b'a')],
            &units("aaa"),
            0,
            opts,
            Ok(Some((span(0, 0), &[None]))),
        )?;
        anchored(
            &[repeat(1, None, lazy), literal(b'a')],
            &units("aaa"),
            0,
            opts,
            Ok(Some((span(0, if lazy { 1 } else { 3 }), &[]))),
        )?;
        anchored(
            &[
                Seq,
                repeat(0, None, lazy),
                Capture,
                Alt,
                repeat(0, Some(1), true),
                Capture,
                literal(b'a'),
                Empty,
                End,
            ],
            &units("aa"),
            0,
            opts,
            Ok(Some((span(0, 2), &[Some(span(1, 2)), Some(span(1, 2))]))),
        )?;
    }
    let p = program(&[repeat(2, Some(2), false), Capture, Capture, Empty], opts)?;
    let empty = input(&[], opts.mode)?;
    exact(
        attempt,
        &p,
        &empty,
        0,
        &Identity,
        &[
            Start, Init, Init, Visit, Repeat, Enter, Clear, Clear, Visit, Visit, Visit, Save, Save,
            Progress, Repeat, Enter, Clear, Clear, Visit, Visit, Visit, Save, Save, Progress,
            Repeat, Accept, Emit, Emit,
        ],
        Ok(Some((span(0, 0), &[Some(span(0, 0)), Some(span(0, 0))]))),
    )
}

// These complete equivalence groups cover the selected Unicode 16 witnesses.
// Calls are recorded solely to observe the matcher/provider boundary.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Call {
    Canon(Mode, u32),
    Group(Mode, u32),
}

#[derive(Default)]
struct Witness(RefCell<Vec<Call>>);

impl Witness {
    fn group(mode: Mode, ch: u32, out: &mut [u32; 4]) -> (u32, usize) {
        let (canonical, group): (u32, &[u32]) = match (mode, ch) {
            (Mode::Unicode, 0x4b | 0x6b | 0x212a) => (0x6b, &[0x4b, 0x6b, 0x212a]),
            (Mode::Unicode, 0x53 | 0x73 | 0x17f) => (0x73, &[0x53, 0x73, 0x17f]),
            (Mode::Unit, 0x3a3 | 0x3c2 | 0x3c3) => (0x3a3, &[0x3a3, 0x3c2, 0x3c3]),
            (Mode::Unicode, 0x3a3 | 0x3c2 | 0x3c3) => (0x3c3, &[0x3a3, 0x3c2, 0x3c3]),
            (Mode::Unicode, 0x345 | 0x399 | 0x3b9 | 0x1fbe) => {
                (0x3b9, &[0x345, 0x399, 0x3b9, 0x1fbe])
            }
            (Mode::Unicode, 0xdf | 0x1e9e) => (0xdf, &[0xdf, 0x1e9e]),
            (Mode::Unicode, 0x1f80 | 0x1f88) => (0x1f80, &[0x1f80, 0x1f88]),
            (Mode::Unit, 0x264 | 0xa7cb) => (0xa7cb, &[0x264, 0xa7cb]),
            (Mode::Unicode, 0x264 | 0xa7cb) => (0x264, &[0x264, 0xa7cb]),
            (Mode::Unicode, 0x10400 | 0x10428) => (0x10428, &[0x10400, 0x10428]),
            (_, 0x41..=0x5a | 0x61..=0x7a) => {
                let upper = ch & !0x20;
                let lower = upper + 0x20;
                out[..2].copy_from_slice(&[upper, lower]);
                return (if mode == Mode::Unit { upper } else { lower }, 2);
            }
            _ => {
                out[0] = ch;
                return (ch, 1);
            }
        };
        out[..group.len()].copy_from_slice(group);
        (canonical, group.len())
    }
}

impl Canonicalize16 for Witness {
    fn canonicalize(&self, mode: Mode, ch: u32) -> u32 {
        self.0.borrow_mut().push(Call::Canon(mode, ch));
        Self::group(mode, ch, &mut [0; 4]).0
    }

    fn variants(&self, mode: Mode, ch: u32, out: &mut [u32; 4]) -> usize {
        self.0.borrow_mut().push(Call::Group(mode, ch));
        // A nonmember in the arbitrary suffix detects reads beyond the count.
        *out = [0x10ffff; 4];
        Self::group(mode, ch, out).1
    }
}

fn matched_one(yes: bool) -> Outcome<'static> {
    Ok(yes.then_some((span(0, 1), &[][..])))
}

fn scalar_units(ch: u32) -> Vec<u16> {
    if ch < 0x10000 {
        vec![ch as u16]
    } else {
        let payload = ch - 0x10000;
        vec![
            0xd800 + (payload >> 10) as u16,
            0xdc00 + (payload & 0x3ff) as u16,
        ]
    }
}

// check: REMATCH-CASE-1, REMATCH-UTF16-1, REMATCH-WORK-1
#[test]
fn literal_case_controls_and_call_order() -> Result<(), &'static str> {
    for (subject, pattern, legacy, unicode) in [
        (0x212a, 0x6b, false, true),
        (0x17f, 0x73, false, true),
        (0xdf, 0x53, false, false),
        (0xdf, 0x1e9e, false, true),
        (0x130, 0x69, false, false),
        (0x131, 0x49, false, false),
        (0x3c2, 0x3a3, true, true),
        (0x1f80, 0x1f88, false, true),
        (0x264, 0xa7cb, true, true),
        (0xd800, 0xd800, true, true),
        (0xdc00, 0xdc00, true, true),
        (0x62, 0x42, true, true),
        (0x62, 0x62, true, true),
    ] {
        for (mode, folded) in [(Mode::Unit, legacy), (Mode::Unicode, unicode)] {
            let prepared = input(&scalar_units(subject), mode)?;
            for i in [false, true] {
                let pattern_program = program(&[Literal(pattern)], Options { i, ..options(mode) })?;
                let provider = Witness::default();
                let yes = if i { folded } else { subject == pattern };
                let mut events = vec![Start, Visit, Read, Compare];
                if yes {
                    events.push(Accept);
                }
                for n in 0..=events.len() {
                    provider.0.borrow_mut().clear();
                    trace(n as u64, &events[..n], |meter| {
                        outcome(
                            attempt(&pattern_program, &prepared, 0, &provider, meter),
                            if n < events.len() {
                                Err(Error::Resource(Resource::Fuel))
                            } else {
                                matched_one(yes)
                            },
                        )
                    })?;
                    if i && n >= 4 {
                        check(
                            *provider.0.borrow()
                                == [Call::Canon(mode, subject), Call::Canon(mode, pattern)],
                        )?;
                    } else {
                        check(provider.0.borrow().is_empty())?;
                    }
                }
            }
        }
    }
    let mode = Mode::Unicode;
    let prepared = input(&[0xd801, 0xdc00, 0xd800], mode)?;
    let p = program(
        &[Capture, Literal(0x10428)],
        Options {
            i: true,
            ..options(mode)
        },
    )?;
    outcome(
        attempt(
            &p,
            &prepared,
            0,
            &Witness::default(),
            &mut Meter::new(10, None),
        ),
        Ok(Some((span(0, 1), &[Some(span(0, 1))]))),
    )?;
    check(prepared.unit_offset(1) == Some(2) && prepared.unit_offset(2) == Some(3))
}

// check: REMATCH-ATOM-1, REMATCH-CASE-1, REMATCH-WORK-1
#[test]
fn class_candidate_order_and_union() -> Result<(), &'static str> {
    let mode = Mode::Unicode;
    let provider = Witness::default();
    let p = program(
        &[Class {
            negate: false,
            members: &[Member::Range(0x61, 0x63), Member::Range(0x78, 0x7a)],
        }],
        Options {
            i: true,
            ..options(mode)
        },
    )?;
    let prepared = input(&[0x42], mode)?;
    let events = [
        Start, Visit, Read, Member, Variants, Candidate, Candidate, Accept,
    ];
    for n in 0..=events.len() {
        provider.0.borrow_mut().clear();
        trace(n as u64, &events[..n], |meter| {
            outcome(
                attempt(&p, &prepared, 0, &provider, meter),
                if n == events.len() {
                    matched_one(true)
                } else {
                    Err(Error::Resource(Resource::Fuel))
                },
            )
        })?;
        if n >= 5 {
            check(*provider.0.borrow() == [Call::Group(mode, 0x42)])?;
        } else {
            check(provider.0.borrow().is_empty())?;
        }
    }
    let sensitive = program(
        &[Class {
            negate: false,
            members: &[Member::Range(0x61, 0x63), Member::Range(0x78, 0x7a)],
        }],
        options(mode),
    )?;
    provider.0.borrow_mut().clear();
    exact(
        attempt,
        &sensitive,
        &input(&[0x62], mode)?,
        0,
        &provider,
        &[Start, Visit, Read, Member, Candidate, Accept],
        matched_one(true),
    )?;
    check(provider.0.borrow().is_empty())?;
    exact(
        attempt,
        &p,
        &prepared,
        1,
        &provider,
        &[Start, Visit, Read],
        Ok(None),
    )?;
    check(provider.0.borrow().is_empty())?;
    for (endpoint, count) in [
        (0x345, 1),
        (0x399, 2),
        (0x3b9, 3),
        (0x1fbe, 4),
        (0x10ffff, 4),
    ] {
        // The fifth row has no equivalent in range; only the candidate tests remain.
        for negate in [false, true] {
            let yes = (endpoint != 0x10ffff) != negate;
            let p = program(
                &[Class {
                    negate,
                    members: &[Member::Range(endpoint, endpoint)],
                }],
                Options {
                    i: true,
                    ..options(mode)
                },
            )?;
            let mut events = vec![Start, Visit, Read, Member, Variants];
            events.extend(vec![Candidate; count]);
            if yes {
                events.push(Accept);
            }
            exact(
                attempt,
                &p,
                &input(&[0x399], mode)?,
                0,
                &provider,
                &events,
                matched_one(yes),
            )?;
        }
    }
    let p = program(
        &[Class {
            negate: false,
            members: &[Member::Range(0x10ffff, 0x10ffff)],
        }],
        Options {
            i: true,
            ..options(mode)
        },
    )?;
    exact(
        attempt,
        &p,
        &input(&[0x42], mode)?,
        0,
        &provider,
        &[Start, Visit, Read, Member, Variants, Candidate, Candidate],
        Ok(None),
    )?;
    let p = program(
        &[Class {
            negate: false,
            members: &[Member::Range(0x212a, 0x212a)],
        }],
        Options {
            i: true,
            ..options(mode)
        },
    )?;
    exact(
        attempt,
        &p,
        &input(&[0x6b], mode)?,
        0,
        &provider,
        &[
            Start, Visit, Read, Member, Variants, Candidate, Candidate, Candidate, Accept,
        ],
        matched_one(true),
    )?;
    for (ch, yes, count) in [
        (0x61, true, 1),
        (0x39, true, 2),
        (0x31, true, 2),
        (0x35, false, 2),
    ] {
        let p = program(
            &[Class {
                negate: false,
                members: &[
                    Member::NotSet(Set::Digit),
                    Member::Range(0x39, 0x39),
                    Member::Range(0x31, 0x31),
                ],
            }],
            options(mode),
        )?;
        let mut events = vec![Start, Visit, Read, Member];
        if count == 2 {
            events.extend([Member, Candidate]);
        }
        if ch == 0x31 || ch == 0x35 {
            events.extend([Member, Candidate]);
        }
        if yes {
            events.push(Accept);
        }
        exact(
            attempt,
            &p,
            &input(&[ch], mode)?,
            0,
            &Identity,
            &events,
            matched_one(yes),
        )?;
    }
    for negate in [false, true] {
        let p = program(
            &[Class {
                negate,
                members: &[],
            }],
            options(mode),
        )?;
        let mut events = vec![Start, Visit, Read];
        if negate {
            events.push(Accept);
        }
        exact(
            attempt,
            &p,
            &prepared,
            0,
            &Identity,
            &events,
            matched_one(negate),
        )?;
    }
    Ok(())
}

// check: REMATCH-SET-1, REMATCH-CASE-1, REMATCH-ATOM-1
#[test]
fn sets_and_unicode_word_controls() -> Result<(), &'static str> {
    let spaces = [
        0x9, 0xa, 0xb, 0xc, 0xd, 0x20, 0xa0, 0x1680, 0x2000, 0x2001, 0x2002, 0x2003, 0x2004,
        0x2005, 0x2006, 0x2007, 0x2008, 0x2009, 0x200a, 0x2028, 0x2029, 0x202f, 0x205f, 0x3000,
        0xfeff,
    ];
    for (set, yes, candidates) in [
        (Set::Space, true, &spaces[..]),
        (
            Set::Space,
            false,
            &[
                0x8, 0xe, 0x1f, 0x21, 0x85, 0x9f, 0xa1, 0x167f, 0x1681, 0x180e, 0x1fff, 0x200b,
                0x2027, 0x202a, 0x202e, 0x2030, 0x205e, 0x2060, 0x2fff, 0x3001, 0xfefe, 0xff00,
            ][..],
        ),
        (Set::Digit, true, &[0x30, 0x31, 0x39][..]),
        (Set::Digit, false, &[0x2f, 0x3a, 0x660, 0xff10][..]),
        (
            Set::Word,
            true,
            &[0x30, 0x39, 0x41, 0x5a, 0x5f, 0x61, 0x7a][..],
        ),
        (
            Set::Word,
            false,
            &[
                0x2f, 0x3a, 0x40, 0x5b, 0x5e, 0x60, 0x7b, 0x212a, 0x17f, 0xd800,
            ][..],
        ),
    ] {
        for &ch in candidates {
            anchored(
                &[Class {
                    negate: false,
                    members: &[Member::Set(set)],
                }],
                &[ch],
                0,
                options(Mode::Unit),
                matched_one(yes),
            )?;
        }
    }
    for mode in [Mode::Unit, Mode::Unicode] {
        for i in [false, true] {
            let opts = Options { i, ..options(mode) };
            let unicode_fold = i && mode == Mode::Unicode;
            for ch in [0x212a, 0x17f] {
                let prepared = input(&[ch], mode)?;
                let provider = Witness::default();
                for (member, negate, yes) in [
                    (Member::Range(0x61, 0x7a), false, unicode_fold),
                    (Member::Range(0x61, 0x7a), true, !unicode_fold),
                    (Member::Set(Set::Word), false, unicode_fold),
                    (Member::NotSet(Set::Word), false, !unicode_fold),
                ] {
                    let p = program(
                        &[Class {
                            negate,
                            members: &[member],
                        }],
                        opts,
                    )?;
                    provider.0.borrow_mut().clear();
                    outcome(
                        attempt(&p, &prepared, 0, &provider, &mut Meter::new(20, None)),
                        matched_one(yes),
                    )?;
                    match member {
                        Member::Range(_, _) if i => {
                            check(*provider.0.borrow() == [Call::Group(mode, u32::from(ch))])?
                        }
                        Member::Set(_) | Member::NotSet(_) if unicode_fold => {
                            check(*provider.0.borrow() == [Call::Canon(mode, u32::from(ch))])?
                        }
                        _ => check(provider.0.borrow().is_empty())?,
                    }
                }
            }
        }
    }
    let mode = Mode::Unicode;
    let p = program(
        &[Class {
            negate: false,
            members: &[Member::Set(Set::Word)],
        }],
        Options {
            i: true,
            ..options(mode)
        },
    )?;
    let provider = Witness::default();
    exact(
        attempt,
        &p,
        &input(&[0x61], mode)?,
        0,
        &provider,
        &[Start, Visit, Read, Member, Accept],
        matched_one(true),
    )?;
    check(provider.0.borrow().is_empty())?;
    Ok(())
}

// check: REMATCH-ATOM-1, REMATCH-ASSERT-1, REMATCH-CASE-1, REMATCH-WORK-1
#[test]
fn dot_anchors_and_adjacent_word_boundaries() -> Result<(), &'static str> {
    let mode = Mode::Unicode;
    let opts = options(mode);
    for ch in [0xa, 0xd, 0x2028, 0x2029, 0x85, 0x61] {
        let prepared = input(&[ch, ch], mode)?;
        let terminator = matches!(ch, 0xa | 0xd | 0x2028 | 0x2029);
        for s in [false, true] {
            let p = program(&[Dot], Options { s, ..opts })?;
            let yes = s || !terminator;
            let mut events = vec![Start, Visit, Read];
            if yes {
                events.push(Accept);
            }
            exact(
                attempt,
                &p,
                &prepared,
                0,
                &Identity,
                &events,
                matched_one(yes),
            )?;
        }
        for (term, edge) in [(Begin, 0), (End, 2)] {
            for m in [false, true] {
                let p = program(&[term], Options { m, ..opts })?;
                exact(
                    attempt,
                    &p,
                    &prepared,
                    edge,
                    &Identity,
                    &[Start, Visit, Accept],
                    Ok(Some((span(edge, edge), &[]))),
                )?;
                let mut events = vec![Start, Visit];
                if m {
                    events.push(Read);
                }
                let yes = m && terminator;
                if yes {
                    events.push(Accept);
                }
                exact(
                    attempt,
                    &p,
                    &prepared,
                    1,
                    &Identity,
                    &events,
                    Ok(yes.then_some((span(1, 1), &[][..]))),
                )?;
            }
        }
    }
    anchored(
        &[Begin],
        &[0xd, 0xa, 0x78],
        2,
        Options { m: true, ..opts },
        Ok(Some((span(2, 2), &[]))),
    )?;
    anchored(&[End], &[0x78, 0xa], 1, opts, Ok(None))?;
    for negate in [false, true] {
        let p = program(&[WordBoundary { negate }], opts)?;
        for (chars, start, boundary) in [
            (&[][..], 0, false),
            (&[0x61][..], 0, true),
            (&[0x61][..], 1, true),
            (&[0x61, 0x21][..], 1, true),
            (&[0x61, 0x5f][..], 1, false),
        ] {
            let yes = boundary != negate;
            let mut events = vec![Start, Visit, Read, Read];
            if yes {
                events.push(Accept);
            }
            exact(
                attempt,
                &p,
                &input(chars, mode)?,
                start,
                &Identity,
                &events,
                Ok(yes.then_some((span(start, start), &[][..]))),
            )?;
        }
    }
    let p = program(
        &[WordBoundary { negate: true }],
        Options { i: true, ..opts },
    )?;
    let prepared = input(&[0x212a, 0x17f], mode)?;
    let provider = Witness::default();
    trace(5, &[Start, Visit, Read, Read, Accept], |meter| {
        outcome(
            attempt(&p, &prepared, 1, &provider, meter),
            Ok(Some((span(1, 1), &[]))),
        )
    })?;
    check(*provider.0.borrow() == [Call::Canon(mode, 0x212a), Call::Canon(mode, 0x17f)])?;
    Ok(())
}

// check: REMATCH-WORK-1, REMATCH-ORDER-1
#[test]
fn cumulative_meter_short_trace_and_fresh_attempts() -> Result<(), &'static str> {
    let opts = options(Mode::Unit);
    trace(
        16,
        &[
            ValidateTerm,
            BuildTerm,
            Decode,
            Start,
            Visit,
            Accept,
            Start,
            Visit,
            Accept,
        ],
        |meter| {
            let p = compile(&[Empty], opts, meter).map_err(|_| "unexpected compile failure")?;
            let prepared =
                prepare(&[0x61], opts.mode, meter).map_err(|_| "unexpected prepare failure")?;
            for boundary in 0..=1 {
                outcome(
                    attempt(&p, &prepared, boundary, &Identity, meter),
                    Ok(Some((span(boundary, boundary), &[]))),
                )?;
            }
            Ok(())
        },
    )?;
    let mut buf = [Emit; 5];
    {
        let meter = Meter::new(100, Some(&mut buf));
        check(meter.spent() == 0 && meter.remaining() == 100)?;
    }
    check(buf == [Emit; 5])?;
    let end = {
        let mut meter = Meter::new(19, Some(&mut buf[..3]));
        let p = compile(
            &[
                Alt,
                Seq,
                Capture,
                literal(b'a'),
                literal(b'b'),
                literal(b'c'),
            ],
            opts,
            &mut meter,
        )
        .map_err(|_| "unexpected compile failure")?;
        check(meter.spent() == 12 && meter.remaining() == 7)?;
        let prepared = prepare(&[0x61, 0x63], opts.mode, &mut meter)
            .map_err(|_| "unexpected prepare failure")?;
        check(meter.spent() == 14 && meter.remaining() == 5)?;
        outcome(
            search(&p, &prepared, 0, &Identity, &mut meter),
            Err(Error::Resource(Resource::Fuel)),
        )?;
        check(meter.spent() == 19 && meter.remaining() == 0)?;
        prepared
    };
    check(buf == [ValidateTerm, ValidateTerm, ValidateTerm, Emit, Emit])?;
    let p = program(
        &[
            Alt,
            Seq,
            Capture,
            literal(b'a'),
            literal(b'b'),
            literal(b'c'),
        ],
        opts,
    )?;
    let events = [
        Start, Init, Visit, Fork, Visit, Visit, Visit, Read, Compare, Save, Visit, Read, Compare,
        Resume, Visit, Read, Compare, Start, Init, Visit, Fork, Visit, Visit, Visit, Read, Compare,
        Resume, Visit, Read, Compare, Accept, Emit,
    ];
    exact(
        search,
        &p,
        &end,
        0,
        &Identity,
        &events,
        Ok(Some((span(1, 2), &[None]))),
    )
}

// check: REMATCH-SCRATCH-1, REMATCH-REPEAT-1, REMATCH-WORK-1
#[test]
fn choice_quota_precedes_saving_and_lazy_can_accept() -> Result<(), &'static str> {
    let opts = options(Mode::Unit);
    let prepared = input(&vec![0x61; 4096], opts.mode)?;
    let greedy = program(&[repeat(0, None, false), literal(b'a')], opts)?;
    let mut expected = vec![Start, Visit, Repeat];
    for _ in 0..4096 {
        expected.extend([Fork, Enter, Visit, Read, Compare, Progress, Repeat]);
    }
    expected.push(Fork);
    check(expected.len() == 28_676)?;
    for n in [
        expected.len() - 2,
        expected.len() - 1,
        expected.len(),
        expected.len() + 1,
    ] {
        let error = if n < expected.len() {
            Resource::Fuel
        } else {
            Resource::Scratch
        };
        trace(n as u64, &expected[..n.min(expected.len())], |meter| {
            outcome(
                attempt(&greedy, &prepared, 0, &Identity, meter),
                Err(Error::Resource(error)),
            )
        })?;
    }
    let lazy = program(&[repeat(0, None, true), literal(b'a')], opts)?;
    exact(
        attempt,
        &lazy,
        &prepared,
        0,
        &Identity,
        &[Start, Visit, Repeat, Fork, Accept],
        Ok(Some((span(0, 0), &[]))),
    )?;
    let finite = program(&[repeat(0, Some(4096), false), literal(b'a')], opts)?;
    expected.pop();
    expected.push(Accept);
    trace(expected.len() as u64, &expected, |meter| {
        outcome(
            attempt(&finite, &prepared, 0, &Identity, meter),
            Ok(Some((span(0, 4096), &[]))),
        )
    })
}
