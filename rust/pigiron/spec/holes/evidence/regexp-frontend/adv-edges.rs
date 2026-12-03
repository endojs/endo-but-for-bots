#![forbid(unsafe_code)]

use pigiron_regexp_frontend::{
    Error, Event, Goal, IdentifierContinue16, Literal, Meter, Resource, Slash, Units, admit,
    scan_slash,
};
use pigiron_regexp_matcher::{Member, Term};

const ASSERTION: &str = "specgraph assertion";

struct Ids;

impl IdentifierContinue16 for Ids {
    fn id_continue(&self, cp: u32) -> bool {
        matches!(cp, 0x30..=0x39 | 0x41..=0x5A | 0x5F | 0x61..=0x7A)
    }
}

fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn verdict(ok: bool) -> Result<(), &'static str> {
    if ok { Ok(()) } else { Err(ASSERTION) }
}

fn verify_invalid(input: &str, flags: &str, consumed: usize) -> Result<(), &'static str> {
    let body = units(input);
    let flags = units(flags);
    let expected = [
        vec![Event::Flag; flags.len()],
        vec![Event::Decode; body.len()],
        vec![Event::Consume; consumed],
    ]
    .concat();
    for fuel in 0..=expected.len() {
        let mut trace = vec![Event::Project; expected.len() + 1];
        let mut meter = Meter::new(fuel as u64, Some(&mut trace));
        let outcome = admit(&body, &flags, &Ids, &mut meter).err();
        let expected_error = if fuel == expected.len() {
            Error::Pattern
        } else {
            Error::Resource(Resource::Fuel)
        };
        verdict(outcome == Some(expected_error))?;
        verdict(meter.spent() == fuel as u64)?;
        verdict(trace[..fuel] == expected[..fuel])?;
        verdict(trace[fuel..].iter().all(|event| *event == Event::Project))?;
    }
    Ok(())
}

// check: REFRONT-LEX-1, REFRONT-WORK-1
#[test]
fn escaped_backslash_leaves_closing_slash_unescaped() -> Result<(), &'static str> {
    let input = units(r"/\\/");
    let mut trace = [Event::Emit; 5];
    let mut meter = Meter::new(4, Some(&mut trace));
    verdict(
        scan_slash(&input, Goal::RegExp, &Ids, &mut meter)
            == Ok(Slash::Literal(Literal {
                body: Units { start: 1, end: 3 },
                flags: Units { start: 4, end: 4 },
                end: 4,
            })),
    )?;
    verdict(meter.spent() == 4)?;
    verdict(trace == [Event::Lex, Event::Lex, Event::Lex, Event::Lex, Event::Emit])
}

// check: REFRONT-CONTROL-1, REFRONT-WORK-1
#[test]
fn duplicate_disabled_modifiers_fail_after_colon() -> Result<(), &'static str> {
    for flags in ["", "u"] {
        verify_invalid("(?-ii:a)", flags, 6)?;
    }
    Ok(())
}

// check: REFRONT-ESCAPE-1, REFRONT-WORK-1
#[test]
fn zero_escape_followed_by_eight_fails_after_zero() -> Result<(), &'static str> {
    for flags in ["", "u"] {
        verify_invalid(r"\08", flags, 2)?;
    }
    Ok(())
}

// check: REFRONT-CLASS-1, REFRONT-PROJECT-1
#[test]
fn equal_class_range_is_admitted() -> Result<(), &'static str> {
    for flags in ["", "u"] {
        let artifact = admit(
            &units("[a-a]"),
            &units(flags),
            &Ids,
            &mut Meter::new(20, None),
        )
        .map_err(|_| ASSERTION)?;
        verdict(
            artifact.terms(&mut Meter::new(1, None))
                == Ok(vec![Term::Class {
                    negate: false,
                    members: &[Member::Range(97, 97)],
                }]),
        )?;
    }
    Ok(())
}

// check: REFRONT-ESCAPE-1, REFRONT-PROJECT-1
#[test]
fn highest_paired_surrogate_projects_as_one_literal() -> Result<(), &'static str> {
    let artifact = admit(
        &units(r"\uDBFF\uDFFF"),
        &units("u"),
        &Ids,
        &mut Meter::new(26, None),
    )
    .map_err(|_| ASSERTION)?;
    verdict(artifact.terms(&mut Meter::new(1, None)) == Ok(vec![Term::Literal(0x10FFFF)]))
}
