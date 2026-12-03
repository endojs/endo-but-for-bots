#![forbid(unsafe_code)]

use std::cell::Cell;

use pigiron_regexp_matcher_properties_v3::{
    Canonicalize16, Error, Event, Feature, Member as ClassMember, Meter, Mode, Options, Resource,
    Set, Span, Term, attempt, compile, prepare, search,
};

const ASSERTION: &str = "specgraph assertion";
const UNIT: Options = Options {
    mode: Mode::Unit,
    i: false,
    m: false,
    s: false,
};
const UNICODE: Options = Options {
    mode: Mode::Unicode,
    ..UNIT
};

// Every run here has i clear. Record any call while answering according
// to Unicode 16 for the exercised alphabet.
#[derive(Default)]
struct UnusedCase(Cell<bool>);

impl Canonicalize16 for UnusedCase {
    fn canonicalize(&self, mode: Mode, ch: u32) -> u32 {
        self.0.set(true);
        match (mode, ch) {
            (Mode::Unit, 0x61..=0x63) => ch - 0x20,
            (Mode::Unicode, 0x41..=0x43) => ch + 0x20,
            _ => ch,
        }
    }

    fn variants(&self, _: Mode, ch: u32, out: &mut [u32; 4]) -> usize {
        self.0.set(true);
        match ch {
            0x41..=0x43 => {
                out[..2].copy_from_slice(&[ch, ch + 0x20]);
                2
            }
            0x61..=0x63 => {
                out[..2].copy_from_slice(&[ch - 0x20, ch]);
                2
            }
            _ => {
                out[0] = ch;
                1
            }
        }
    }
}

fn require(condition: bool) -> Result<(), &'static str> {
    condition.then_some(()).ok_or(ASSERTION)
}

fn class(members: &[ClassMember], negate: bool) -> Term<'_> {
    Term::Class { members, negate }
}

fn repeat(min: u32, max: Option<u32>, lazy: bool) -> Term<'static> {
    Term::Repeat { min, max, lazy }
}

// check: REMPROP-LIMIT-1, REMPROP-PARSE-1, REMPROP-BUILD-1
#[test]
fn class_quota_and_build_boundary() -> Result<(), &'static str> {
    use Event::*;
    let exact = [ClassMember::Set(Set::Digit); 1024];
    let mut meter = Meter::new(2050, None);
    require(compile(&[class(&exact, false)], UNIT, &mut meter).is_ok())?;
    require(meter.spent() == 2050)?;

    let mut excessive = [ClassMember::Set(Set::Digit); 1025];
    excessive[0] = ClassMember::Range(2, 1);
    let mut trace = [Decode; 3];
    let mut meter = Meter::new(3, Some(&mut trace));
    require(
        compile(&[class(&excessive, false)], UNIT, &mut meter).err()
            == Some(Error::Resource(Resource::Program)),
    )?;
    require(meter.spent() == 1)?;
    require(trace == [ValidateTerm, Decode, Decode])
}

// check: REMPROP-LIMIT-1, REMPROP-UTF16-1
#[test]
fn source_unit_quota_is_inclusive_and_precedes_debit() -> Result<(), &'static str> {
    let mut units = vec![0; 1_048_576];
    let mut meter = Meter::new(1_048_576, None);
    let input = prepare(&units, Mode::Unit, &mut meter).map_err(|_| ASSERTION)?;
    require(input.len() == 1_048_576 && meter.spent() == 1_048_576)?;
    units.push(0);
    let mut meter = Meter::new(0, None);
    require(
        prepare(&units, Mode::Unicode, &mut meter).err() == Some(Error::Resource(Resource::Input)),
    )?;
    require(meter.spent() == 0)
}

// check: REMPROP-PARSE-1
#[test]
fn mode_domains_and_first_deferred_construct() -> Result<(), &'static str> {
    use Term::*;
    for (term, options, outcome) in [
        (Literal(0x10000), UNIT, Some(Error::InvalidProgram)),
        (
            class(&[ClassMember::Range(0xFFFF, 0x10000)], false),
            UNIT,
            Some(Error::InvalidProgram),
        ),
        (Literal(0x10FFFF), UNICODE, None),
        (
            class(&[ClassMember::Range(0xD800, 0x10FFFF)], false),
            UNICODE,
            None,
        ),
        (
            class(&[ClassMember::Range(0x10FFFF, 0x110000)], false),
            UNICODE,
            Some(Error::InvalidProgram),
        ),
    ] {
        require(compile(&[term], options, &mut Meter::new(4, None)).err() == outcome)?;
    }
    for terms in [
        [
            Seq,
            Deferred(Feature::Lookaround),
            Deferred(Feature::RepeatBound),
            Empty,
        ],
        [
            Seq,
            Deferred(Feature::Lookaround),
            repeat(0, Some(65536), false),
            Empty,
        ],
        [
            Seq,
            repeat(0, Some(65536), false),
            Empty,
            Deferred(Feature::Lookaround),
        ],
        [
            Seq,
            repeat(65536, None, false),
            Empty,
            Deferred(Feature::Lookaround),
        ],
    ] {
        let (length, first) = match terms[1] {
            Deferred(Feature::Lookaround) if matches!(terms[2], Deferred(_)) => {
                (3, Feature::Lookaround)
            }
            Deferred(Feature::Lookaround) => (4, Feature::Lookaround),
            _ => (4, Feature::RepeatBound),
        };
        let mut meter = Meter::new(length as u64, None);
        require(compile(&terms[..length], UNIT, &mut meter).err() == Some(Error::Deferred(first)))?;
        require(meter.spent() == length as u64)?;
    }
    Ok(())
}

// check: REMPROP-UTF16-1, REMPROP-WORK-1, REMPROP-CASE-1
#[test]
fn unicode_edges_and_cumulative_meter() -> Result<(), &'static str> {
    use Event::*;
    let mut trace = [Accept; 10];
    let mut meter = Meter::new(8, Some(&mut trace));
    let input =
        prepare(&[0xDBFF, 0xDFFF, 0xDFFF], Mode::Unicode, &mut meter).map_err(|_| ASSERTION)?;
    require(!input.is_empty() && input.len() == 2)?;
    let offsets = [0, 1, 2, 3].map(|index| input.unit_offset(index));
    require(offsets == [Some(0), Some(2), Some(3), None])?;
    let program =
        compile(&[Term::Literal(0x10FFFF)], UNICODE, &mut meter).map_err(|_| ASSERTION)?;
    let provider = UnusedCase::default();
    let result = attempt(&program, &input, 0, &provider, &mut meter);
    require(!provider.0.get())?;
    require(matches!(result, Err(Error::Resource(Resource::Fuel))))?;
    require(meter.spent() == 8 && meter.remaining() == 0)?;
    require(
        trace
            == [
                Decode,
                Decode,
                ValidateTerm,
                BuildTerm,
                Start,
                Visit,
                Read,
                Compare,
                Accept,
                Accept,
            ],
    )
}

// check: REMPROP-ATOM-1, REMPROP-SET-1, REMPROP-WORK-1, REMPROP-CASE-1
#[test]
fn class_consults_in_order_and_complements_each_negation() -> Result<(), &'static str> {
    use Event::*;
    let cases: &[(Term<'_>, u16, &[Event])] = &[
        (
            class(
                &[ClassMember::Range(97, 98), ClassMember::Range(120, 122)],
                false,
            ),
            98,
            &[Start, Visit, Read, Member, Candidate, Accept],
        ),
        (
            class(
                &[ClassMember::Range(97, 98), ClassMember::Range(120, 122)],
                false,
            ),
            99,
            &[Start, Visit, Read, Member, Candidate, Member, Candidate],
        ),
        (
            class(&[ClassMember::Set(Set::Digit)], false),
            57,
            &[Start, Visit, Read, Member, Accept],
        ),
        (
            class(&[ClassMember::NotSet(Set::Digit)], false),
            97,
            &[Start, Visit, Read, Member, Accept],
        ),
        (
            class(&[ClassMember::Range(97, 97)], true),
            98,
            &[Start, Visit, Read, Member, Candidate, Accept],
        ),
    ];
    for &(term, unit, trace) in cases {
        let mut meter = Meter::new(20, None);
        let program = compile(&[term], UNIT, &mut meter).map_err(|_| ASSERTION)?;
        let input = prepare(&[unit], Mode::Unit, &mut meter).map_err(|_| ASSERTION)?;
        let mut stored = [Decode; 8];
        let mut meter = Meter::new(trace.len() as u64, Some(&mut stored));
        let provider = UnusedCase::default();
        let result = attempt(&program, &input, 0, &provider, &mut meter).map_err(|_| ASSERTION)?;
        require(!provider.0.get())?;
        require(result.is_some() == (trace.last() == Some(&Accept)))?;
        require(meter.remaining() == 0 && &stored[..trace.len()] == trace)?;
    }
    Ok(())
}

// check: REMPROP-ATOM-1, REMPROP-ASSERT-1, REMPROP-CASE-1
#[test]
fn dotall_and_line_assertions_use_unicode_separators() -> Result<(), &'static str> {
    for unit in [0x0A, 0x0D, 0x2028, 0x2029] {
        let mut meter = Meter::new(40, None);
        let input = prepare(&[unit], Mode::Unit, &mut meter).map_err(|_| ASSERTION)?;
        for (term, options, start, expected) in [
            (Term::Dot, UNIT, 0, None),
            (
                Term::Dot,
                Options { s: true, ..UNIT },
                0,
                Some(Span { start: 0, end: 1 }),
            ),
            (
                Term::Begin,
                Options { m: true, ..UNIT },
                1,
                Some(Span { start: 1, end: 1 }),
            ),
            (
                Term::End,
                Options { m: true, ..UNIT },
                0,
                Some(Span { start: 0, end: 0 }),
            ),
            (Term::End, UNIT, 0, None),
        ] {
            let program = compile(&[term], options, &mut meter).map_err(|_| ASSERTION)?;
            let provider = UnusedCase::default();
            let run =
                attempt(&program, &input, start, &provider, &mut meter).map_err(|_| ASSERTION)?;
            require(!provider.0.get())?;
            require(run.map(|m| m.span()) == expected)?;
        }
    }
    Ok(())
}

// check: REMPROP-REPEAT-1, REMPROP-ORDER-1, REMPROP-CASE-1
#[test]
fn lazy_and_finite_repetition_choose_correct_exits() -> Result<(), &'static str> {
    let input =
        prepare(&[97, 97, 97], Mode::Unit, &mut Meter::new(3, None)).map_err(|_| ASSERTION)?;
    for (term, end) in [
        (repeat(0, Some(0), false), 0),
        (repeat(1, Some(2), false), 2),
        (repeat(1, None, true), 1),
        (repeat(1, None, false), 3),
    ] {
        let program = compile(&[term, Term::Literal(97)], UNIT, &mut Meter::new(4, None))
            .map_err(|_| ASSERTION)?;
        let provider = UnusedCase::default();
        let run = search(&program, &input, 0, &provider, &mut Meter::new(100, None))
            .map_err(|_| ASSERTION)?;
        require(!provider.0.get())?;
        require(run.map(|m| m.span()) == Some(Span { start: 0, end }))?;
    }
    Ok(())
}
