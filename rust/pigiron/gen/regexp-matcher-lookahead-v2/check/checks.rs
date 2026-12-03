#![forbid(unsafe_code)]

use pigiron_regexp_matcher_lookahead_v2::{
    attempt, compile, prepare, search, Canonicalize16, Error, Event, Feature, Input,
    Member as ClassMember, Meter, Mode, Options, Program, Resource, Span, Term,
};

// Complete Unicode 16 equivalence classes for all characters consulted by the
// case-enabled vectors. Other characters are outside this fixture's test alphabet.
struct CaseFixture;

impl CaseFixture {
    fn class(mode: Mode, ch: u32) -> Option<&'static [u32]> {
        match (mode, ch) {
            (Mode::Unicode, 0x004B | 0x006B | 0x212A) => Some(&[0x004B, 0x006B, 0x212A]),
            (Mode::Unit, 0x004B | 0x006B) => Some(&[0x004B, 0x006B]),
            (Mode::Unicode, 0x0053 | 0x0073 | 0x017F) => Some(&[0x0053, 0x0073, 0x017F]),
            (Mode::Unicode, 0x00DF | 0x1E9E) => Some(&[0x00DF, 0x1E9E]),
            (Mode::Unicode, 0x10400 | 0x10428) => Some(&[0x10400, 0x10428]),
            _ => None,
        }
    }
}

impl Canonicalize16 for CaseFixture {
    fn canonicalize(&self, mode: Mode, ch: u32) -> u32 {
        match (mode, ch) {
            (Mode::Unicode, 0x004B | 0x212A) => 0x006B,
            (Mode::Unit, 0x006B) => 0x004B,
            (Mode::Unicode, 0x0053 | 0x017F) => 0x0073,
            (Mode::Unicode, 0x1E9E) => 0x00DF,
            (Mode::Unicode, 0x10400) => 0x10428,
            _ => ch,
        }
    }

    fn variants(&self, mode: Mode, ch: u32, out: &mut [u32; 4]) -> usize {
        if let Some(class) = Self::class(mode, ch) {
            out[..class.len()].copy_from_slice(class);
            class.len()
        } else {
            out[0] = ch;
            1
        }
    }
}

const ASSERTION: &str = "specgraph assertion";
const FUEL: Error = Error::Resource(Resource::Fuel);
const POS: Term<'static> = Term::LookAhead { negate: false };
const NEG: Term<'static> = Term::LookAhead { negate: true };
const REF: Term<'static> = Term::Backreference { slot: 0 };

type Verdict = Result<(), &'static str>;

fn check(condition: bool) -> Verdict {
    if condition {
        Ok(())
    } else {
        Err(ASSERTION)
    }
}

fn literal(ch: u8) -> Term<'static> {
    Term::Literal(u32::from(ch))
}

fn span(start: u32, end: u32) -> Span {
    Span { start, end }
}

fn options(mode: Mode, i: bool) -> Options {
    Options {
        mode,
        i,
        m: false,
        s: false,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Outcome<'a> {
    Error(Error),
    Miss,
    Hit(Span, &'a [Option<Span>]),
}

fn prepared(
    terms: &[Term<'_>],
    units: &[u16],
    opts: Options,
) -> Result<(Program, Input), &'static str> {
    let mut meter = Meter::new(u64::MAX, None);
    let program = compile(terms, opts, &mut meter).map_err(|_| "helper compile failed")?;
    let input = prepare(units, opts.mode, &mut meter).map_err(|_| "helper prepare failed")?;
    Ok((program, input))
}

fn with_trace(
    fuel: u64,
    expected: &[Event],
    capacity: Option<usize>,
    run: impl FnOnce(&mut Meter<'_>) -> Verdict,
) -> Verdict {
    let mut buffer = capacity.map(|size| vec![Event::Decode; size]);
    {
        let mut meter = Meter::new(fuel, buffer.as_deref_mut());
        check(meter.spent() == 0 && meter.remaining() == fuel)?;
        run(&mut meter)?;
        check(meter.spent() == expected.len() as u64)?;
        check(meter.remaining() == fuel - expected.len() as u64)?;
    }
    if let Some(buffer) = buffer {
        let stored = expected.len().min(buffer.len());
        check(buffer[..stored] == expected[..stored])?;
        check(buffer[stored..].iter().all(|&event| event == Event::Decode))?;
    }
    Ok(())
}

fn traced_match(
    program: &Program,
    input: &Input,
    start: u32,
    searching: bool,
    trace: &[Event],
    final_outcome: Outcome<'_>,
) -> Verdict {
    for budget in 0..=trace.len() + 2 {
        let prefix = &trace[..trace.len().min(budget)];
        let outcome = if budget < trace.len() {
            Outcome::Error(FUEL)
        } else {
            final_outcome
        };
        for capacity in [None, Some(0), Some(3), Some(trace.len() + 2)] {
            with_trace(budget as u64, prefix, capacity, |meter| {
                let result = if searching {
                    search(program, input, start, &CaseFixture, meter)
                } else {
                    attempt(program, input, start, &CaseFixture, meter)
                };
                check(match result {
                    Err(error) => outcome == Outcome::Error(error),
                    Ok(None) => outcome == Outcome::Miss,
                    Ok(Some(ref hit)) => outcome == Outcome::Hit(hit.span(), hit.captures()),
                })
            })?;
        }
    }
    Ok(())
}

fn traced_compile(terms: &[Term<'_>], trace: &[Event], outcome: Option<Error>) -> Verdict {
    for budget in 0..=trace.len() + 2 {
        let prefix = &trace[..trace.len().min(budget)];
        let error = if budget < trace.len() {
            Some(FUEL)
        } else {
            outcome
        };
        for capacity in [None, Some(0), Some(3), Some(trace.len() + 2)] {
            with_trace(budget as u64, prefix, capacity, |meter| {
                check(compile(terms, options(Mode::Unit, false), meter).err() == error)
            })?;
        }
    }
    Ok(())
}

// check: RELOOK-PARSE-1, RELOOK-BUILD-1, RELOOK-WORK-1
#[test]
fn references_follow_members_and_precede_deferral() -> Result<(), &'static str> {
    use Event::*;
    let members = [ClassMember::Range(1, 2)];
    let class = Term::Class {
        negate: false,
        members: &members,
    };
    let complete = [Term::Seq, REF, NEG, Term::Capture, class];
    let validation = [
        ValidateTerm,
        ValidateTerm,
        ValidateTerm,
        ValidateTerm,
        ValidateTerm,
        ValidateMember,
        ValidateReference,
    ];
    let mut build = validation.to_vec();
    build.extend([
        BuildTerm,
        BuildTerm,
        BuildTerm,
        BuildTerm,
        BuildTerm,
        BuildMember,
    ]);
    traced_compile(&complete, &build, None)?;
    let invalid_member = [ClassMember::Range(2, 1)];
    let invalid_class = Term::Class {
        negate: false,
        members: &invalid_member,
    };
    let invalid = [
        Term::Seq,
        Term::Backreference { slot: 1 },
        NEG,
        Term::Capture,
        invalid_class,
    ];
    traced_compile(&invalid, &validation[..6], Some(Error::InvalidProgram))?;
    let unsupported = Term::Deferred(Feature::Lookaround);
    traced_compile(
        &[Term::Seq, REF, unsupported],
        &[ValidateTerm, ValidateTerm, ValidateTerm, ValidateReference],
        Some(Error::InvalidProgram),
    )?;
    traced_compile(
        &[Term::Seq, Term::Empty, unsupported],
        &[ValidateTerm, ValidateTerm, ValidateTerm],
        Some(Error::Deferred(Feature::Lookaround)),
    )?;
    traced_compile(
        &[Term::Seq, REF, unsupported, Term::Empty],
        &[ValidateTerm; 4],
        Some(Error::InvalidProgram),
    )?;
    traced_compile(&[POS], &[ValidateTerm], Some(Error::InvalidProgram))
}

// check: RELOOK-PARSE-1, RELOOK-LIMIT-1
#[test]
fn program_limits_precede_reference_validation() -> Result<(), &'static str> {
    use Event::*;
    let mut terms = vec![Term::Seq, Term::Backreference { slot: 63 }, POS];
    terms.extend([Term::Capture; 64]);
    terms.push(Term::Empty);
    let mut trace = vec![ValidateTerm; 68];
    trace.push(ValidateReference);
    trace.extend([BuildTerm; 68]);
    traced_compile(&terms, &trace, None)?;
    terms.insert(67, Term::Capture);
    traced_compile(
        &terms,
        &[ValidateTerm; 68],
        Some(Error::Resource(Resource::Program)),
    )?;
    traced_compile(
        &[Term::Empty; 1025],
        &[],
        Some(Error::Resource(Resource::Program)),
    )
}

// check: RELOOK-ASSERTION-1, RELOOK-CAPTURE-1, RELOOK-WORK-1
#[test]
fn positive_success_keeps_outlying_capture() -> Result<(), &'static str> {
    use Event::*;
    let (program, input) = prepared(
        &[
            Term::Capture,
            POS,
            Term::Capture,
            Term::Alt,
            literal(b'a'),
            Term::Empty,
        ],
        &[97],
        options(Mode::Unit, false),
    )?;
    traced_match(
        &program,
        &input,
        0,
        false,
        &[
            Start,
            Init,
            Init,
            Visit,
            Visit,
            LookEnter,
            Visit,
            Visit,
            Fork,
            Visit,
            Read,
            Compare,
            Save,
            LookDiscard,
            LookPass,
            Save,
            Accept,
            Emit,
            Emit,
        ],
        Outcome::Hit(span(0, 0), &[Some(span(0, 0)), Some(span(0, 1))]),
    )
}

// check: RELOOK-ASSERTION-1, RELOOK-ORDER-1, RELOOK-WORK-1
#[test]
fn failed_positive_resumes_local_then_outer_choice() -> Result<(), &'static str> {
    use Event::*;
    let (program, input) = prepared(
        &[
            Term::Alt,
            POS,
            Term::Alt,
            literal(b'a'),
            literal(b'b'),
            literal(b'c'),
        ],
        &[99],
        options(Mode::Unit, false),
    )?;
    traced_match(
        &program,
        &input,
        0,
        false,
        &[
            Start, Visit, Fork, Visit, LookEnter, Visit, Fork, Visit, Read, Compare, Resume, Visit,
            Read, Compare, LookFail, Resume, Visit, Read, Compare, Accept,
        ],
        Outcome::Hit(span(0, 1), &[]),
    )
}

// check: RELOOK-ASSERTION-1, RELOOK-CAPTURE-1, RELOOK-REFERENCE-1, RELOOK-WORK-1
#[test]
fn negative_success_restores_entry_captures_before_reference() -> Result<(), &'static str> {
    use Event::*;
    let (program, input) = prepared(
        &[
            Term::Seq,
            NEG,
            Term::Seq,
            Term::Capture,
            literal(b'a'),
            literal(b'b'),
            REF,
        ],
        &[97],
        options(Mode::Unit, false),
    )?;
    traced_match(
        &program,
        &input,
        0,
        true,
        &[
            Start, Init, Visit, Visit, LookEnter, Visit, Visit, Visit, Read, Compare, Save, Visit,
            Read, LookFail, Visit, RefSlot, Accept, Emit,
        ],
        Outcome::Hit(span(0, 0), &[None]),
    )
}

// check: RELOOK-ASSERTION-1, RELOOK-ORDER-1, RELOOK-WORK-1
#[test]
fn negative_failure_discards_then_resumes_outer() -> Result<(), &'static str> {
    use Event::*;
    let (program, input) = prepared(
        &[
            Term::Alt,
            NEG,
            Term::Alt,
            Term::Alt,
            Term::Empty,
            Term::Empty,
            Term::Empty,
            Term::End,
        ],
        &[],
        options(Mode::Unit, false),
    )?;
    traced_match(
        &program,
        &input,
        0,
        false,
        &[
            Start,
            Visit,
            Fork,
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
            Resume,
            Visit,
            Accept,
        ],
        Outcome::Hit(span(0, 0), &[]),
    )
}

// check: RELOOK-ASSERTION-1, RELOOK-REFERENCE-1, RELOOK-TERMINATE-1
#[test]
fn child_choices_are_atomic_when_parent_continuation_fails() -> Result<(), &'static str> {
    use Event::*;
    let (program, input) = prepared(
        &[
            Term::Seq,
            POS,
            Term::Capture,
            Term::Alt,
            literal(b'a'),
            Term::Empty,
            Term::Seq,
            REF,
            literal(b'a'),
        ],
        &[97],
        options(Mode::Unit, false),
    )?;
    let trace = [
        Start,
        Init,
        Visit,
        Visit,
        LookEnter,
        Visit,
        Visit,
        Fork,
        Visit,
        Read,
        Compare,
        Save,
        LookDiscard,
        LookPass,
        Visit,
        Visit,
        RefSlot,
        RefPair,
        Visit,
        Read,
    ];
    // Retrying the empty assertion alternative would leave the only input character
    // for the trailing literal. The committed capture makes the reference consume it.
    traced_match(&program, &input, 0, false, &trace, Outcome::Miss)
}

// check: RELOOK-PARSE-1, RELOOK-CAPTURE-1, RELOOK-REFERENCE-1
#[test]
fn forward_and_open_capture_references_are_undefined() -> Result<(), &'static str> {
    use Event::*;
    let (forward, input) = prepared(
        &[Term::Seq, REF, Term::Capture, literal(b'a')],
        &[97],
        options(Mode::Unit, false),
    )?;
    let (open, _) = prepared(
        &[Term::Capture, Term::Seq, REF, literal(b'a')],
        &[97],
        options(Mode::Unit, false),
    )?;
    let forward_trace = [
        Start, Init, Visit, Visit, RefSlot, Visit, Visit, Read, Compare, Save, Accept, Emit,
    ];
    let open_trace = [
        Start, Init, Visit, Visit, Visit, RefSlot, Visit, Read, Compare, Save, Accept, Emit,
    ];
    let hit = [Some(span(0, 1))];
    traced_match(
        &forward,
        &input,
        0,
        false,
        &forward_trace,
        Outcome::Hit(span(0, 1), &hit),
    )?;
    traced_match(
        &open,
        &input,
        0,
        false,
        &open_trace,
        Outcome::Hit(span(0, 1), &hit),
    )
}

// check: RELOOK-ASSERTION-1, RELOOK-REFERENCE-1, RELOOK-WORK-1
#[test]
fn overlapping_reference_pairs_and_short_candidate_use_exact_fuel() -> Result<(), &'static str> {
    use Event::*;
    let terms = [
        Term::Seq,
        POS,
        Term::Capture,
        Term::Seq,
        literal(b'a'),
        literal(b'b'),
        Term::Seq,
        Term::Dot,
        REF,
    ];
    let trace = [
        Start, Init, Visit, Visit, LookEnter, Visit, Visit, Visit, Read, Compare, Visit, Read,
        Compare, Save, LookPass, Visit, Visit, Read, Visit, RefSlot, RefPair,
    ];
    let opts = options(Mode::Unit, false);
    let (program, input) = prepared(&terms, &[97, 98, 98], opts)?;
    traced_match(&program, &input, 0, false, &trace, Outcome::Miss)?;
    let input = prepare(&[97, 98], opts.mode, &mut Meter::new(2, None))
        .map_err(|_| "helper prepare failed")?;
    traced_match(
        &program,
        &input,
        0,
        false,
        &trace[..trace.len() - 1],
        Outcome::Miss,
    )?;
    let terms = [
        Term::Seq,
        POS,
        Term::Capture,
        Term::Seq,
        literal(b'a'),
        literal(b'a'),
        Term::Seq,
        Term::Dot,
        REF,
    ];
    let (program, input) = prepared(&terms, &[97, 97, 97], opts)?;
    let mut success = trace.to_vec();
    success.extend([RefPair, Accept, Emit]);
    traced_match(
        &program,
        &input,
        0,
        false,
        &success,
        Outcome::Hit(span(0, 3), &[Some(span(0, 2))]),
    )
}

// check: RELOOK-REFERENCE-1, RELOOK-CASE-1, RELOOK-UTF16-1
#[test]
fn reference_folds_prepared_characters_by_mode() -> Result<(), &'static str> {
    use Event::*;
    let terms = [Term::Seq, Term::Capture, Term::Dot, REF];
    let base = [
        Start, Init, Visit, Visit, Visit, Read, Save, Visit, RefSlot, RefPair,
    ];
    let mut success = base.to_vec();
    success.extend([Accept, Emit]);
    let hit = Outcome::Hit(span(0, 2), &[Some(span(0, 1))]);
    for (units, mode, i, expected, trace) in [
        (
            &[0x006B, 0x212A][..],
            Mode::Unit,
            true,
            Outcome::Miss,
            &base[..],
        ),
        (
            &[0x006B, 0x212A],
            Mode::Unicode,
            false,
            Outcome::Miss,
            &base[..],
        ),
        (&[0x006B, 0x212A], Mode::Unicode, true, hit, &success[..]),
        (
            &[0xD801, 0xDC00, 0xD801, 0xDC28],
            Mode::Unicode,
            true,
            hit,
            &success[..],
        ),
        (
            &[0xD801, 0xDC00, 0xD801, 0xDC28],
            Mode::Unit,
            true,
            Outcome::Miss,
            &base[..],
        ),
        (&[0xD800, 0xD800], Mode::Unicode, true, hit, &success[..]),
        (
            &[0x00DF, 0x0073, 0x0073],
            Mode::Unicode,
            true,
            Outcome::Miss,
            &base[..],
        ),
    ] {
        let (program, input) = prepared(&terms, units, options(mode, i))?;
        traced_match(&program, &input, 0, false, trace, expected)?;
        if mode == Mode::Unicode && units.len() == 4 {
            check(
                input.len() == 2
                    && input.unit_offset(1) == Some(2)
                    && input.unit_offset(2) == Some(4)
                    && input.unit_offset(3).is_none(),
            )?;
        }
    }
    Ok(())
}

// check: RELOOK-SCRATCH-1, RELOOK-TERMINATE-1, RELOOK-WORK-1
#[test]
fn assertion_fork_respects_aggregate_choice_limit() -> Result<(), &'static str> {
    use Event::*;
    let repeat = Term::Repeat {
        min: 0,
        max: Some(4096),
        lazy: false,
    };
    let (program, input) = prepared(
        &[
            Term::Seq,
            repeat,
            literal(b'a'),
            NEG,
            Term::Alt,
            literal(b'b'),
            literal(b'c'),
        ],
        &vec![97; 4096],
        options(Mode::Unit, false),
    )?;
    let mut trace = vec![Start, Visit, Visit, Repeat];
    for _ in 0..4096 {
        trace.extend([Fork, Enter, Visit, Read, Compare, Progress, Repeat]);
    }
    trace.extend([Visit, LookEnter, Visit, Fork]);
    check(trace.len() == 28680)?;
    for (budget, expected_error) in [
        (28679, FUEL),
        (28680, Error::Resource(Resource::Scratch)),
        (28681, Error::Resource(Resource::Scratch)),
    ] {
        let prefix = &trace[..trace.len().min(budget)];
        for run in [attempt, search] {
            with_trace(budget as u64, prefix, Some(trace.len() + 2), |meter| {
                check(run(&program, &input, 0, &CaseFixture, meter).err() == Some(expected_error))
            })?;
        }
    }
    Ok(())
}

// check: RELOOK-SCRATCH-1, RELOOK-STORAGE-1, RELOOK-WORK-1
#[test]
fn maximum_assertion_depth_and_long_discard_history() -> Result<(), &'static str> {
    use Event::*;
    let mut terms = vec![POS; 1023];
    terms.push(Term::Empty);
    let opts = options(Mode::Unit, false);
    let (program, input) = prepared(&terms, &[], opts)?;
    let mut depth_trace = vec![Start];
    for _ in 0..1023 {
        depth_trace.extend([Visit, LookEnter]);
    }
    depth_trace.push(Visit);
    depth_trace.extend([LookPass; 1023]);
    depth_trace.push(Accept);
    check(depth_trace.len() == 3072)?;
    for budget in [0, 2046, 2047, 2048, 3071, 3072] {
        let prefix = &depth_trace[..budget];
        with_trace(
            budget as u64,
            prefix,
            Some(depth_trace.len() + 2),
            |meter| {
                let result = attempt(&program, &input, 0, &CaseFixture, meter);
                if budget < depth_trace.len() {
                    check(result.err() == Some(FUEL))
                } else {
                    let hit = result.ok().flatten().ok_or(ASSERTION)?;
                    check(hit.span() == span(0, 0) && hit.captures().is_empty())
                }
            },
        )?;
    }

    let repeat = Term::Repeat {
        min: 65535,
        max: Some(65535),
        lazy: false,
    };
    let (program, input) = prepared(
        &[repeat, POS, Term::Alt, Term::Empty, Term::Empty],
        &[],
        opts,
    )?;
    let mut history = vec![Start, Visit, Repeat];
    for _ in 0..65535 {
        history.extend([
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
    history.push(Accept);
    check(history.len() == 655354)?;
    with_trace(655354, &history, Some(history.len() + 2), |meter| {
        let hit = attempt(&program, &input, 0, &CaseFixture, meter)
            .ok()
            .flatten()
            .ok_or(ASSERTION)?;
        check(hit.span() == span(0, 0) && hit.captures().is_empty())
    })
}

// check: RELOOK-ORDER-1, RELOOK-REPEAT-1, RELOOK-TERMINATE-1
#[test]
fn inherited_v1_greedy_empty_iterations_keep_their_event_schedule() -> Result<(), &'static str> {
    use Event::*;
    let (program, input) = prepared(
        &[
            Term::Repeat {
                min: 0,
                max: None,
                lazy: false,
            },
            Term::Capture,
            Term::Empty,
        ],
        &[],
        options(Mode::Unit, false),
    )?;
    traced_match(
        &program,
        &input,
        0,
        false,
        &[
            Start, Init, Visit, Repeat, Fork, Enter, Clear, Visit, Visit, Save, Progress, Resume,
            Accept, Emit,
        ],
        Outcome::Hit(span(0, 0), &[None]),
    )
}

// check: RELOOK-UTF16-1, RELOOK-ASSERTION-1, RELOOK-ORDER-1, RELOOK-WORK-1
#[test]
fn search_reaches_terminal_assertion() -> Result<(), &'static str> {
    use Event::*;
    let (program, input) = prepared(&[POS, Term::End], &[97], options(Mode::Unit, false))?;
    traced_match(
        &program,
        &input,
        0,
        true,
        &[
            Start, Visit, LookEnter, Visit, LookFail, Start, Visit, LookEnter, Visit, LookPass,
            Accept,
        ],
        Outcome::Hit(span(1, 1), &[]),
    )?;
    traced_match(
        &program,
        &input,
        2,
        true,
        &[],
        Outcome::Error(Error::Boundary),
    )?;
    let wrong_mode = prepare(&[97], Mode::Unicode, &mut Meter::new(1, None))
        .map_err(|_| "helper prepare failed")?;
    traced_match(
        &program,
        &wrong_mode,
        0,
        false,
        &[],
        Outcome::Error(Error::Boundary),
    )
}

// check: RELOOK-ASSERTION-1, RELOOK-CAPTURE-1, RELOOK-REFERENCE-1, RELOOK-WORK-1
#[test]
fn nested_assertions_restore_each_cursor() -> Result<(), &'static str> {
    use Event::*;
    let (program, input) = prepared(
        &[
            Term::Seq,
            POS,
            Term::Seq,
            POS,
            Term::Capture,
            literal(b'a'),
            REF,
            REF,
        ],
        &[97],
        options(Mode::Unit, false),
    )?;
    traced_match(
        &program,
        &input,
        0,
        false,
        &[
            Start, Init, Visit, Visit, LookEnter, Visit, Visit, LookEnter, Visit, Visit, Read,
            Compare, Save, LookPass, Visit, RefSlot, RefPair, LookPass, Visit, RefSlot, RefPair,
            Accept, Emit,
        ],
        Outcome::Hit(span(0, 1), &[Some(span(0, 1))]),
    )
}

// check: RELOOK-ASSERTION-1, RELOOK-CAPTURE-1, RELOOK-REPEAT-1, RELOOK-REFERENCE-1
#[test]
fn optional_zero_width_iteration_rolls_back_assertion_capture() -> Result<(), &'static str> {
    use Event::*;
    let opts = options(Mode::Unit, false);
    let repeat = |min, max| Term::Repeat {
        min,
        max,
        lazy: false,
    };
    let terms = |min, max| {
        [
            Term::Seq,
            repeat(min, max),
            POS,
            Term::Capture,
            literal(b'a'),
            REF,
        ]
    };
    let (program, input) = prepared(&terms(0, None), &[97], opts)?;
    traced_match(
        &program,
        &input,
        0,
        false,
        &[
            Start, Init, Visit, Visit, Repeat, Fork, Enter, Clear, Visit, LookEnter, Visit, Visit,
            Read, Compare, Save, LookPass, Progress, Resume, Visit, RefSlot, Accept, Emit,
        ],
        Outcome::Hit(span(0, 0), &[None]),
    )?;
    let (program, _) = prepared(&terms(1, Some(1)), &[97], opts)?;
    traced_match(
        &program,
        &input,
        0,
        false,
        &[
            Start, Init, Visit, Visit, Repeat, Enter, Clear, Visit, LookEnter, Visit, Visit, Read,
            Compare, Save, LookPass, Progress, Repeat, Visit, RefSlot, RefPair, Accept, Emit,
        ],
        Outcome::Hit(span(0, 1), &[Some(span(0, 1))]),
    )
}

// check: RELOOK-ATOM-1, RELOOK-SET-1, RELOOK-ASSERT-1, RELOOK-CASE-1
#[test]
fn inherited_class_and_boundary_use_case_rules() -> Result<(), &'static str> {
    use pigiron_regexp_matcher_lookahead_v2::Set;
    use Event::*;
    let members = [ClassMember::Range(0x006B, 0x006B)];
    let terms = [
        Term::Seq,
        Term::WordBoundary { negate: false },
        Term::Class {
            negate: false,
            members: &members,
        },
    ];
    let opts = options(Mode::Unicode, true);
    let (program, input) = prepared(&terms, &[0x212A], opts)?;
    traced_match(
        &program,
        &input,
        0,
        false,
        &[
            Start, Visit, Visit, Read, Read, Visit, Read, Member, Variants, Candidate, Candidate,
            Accept,
        ],
        Outcome::Hit(span(0, 1), &[]),
    )?;
    let members = [ClassMember::Set(Set::Space)];
    let (program, input) = prepared(
        &[Term::Class {
            negate: false,
            members: &members,
        }],
        &[0xFEFF, 0x0085],
        options(Mode::Unit, false),
    )?;
    traced_match(
        &program,
        &input,
        0,
        false,
        &[Start, Visit, Read, Member, Accept],
        Outcome::Hit(span(0, 1), &[]),
    )?;
    traced_match(
        &program,
        &input,
        1,
        false,
        &[Start, Visit, Read, Member],
        Outcome::Miss,
    )
}

// check: RELOOK-ORDER-1, RELOOK-ASSERTION-1, RELOOK-REFERENCE-1, RELOOK-WORK-1
#[test]
fn search_obeys_adjacent_character_predicates() -> Result<(), &'static str> {
    let opts = options(Mode::Unit, false);
    let positive = [
        Term::Seq,
        POS,
        Term::Capture,
        Term::Dot,
        Term::Seq,
        REF,
        REF,
    ];
    let negative = [Term::Seq, Term::Capture, Term::Dot, NEG, REF];
    let mut build_meter = Meter::new(u64::MAX, None);
    let positive =
        compile(&positive, opts, &mut build_meter).map_err(|_| "helper compile failed")?;
    let negative =
        compile(&negative, opts, &mut build_meter).map_err(|_| "helper compile failed")?;
    for length in 0..=5 {
        for bits in 0..(1u32 << length) {
            let units: Vec<u16> = (0..length)
                .map(|index| 97 + ((bits >> index) & 1) as u16)
                .collect();
            let input = prepare(&units, opts.mode, &mut Meter::new(u64::MAX, None))
                .map_err(|_| "helper prepare failed")?;
            for start in 0..=length {
                let suffix = &units[start as usize..];
                let double = suffix.windows(2).position(|pair| pair[0] == pair[1]);
                let distinct = suffix
                    .iter()
                    .enumerate()
                    .find_map(|(index, ch)| (suffix.get(index + 1) != Some(ch)).then_some(index));
                for (program, expected, width) in [(&positive, double, 2), (&negative, distinct, 1)]
                {
                    let mut fuel = Meter::new(u64::MAX, None);
                    let got = search(program, &input, start, &CaseFixture, &mut fuel)
                        .map_err(|_| ASSERTION)?;
                    match (got, expected) {
                        (None, None) => (),
                        (Some(hit), Some(index)) => {
                            let found = start + index as u32;
                            check(hit.span() == span(found, found + width))?;
                            check(hit.captures() == &[Some(span(found, found + 1))])?;
                        }
                        _ => return Err(ASSERTION),
                    }
                }
            }
        }
    }
    Ok(())
}
