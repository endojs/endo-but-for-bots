#![forbid(unsafe_code)]

use std::cell::RefCell;

use pigiron_regexp_matcher_properties_v3::{
    Canonicalize16, Error, Event, Meter, Mode, Options, Resource, Span, Term, attempt, compile,
    prepare,
};

const ASSERTION: &str = "specgraph assertion";
const UNIT: Options = Options {
    mode: Mode::Unit,
    i: false,
    m: false,
    s: false,
};
const POS: Term<'static> = Term::LookAhead { negate: false };
const REF: Term<'static> = Term::Backreference { slot: 0 };

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CaseCall {
    Canonicalize(Mode, u32),
    Variants(Mode, u32),
}

#[derive(Default)]
struct RecordingCase(RefCell<Vec<CaseCall>>);

impl RecordingCase {
    // Complete Unicode 16 classes for the exercised alphabet.
    fn class(mode: Mode, ch: u32) -> Option<&'static [u32]> {
        match (mode, ch) {
            (_, 0x0041 | 0x0061) => Some(&[0x0041, 0x0061]),
            (_, 0x0042 | 0x0062) => Some(&[0x0042, 0x0062]),
            (_, 0x0058 | 0x0078) => Some(&[0x0058, 0x0078]),
            (Mode::Unicode, 0x004B | 0x006B | 0x212A) => Some(&[0x004B, 0x006B, 0x212A]),
            (Mode::Unit, 0x004B | 0x006B) => Some(&[0x004B, 0x006B]),
            _ => None,
        }
    }
}

impl Canonicalize16 for RecordingCase {
    // The log observes the invocation schedule and never affects the answers.
    fn canonicalize(&self, mode: Mode, ch: u32) -> u32 {
        self.0.borrow_mut().push(CaseCall::Canonicalize(mode, ch));
        match (mode, Self::class(mode, ch)) {
            (Mode::Unit, Some(class)) => class[0],
            (Mode::Unicode, Some(class)) => class[1],
            (_, None) => ch,
        }
    }

    fn variants(&self, mode: Mode, ch: u32, out: &mut [u32; 4]) -> usize {
        self.0.borrow_mut().push(CaseCall::Variants(mode, ch));
        if let Some(class) = Self::class(mode, ch) {
            out[..class.len()].copy_from_slice(class);
            class.len()
        } else {
            out[0] = ch;
            1
        }
    }
}

fn require(condition: bool) -> Result<(), &'static str> {
    condition.then_some(()).ok_or(ASSERTION)
}

fn literal(ch: u8) -> Term<'static> {
    Term::Literal(u32::from(ch))
}

fn expect_hit(
    terms: &[Term<'_>],
    units: &[u16],
    expected: Span,
    captures: &[Option<Span>],
) -> Result<(), &'static str> {
    let mut meter = Meter::new(100, None);
    let program = compile(terms, UNIT, &mut meter).map_err(|_| ASSERTION)?;
    let input = prepare(units, Mode::Unit, &mut meter).map_err(|_| ASSERTION)?;
    let provider = RecordingCase::default();
    let result = attempt(&program, &input, 0, &provider, &mut meter)
        .map_err(|_| ASSERTION)?
        .ok_or(ASSERTION)?;
    require(result.span() == expected && result.captures() == captures)?;
    require(provider.0.borrow().is_empty())
}

// check: REMPROP-PARSE-1, REMPROP-WORK-1
#[test]
fn invalid_reference_first_stops_the_postpass() -> Result<(), &'static str> {
    use Term::*;
    let terms = [Seq, Backreference { slot: 1 }, Seq, REF, Capture, Empty];
    let mut trace = [Event::Decode; 8];
    let mut meter = Meter::new(7, Some(&mut trace));
    require(compile(&terms, UNIT, &mut meter).err() == Some(Error::InvalidProgram))?;
    require(meter.remaining() == 0)?;
    require(trace[..6] == [Event::ValidateTerm; 6])?;
    require(trace[6..] == [Event::ValidateReference, Event::Decode])
}

// check: REMPROP-REFERENCE-1, REMPROP-CASE-1
#[test]
fn reference_reads_distinct_pairs_in_forward_order() -> Result<(), &'static str> {
    use Term::*;
    expect_hit(
        &[Seq, Capture, Seq, literal(b'a'), literal(b'b'), REF],
        &[97, 98, 97, 98],
        Span { start: 0, end: 4 },
        &[Some(Span { start: 0, end: 2 })],
    )
}

// check: REMPROP-ASSERTION-1, REMPROP-ORDER-1, REMPROP-CAPTURE-1, REMPROP-CASE-1
#[test]
fn local_retry_keeps_parent_continuation_and_restores_local_cursor() -> Result<(), &'static str> {
    use Term::*;
    expect_hit(
        &[
            Seq,
            POS,
            Capture,
            Alt,
            Seq,
            literal(b'a'),
            literal(b'x'),
            literal(b'a'),
            REF,
        ],
        &[97],
        Span { start: 0, end: 1 },
        &[Some(Span { start: 0, end: 1 })],
    )
}

// check: REMPROP-CASE-1, REMPROP-REFERENCE-1, REMPROP-WORK-1
#[test]
fn comparison_provider_receives_ordered_and_identical_pairs() -> Result<(), &'static str> {
    use Term::*;
    let unicode = Options {
        mode: Mode::Unicode,
        i: true,
        ..UNIT
    };
    for (terms, units, expected, compare_fuel) in [
        (&[Literal(0x212A)][..], &[0x006B][..], [0x006B, 0x212A], 4),
        (
            &[Seq, Capture, Dot, REF][..],
            &[0x006B, 0x212A][..],
            [0x006B, 0x212A],
            10,
        ),
        (
            &[Seq, Capture, Dot, REF][..],
            &[0x006B, 0x006B][..],
            [0x006B, 0x006B],
            10,
        ),
    ] {
        let mut meter = Meter::new(40, None);
        let program = compile(terms, unicode, &mut meter).map_err(|_| ASSERTION)?;
        let input = prepare(units, unicode.mode, &mut meter).map_err(|_| ASSERTION)?;
        let provider = RecordingCase::default();
        let limited = attempt(
            &program,
            &input,
            0,
            &provider,
            &mut Meter::new(compare_fuel - 1, None),
        );
        require(matches!(limited, Err(Error::Resource(Resource::Fuel))))?;
        require(provider.0.borrow().is_empty())?;
        let full = attempt(&program, &input, 0, &provider, &mut Meter::new(30, None))
            .map_err(|_| ASSERTION)?;
        require(full.is_some())?;
        require(
            provider.0.borrow().as_slice()
                == expected.map(|ch| CaseCall::Canonicalize(unicode.mode, ch)),
        )?;
    }
    Ok(())
}
