#![forbid(unsafe_code)]

use std::cell::RefCell;

use pigiron_regexp_matcher_modifiers_v4::{self as matcher, *};
use pigiron_regexp_matcher_properties_v3 as previous;
use pigiron_regexp_modifier_prefix::parse_prefix;
use pigiron_regexp_property_data::{resolve_lone, resolve_pair};

const FAILURE: &str = "specgraph assertion";
type Check = Result<(), &'static str>;
type Outcome = Result<Option<(Span, Vec<Option<Span>>)>, Error>;
use ClassMember::{Property, Range};
use Event::*;
use Term::{Alt, Begin, Capture as C, Dot, Empty as E, End, Seq};

fn check(condition: bool) -> Check {
    condition.then_some(()).ok_or(FAILURE)
}

fn options(flags: &str) -> Options {
    Options {
        mode: if flags.contains('u') {
            Mode::Unicode
        } else {
            Mode::Unit
        },
        i: flags.contains('i'),
        m: flags.contains('m'),
        s: flags.contains('s'),
    }
}

fn scope(flags: &str) -> Term<'static> {
    let suffix: Vec<_> = flags.bytes().chain([b':']).map(u32::from).collect();
    let prefix = parse_prefix(&suffix, || Ok::<(), ()>(()))
        .expect("modifier parser fixture")
        .expect("modifier prefix fixture");
    Term::Scope(prefix.modifiers)
}

fn literal(ch: char) -> Term<'static> {
    Term::Literal(u32::from(ch))
}

fn refer(slot: u32) -> Term<'static> {
    Term::Backreference { slot }
}

fn look(negate: bool) -> Term<'static> {
    Term::LookAhead { negate }
}

fn word_boundary(negate: bool) -> Term<'static> {
    Term::WordBoundary { negate }
}

fn repeat(min: u32, max: Option<u32>) -> Term<'static> {
    Term::Repeat {
        min,
        max,
        lazy: false,
    }
}

fn class(members: &[ClassMember]) -> Term<'_> {
    Term::Class {
        negate: false,
        members,
    }
}

fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn prop(spelling: &str, negate: bool) -> ClassMember {
    let property = if let Some((name, value)) = spelling.split_once('=') {
        resolve_pair(&units(name), &units(value))
    } else {
        resolve_lone(&units(spelling))
    }
    .expect("property resolver fixture");
    Property { property, negate }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Canon(Mode, u32),
    Variants(Mode, u32),
}
use Call::Canon;

#[derive(Default)]
struct Recording(RefCell<Vec<Call>>);

// Unicode 16 answers for the equivalence classes exercised by these checks.
// All other inputs in the checks either have singleton classes or never call
// this provider. Keep the observation in the wrapper, not in the table.
impl Canonicalize16 for Recording {
    fn canonicalize(&self, mode: Mode, ch: u32) -> u32 {
        self.0.borrow_mut().push(Canon(mode, ch));
        match (mode, ch) {
            (Mode::Unit, 97..=122) => ch - 32,
            (Mode::Unicode, 65..=90) => ch + 32,
            (Mode::Unicode, 0x212a) => 0x6b,
            (Mode::Unicode, 0x017f) => 0x73,
            (Mode::Unicode, 0x1e9e) => 0x00df,
            (Mode::Unicode, 0x10400..=0x10427) => ch + 0x28,
            _ => ch,
        }
    }

    fn variants(&self, mode: Mode, ch: u32, out: &mut [u32; 4]) -> usize {
        self.0.borrow_mut().push(Call::Variants(mode, ch));
        let lower = match ch {
            65..=90 => ch + 32,
            0x212a if mode == Mode::Unicode => 0x6b,
            0x017f if mode == Mode::Unicode => 0x73,
            _ => ch,
        };
        match (mode, lower) {
            (Mode::Unicode, 0x00df | 0x1e9e) => {
                *out = [0x00df, 0x1e9e, 0, 0];
                2
            }
            (Mode::Unicode, 0x6b) => {
                *out = [0x4b, 0x6b, 0x212a, 0];
                3
            }
            (Mode::Unicode, 0x73) => {
                *out = [0x53, 0x73, 0x017f, 0];
                3
            }
            (_, 97..=122) => {
                *out = [lower - 32, lower, 0, 0];
                2
            }
            (Mode::Unicode, 0x10400..=0x10427) => {
                *out = [ch, ch + 0x28, 0, 0];
                2
            }
            (Mode::Unicode, 0x10428..=0x1044f) => {
                *out = [ch - 0x28, ch, 0, 0];
                2
            }
            _ => {
                *out = [ch, 0, 0, 0];
                1
            }
        }
    }
}

fn budgets(n: usize) -> Vec<usize> {
    if n > 256 {
        vec![0, n - 2, n - 1, n, n + 1]
    } else {
        (0..=n + 1).collect()
    }
}

fn inspect<T: PartialEq>(
    events: &[Event],
    expected: Result<T, Error>,
    mut run: impl FnMut(&mut Meter<'_>, usize) -> Result<T, Error>,
) -> Check {
    let n = events.len();
    for fuel in budgets(n) {
        let spent = n.min(fuel);
        let wanted = if fuel < n {
            &Err(Error::Resource(Resource::Fuel))
        } else {
            &expected
        };
        for capacity in [None, Some(0), Some(n / 2), Some(n + 2)] {
            let mut trace = vec![Decode; capacity.unwrap_or(0)];
            // Choose a sentinel different from every event of the Decode witnesses.
            let sentinel = if events.contains(&Decode) {
                Emit
            } else {
                Decode
            };
            trace.fill(sentinel);
            let mut meter = Meter::new(fuel as u64, capacity.map(|_| trace.as_mut_slice()));
            check(meter.spent() == 0 && meter.remaining() == fuel as u64)?;
            check(&run(&mut meter, spent) == wanted)?;
            check(meter.spent() == spent as u64 && meter.remaining() == (fuel - spent) as u64)?;
            let recorded = trace.len().min(spent);
            check(trace[..recorded] == events[..recorded])?;
            check(trace[recorded..].iter().all(|event| *event == sentinel))?;
        }
    }
    Ok(())
}

fn compile_case(
    terms: &[Term<'_>],
    flags: &str,
    trace: &[Event],
    expected: Result<(), Error>,
) -> Check {
    inspect(trace, expected, |meter, _| {
        compile(terms, options(flags), meter).map(drop)
    })
}

fn snapshot(result: Result<Option<Matched>, Error>) -> Outcome {
    result.map(|matched| matched.map(|m| (m.span(), m.captures().to_vec())))
}

fn hit(start: u32, end: u32, captures: &[Option<Span>]) -> Outcome {
    Ok(Some((Span { start, end }, captures.to_vec())))
}

fn input_case(
    terms: &[Term<'_>],
    flags: &str,
    source: &[u16],
    start: u32,
    searching: bool,
    trace: &[Event],
    expected: Outcome,
    calls: &[(usize, Call)],
) -> Check {
    let opts = options(flags);
    let mut setup = Meter::new(4_000_000, None);
    let program = compile(terms, opts, &mut setup).map_err(|_| "compile fixture")?;
    let input = prepare(source, opts.mode, &mut setup).map_err(|_| "prepare fixture")?;
    let mut calls_correct = true;
    inspect(trace, expected, |meter, spent| {
        let provider = Recording::default();
        let run = if searching { search } else { attempt };
        let observed = snapshot(run(&program, &input, start, &provider, meter));
        let expected = calls
            .iter()
            .take_while(|(event, _)| *event <= spent)
            .map(|(_, c)| *c);
        calls_correct &= provider.0.into_inner().into_iter().eq(expected);
        observed
    })?;
    check(calls_correct)
}

use Event::{
    BuildMember as BM, BuildTerm as BT, ValidateMember as VM, ValidateReference as VR,
    ValidateTerm as VT,
};

// check: REMSCOPE-PARSE-1, REMSCOPE-BUILD-1, REMSCOPE-SCOPE-1, REMSCOPE-WORK-1
#[test]
fn v01_through_v09_compile() -> Check {
    let s = scope("i");
    let bad = [Range(9, 0)];
    let good = [Range(97, 122)];
    let ll = [prop("Ll", false)];
    let invalid = Err(Error::InvalidProgram);
    let deferred = Term::Deferred(Feature::Modifiers);
    let rows: &[(&[Term<'_>], &[Event], Result<(), Error>)] = &[
        (&[], &[], invalid),
        (&[s], &[VT], invalid),
        (&[s, E], &[VT, VT, BT, BT], Ok(())),
        (&[s, E, class(&bad)], &[VT; 3], invalid),
        (
            &[Seq, deferred, s, class(&bad)],
            &[VT, VT, VT, VT, VM],
            invalid,
        ),
        (
            &[Seq, deferred, s, refer(0)],
            &[VT, VT, VT, VT, VR],
            invalid,
        ),
        (
            &[Seq, deferred, s, E],
            &[VT; 4],
            Err(Error::Deferred(Feature::Modifiers)),
        ),
        (
            &[Seq, s, repeat(65536, None), E, deferred],
            &[VT; 5],
            Err(Error::Deferred(Feature::RepeatBound)),
        ),
        (
            &[Seq, refer(0), s, C, class(&good)],
            &[VT, VT, VT, VT, VT, VM, VR, BT, BT, BT, BT, BT, BM],
            Ok(()),
        ),
        (&[s, class(&ll)], &[VT, VT, VM], invalid),
    ];
    for (terms, trace, result) in rows {
        compile_case(terms, "", trace, *result)?;
    }
    Ok(())
}

// check: REMSCOPE-LIMIT-1, REMSCOPE-STORAGE-1, REMSCOPE-SCOPE-2
#[test]
fn v10_v11_v12_v32_program_shape() -> Check {
    let s = scope("i");
    let limit = Err(Error::Resource(Resource::Program));
    let terms: Vec<_> = std::iter::repeat_n(s, 1023).chain([E]).collect();
    compile_case(
        &terms,
        "",
        &[vec![VT; 1024], vec![BT; 1024]].concat(),
        Ok(()),
    )?;
    input_case(
        &terms,
        "",
        &[],
        0,
        false,
        &[vec![Start], vec![Visit; 1024], vec![Accept]].concat(),
        hit(0, 0, &[]),
        &[],
    )?;
    compile_case(&[&[s][..], &terms].concat(), "", &[], limit)?;
    let captures: Vec<_> = [s]
        .into_iter()
        .chain(std::iter::repeat_n(C, 64))
        .chain([E])
        .collect();
    compile_case(
        &captures,
        "",
        &[vec![VT; 66], vec![BT; 66]].concat(),
        Ok(()),
    )?;
    let too_many_captures: Vec<_> = [s]
        .into_iter()
        .chain(std::iter::repeat_n(C, 65))
        .chain([E])
        .collect();
    compile_case(&too_many_captures, "", &[VT; 66], limit)?;
    let members = vec![Range(9, 0); 1025];
    compile_case(&[s, class(&members)], "", &[VT; 2], limit)?;
    let members = vec![Range(0, 9); 1024];
    compile_case(
        &[s, class(&members)],
        "",
        &[vec![VT; 2], vec![VM; 1024], vec![BT; 2], vec![BM; 1024]].concat(),
        Ok(()),
    )
}

fn decode_case(source: &[u16], mode: Mode, offsets: &[u32]) -> Check {
    let expected: Vec<_> = offsets.iter().copied().map(Some).chain([None]).collect();
    let length = (offsets.len() - 1) as u32;
    inspect(
        &vec![Decode; length as usize],
        Ok((length, length == 0, expected)),
        |meter, _| {
            prepare(source, mode, meter).map(|input| {
                (
                    input.len(),
                    input.is_empty(),
                    (0..=length + 1).map(|k| input.unit_offset(k)).collect(),
                )
            })
        },
    )
}

// check: REMSCOPE-UTF16-1, REMSCOPE-LIMIT-1
#[test]
fn v13_utf16_boundaries() -> Check {
    decode_case(&[0xd801, 0xdc28, 0xd800], Mode::Unicode, &[0, 2, 3])?;
    decode_case(&[0xd801, 0xdc28, 0xd800], Mode::Unit, &[0, 1, 2, 3])?;
    decode_case(&[], Mode::Unit, &[0])?;
    let source = vec![0; 1_048_577];
    inspect(&[], Err(Error::Resource(Resource::Input)), |meter, _| {
        prepare(&source, Mode::Unit, meter).map(drop)
    })?;
    let mut meter = Meter::new(1_048_576, None);
    let input = prepare(&source[..1_048_576], Mode::Unit, &mut meter).map_err(|_| FAILURE)?;
    check(
        input.len() == 1_048_576
            && input.unit_offset(input.len()) == Some(1_048_576)
            && meter.remaining() == 0,
    )
}

// check: REMSCOPE-SCOPE-2, REMSCOPE-WORK-1
#[test]
fn v14_scope_and_cumulative_meter() -> Check {
    let terms = [scope("i"), E];
    input_case(
        &terms,
        "",
        &[],
        0,
        false,
        &[Start, Visit, Visit, Accept],
        hit(0, 0, &[]),
        &[],
    )?;
    inspect(
        &[VT, VT, BT, BT, Start, Visit, Visit, Accept],
        hit(0, 0, &[]),
        |meter, _| {
            let input = prepare(&[], Mode::Unit, meter)?;
            let program = compile(&terms, options(""), meter)?;
            snapshot(attempt(&program, &input, 0, &Recording::default(), meter))
        },
    )
}

// check: REMSCOPE-SCOPE-1, REMSCOPE-SCOPE-2, REMSCOPE-ORDER-1, REMSCOPE-REPEAT-1, REMSCOPE-ATOM-1
#[test]
fn v15_v16_scoped_dot_and_reentry() -> Check {
    input_case(
        &[Seq, scope("s"), Alt, Seq, Dot, Dot, Dot, literal('X')],
        "",
        &units("\nX"),
        0,
        false,
        &[
            Start, Visit, Visit, Visit, Fork, Visit, Visit, Read, Visit, Read, Visit, Read, Resume,
            Visit, Read, Visit, Read, Compare, Accept,
        ],
        hit(0, 2, &[]),
        &[],
    )?;
    let terms = [Seq, repeat(2, Some(2)), scope("s"), Dot, Dot];
    let trace = [
        Start, Visit, Visit, Repeat, Enter, Visit, Visit, Read, Progress, Repeat, Enter, Visit,
        Visit, Read, Progress, Repeat, Visit, Read, Accept,
    ];
    input_case(
        &terms,
        "",
        &units("\n\nx"),
        0,
        false,
        &trace,
        hit(0, 3, &[]),
        &[],
    )?;
    input_case(
        &terms,
        "",
        &units("\n\n\n"),
        0,
        false,
        &trace[..trace.len() - 1],
        Ok(None),
        &[],
    )
}

// check: REMSCOPE-ASSERTION-1, REMSCOPE-CASE-1, REMSCOPE-SCOPE-2, REMSCOPE-TERMINATE-1
#[test]
fn v17_v18_assertion_scope_resolution() -> Check {
    let unit = Mode::Unit;
    input_case(
        &[
            Seq,
            look(false),
            scope("i"),
            Alt,
            literal('a'),
            literal('b'),
            literal('a'),
        ],
        "",
        &units("A"),
        0,
        false,
        &[
            Start,
            Visit,
            Visit,
            LookEnter,
            Visit,
            Visit,
            Fork,
            Visit,
            Read,
            Compare,
            LookDiscard,
            LookPass,
            Visit,
            Read,
            Compare,
        ],
        Ok(None),
        &[(10, Canon(unit, 65)), (10, Canon(unit, 97))],
    )?;
    input_case(
        &[Seq, look(true), scope("-i"), literal('a'), literal('a')],
        "i",
        &units("A"),
        0,
        false,
        &[
            Start, Visit, Visit, LookEnter, Visit, Visit, Read, Compare, LookFail, Visit, Read,
            Compare, Accept,
        ],
        hit(0, 1, &[]),
        &[(12, Canon(unit, 65)), (12, Canon(unit, 97))],
    )
}

// check: REMSCOPE-REFERENCE-1, REMSCOPE-CAPTURE-1, REMSCOPE-SCOPE-1
#[test]
fn v19_reference_use_site_options() -> Check {
    input_case(
        &[Seq, C, literal('k'), Seq, scope("i"), refer(0), refer(0)],
        "u",
        &[0x6b, 0x212a, 0x6b],
        0,
        false,
        &[
            Start, Init, Visit, Visit, Visit, Read, Compare, Save, Visit, Visit, Visit, RefSlot,
            RefPair, Visit, RefSlot, RefPair, Accept, Emit,
        ],
        hit(0, 3, &[Some(Span { start: 0, end: 1 })]),
        &[
            (13, Canon(Mode::Unicode, 0x6b)),
            (13, Canon(Mode::Unicode, 0x212a)),
        ],
    )
}

// check: REMSCOPE-ATOM-1, REMSCOPE-CASE-1, REMSCOPE-PROPERTY-1, REMSCOPE-PROPERTYWORK-1, REMSCOPE-UTF16-1
#[test]
fn v20_v21_v24_ordered_folded_class_candidates() -> Check {
    let range = [Range(0x10400, 0x10400)];
    let dsrt = [prop("sc=Dsrt", false)];
    let not_ll = [prop("Ll", true)];
    let lu = [prop("Lu", false)];
    let trace = [
        Start, Visit, Visit, Visit, Read, Member, Variants, Candidate, Visit, Visit, Read, Member,
        Candidate, Accept,
    ];
    let rows = [
        (
            &range,
            &dsrt,
            "u",
            &[0xd801, 0xdc28, 0xd801, 0xdc28][..],
            0x10428,
        ),
        (&not_ll, &lu, "iu", &[0x61, 0x41], 0x61),
        (&lu, &lu, "u", &[0xd801, 0xdc28, 0xd801, 0xdc00], 0x10428),
    ];
    for (first, second, flags, source, queried) in rows {
        input_case(
            &[Seq, scope("i"), class(first), scope("-i"), class(second)],
            flags,
            source,
            0,
            false,
            &trace,
            hit(0, 2, &[]),
            &[(7, Call::Variants(Mode::Unicode, queried))],
        )?;
        if source.len() == 4 {
            decode_case(source, Mode::Unicode, &[0, 2, 4])?;
        }
    }
    Ok(())
}

// check: REMSCOPE-SET-1, REMSCOPE-ASSERT-1, REMSCOPE-CASE-1, REMSCOPE-SCOPE-1
#[test]
fn v22_v23_scoped_boundary_predicates() -> Check {
    let word = [ClassMember::Set(Set::Word)];
    input_case(
        &[
            Seq,
            scope("i"),
            Seq,
            word_boundary(false),
            class(&word),
            scope("-i"),
            word_boundary(true),
        ],
        "u",
        &[0x212a],
        0,
        false,
        &[
            Start, Visit, Visit, Visit, Visit, Read, Read, Visit, Read, Member, Visit, Visit, Read,
            Read, Accept,
        ],
        hit(0, 1, &[]),
        &[
            (7, Canon(Mode::Unicode, 0x212a)),
            (10, Canon(Mode::Unicode, 0x212a)),
        ],
    )?;
    input_case(
        &[Seq, scope("-m"), Begin, End],
        "m",
        &units("\na"),
        1,
        false,
        &[Start, Visit, Visit, Visit],
        Ok(None),
        &[],
    )?;
    input_case(
        &[Seq, scope("m"), Begin, End],
        "",
        &units("\na"),
        1,
        false,
        &[Start, Visit, Visit, Visit, Read, Visit],
        Ok(None),
        &[],
    )
}

fn observe(
    terms: &[Term<'_>],
    flags: &str,
    source: &[u16],
    start: u32,
    searching: bool,
) -> Result<(Outcome, Vec<Event>, Vec<Call>), &'static str> {
    let opts = options(flags);
    let mut setup = Meter::new(4_000_000, None);
    let program = compile(terms, opts, &mut setup).map_err(|_| "compile fixture")?;
    let input = prepare(source, opts.mode, &mut setup).map_err(|_| "prepare fixture")?;
    let mut trace = vec![Decode; 10_000];
    let provider = Recording::default();
    let mut meter = Meter::new(1_000_000, Some(&mut trace));
    let run = if searching { search } else { attempt };
    let outcome = snapshot(run(&program, &input, start, &provider, &mut meter));
    let spent = meter.spent() as usize;
    trace.truncate(spent);
    Ok((outcome, trace, provider.0.into_inner()))
}

// check: REMSCOPE-SCOPE-1, REMSCOPE-SCOPE-2, REMSCOPE-CASE-1, REMSCOPE-ORDER-1, REMSCOPE-ASSERT-1
#[test]
fn v25_v26_v27_lexical_siblings() -> Check {
    let terms = [
        Seq,
        scope("i"),
        Seq,
        literal('a'),
        Seq,
        scope("-i"),
        literal('b'),
        literal('c'),
        literal('d'),
    ];
    let unit = Mode::Unit;
    let (outcome, _, calls) = observe(&terms, "", &units("AbCd"), 0, false)?;
    check(
        outcome == hit(0, 4, &[])
            && calls
                == [
                    Canon(unit, 65),
                    Canon(unit, 97),
                    Canon(unit, 67),
                    Canon(unit, 99),
                ],
    )?;
    for source in ["ABCd", "AbCD"] {
        check(observe(&terms, "", &units(source), 0, false)?.0 == Ok(None))?;
    }
    let terms = [
        Alt,
        scope("i"),
        Seq,
        literal('a'),
        literal('b'),
        literal('a'),
    ];
    for (source, expected) in [("a", hit(0, 1, &[])), ("A", Ok(None))] {
        let (outcome, trace, _) = observe(&terms, "", &units(source), 0, false)?;
        check(
            outcome == expected
                && trace
                    .windows(5)
                    .any(|w| w == [Read, Resume, Visit, Read, Compare]),
        )?;
    }
    let terms = [
        Seq,
        scope("m"),
        Seq,
        Begin,
        Seq,
        literal('a'),
        End,
        Seq,
        literal('\n'),
        End,
    ];
    input_case(
        &terms,
        "",
        &units("a\n"),
        0,
        false,
        &[
            Start, Visit, Visit, Visit, Visit, Visit, Visit, Read, Compare, Visit, Read, Visit,
            Visit, Read, Compare, Visit, Accept,
        ],
        hit(0, 2, &[]),
        &[],
    )
}

// check: REMSCOPE-REFERENCE-1, REMSCOPE-CAPTURE-1, REMSCOPE-REPEAT-1, REMSCOPE-ASSERTION-1, REMSCOPE-UTF16-1
#[test]
fn v28_v29_v30_capture_and_retry() -> Check {
    let terms = [Seq, scope("i"), C, literal('k'), scope("-i"), refer(0)];
    let (outcome, _, calls) = observe(&terms, "u", &units("Kk"), 0, false)?;
    check(outcome == Ok(None) && calls == [Canon(Mode::Unicode, 75), Canon(Mode::Unicode, 107)])?;
    check(
        observe(&terms, "u", &units("KK"), 0, false)?.0
            == hit(0, 2, &[Some(Span { start: 0, end: 1 })]),
    )?;
    let terms = [
        repeat(2, Some(2)),
        scope("i"),
        Alt,
        Seq,
        C,
        literal('a'),
        literal('x'),
        C,
        literal('b'),
    ];
    let (outcome, trace, _) = observe(&terms, "", &units("AxB"), 0, false)?;
    check(outcome == hit(0, 3, &[None, Some(Span { start: 2, end: 3 })]))?;
    check(
        trace
            .windows(3)
            .filter(|w| *w == [Enter, Clear, Clear])
            .count()
            == 2
            && trace.iter().filter(|e| **e == Resume).count() == 1,
    )?;
    let dsrt = [prop("sc=Dsrt", false)];
    let terms = [look(false), scope("i"), C, class(&dsrt)];
    let source = [0xd801, 0xdc28];
    check(
        observe(&terms, "u", &source, 0, false)?.0 == hit(0, 0, &[Some(Span { start: 0, end: 1 })]),
    )?;
    decode_case(&source, Mode::Unicode, &[0, 2])?;
    check(observe(&terms, "u", &source, 1, false)?.0 == Ok(None))?;
    input_case(
        &terms,
        "u",
        &source,
        2,
        false,
        &[],
        Err(Error::Boundary),
        &[],
    )?;
    let mut setup = Meter::new(100, None);
    let program = compile(&terms, options("u"), &mut setup).map_err(|_| "compile fixture")?;
    let input = prepare(&source, Mode::Unit, &mut setup).map_err(|_| "prepare fixture")?;
    inspect(&[], Err(Error::Boundary), |meter, _| {
        snapshot(attempt(&program, &input, 0, &Recording::default(), meter))
    })
}

// check: REMSCOPE-SCRATCH-1, REMSCOPE-TERMINATE-1, REMSCOPE-ORDER-1, REMSCOPE-UTF16-1
#[test]
fn v31_v33_search_and_scratch_abort() -> Check {
    let terms = [repeat(0, None), scope("i"), literal('a')];
    let mut trace = vec![Start, Visit];
    let mut calls = Vec::new();
    for _ in 0..4096 {
        trace.extend([Repeat, Fork, Enter, Visit, Visit, Read, Compare, Progress]);
        calls.extend([(trace.len() - 1, Canon(Mode::Unit, 97)); 2]);
    }
    trace.extend([Repeat, Fork]);
    check(trace.len() == 32772)?;
    for searching in [false, true] {
        input_case(
            &terms,
            "",
            &vec![97; 4096],
            0,
            searching,
            &trace,
            Err(Error::Resource(Resource::Scratch)),
            &calls,
        )?;
    }
    let terms = [scope("i"), literal('b')];
    let trace = [
        Start, Visit, Visit, Read, Compare, Start, Visit, Visit, Read, Compare, Accept,
    ];
    let calls = [
        (5, Canon(Mode::Unit, 97)),
        (5, Canon(Mode::Unit, 98)),
        (10, Canon(Mode::Unit, 66)),
        (10, Canon(Mode::Unit, 98)),
    ];
    input_case(
        &terms,
        "",
        &units("aB"),
        0,
        true,
        &trace,
        hit(1, 2, &[]),
        &calls,
    )?;
    input_case(
        &terms,
        "",
        &units("a"),
        0,
        true,
        &trace[..9],
        Ok(None),
        &calls[..2],
    )
}

#[derive(Clone, Copy)]
struct Atom {
    pattern: Option<u16>,
    fold: bool,
    dot_all: bool,
}

fn model_attempt(atoms: &[Atom], source: &[u16], cursor: usize) -> bool {
    // This oracle models only sequential ASCII literals and dots. Its flags
    // are assigned explicitly to each atom independently of the prefix tree.
    atoms.iter().enumerate().all(|(offset, atom)| {
        let Some(&ch) = source.get(cursor + offset) else {
            return false;
        };
        match atom.pattern {
            None => atom.dot_all || ![10, 13, 0x2028, 0x2029].contains(&ch),
            Some(pattern) if atom.fold => (ch as u8).eq_ignore_ascii_case(&(pattern as u8)),
            Some(pattern) => ch == pattern,
        }
    })
}

fn random(state: &mut u32) -> u32 {
    *state ^= *state << 13;
    *state ^= *state >> 17;
    *state ^= *state << 5;
    *state
}

// check: REMSCOPE-SCOPE-1, REMSCOPE-SCOPE-2, REMSCOPE-ATOM-1, REMSCOPE-ORDER-1
#[test]
fn sequential_scope_oracle() -> Check {
    let mut rng = 0xf834_b45a;
    let alphabet = [b'a', b'A', b'b', b'B', b'\n', b'\r'];
    let modifier = scope("is");
    let remove_i = scope("-i");
    let remove_s = scope("-s");
    for _ in 0..192 {
        let root_i = random(&mut rng) & 1 != 0;
        let root_s = random(&mut rng) & 1 != 0;
        let opts = Options {
            mode: Mode::Unit,
            i: root_i,
            m: false,
            s: root_s,
        };
        let mut next_atom = || {
            if random(&mut rng) & 1 == 0 {
                None
            } else {
                Some(alphabet[(random(&mut rng) % 4) as usize] as u16)
            }
        };
        let patterns = [next_atom(), next_atom(), next_atom(), next_atom()];
        let terms = patterns.map(|p| p.map_or(Dot, |ch| Term::Literal(u32::from(ch))));
        let prefix = [
            Seq, modifier, Seq, terms[0], Seq, remove_i, terms[1], remove_s, terms[2], terms[3],
        ];
        let atoms = [
            Atom {
                pattern: patterns[0],
                fold: true,
                dot_all: true,
            },
            Atom {
                pattern: patterns[1],
                fold: false,
                dot_all: true,
            },
            Atom {
                pattern: patterns[2],
                fold: true,
                dot_all: false,
            },
            Atom {
                pattern: patterns[3],
                fold: root_i,
                dot_all: root_s,
            },
        ];
        let mut source = (0..8)
            .map(|_| u16::from(alphabet[(random(&mut rng) % 6) as usize]))
            .collect::<Vec<_>>();
        // Regularly plant a successful match as well as wholly random input.
        if random(&mut rng) & 1 != 0 {
            let selected = (random(&mut rng) % 5) as usize;
            for (offset, atom) in atoms.iter().enumerate() {
                source[selected + offset] = atom.pattern.unwrap_or(u16::from(b'a'));
            }
        }
        let start = (random(&mut rng) % 9) as usize;
        let expected =
            (start..=source.len()).find(|&cursor| model_attempt(&atoms, &source, cursor));
        let mut meter = Meter::new(1000, None);
        let program = compile(&prefix, opts, &mut meter).map_err(|_| "oracle compile fixture")?;
        let input =
            prepare(&source, opts.mode, &mut meter).map_err(|_| "oracle prepare fixture")?;
        let actual = snapshot(search(
            &program,
            &input,
            start as u32,
            &Recording::default(),
            &mut meter,
        ));
        check(actual == expected.map_or(Ok(None), |i| hit(i as u32, i as u32 + 4, &[])))?;
        let mut invalid = prefix.to_vec();
        invalid.push(E);
        let result = compile(&invalid, opts, &mut meter);
        check(matches!(result, Err(Error::InvalidProgram)))?;
    }
    Ok(())
}

// check: REMSCOPE-SCOPE-1, REMSCOPE-SCOPE-2, REMSCOPE-ATOM-1, REMSCOPE-ASSERT-1
#[test]
fn combined_deltas_keep_other_inherited_flags() -> Check {
    // Inside the scope, dotAll is removed, multiline is added, and root i
    // persists. After the scope the enclosing operation uses root dotAll.
    let terms = [Seq, scope("m-s"), Seq, Begin, Seq, literal('a'), Dot, Dot];
    check(observe(&terms, "is", &units("\nAx\n"), 1, false)?.0 == hit(1, 4, &[]))?;
    check(observe(&terms, "is", &units("\nA\n\n"), 1, false)?.0 == Ok(None))
}

// check: REMSCOPE-SCOPE-2, REMSCOPE-ASSERTION-1, REMSCOPE-CAPTURE-1, REMSCOPE-REFERENCE-1
#[test]
fn restored_outer_choice_reenters_scoped_assertion() -> Check {
    // The assertion is the continuation of an outer Alt. Its first entry
    // starts at the end after L(a) and fails, then Resume retries at zero.
    let terms = [
        Seq,
        Alt,
        literal('a'),
        E,
        Seq,
        look(false),
        scope("i"),
        C,
        literal('a'),
        scope("-i"),
        refer(0),
    ];
    let trace = [
        Start, Init, Visit, Visit, Fork, Visit, Read, Compare, Visit, Visit, LookEnter, Visit,
        Visit, Visit, Read, LookFail, Resume, Visit, Visit, Visit, LookEnter, Visit, Visit, Visit,
        Read, Compare, Save, LookPass, Visit, Visit, RefSlot, RefPair, Accept, Emit,
    ];
    input_case(
        &terms,
        "i",
        &units("A"),
        0,
        false,
        &trace,
        hit(0, 1, &[Some(Span { start: 0, end: 1 })]),
        &[
            (8, Canon(Mode::Unit, 65)),
            (8, Canon(Mode::Unit, 97)),
            (26, Canon(Mode::Unit, 65)),
            (26, Canon(Mode::Unit, 97)),
        ],
    )
}

fn old_term(term: Term<'_>) -> previous::Term<'_> {
    match term {
        Term::Empty => previous::Term::Empty,
        Term::Seq => previous::Term::Seq,
        Term::Alt => previous::Term::Alt,
        Term::Capture => previous::Term::Capture,
        Term::Repeat { min, max, lazy } => previous::Term::Repeat { min, max, lazy },
        Term::Literal(value) => previous::Term::Literal(value),
        Term::Dot => previous::Term::Dot,
        Term::Class { negate, members } => previous::Term::Class { negate, members },
        Term::Begin => previous::Term::Begin,
        Term::End => previous::Term::End,
        Term::WordBoundary { negate } => previous::Term::WordBoundary { negate },
        Term::Deferred(feature) => previous::Term::Deferred(feature),
        Term::LookAhead { negate } => previous::Term::LookAhead { negate },
        Term::Backreference { slot } => previous::Term::Backreference { slot },
        Term::Scope(_) => panic!("the retained interface cannot express a scope"),
    }
}

fn old_event(event: Event) -> previous::Event {
    match event {
        ValidateTerm => previous::Event::ValidateTerm,
        ValidateMember => previous::Event::ValidateMember,
        ValidateReference => previous::Event::ValidateReference,
        BuildTerm => previous::Event::BuildTerm,
        BuildMember => previous::Event::BuildMember,
        Decode => previous::Event::Decode,
        Start => previous::Event::Start,
        Init => previous::Event::Init,
        Visit => previous::Event::Visit,
        Read => previous::Event::Read,
        Compare => previous::Event::Compare,
        Member => previous::Event::Member,
        Variants => previous::Event::Variants,
        Candidate => previous::Event::Candidate,
        Fork => previous::Event::Fork,
        Resume => previous::Event::Resume,
        Repeat => previous::Event::Repeat,
        Enter => previous::Event::Enter,
        Progress => previous::Event::Progress,
        Clear => previous::Event::Clear,
        Save => previous::Event::Save,
        Accept => previous::Event::Accept,
        Emit => previous::Event::Emit,
        LookEnter => previous::Event::LookEnter,
        LookDiscard => previous::Event::LookDiscard,
        LookPass => previous::Event::LookPass,
        LookFail => previous::Event::LookFail,
        RefSlot => previous::Event::RefSlot,
        RefPair => previous::Event::RefPair,
    }
}

fn equivalent<R: PartialEq>(
    mut after: impl FnMut(&mut Meter<'_>) -> R,
    mut before: impl FnMut(&mut previous::Meter<'_>) -> R,
) -> Check {
    let mut baseline = previous::Meter::new(2_000_000, None);
    before(&mut baseline);
    let n = baseline.spent() as usize;
    for fuel in budgets(n) {
        for capacity in [None, Some(0), Some(n / 2), Some(n + 2)] {
            let mut new_trace = vec![Decode; capacity.unwrap_or(0)];
            let mut old_trace = vec![previous::Event::Decode; capacity.unwrap_or(0)];
            let mut newer = Meter::new(fuel as u64, capacity.map(|_| new_trace.as_mut_slice()));
            let mut older =
                previous::Meter::new(fuel as u64, capacity.map(|_| old_trace.as_mut_slice()));
            check(after(&mut newer) == before(&mut older))?;
            check(newer.spent() == older.spent() && newer.remaining() == older.remaining())?;
            check(new_trace.into_iter().map(old_event).eq(old_trace))?;
        }
    }
    Ok(())
}

fn equivalent_compile(terms: &[Term<'_>], flags: &str) -> Check {
    let old: Vec<_> = terms.iter().copied().map(old_term).collect();
    let opts = options(flags);
    equivalent(
        |meter| matcher::compile(terms, opts, meter).map(drop),
        |meter| previous::compile(&old, opts, meter).map(drop),
    )
}

fn equivalent_prepare(source: &[u16], mode: Mode) -> Check {
    equivalent(
        |meter| {
            prepare(source, mode, meter).map(|input| {
                (
                    input.len(),
                    input.is_empty(),
                    (0..=input.len() + 1)
                        .map(|k| input.unit_offset(k))
                        .collect::<Vec<_>>(),
                )
            })
        },
        |meter| {
            previous::prepare(source, mode, meter).map(|input| {
                (
                    input.len(),
                    input.is_empty(),
                    (0..=input.len() + 1)
                        .map(|k| input.unit_offset(k))
                        .collect::<Vec<_>>(),
                )
            })
        },
    )
}

fn equivalent_run(
    terms: &[Term<'_>],
    flags: &str,
    source: &[u16],
    input_mode: Mode,
    start: u32,
    searching: bool,
) -> Check {
    let old: Vec<_> = terms.iter().copied().map(old_term).collect();
    let opts = options(flags);
    let mut first_setup = Meter::new(4_000_000, None);
    let mut second_setup = previous::Meter::new(4_000_000, None);
    let program = compile(terms, opts, &mut first_setup).map_err(|_| "compile fixture")?;
    let input = prepare(source, input_mode, &mut first_setup).map_err(|_| "prepare fixture")?;
    let old_program = previous::compile(&old, opts, &mut second_setup)
        .map_err(|_| "predecessor compile fixture")?;
    let old_input = previous::prepare(source, input_mode, &mut second_setup)
        .map_err(|_| "predecessor prepare fixture")?;
    equivalent(
        |meter| {
            let provider = Recording::default();
            let run = if searching { search } else { attempt };
            let result = snapshot(run(&program, &input, start, &provider, meter));
            (result, provider.0.into_inner())
        },
        |meter| {
            let provider = Recording::default();
            let run = if searching {
                previous::search
            } else {
                previous::attempt
            };
            let result = run(&old_program, &old_input, start, &provider, meter)
                .map(|matched| matched.map(|m| (m.span(), m.captures().to_vec())));
            (result, provider.0.into_inner())
        },
    )
}

fn retained_compile(terms: &[Term<'_>], trace: &[Event], expected: Result<(), Error>) -> Check {
    compile_case(terms, "", trace, expected)?;
    equivalent_compile(terms, "")
}

fn retained_run(
    terms: &[Term<'_>],
    flags: &str,
    source: &[u16],
    start: u32,
    searching: bool,
    expected: Outcome,
) -> Check {
    check(observe(terms, flags, source, start, searching)?.0 == expected)?;
    equivalent_compile(terms, flags)?;
    equivalent_prepare(source, options(flags).mode)?;
    equivalent_run(terms, flags, source, options(flags).mode, start, searching)
}

fn retained_exact(
    terms: &[Term<'_>],
    flags: &str,
    source: &[u16],
    start: u32,
    searching: bool,
    trace: &[Event],
    expected: Outcome,
    calls: &[(usize, Call)],
) -> Check {
    input_case(
        terms, flags, source, start, searching, trace, expected, calls,
    )?;
    equivalent_run(terms, flags, source, options(flags).mode, start, searching)
}

fn cap(start: u32, end: u32) -> Option<Span> {
    Some(Span { start, end })
}

// check: REMSCOPE-TERMINATE-1, REMSCOPE-PARSE-1, REMSCOPE-BUILD-1, REMSCOPE-LIMIT-1
#[test]
fn v34_v35_v36_v48_to_v51_retained_compile() -> Check {
    let invalid = Err(Error::InvalidProgram);
    let limit = Err(Error::Resource(Resource::Program));
    let deferred = Term::Deferred(Feature::Property);
    for root in [Seq, Alt] {
        retained_compile(&[root, deferred, Term::Literal(0x10000)], &[VT; 3], invalid)?;
        retained_compile(
            &[root, deferred, E],
            &[VT; 3],
            Err(Error::Deferred(Feature::Property)),
        )?;
    }
    retained_compile(&[E; 1025], &[], limit)?;
    let unary: Vec<_> = std::iter::repeat_n(repeat(0, Some(1)), 1023)
        .chain([E])
        .collect();
    retained_compile(&unary, &[vec![VT; 1024], vec![BT; 1024]].concat(), Ok(()))?;
    let mut captures = vec![C; 65];
    captures.push(E);
    retained_compile(&captures, &[VT; 65], limit)?;
    retained_compile(
        &[class(&[Range(1, 2), ClassMember::Set(Set::Word)])],
        &[VT, VM, VM, BT, BM, BM],
        Ok(()),
    )?;
    retained_compile(
        &[Seq, refer(0), look(false), C, E],
        &[VT, VT, VT, VT, VT, VR, BT, BT, BT, BT, BT],
        Ok(()),
    )?;
    retained_compile(
        &[Seq, refer(1), look(false), C, E],
        &[VT, VT, VT, VT, VT, VR],
        invalid,
    )?;
    let deferred = Term::Deferred(Feature::Lookaround);
    retained_compile(&[Seq, refer(0), deferred], &[VT, VT, VT, VR], invalid)?;
    retained_compile(
        &[Seq, E, deferred],
        &[VT; 3],
        Err(Error::Deferred(Feature::Lookaround)),
    )?;
    retained_compile(&[Seq, refer(0), deferred, E], &[VT; 4], invalid)?;
    retained_compile(&[look(false)], &[VT], invalid)?;
    retained_compile(
        &[Seq, refer(0), Seq, refer(1), look(true), C, E],
        &[VT, VT, VT, VT, VT, VT, VT, VR, VR],
        invalid,
    )?;
    let mut tree = vec![Seq, refer(63), look(false)];
    tree.extend([C; 64]);
    tree.push(E);
    retained_compile(
        &tree,
        &[vec![VT; 68], vec![VR], vec![BT; 68]].concat(),
        Ok(()),
    )?;
    tree.insert(tree.len() - 1, C);
    retained_compile(&tree, &[VT; 68], limit)
}

// check: REMSCOPE-TERMINATE-1, REMSCOPE-ORDER-1, REMSCOPE-CAPTURE-1, REMSCOPE-REPEAT-1, REMSCOPE-UTF16-1
#[test]
fn v37_to_v40_retained_utf16_order_and_repetition() -> Check {
    let source = [0xd83d, 0xde00, 0xd800];
    decode_case(&source, Mode::Unit, &[0, 1, 2, 3])?;
    decode_case(&source, Mode::Unicode, &[0, 2, 3])?;
    equivalent_prepare(&source, Mode::Unit)?;
    for (start, expected) in [
        (1, hit(1, 2, &[])),
        (2, Ok(None)),
        (3, Err(Error::Boundary)),
    ] {
        retained_run(&[Dot], "u", &source, start, false, expected)?;
    }
    let (a, b, c) = (literal('a'), literal('b'), literal('c'));
    let rows: &[(&[Term<'_>], &str, Outcome)] = &[
        (
            &[Seq, C, Alt, a, Seq, a, a, b],
            "aab",
            hit(0, 3, &[cap(0, 2)]),
        ),
        (
            &[repeat(1, None), C, Alt, a, C, b],
            "ba",
            hit(0, 2, &[cap(1, 2), None]),
        ),
        (&[Alt, Seq, C, a, c, Seq, a, b], "ab", hit(0, 2, &[None])),
        (&[repeat(0, None), C, E], "", hit(0, 0, &[None])),
        (&[repeat(1, None), C, E], "", hit(0, 0, &[cap(0, 0)])),
        (&[repeat(1, None), a], "aaa", hit(0, 3, &[])),
        (
            &[
                Term::Repeat {
                    min: 1,
                    max: None,
                    lazy: true,
                },
                a,
            ],
            "aaa",
            hit(0, 1, &[]),
        ),
    ];
    for (terms, text, expected) in rows {
        retained_run(terms, "", &units(text), 0, false, expected.clone())?;
    }
    Ok(())
}

// check: REMSCOPE-TERMINATE-1, REMSCOPE-ATOM-1, REMSCOPE-SET-1, REMSCOPE-ASSERT-1, REMSCOPE-CASE-1
#[test]
fn v41_to_v44_retained_predicates() -> Check {
    let ranges = [Range(97, 99), Range(120, 122)];
    retained_exact(
        &[class(&ranges)],
        "",
        &units("b"),
        0,
        false,
        &[Start, Visit, Read, Member, Candidate, Accept],
        hit(0, 1, &[]),
        &[],
    )?;
    retained_exact(
        &[class(&ranges)],
        "iu",
        &units("B"),
        0,
        false,
        &[
            Start, Visit, Read, Member, Variants, Candidate, Candidate, Accept,
        ],
        hit(0, 1, &[]),
        &[(5, Call::Variants(Mode::Unicode, 66))],
    )?;
    for (flags, expected) in [("", Ok(None)), ("s", hit(0, 1, &[]))] {
        retained_run(&[Dot], flags, &[10], 0, false, expected)?;
    }
    for (source, expected) in [(0xfeff, hit(0, 1, &[])), (0x85, Ok(None))] {
        retained_run(
            &[class(&[ClassMember::Set(Set::Space)])],
            "",
            &[source],
            0,
            false,
            expected,
        )?;
    }
    for flags in ["", "i", "u", "iu"] {
        let expected = if flags == "iu" {
            hit(0, 1, &[])
        } else {
            Ok(None)
        };
        retained_run(
            &[class(&[ClassMember::Set(Set::Word)])],
            flags,
            &[0x212a],
            0,
            false,
            expected,
        )?;
    }
    retained_run(&[End], "", &units("a\n"), 1, false, Ok(None))?;
    retained_run(&[Begin], "m", &units("\r\nx"), 2, false, hit(2, 2, &[]))?;
    retained_run(
        &[word_boundary(false)],
        "",
        &units("a!"),
        1,
        false,
        hit(1, 1, &[]),
    )?;
    retained_exact(
        &[word_boundary(false)],
        "",
        &[],
        0,
        false,
        &[Start, Visit, Read, Read],
        Ok(None),
        &[],
    )?;
    retained_exact(
        &[word_boundary(true)],
        "",
        &[],
        0,
        false,
        &[Start, Visit, Read, Read, Accept],
        hit(0, 0, &[]),
        &[],
    )?;
    for (ch, pattern) in [(0x212a, 'k'), (0x017f, 's'), (0x00df, 'S')] {
        for flags in if pattern == 'S' {
            &["i"][..]
        } else {
            &["i", "iu"][..]
        } {
            let mode = options(flags).mode;
            let mut trace = vec![Start, Visit, Read, Compare];
            let expected = if *flags == "iu" {
                trace.push(Accept);
                hit(0, 1, &[])
            } else {
                Ok(None)
            };
            retained_exact(
                &[literal(pattern)],
                flags,
                &[ch],
                0,
                false,
                &trace,
                expected,
                &[
                    (4, Canon(mode, ch.into())),
                    (4, Canon(mode, pattern.into())),
                ],
            )?;
        }
    }
    Ok(())
}

// check: REMSCOPE-TERMINATE-1, REMSCOPE-WORK-1, REMSCOPE-SCRATCH-1, REMSCOPE-REPEAT-1, REMSCOPE-ATOM-1
#[test]
fn v45_to_v47_retained_meter_boundaries() -> Check {
    let terms = [literal('b')];
    retained_exact(
        &terms,
        "",
        &units("ab"),
        0,
        true,
        &[
            Start, Visit, Read, Compare, Start, Visit, Read, Compare, Accept,
        ],
        hit(1, 2, &[]),
        &[],
    )?;
    retained_exact(
        &terms,
        "",
        &units("ab"),
        2,
        false,
        &[Start, Visit, Read],
        Ok(None),
        &[],
    )?;
    let source = vec![97; 4096];
    let mut trace = vec![Start, Visit];
    for _ in 0..4096 {
        trace.extend([Repeat, Fork, Enter, Visit, Read, Compare, Progress]);
    }
    trace.extend([Repeat, Fork]);
    check(trace.len() == 28676)?;
    retained_exact(
        &[repeat(0, None), literal('a')],
        "",
        &source,
        0,
        false,
        &trace,
        Err(Error::Resource(Resource::Scratch)),
        &[],
    )?;
    retained_exact(
        &[
            Term::Repeat {
                min: 0,
                max: None,
                lazy: true,
            },
            literal('a'),
        ],
        "",
        &source,
        0,
        false,
        &[Start, Visit, Repeat, Fork, Accept],
        hit(0, 0, &[]),
        &[],
    )?;
    retained_exact(
        &[repeat(0, None), C, E],
        "",
        &[],
        0,
        false,
        &[
            Start, Init, Visit, Repeat, Fork, Enter, Clear, Visit, Visit, Save, Progress, Resume,
            Accept, Emit,
        ],
        hit(0, 0, &[None]),
        &[],
    )?;
    retained_exact(
        &[class(&[ClassMember::Set(Set::Word)])],
        "",
        &units("a"),
        1,
        false,
        &[Start, Visit, Read],
        Ok(None),
        &[],
    )
}

// check: REMSCOPE-TERMINATE-1, REMSCOPE-ASSERTION-1, REMSCOPE-CAPTURE-1, REMSCOPE-REFERENCE-1, REMSCOPE-UTF16-1, REMSCOPE-REPEAT-1
#[test]
fn v52_to_v60_retained_assertion_and_reference_state() -> Check {
    let (a, b, c) = (literal('a'), literal('b'), literal('c'));
    let (y, n, r) = (look(false), look(true), refer(0));
    let rows: &[(&[Term<'_>], &str, bool, Outcome)] = &[
        (
            &[y, C, repeat(1, None), a],
            "aaa",
            false,
            hit(0, 0, &[cap(0, 3)]),
        ),
        (
            &[C, y, C, a],
            "a",
            false,
            hit(0, 0, &[cap(0, 0), cap(0, 1)]),
        ),
        (
            &[Seq, Seq, y, C, Alt, a, Seq, a, a, r, b],
            "aab",
            false,
            Ok(None),
        ),
        (
            &[Seq, Seq, y, C, Alt, a, Seq, a, a, r, b],
            "aab",
            true,
            hit(1, 3, &[cap(1, 2)]),
        ),
        (
            &[Seq, Seq, y, C, Alt, Seq, a, b, a, r, c],
            "ac",
            false,
            hit(0, 2, &[cap(0, 1)]),
        ),
        (
            &[Alt, Seq, y, C, a, c, Seq, r, C, a],
            "a",
            false,
            hit(0, 1, &[None, cap(0, 1)]),
        ),
        (
            &[Seq, Seq, n, Seq, C, a, b, r, a],
            "a",
            false,
            hit(0, 1, &[None]),
        ),
        (
            &[Alt, n, C, a, C, a],
            "a",
            false,
            hit(0, 1, &[None, cap(0, 1)]),
        ),
        (
            &[Seq, Seq, C, a, y, r, r],
            "aa",
            false,
            hit(0, 2, &[cap(0, 1)]),
        ),
        (
            &[Seq, y, Seq, y, C, a, r, r],
            "a",
            false,
            hit(0, 1, &[cap(0, 1)]),
        ),
        (
            &[Seq, Seq, n, Seq, y, C, a, b, r, a],
            "a",
            false,
            hit(0, 1, &[None]),
        ),
        (&[y, a], "ba", false, Ok(None)),
        (&[y, a], "ba", true, hit(1, 1, &[])),
        (&[y, End], "", false, hit(0, 0, &[])),
        (
            &[Seq, repeat(0, None), y, C, a, r],
            "a",
            false,
            hit(0, 0, &[None]),
        ),
        (
            &[Seq, repeat(1, Some(1)), y, C, a, r],
            "a",
            false,
            hit(0, 1, &[cap(0, 1)]),
        ),
        (
            &[Seq, Seq, repeat(1, None), Alt, Seq, y, C, a, a, b, r, End],
            "ab",
            false,
            hit(0, 2, &[None]),
        ),
        (
            &[Seq, Seq, y, C, Seq, a, a, a, r],
            "aaa",
            false,
            hit(0, 3, &[cap(0, 2)]),
        ),
    ];
    for (terms, text, searching, expected) in rows {
        retained_run(terms, "", &units(text), 0, *searching, expected.clone())?;
    }
    equivalent_run(&[y, End], "", &[], Mode::Unicode, 0, false)?;
    retained_exact(&[y, End], "", &[], 1, false, &[], Err(Error::Boundary), &[])?;
    for terms in [[Seq, r, C, a], [C, Seq, r, a], [Seq, C, E, r]] {
        let (source, end) = if terms[2] == E { ("", 0) } else { ("a", 1) };
        retained_run(
            &terms,
            "",
            &units(source),
            0,
            false,
            hit(0, end, &[cap(0, end)]),
        )?;
        check(
            !observe(&terms, "", &units(source), 0, false)?
                .1
                .contains(&RefPair),
        )?;
    }
    let overlap = [Seq, Seq, y, C, Seq, a, a, a, r];
    check(
        observe(&overlap, "", &units("aaa"), 0, false)?
            .1
            .iter()
            .filter(|e| **e == RefPair)
            .count()
            == 2,
    )
}

// check: REMSCOPE-TERMINATE-1, REMSCOPE-REFERENCE-1, REMSCOPE-CASE-1, REMSCOPE-UTF16-1
#[test]
fn v61_v62_retained_reference_providers() -> Check {
    let terms = [Seq, C, Dot, refer(0)];
    let rows: &[(&[u16], &str, &[u32], Outcome)] = &[
        (&[0x6b, 0x212a], "i", &[0x6b, 0x212a], Ok(None)),
        (
            &[0x6b, 0x212a],
            "iu",
            &[0x6b, 0x212a],
            hit(0, 2, &[cap(0, 1)]),
        ),
        (&[0x6b, 0x6b], "i", &[0x6b, 0x6b], hit(0, 2, &[cap(0, 1)])),
        (&[0x6b, 0x6b], "iu", &[0x6b, 0x6b], hit(0, 2, &[cap(0, 1)])),
        (&[0x6b, 0x6b], "", &[], hit(0, 2, &[cap(0, 1)])),
        (
            &[0xd801, 0xdc00, 0xd801, 0xdc28],
            "iu",
            &[0x10400, 0x10428],
            hit(0, 2, &[cap(0, 1)]),
        ),
        (
            &[0xd801, 0xdc00, 0xd801, 0xdc28],
            "i",
            &[0xd801, 0xdc00],
            Ok(None),
        ),
        (
            &[0xd800, 0xd800],
            "iu",
            &[0xd800, 0xd800],
            hit(0, 2, &[cap(0, 1)]),
        ),
        (
            &[0xd800, 0xd800],
            "i",
            &[0xd800, 0xd800],
            hit(0, 2, &[cap(0, 1)]),
        ),
        (&[0xdf, 0x73, 0x73], "iu", &[0xdf, 0x73], Ok(None)),
    ];
    for (source, flags, pairs, expected) in rows {
        let mut trace = vec![
            Start, Init, Visit, Visit, Visit, Read, Save, Visit, RefSlot, RefPair,
        ];
        if matches!(expected, Ok(Some(_))) {
            trace.extend([Accept, Emit]);
        }
        let calls: Vec<_> = pairs
            .iter()
            .map(|ch| (10, Canon(options(flags).mode, *ch)))
            .collect();
        retained_exact(
            &terms,
            flags,
            source,
            0,
            false,
            &trace,
            expected.clone(),
            &calls,
        )?;
    }
    decode_case(&[0xd801, 0xdc00, 0xd801, 0xdc28], Mode::Unicode, &[0, 2, 4])
}

// check: REMSCOPE-TERMINATE-1, REMSCOPE-WORK-1, REMSCOPE-ASSERTION-1, REMSCOPE-REFERENCE-1
#[test]
fn v63_to_v66_retained_exact_fuel() -> Check {
    let (a, b) = (literal('a'), literal('b'));
    retained_exact(
        &[Seq, look(false), Alt, a, b, a],
        "",
        &units("a"),
        0,
        false,
        &[
            Start,
            Visit,
            Visit,
            LookEnter,
            Visit,
            Fork,
            Visit,
            Read,
            Compare,
            LookDiscard,
            LookPass,
            Visit,
            Read,
            Compare,
            Accept,
        ],
        hit(0, 1, &[]),
        &[],
    )?;
    retained_exact(
        &[look(false), Alt, Alt, E, E, E],
        "",
        &[],
        0,
        false,
        &[
            Start,
            Visit,
            LookEnter,
            Visit,
            Fork,
            Visit,
            Fork,
            Visit,
            LookDiscard,
            LookDiscard,
            LookPass,
            Accept,
        ],
        hit(0, 0, &[]),
        &[],
    )?;
    for searching in [false, true] {
        retained_exact(
            &[Seq, look(true), a, b],
            "",
            &units("b"),
            0,
            searching,
            &[
                Start, Visit, Visit, LookEnter, Visit, Read, Compare, LookFail, Visit, Read,
                Compare, Accept,
            ],
            hit(0, 1, &[]),
            &[],
        )?;
    }
    let terms = [Seq, C, Seq, a, a, refer(0)];
    let trace = [
        Start, Init, Visit, Visit, Visit, Visit, Read, Compare, Visit, Read, Compare, Save, Visit,
        RefSlot, RefPair, RefPair, Accept, Emit,
    ];
    for (source, count, expected) in [
        ("aaaa", 18, hit(0, 4, &[cap(0, 2)])),
        ("aaa", 14, Ok(None)),
        ("aaab", 16, Ok(None)),
        ("aaba", 15, Ok(None)),
    ] {
        retained_exact(
            &terms,
            "",
            &units(source),
            0,
            false,
            &trace[..count],
            expected,
            &[],
        )?;
    }
    Ok(())
}

// check: REMSCOPE-TERMINATE-1, REMSCOPE-SCRATCH-1, REMSCOPE-STORAGE-1
#[test]
fn v67_to_v69_retained_scratch_and_storage() -> Check {
    let mut trace = vec![Start, Visit, Visit];
    for _ in 0..4096 {
        trace.extend([Repeat, Fork, Enter, Visit, Read, Compare, Progress]);
    }
    trace.extend([Repeat, Visit, LookEnter, Visit, Fork]);
    check(trace.len() == 28680)?;
    let terms = [
        Seq,
        repeat(0, Some(4096)),
        literal('a'),
        look(true),
        Alt,
        literal('b'),
        literal('c'),
    ];
    let source = vec![97; 4096];
    for searching in [false, true] {
        retained_exact(
            &terms,
            "",
            &source,
            0,
            searching,
            &trace,
            Err(Error::Resource(Resource::Scratch)),
            &[],
        )?;
    }
    let terms: Vec<_> = std::iter::repeat_n(look(false), 1023).chain([E]).collect();
    let mut trace = vec![Start];
    for _ in 0..1023 {
        trace.extend([Visit, LookEnter]);
    }
    trace.push(Visit);
    trace.extend(std::iter::repeat_n(LookPass, 1023));
    trace.push(Accept);
    retained_exact(&terms, "", &[], 0, false, &trace, hit(0, 0, &[]), &[])?;
    let terms = [repeat(65535, Some(65535)), look(false), Alt, E, E];
    let mut trace = vec![Start, Visit, Repeat];
    for _ in 0..65535 {
        trace.extend([
            Enter,
            Visit,
            LookEnter,
            Visit,
            Fork,
            Visit,
            LookDiscard,
            LookPass,
            Progress,
            Repeat,
        ]);
    }
    trace.push(Accept);
    check(trace.len() == 655354)?;
    retained_exact(&terms, "", &[], 0, false, &trace, hit(0, 0, &[]), &[])
}

// check: REMSCOPE-TERMINATE-1, REMSCOPE-PROPERTY-1, REMSCOPE-PROPERTYWORK-1, REMSCOPE-UTF16-1, REMSCOPE-ASSERTION-1
#[test]
fn v70_to_v74_retained_properties() -> Check {
    for negate in [false, true] {
        let members = [prop("Ll", negate)];
        for flags in ["u", "iu"] {
            let expected = if flags == "iu" || !negate {
                hit(0, 1, &[])
            } else {
                Ok(None)
            };
            retained_run(&[class(&members)], flags, &units("a"), 0, false, expected)?;
        }
        retained_run(
            &[Term::Class {
                negate: true,
                members: &members,
            }],
            "iu",
            &units("a"),
            0,
            false,
            Ok(None),
        )?;
    }
    for (spelling, successful_negate) in [("Any", false), ("sc=Hrkt", true)] {
        for flags in ["u", "iu"] {
            for negate in [false, true] {
                let members = [prop(spelling, negate)];
                for (source, offsets) in [
                    (&[0xd800][..], &[0, 1][..]),
                    (&[0xd83d, 0xde00], &[0, 2]),
                    (&[0x0378], &[0, 1]),
                ] {
                    let expected = if negate == successful_negate {
                        hit(0, 1, &[])
                    } else {
                        Ok(None)
                    };
                    retained_run(&[class(&members)], flags, source, 0, false, expected)?;
                    decode_case(source, Mode::Unicode, offsets)?;
                }
                retained_run(&[class(&members)], flags, &[], 0, false, Ok(None))?;
            }
        }
    }
    let surrogate = [0xd801, 0xdc00];
    let dsrt = [prop("sc=Dsrt", false)];
    retained_run(
        &[look(false), C, class(&dsrt)],
        "u",
        &surrogate,
        0,
        false,
        hit(0, 0, &[cap(0, 1)]),
    )?;
    decode_case(&surrogate, Mode::Unicode, &[0, 2])?;
    let any = [prop("Any", false)];
    retained_exact(
        &[class(&any)],
        "u",
        &units("a"),
        0,
        false,
        &[Start, Visit, Read, Member, Candidate, Accept],
        hit(0, 1, &[]),
        &[],
    )?;
    retained_exact(
        &[class(&any)],
        "u",
        &units("a"),
        1,
        false,
        &[Start, Visit, Read],
        Ok(None),
        &[],
    )?;
    let one_candidate = [Start, Visit, Read, Member, Variants, Candidate, Accept];
    let two_candidates = [
        Start, Visit, Read, Member, Variants, Candidate, Candidate, Accept,
    ];
    let call = [(5, Call::Variants(Mode::Unicode, 97))];
    retained_exact(
        &[class(&any)],
        "iu",
        &units("a"),
        0,
        false,
        &one_candidate,
        hit(0, 1, &[]),
        &call,
    )?;
    let ll = prop("Ll", false);
    let not_ll = prop("Ll", true);
    let word = ClassMember::Set(Set::Word);
    retained_exact(
        &[class(&[not_ll])],
        "iu",
        &units("a"),
        0,
        false,
        &one_candidate,
        hit(0, 1, &[]),
        &call,
    )?;
    retained_exact(
        &[class(&[ll])],
        "iu",
        &units("a"),
        0,
        false,
        &two_candidates,
        hit(0, 1, &[]),
        &call,
    )?;
    retained_exact(
        &[class(&[ll, word])],
        "iu",
        &units("a"),
        0,
        false,
        &two_candidates,
        hit(0, 1, &[]),
        &call,
    )?;
    retained_exact(
        &[class(&[word, ll])],
        "iu",
        &units("a"),
        0,
        false,
        &[Start, Visit, Read, Member, Accept],
        hit(0, 1, &[]),
        &[],
    )
}

// check: REMSCOPE-SCOPE-1, REMSCOPE-ATOM-1, REMSCOPE-SET-1, REMSCOPE-ASSERT-1
#[test]
fn dot_all_and_multiline_cover_each_line_terminator() -> Check {
    for newline in [0x000a, 0x000d, 0x2028, 0x2029] {
        input_case(
            &[scope("s"), Dot],
            "u",
            &[newline],
            0,
            false,
            &[Start, Visit, Visit, Read, Accept],
            hit(0, 1, &[]),
            &[],
        )?;
        input_case(
            &[scope("-s"), Dot],
            "su",
            &[newline],
            0,
            false,
            &[Start, Visit, Visit, Read],
            Ok(None),
            &[],
        )?;
        input_case(
            &[scope("m"), End],
            "u",
            &[newline],
            0,
            false,
            &[Start, Visit, Visit, Read, Accept],
            hit(0, 0, &[]),
            &[],
        )?;
        input_case(
            &[scope("-m"), End],
            "mu",
            &[newline],
            0,
            false,
            &[Start, Visit, Visit],
            Ok(None),
            &[],
        )?;
    }
    let not_word = [ClassMember::NotSet(Set::Word)];
    input_case(
        &[scope("-i"), class(&not_word)],
        "iu",
        &[0x212a],
        0,
        false,
        &[Start, Visit, Visit, Read, Member, Accept],
        hit(0, 1, &[]),
        &[],
    )?;
    input_case(
        &[scope("i"), class(&not_word)],
        "u",
        &[0x212a],
        0,
        false,
        &[Start, Visit, Visit, Read, Member],
        Ok(None),
        &[(5, Canon(Mode::Unicode, 0x212a))],
    )
}

// check: REMSCOPE-PARSE-1, REMSCOPE-LIMIT-1, REMSCOPE-SCOPE-1
#[test]
fn validation_checks_scoped_fields_without_switching_mode() -> Check {
    let s = scope("i");
    let invalid = Err(Error::InvalidProgram);
    let cases = [
        ([s, Term::Literal(0x10000)], "", invalid),
        ([s, Term::Literal(0x10ffff)], "u", Ok(())),
        ([s, Term::Literal(0x110000)], "u", invalid),
        ([s, Term::Literal(0xd800)], "", Ok(())),
    ];
    for (terms, flags, expected) in cases {
        let trace = if expected.is_ok() {
            &[VT, VT, BT, BT][..]
        } else {
            &[VT, VT][..]
        };
        compile_case(&terms, flags, trace, expected)?;
    }
    let outside = [Range(0, 0x110000)];
    compile_case(&[s, class(&outside)], "u", &[VT, VT, VM], invalid)?;
    compile_case(&[s, repeat(2, Some(1)), E], "", &[VT, VT], invalid)?;
    let oversized = vec![Range(0, 0); 1025];
    compile_case(&[s, E, class(&oversized)], "", &[VT; 3], invalid)
}
