#![forbid(unsafe_code)]

use std::cell::RefCell;

use pigiron_regexp_matcher::{
    attempt, compile, prepare, search, Canonicalize16, Error, Event, Feature, Input, Matched,
    Member, Meter, Mode, Options, Program, Resource, Set, Span, Term,
};
use Event::*;
use Term::{Alt, Capture, Class, Deferred, Empty, End, Literal, Seq, WordBoundary};

type Verdict = Result<(), &'static str>;

struct Identity;

impl Canonicalize16 for Identity {
    fn canonicalize(&self, _: Mode, ch: u32) -> u32 {
        ch
    }

    fn variants(&self, _: Mode, ch: u32, out: &mut [u32; 4]) -> usize {
        out[0] = ch;
        1
    }
}

fn check(condition: bool, _message: &'static str) -> Verdict {
    if condition {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

fn opts(mode: Mode) -> Options {
    Options {
        mode,
        i: false,
        m: false,
        s: false,
    }
}

fn l(ch: u8) -> Term<'static> {
    Literal(u32::from(ch))
}

fn repeat(min: u32, max: Option<u32>, lazy: bool) -> Term<'static> {
    Term::Repeat { min, max, lazy }
}

fn program(terms: &[Term<'_>], options: Options) -> Result<Program, &'static str> {
    compile(terms, options, &mut Meter::new(5000, None))
        .map_err(|_| "valid test program failed to compile")
}

fn input(units: &[u16], mode: Mode) -> Result<Input, &'static str> {
    prepare(units, mode, &mut Meter::new(2_000_000, None))
        .map_err(|_| "valid test input failed to prepare")
}

fn text(ascii: &str) -> Result<Input, &'static str> {
    input(&ascii.encode_utf16().collect::<Vec<_>>(), Mode::Unit)
}

fn span(start: u32, end: u32) -> Span {
    Span { start, end }
}

fn found(
    actual: Result<Option<Matched>, Error>,
    whole: Span,
    captures: &[Option<Span>],
) -> Verdict {
    match actual {
        Ok(Some(matched)) => check(
            matched.span() == whole && matched.captures() == captures,
            "match spans differ",
        ),
        _ => Err("specgraph assertion"),
    }
}

fn traced(fuel: u64, events: &[Event], run: impl FnOnce(&mut Meter<'_>) -> Verdict) -> Verdict {
    let mut trace: Vec<_> = events
        .iter()
        .map(|e| if *e == Emit { Decode } else { Emit })
        .collect();
    trace.push(Emit);
    {
        let mut meter = Meter::new(fuel, Some(&mut trace));
        run(&mut meter)?;
        check(meter.spent() == events.len() as u64, "wrong debit count")?;
        check(
            meter.remaining() == fuel - events.len() as u64,
            "wrong remaining fuel",
        )?;
    }
    check(
        &trace[..events.len()] == events && trace[events.len()] == Emit,
        "wrong trace",
    )
}

// check: REMATCH-PARSE-1, REMATCH-WORK-1
#[test]
fn visited_deferral_does_not_hide_a_missing_child() -> Result<(), &'static str> {
    let terms = [Seq, Empty, Alt, Deferred(Feature::Modifiers)];
    traced(5, &[ValidateTerm; 4], |meter| {
        check(
            compile(&terms, opts(Mode::Unit), meter).err() == Some(Error::InvalidProgram),
            "a visited deferred leaf masked a missing right child",
        )
    })
}

// check: REMATCH-PARSE-1
#[test]
fn oversized_finite_maximum_defers_with_small_valid_minimum() -> Result<(), &'static str> {
    let terms = [repeat(1, Some(65_536), false), l(b'x')];
    traced(3, &[ValidateTerm; 2], |meter| {
        check(
            compile(&terms, opts(Mode::Unit), meter).err()
                == Some(Error::Deferred(Feature::RepeatBound)),
            "maximum bound alone must defer without building",
        )
    })
}

// check: REMATCH-CAPTURE-1, REMATCH-BUILD-1, REMATCH-REPEAT-1
#[test]
fn repeat_clears_only_its_child_subtree() -> Result<(), &'static str> {
    let p = program(
        &[
            Seq,
            Capture,
            l(b'x'),
            repeat(2, Some(2), false),
            Capture,
            repeat(1, Some(1), false),
            Capture,
            l(b'a'),
        ],
        opts(Mode::Unit),
    )?;
    let chars = text("xaa")?;
    found(
        attempt(&p, &chars, 0, &Identity, &mut Meter::new(100, None)),
        span(0, 3),
        &[Some(span(0, 1)), Some(span(2, 3)), Some(span(2, 3))],
    )
}

// check: REMATCH-UTF16-1
#[test]
fn final_high_low_pair_is_combined() -> Result<(), &'static str> {
    let mode = Mode::Unicode;
    let units = [0xd800, 0xdbff, 0xdfff];
    let chars =
        prepare(&units, mode, &mut Meter::new(2, None)).map_err(|_| "specgraph assertion")?;
    check(
        chars.len() == 2
            && chars.unit_offset(0) == Some(0)
            && chars.unit_offset(1) == Some(1)
            && chars.unit_offset(2) == Some(3)
            && chars.unit_offset(3).is_none(),
        "final pair or preceding lone high surrogate has the wrong boundary",
    )?;
    let p = program(
        &[Seq, Literal(0xd800), Capture, Literal(0x10ffff)],
        opts(mode),
    )?;
    found(
        attempt(&p, &chars, 0, &Identity, &mut Meter::new(30, None)),
        span(0, 2),
        &[Some(span(1, 2))],
    )
}

// check: REMATCH-ASSERT-1
#[test]
fn multiline_end_looks_only_at_its_successor() -> Result<(), &'static str> {
    let p = program(
        &[End],
        Options {
            m: true,
            ..opts(Mode::Unit)
        },
    )?;
    traced(4, &[Start, Visit, Read], |meter| {
        check(
            matches!(attempt(&p, &text("\nx")?, 1, &Identity, meter), Ok(None)),
            "End accepted a preceding line terminator",
        )
    })?;
    traced(4, &[Start, Visit, Read, Accept], |meter| {
        found(
            attempt(&p, &text("x\n")?, 1, &Identity, meter),
            span(1, 1),
            &[],
        )
    })
}

// check: REMATCH-LIMIT-1, REMATCH-BUILD-1
#[test]
fn class_member_limit_is_per_class() -> Result<(), &'static str> {
    let digits = [Member::Set(Set::Digit); 1024];
    let words = [Member::Set(Set::Word); 1024];
    let terms = [
        Seq,
        Class {
            negate: false,
            members: &digits,
        },
        Class {
            negate: false,
            members: &words,
        },
    ];
    let mut meter = Meter::new(4102, None);
    let p = compile(&terms, opts(Mode::Unit), &mut meter).map_err(|_| "specgraph assertion")?;
    check(meter.spent() == 4102, "wrong compile event count")?;
    found(
        attempt(&p, &text("0a")?, 0, &Identity, &mut Meter::new(20, None)),
        span(0, 2),
        &[],
    )
}

// check: REMATCH-ORDER-1
#[test]
fn search_honors_nonzero_start_and_reaches_end() -> Result<(), &'static str> {
    let mode = Mode::Unit;
    let p = program(&[l(b'a')], opts(mode))?;
    traced(
        9,
        &[
            Start, Visit, Read, Compare, Start, Visit, Read, Compare, Accept,
        ],
        |meter| {
            found(
                search(&p, &text("aba")?, 1, &Identity, meter),
                span(2, 3),
                &[],
            )
        },
    )?;
    let p = program(&[Capture, End], opts(mode))?;
    traced(
        11,
        &[
            Start, Init, Visit, Visit, Start, Init, Visit, Visit, Save, Accept, Emit,
        ],
        |meter| {
            found(
                search(&p, &text("ab")?, 1, &Identity, meter),
                span(2, 2),
                &[Some(span(2, 2))],
            )
        },
    )
}

// check: REMATCH-ORDER-1, REMATCH-CAPTURE-1
#[test]
fn newest_choice_wins_even_when_older_choice_could_match() -> Result<(), &'static str> {
    let p = program(
        &[Alt, Alt, l(b'x'), Capture, l(b'a'), l(b'a')],
        opts(Mode::Unit),
    )?;
    traced(
        17,
        &[
            Start, Init, Visit, Fork, Visit, Fork, Visit, Read, Compare, Resume, Visit, Visit,
            Read, Compare, Save, Accept, Emit,
        ],
        |meter| {
            found(
                attempt(&p, &text("a")?, 0, &Identity, meter),
                span(0, 1),
                &[Some(span(0, 1))],
            )
        },
    )
}

// check: REMATCH-CAPTURE-1, REMATCH-ORDER-1
#[test]
fn resuming_an_older_capture_close_recovers_its_entry_cursor() -> Result<(), &'static str> {
    let p = program(
        &[
            Seq,
            Capture,
            Alt,
            l(b'a'),
            Seq,
            l(b'a'),
            l(b'a'),
            Seq,
            Capture,
            Empty,
            End,
        ],
        opts(Mode::Unit),
    )?;
    found(
        attempt(&p, &text("aa")?, 0, &Identity, &mut Meter::new(100, None)),
        span(0, 2),
        &[Some(span(0, 2)), Some(span(2, 2))],
    )
}

// check: REMATCH-REPEAT-1, REMATCH-ORDER-1
#[test]
fn resuming_a_child_choice_recovers_finite_repeat_count() -> Result<(), &'static str> {
    let p = program(
        &[
            Seq,
            repeat(2, Some(2), false),
            Alt,
            l(b'a'),
            Seq,
            l(b'a'),
            l(b'a'),
            End,
        ],
        opts(Mode::Unit),
    )?;
    traced(
        34,
        &[
            Start, Visit, Visit, Repeat, Enter, Visit, Fork, Visit, Read, Compare, Progress,
            Repeat, Enter, Visit, Fork, Visit, Read, Compare, Progress, Repeat, Visit, Resume,
            Visit, Visit, Read, Compare, Visit, Read, Compare, Progress, Repeat, Visit, Accept,
        ],
        |meter| {
            found(
                attempt(&p, &text("aaa")?, 0, &Identity, meter),
                span(0, 3),
                &[],
            )
        },
    )
}

// check: REMATCH-SCRATCH-1
#[test]
fn alt_and_repeat_share_the_pending_choice_limit() -> Result<(), &'static str> {
    let p = program(
        &[Alt, repeat(0, None, false), l(b'a'), Empty],
        opts(Mode::Unit),
    )?;
    let chars = input(&vec![0x61; 4095], Mode::Unit)?;
    let mut events = vec![Start, Visit, Fork, Visit, Repeat];
    for _ in 0..4095 {
        events.extend([Fork, Enter, Visit, Read, Compare, Progress, Repeat]);
    }
    traced(28_670, &events, |meter| {
        check(
            attempt(&p, &chars, 0, &Identity, meter).err() == Some(Error::Resource(Resource::Fuel)),
            "Fork must debit before checking the choice limit",
        )
    })?;
    events.push(Fork);
    traced(28_671, &events, |meter| {
        check(
            attempt(&p, &chars, 0, &Identity, meter).err()
                == Some(Error::Resource(Resource::Scratch)),
            "pending Alt choice must count toward repeat scratch limit",
        )
    })
}

// check: REMATCH-WORK-1
#[test]
fn full_width_fuel_is_cumulative_without_a_trace_sink() -> Result<(), &'static str> {
    let mut meter = Meter::new(u64::MAX, None);
    let p = compile(&[Empty], opts(Mode::Unit), &mut meter).map_err(|_| "specgraph assertion")?;
    let chars = prepare(&[], Mode::Unit, &mut meter).map_err(|_| "specgraph assertion")?;
    found(
        attempt(&p, &chars, 0, &Identity, &mut meter),
        span(0, 0),
        &[],
    )?;
    check(
        meter.spent() == 5 && meter.remaining() == u64::MAX - 5,
        "full-width fuel was narrowed",
    )?;
    let mut zero_capacity = [];
    let mut meter = Meter::new(4, Some(&mut zero_capacity));
    found(
        attempt(&p, &chars, 0, &Identity, &mut meter),
        span(0, 0),
        &[],
    )?;
    check(
        attempt(&p, &chars, 0, &Identity, &mut meter).err()
            == Some(Error::Resource(Resource::Fuel))
            && meter.spent() == 4
            && meter.remaining() == 0,
        "zero-capacity trace altered the fuel accounting",
    )
}

#[derive(Default)]
struct BoundaryWitness(RefCell<Vec<(Mode, u32)>>);

impl Canonicalize16 for BoundaryWitness {
    fn canonicalize(&self, mode: Mode, ch: u32) -> u32 {
        self.0.borrow_mut().push((mode, ch));
        match ch {
            0x4b | 0x6b | 0x212a => 0x6b,
            0x03a3 | 0x03c2 | 0x03c3 => 0x03c3,
            _ => ch,
        }
    }

    fn variants(&self, _: Mode, ch: u32, out: &mut [u32; 4]) -> usize {
        let group: &[u32] = match ch {
            0x4b | 0x6b | 0x212a => &[0x4b, 0x6b, 0x212a],
            0x03a3 | 0x03c2 | 0x03c3 => &[0x03a3, 0x03c2, 0x03c3],
            _ => {
                out[0] = ch;
                return 1;
            }
        };
        out[..group.len()].copy_from_slice(group);
        group.len()
    }
}

// check: REMATCH-ASSERT-1, REMATCH-CASE-1, REMATCH-WORK-1
#[test]
fn word_boundary_queries_predecessor_before_successor_debit() -> Result<(), &'static str> {
    let mode = Mode::Unicode;
    let p = program(
        &[WordBoundary { negate: false }],
        Options {
            i: true,
            ..opts(mode)
        },
    )?;
    let chars = input(&[0x212a, 0x03a3], mode)?;
    let events = [Start, Visit, Read, Read, Accept];
    let calls = [(mode, 0x212a), (mode, 0x03a3)];
    for (budget, call_count) in [(2, 0), (3, 1), (4, 2), (5, 2)] {
        let provider = BoundaryWitness::default();
        traced(budget as u64, &events[..budget], |meter| {
            let result = attempt(&p, &chars, 1, &provider, meter);
            if budget == 5 {
                found(result, span(1, 1), &[])
            } else {
                check(
                    result.err() == Some(Error::Resource(Resource::Fuel)),
                    "boundary must suspend at missing fuel",
                )
            }
        })?;
        check(
            *provider.0.borrow() == calls[..call_count],
            "provider called outside paid Read",
        )?;
    }
    Ok(())
}
