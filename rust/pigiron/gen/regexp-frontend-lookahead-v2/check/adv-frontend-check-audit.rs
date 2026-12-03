#![forbid(unsafe_code)]

use pigiron_regexp_frontend_lookahead_v2::{
    Error, Event, IdentifierContinue16, Meter, Resource, Unchecked, admit,
};
use pigiron_regexp_matcher_lookahead_v2::{Feature, Member, Term};

struct Ids;

impl IdentifierContinue16 for Ids {
    fn id_continue(&self, cp: u32) -> bool {
        matches!(cp, 0x30..=0x39 | 0x41..=0x5a | 0x5f | 0x61..=0x7a)
    }
}

fn check(value: bool) -> Result<(), &'static str> {
    value.then_some(()).ok_or("specgraph assertion")
}

fn errors(
    body: &str,
    consumed: usize,
    post: &[Event],
    expected: Error,
) -> Result<(), &'static str> {
    let body: Vec<u16> = body.encode_utf16().collect();
    let mut schedule = vec![Event::Decode; body.len()];
    schedule.extend(std::iter::repeat_n(Event::Consume, consumed));
    schedule.extend_from_slice(post);
    let cost = schedule.len();
    for fuel in [cost - 1, cost, cost + 2] {
        let mut trace = vec![Event::Lex; cost + 3];
        let mut meter = Meter::new(fuel as u64, Some(&mut trace));
        let expected = if fuel < cost {
            Error::Resource(Resource::Fuel)
        } else {
            expected
        };
        check(admit(&body, &[], &Ids, &mut meter).err() == Some(expected))?;
        let spent = fuel.min(cost);
        check(meter.spent() == spent as u64 && meter.remaining() == (fuel - spent) as u64)?;
        check(trace[..spent] == schedule[..spent])?;
        check(trace[spent..].iter().all(|event| *event == Event::Lex))?;
    }
    Ok(())
}

fn terms(body: &str, expected: &[Term<'_>]) -> Result<(), &'static str> {
    let body: Vec<u16> = body.encode_utf16().collect();
    let mut meter = Meter::new(128, None);
    let admitted = admit(&body, &[], &Ids, &mut meter).map_err(|_| "specgraph assertion")?;
    let mut meter = Meter::new(expected.len() as u64, None);
    check(admitted.terms(&mut meter).as_deref() == Ok(expected))?;
    check(meter.remaining() == 0)
}

// check: REFLOOK-REFERENCE-1, REFLOOK-NORMAL-1, REFLOOK-WORK-1
#[test]
fn unclosed_group_never_checks_pending_reference() -> Result<(), &'static str> {
    errors(r"\1(", 3, &[], Error::Pattern)
}

// check: REFLOOK-REFERENCE-1, REFLOOK-DECIMAL-1, REFLOOK-WORK-1
#[test]
fn zero_capture_count_has_no_significant_digits() -> Result<(), &'static str> {
    errors(r"\1", 2, &[Event::CheckReference], Error::Pattern)
}

// check: REFLOOK-PATTERN-1, REFLOOK-CONTROL-1, REFLOOK-WORK-1
#[test]
fn lookbehind_rejects_well_formed_quantifier_at_lookahead() -> Result<(), &'static str> {
    errors("(?<=a){2}", 6, &[], Error::Pattern)?;
    errors("(?<!a)*", 6, &[], Error::Pattern)
}

// check: REFLOOK-CONTROL-1, REFLOOK-NORMAL-1, REFLOOK-WORK-1
#[test]
fn repeated_disabled_letters_fail_after_colon() -> Result<(), &'static str> {
    errors("(?i-mm:a)(?<", 7, &[], Error::Pattern)
}

// check: REFLOOK-CONTROL-1, REFLOOK-NORMAL-1, REFLOOK-WORK-1
#[test]
fn enabled_only_modifiers_allow_trailing_minus() -> Result<(), &'static str> {
    errors("(?i-:a)", 7, &[], Error::Deferred(Feature::Modifiers))
}

// check: REFLOOK-PATTERN-1, REFLOOK-CONTROL-1, REFLOOK-NORMAL-1
#[test]
fn scoped_modifier_production_remains_quantifiable() -> Result<(), &'static str> {
    errors("(?i:a){2}?", 10, &[], Error::Deferred(Feature::Modifiers))
}

// check: REFLOOK-PATTERN-1, REFLOOK-NORMAL-1, REFLOOK-PROJECT-1
#[test]
fn empty_plain_group_is_still_a_quantifiable_atom() -> Result<(), &'static str> {
    terms(
        "(?:)*",
        &[
            Term::Repeat {
                min: 0,
                max: None,
                lazy: false,
            },
            Term::Empty,
        ],
    )
}

// check: REFLOOK-CONTROL-1, REFLOOK-LIMIT-1, REFLOOK-WORK-1
#[test]
fn first_modifier_opener_at_depth_257_hits_depth_cap() -> Result<(), &'static str> {
    let body = "(?:".repeat(256) + "(?i:a)" + &")".repeat(256);
    errors(&body, 256 * 3 + 4, &[], Error::Resource(Resource::Depth))
}

// check: REFLOOK-CLASS-1, REFLOOK-NORMAL-1, REFLOOK-PROJECT-1
#[test]
fn raw_dash_can_start_range_after_previous_range() -> Result<(), &'static str> {
    let members = [Member::Range(97, 98), Member::Range(45, 122)];
    terms(
        "[a-b--z]",
        &[Term::Class {
            negate: false,
            members: &members,
        }],
    )
}

// check: REFLOOK-CLASS-1, REFLOOK-NORMAL-1, REFLOOK-PROJECT-1
#[test]
fn equal_range_endpoints_remain_valid() -> Result<(), &'static str> {
    let members = [Member::Range(97, 97)];
    terms(
        "[a-a]",
        &[Term::Class {
            negate: false,
            members: &members,
        }],
    )
}

// check: REFLOOK-UNCHECKED-1, REFLOOK-NORMAL-1, REFLOOK-WORK-1
#[test]
fn named_capture_stops_before_name_text() -> Result<(), &'static str> {
    errors("(?<x", 3, &[], Error::Unchecked(Unchecked::NamedCapture))
}
