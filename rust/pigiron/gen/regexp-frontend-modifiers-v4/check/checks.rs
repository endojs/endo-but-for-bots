#![forbid(unsafe_code)]

use pigiron_regexp_frontend_modifiers_v4 as frontend;
use pigiron_regexp_frontend_properties_v3 as previous;
use pigiron_regexp_matcher_modifiers_v4 as matcher;
use pigiron_regexp_modifier_prefix::{ScopedFlags, parse_prefix};
use pigiron_regexp_property_data::resolve_lone;
use std::cell::RefCell;

use frontend::{Admitted, Error, Event, Goal, Literal, Meter, Resource, Slash, Unchecked, Units};
use matcher::{ClassMember, Feature, Mode, Options, Term};

type Check = Result<(), &'static str>;

fn require(condition: bool) -> Check {
    if condition {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

// All queried values in these fixtures are ASCII, U+200C, an emoji or a lone
// surrogate. This supplies their Unicode 16 ID_Continue classifications.
#[derive(Default)]
struct Identifiers(RefCell<Vec<u32>>);

impl Identifiers {
    fn query(&self, cp: u32) -> bool {
        self.0.borrow_mut().push(cp);
        matches!(cp, 0x30..=0x39 | 0x41..=0x5a | 0x5f | 0x61..=0x7a)
    }
}

impl frontend::IdentifierContinue16 for Identifiers {
    fn id_continue(&self, cp: u32) -> bool {
        self.query(cp)
    }
}

impl previous::IdentifierContinue16 for Identifiers {
    fn id_continue(&self, cp: u32) -> bool {
        self.query(cp)
    }
}

const FUEL: Error = Error::Resource(Resource::Fuel);
const PROGRAM: Error = Error::Resource(Resource::Program);
const DEPTH: Error = Error::Resource(Resource::Depth);
const SOURCE: Error = Error::Resource(Resource::Source);
const PATTERN: Error = Error::Pattern;

fn scope(list: &str) -> Result<Term<'static>, &'static str> {
    let suffix: Vec<_> = list.chars().chain([':']).map(u32::from).collect();
    parse_prefix(&suffix, || Ok::<(), ()>(()))
        .ok()
        .flatten()
        .map(|prefix| Term::Scope(prefix.modifiers))
        .ok_or("could not obtain expected modifier operand from prefix leaf")
}

fn letter() -> Result<ClassMember, &'static str> {
    let property = resolve_lone(&units("L")).ok_or("could not obtain Letter from property leaf")?;
    Ok(ClassMember::Property {
        property,
        negate: false,
    })
}

fn class(members: &[ClassMember]) -> Term<'_> {
    Term::Class {
        negate: false,
        members,
    }
}

fn lit(ch: char) -> Term<'static> {
    Term::Literal(u32::from(ch))
}

fn repeat(min: u32, max: Option<u32>, lazy: bool) -> Term<'static> {
    Term::Repeat { min, max, lazy }
}

const POSITIVE: Term<'static> = Term::LookAhead { negate: false };
const NEGATIVE: Term<'static> = Term::LookAhead { negate: true };

fn expected_trace(flags: usize, decoded: usize, consumed: usize, tail: &str) -> Vec<Event> {
    let mut trace = vec![Event::Flag; flags];
    trace.extend(vec![Event::Decode; decoded]);
    trace.extend(vec![Event::Consume; consumed]);
    trace.extend(tail.bytes().map(|event| match event {
        b'K' => Event::CheckReference,
        b'D' => Event::CompareDigit,
        b'E' => Event::Emit,
        b'@' => Event::ResolveProperty,
        b'c' => Event::Consume,
        _ => unreachable!("malformed authored event fixture"),
    }));
    trace
}

fn trace_capacities(len: usize) -> [Option<usize>; 4] {
    [None, Some(0), Some(len / 2), Some(len + 2)]
}

fn observe<T>(
    fuel: usize,
    capacity: Option<usize>,
    expected: &[Event],
    run: impl FnOnce(&mut Meter<'_>) -> T,
) -> Result<T, &'static str> {
    // Choose a sentinel disjoint from every event in the expected trace.
    let sentinel = if expected.contains(&Event::Lex) {
        Event::Flag
    } else {
        Event::Lex
    };
    let mut trace = capacity.map(|cap| vec![sentinel; cap]);
    let fuel = fuel as u64;
    let mut meter = Meter::new(fuel, trace.as_deref_mut());
    require(meter.spent() == 0 && meter.remaining() == fuel)?;
    let outcome = run(&mut meter);
    let paid = expected.len() as u64;
    require(meter.spent() == paid && meter.remaining() == fuel - paid)?;
    if let Some(trace) = trace {
        let count = expected.len().min(trace.len());
        require(trace[..count] == expected[..count])?;
        require(trace[count..].iter().all(|event| *event == sentinel))?;
    }
    Ok(outcome)
}

fn metadata(flags: &[u16]) -> (u8, Options) {
    let mut mask = 0;
    for &flag in flags {
        if let Some(index) = "dgimsuvy".bytes().position(|ch| u16::from(ch) == flag) {
            mask |= 1 << index;
        }
    }
    let options = Options {
        mode: if mask & 0x20 != 0 {
            Mode::Unicode
        } else {
            Mode::Unit
        },
        i: mask & 4 != 0,
        m: mask & 8 != 0,
        s: mask & 16 != 0,
    };
    (mask, options)
}

fn project(admitted: &Admitted, terms: &[Term<'_>]) -> Check {
    let events = vec![Event::Project; terms.len()];
    let mut first: Option<Vec<Term<'_>>> = None;
    for fuel in 0..=terms.len() + 1 {
        for capacity in trace_capacities(terms.len()) {
            let expected = &events[..fuel.min(terms.len())];
            let result = observe(fuel, capacity, expected, |meter| admitted.terms(meter))?;
            if fuel < terms.len() {
                require(result == Err(FUEL))?;
            } else {
                require(result.as_deref() == Ok(terms))?;
                let projected = result.map_err(|_| "specgraph assertion")?;
                if let Some(prior) = &first {
                    require(projected.iter().zip(prior.iter()).all(|(left, right)| {
                        match (left, right) {
                            (
                                Term::Class { members: left, .. },
                                Term::Class { members: right, .. },
                            ) => std::ptr::eq(*left, *right),
                            _ => true,
                        }
                    }))?;
                } else {
                    first = Some(projected);
                }
            }
        }
    }
    Ok(())
}

type Expected<'a> = Result<(&'a [Term<'a>], u32), Error>;

fn check_at(
    body: &[u16],
    flags: &[u16],
    trace: &[Event],
    expected: Expected<'_>,
    fuel: usize,
    capacity: Option<usize>,
) -> Check {
    let ids = Identifiers::default();
    let actual = observe(fuel, capacity, &trace[..fuel.min(trace.len())], |meter| {
        frontend::admit(body, flags, &ids, meter)
    })?;
    if fuel < trace.len() {
        return require(actual.err() == Some(FUEL));
    }
    match expected {
        Err(error) => require(actual.err() == Some(error)),
        Ok((terms, captures)) => {
            let admitted = actual.map_err(|_| "specgraph assertion")?;
            let (flag_mask, options) = metadata(flags);
            require(admitted.flags() == flag_mask)?;
            require(admitted.options() == options)?;
            require(admitted.capture_count() == captures)?;
            project(&admitted, terms)
        }
    }
}

fn vector(
    body: &str,
    flags: &str,
    decoded: usize,
    consumed: usize,
    tail: &str,
    expected: Expected<'_>,
) -> Check {
    let body = units(body);
    let flags = units(flags);
    let trace = expected_trace(flags.len(), decoded, consumed, tail);
    for fuel in 0..=trace.len() + 1 {
        for capacity in trace_capacities(trace.len()) {
            check_at(&body, &flags, &trace, expected, fuel, capacity)?;
        }
    }
    Ok(())
}

// check: REFSCOPE-OPENER-1, REFSCOPE-CURSOR-1, REFSCOPE-NORMAL-1, REFSCOPE-PROJECT-1
#[test]
fn authored_v01() -> Result<(), &'static str> {
    vector(
        "(?i-:)",
        "",
        6,
        6,
        "EE",
        Ok((&[scope("i-")?, Term::Empty], 0)),
    )
}

// check: REFSCOPE-OPENER-1, REFSCOPE-CURSOR-1, REFSCOPE-NORMAL-1
#[test]
fn authored_v02() -> Result<(), &'static str> {
    vector(
        "(?i:(?i:))",
        "",
        10,
        10,
        "EEE",
        Ok((&[scope("i")?, scope("i")?, Term::Empty], 0)),
    )
}

// check: REFSCOPE-NORMAL-1, REFSCOPE-REFERENCE-1
#[test]
fn authored_v03() -> Result<(), &'static str> {
    vector(
        "(a)(?i:\\1)",
        "",
        10,
        10,
        "KDEEEEE",
        Ok((
            &[
                Term::Seq,
                Term::Capture,
                lit('a'),
                scope("i")?,
                Term::Backreference { slot: 0 },
            ],
            1,
        )),
    )
}

// check: REFSCOPE-OPENER-1, REFSCOPE-CURSOR-1
#[test]
fn authored_v04() -> Result<(), &'static str> {
    vector("(?imsi:a)", "", 9, 7, "", Err(PATTERN))
}

// check: REFSCOPE-CONTROL-1, REFSCOPE-OPENER-1, REFSCOPE-CURSOR-1
#[test]
fn authored_v05() -> Result<(), &'static str> {
    vector("(?1:a)", "", 6, 2, "", Err(PATTERN))
}

// check: REFSCOPE-CURSOR-1, REFSCOPE-WORK-1
#[test]
fn authored_v06() -> Result<(), &'static str> {
    vector("(?-ii:a)", "u", 8, 6, "", Err(PATTERN))?;
    vector("(?-ii:a)", "", 8, 6, "", Err(PATTERN))
}

// check: REFSCOPE-CURSOR-1, REFSCOPE-WORK-1
#[test]
fn authored_v07() -> Result<(), &'static str> {
    vector("(?i-i:)", "", 7, 6, "", Err(PATTERN))?;
    Ok(())
}

// check: REFSCOPE-CURSOR-1, REFSCOPE-WORK-1
#[test]
fn authored_v08() -> Result<(), &'static str> {
    vector("(?i-ix:)", "", 8, 5, "", Err(PATTERN))
}

// check: REFSCOPE-CURSOR-1, REFSCOPE-WORK-1
#[test]
fn authored_v09() -> Result<(), &'static str> {
    vector("(?-:)", "", 5, 4, "", Err(PATTERN))
}

// check: REFSCOPE-CURSOR-1, REFSCOPE-WORK-1
#[test]
fn authored_v10() -> Result<(), &'static str> {
    vector("(?i：a)", "", 6, 3, "", Err(PATTERN))
}

// check: REFSCOPE-OPENER-1, REFSCOPE-WORK-1
#[test]
fn authored_v11() -> Result<(), &'static str> {
    vector("(?i:", "", 4, 4, "", Err(PATTERN))
}

// check: REFSCOPE-OPENER-1, REFSCOPE-CONTROL-1, REFSCOPE-NORMAL-1
#[test]
fn authored_v12() -> Result<(), &'static str> {
    vector(
        "(?i:(?=a))?",
        "",
        11,
        11,
        "EEEE",
        Ok((
            &[repeat(0, Some(1), false), scope("i")?, POSITIVE, lit('a')],
            0,
        )),
    )
}

// check: REFSCOPE-CONTROL-1, REFSCOPE-NORMAL-1
#[test]
fn authored_v13() -> Result<(), &'static str> {
    vector(
        "(?:(?=a))?",
        "",
        10,
        10,
        "EEE",
        Ok((&[repeat(0, Some(1), false), POSITIVE, lit('a')], 0)),
    )
}

// check: REFSCOPE-CONTROL-1, REFSCOPE-PATTERN-1, REFSCOPE-WORK-1
#[test]
fn authored_v14() -> Result<(), &'static str> {
    vector("(?=a)*", "", 6, 5, "", Err(PATTERN))
}

// check: REFSCOPE-REFERENCE-1, REFSCOPE-NORMAL-1
#[test]
fn authored_v15() -> Result<(), &'static str> {
    vector("\\1(?i:)", "", 7, 7, "K", Err(PATTERN))
}

// check: REFSCOPE-REFERENCE-1, REFSCOPE-NORMAL-1
#[test]
fn authored_v16() -> Result<(), &'static str> {
    vector(
        "(?i:(a))\\2(?<=(b))",
        "",
        18,
        18,
        "KD",
        Err(Error::Deferred(Feature::Lookaround)),
    )
}

// check: REFSCOPE-DECIMAL-1, REFSCOPE-NORMAL-1
#[test]
fn authored_v17() -> Result<(), &'static str> {
    vector(
        "(?i:a{65536})(?<=b)",
        "",
        19,
        19,
        "",
        Err(Error::Deferred(Feature::RepeatBound)),
    )
}

// check: REFSCOPE-UNCHECKED-1, REFSCOPE-NORMAL-1
#[test]
fn authored_v18() -> Result<(), &'static str> {
    vector(
        "\\9(?i:a)(?<",
        "",
        11,
        11,
        "",
        Err(Error::Unchecked(Unchecked::NamedCapture)),
    )
}

// check: REFSCOPE-CURSOR-1, REFSCOPE-UNCHECKED-1, REFSCOPE-NORMAL-1
#[test]
fn authored_v19() -> Result<(), &'static str> {
    vector("(?ii:(?<", "", 8, 5, "", Err(PATTERN))
}

// check: REFSCOPE-OPERAND-1, REFSCOPE-TOKEN-1, REFSCOPE-ALIAS-WORK-1, REFSCOPE-PROJECT-1
#[test]
fn authored_v20() -> Result<(), &'static str> {
    vector(
        "(?i:\\p{L})",
        "u",
        10,
        9,
        "@cEEE",
        Ok((&[scope("i")?, class(&[letter()?])], 0)),
    )
}

// check: REFSCOPE-OPERAND-1, REFSCOPE-TOKEN-1, REFSCOPE-ALIAS-WORK-1
#[test]
fn authored_v21() -> Result<(), &'static str> {
    vector("(?i:\\P{NoSuchProperty})", "u", 23, 22, "@", Err(PATTERN))
}

// check: REFSCOPE-FLAGS-1, REFSCOPE-PATTERN-1, REFSCOPE-OPENER-1
#[test]
fn authored_v22() -> Result<(), &'static str> {
    vector(
        "(?i:😀)",
        "u",
        6,
        6,
        "EE",
        Ok((&[scope("i")?, Term::Literal(0x1f600)], 0)),
    )
}

// check: REFSCOPE-FLAGS-1, REFSCOPE-PATTERN-1, REFSCOPE-OPENER-1
#[test]
fn authored_v23() -> Result<(), &'static str> {
    vector(
        "(?i:😀)",
        "",
        7,
        7,
        "EEEE",
        Ok((
            &[
                scope("i")?,
                Term::Seq,
                Term::Literal(0xd83d),
                Term::Literal(0xde00),
            ],
            0,
        )),
    )
}

// check: REFSCOPE-OPENER-1, REFSCOPE-CURSOR-1
#[test]
fn authored_v24() -> Result<(), &'static str> {
    vector(
        "(?i:\0)",
        "",
        6,
        6,
        "EE",
        Ok((&[scope("i")?, Term::Literal(0)], 0)),
    )
}

// check: REFSCOPE-OPENER-1, REFSCOPE-CLASS-1, REFSCOPE-NORMAL-1
#[test]
fn authored_v25() -> Result<(), &'static str> {
    vector(
        "[(?i:)]",
        "",
        7,
        7,
        "EEEEEE",
        Ok((
            &[class(&[
                ClassMember::Range(40, 40),
                ClassMember::Range(63, 63),
                ClassMember::Range(105, 105),
                ClassMember::Range(58, 58),
                ClassMember::Range(41, 41),
            ])],
            0,
        )),
    )
}

// check: REFSCOPE-OPENER-1, REFSCOPE-ESCAPE-1, REFSCOPE-NORMAL-1
#[test]
fn authored_v26() -> Result<(), &'static str> {
    vector(
        "\\(\\?i:",
        "",
        6,
        6,
        "EEEEEEE",
        Ok((
            &[
                Term::Seq,
                Term::Seq,
                Term::Seq,
                lit('('),
                lit('?'),
                lit('i'),
                lit(':'),
            ],
            0,
        )),
    )
}

// check: REFSCOPE-FLAGS-1, REFSCOPE-OPENER-1, REFSCOPE-CONTROL-1, REFSCOPE-REFERENCE-1, REFSCOPE-NORMAL-1
#[test]
fn authored_v27() -> Result<(), &'static str> {
    vector(
        "(?s-im:(a)(?!b)(?:c))\\1",
        "imu",
        23,
        23,
        "KDEEEEEEEEEE",
        Ok((
            &[
                Term::Seq,
                scope("s-im")?,
                Term::Seq,
                Term::Seq,
                Term::Capture,
                lit('a'),
                NEGATIVE,
                lit('b'),
                lit('c'),
                Term::Backreference { slot: 0 },
            ],
            1,
        )),
    )
}

// check: REFSCOPE-CLASS-1, REFSCOPE-REFERENCE-1
#[test]
fn authored_v28() -> Result<(), &'static str> {
    vector("(?i:[\\1])", "u", 9, 6, "", Err(PATTERN))
}

// check: REFSCOPE-FLAGS-1, REFSCOPE-OPENER-1, REFSCOPE-NORMAL-1
#[test]
fn authored_v29() -> Result<(), &'static str> {
    vector(
        "(?mi-s:a)(?im-s:a)",
        "ims",
        18,
        18,
        "EEEEE",
        Ok((
            &[
                Term::Seq,
                scope("mi-s")?,
                lit('a'),
                scope("im-s")?,
                lit('a'),
            ],
            0,
        )),
    )
}

// check: REFSCOPE-FLAGS-1, REFSCOPE-UNCHECKED-1
#[test]
fn authored_v30() -> Result<(), &'static str> {
    vector(
        "(?i:\\p{L})",
        "v",
        0,
        0,
        "",
        Err(Error::Unchecked(Unchecked::UnicodeSets)),
    )
}

// check: REFSCOPE-FLAGS-1
#[test]
fn authored_v31() -> Result<(), &'static str> {
    vector("(?i:\\p{L})", "uv", 0, 0, "", Err(Error::Flags))
}

// check: REFSCOPE-CURSOR-1, REFSCOPE-OPERAND-1, REFSCOPE-ALIAS-WORK-1
#[test]
fn authored_v32() -> Result<(), &'static str> {
    vector(
        "😀(?m:\\p{L})",
        "u",
        11,
        10,
        "@cEEEEE",
        Ok((
            &[
                Term::Seq,
                Term::Literal(0x1f600),
                scope("m")?,
                class(&[letter()?]),
            ],
            0,
        )),
    )
}

use pigiron_regexp_matcher_properties_v3::Term as PreviousTerm;

fn translate_term(term: PreviousTerm<'_>) -> Term<'_> {
    match term {
        PreviousTerm::Empty => Term::Empty,
        PreviousTerm::Seq => Term::Seq,
        PreviousTerm::Alt => Term::Alt,
        PreviousTerm::Capture => Term::Capture,
        PreviousTerm::Repeat { min, max, lazy } => repeat(min, max, lazy),
        PreviousTerm::Literal(cp) => Term::Literal(cp),
        PreviousTerm::Dot => Term::Dot,
        PreviousTerm::Class { negate, members } => Term::Class { negate, members },
        PreviousTerm::Begin => Term::Begin,
        PreviousTerm::End => Term::End,
        PreviousTerm::WordBoundary { negate } => Term::WordBoundary { negate },
        PreviousTerm::Deferred(feature) => Term::Deferred(feature),
        PreviousTerm::LookAhead { negate } => Term::LookAhead { negate },
        PreviousTerm::Backreference { slot } => Term::Backreference { slot },
    }
}

fn translate_error(error: previous::Error) -> Error {
    use previous::{Error as Old, Resource as OldResource, Unchecked as OldUnchecked};
    match error {
        Old::Boundary => Error::Boundary,
        Old::Lexical => Error::Lexical,
        Old::Flags => Error::Flags,
        Old::Pattern => PATTERN,
        Old::Unchecked(unchecked) => Error::Unchecked(match unchecked {
            OldUnchecked::NamedCapture => Unchecked::NamedCapture,
            OldUnchecked::NamedReference => Unchecked::NamedReference,
            OldUnchecked::UnicodeSets => Unchecked::UnicodeSets,
        }),
        Old::Deferred(feature) => Error::Deferred(feature),
        Old::Resource(resource) => Error::Resource(match resource {
            OldResource::Fuel => Resource::Fuel,
            OldResource::Source => Resource::Source,
            OldResource::Depth => Resource::Depth,
            OldResource::Program => Resource::Program,
            OldResource::Allocation => Resource::Allocation,
        }),
    }
}

fn translate_event(event: previous::Event) -> Event {
    use previous::Event as Old;
    match event {
        Old::Lex => Event::Lex,
        Old::Flag => Event::Flag,
        Old::Decode => Event::Decode,
        Old::Consume => Event::Consume,
        Old::CompareDigit => Event::CompareDigit,
        Old::CheckReference => Event::CheckReference,
        Old::ResolveProperty => Event::ResolveProperty,
        Old::Emit => Event::Emit,
        Old::Project => Event::Project,
    }
}

fn translate_slash(slash: previous::Slash) -> Slash {
    match slash {
        previous::Slash::Comment => Slash::Comment,
        previous::Slash::Division { end } => Slash::Division { end },
        previous::Slash::Literal(literal) => Slash::Literal(Literal {
            body: Units {
                start: literal.body.start,
                end: literal.body.end,
            },
            flags: Units {
                start: literal.flags.start,
                end: literal.flags.end,
            },
            end: literal.end,
        }),
    }
}

fn compare_events(trace: &[Event], old_trace: &[previous::Event]) -> Check {
    require(
        trace
            .iter()
            .copied()
            .eq(old_trace.iter().copied().map(translate_event)),
    )
}

fn compare_admission(body: &str, flags: &str, modified: bool, shared: Option<usize>) -> Check {
    let body = units(body);
    let flags = units(flags);
    let mut meter = Meter::new(8192, None);
    let _ = frontend::admit(&body, &flags, &Identifiers::default(), &mut meter);
    let total = meter.spent() as usize;
    let shared = shared.unwrap_or(total);
    for fuel in 0..=total + 1 {
        for capacity in trace_capacities(total) {
            let mut trace = capacity.map(|n| vec![Event::Lex; n]);
            let mut old_trace = capacity.map(|n| vec![previous::Event::Lex; n]);
            let mut meter = Meter::new(fuel as u64, trace.as_deref_mut());
            let mut old_meter = previous::Meter::new(fuel as u64, old_trace.as_deref_mut());
            let ids = Identifiers::default();
            let old_ids = Identifiers::default();
            let actual = frontend::admit(&body, &flags, &ids, &mut meter);
            let old = previous::admit(&body, &flags, &old_ids, &mut old_meter);
            require(ids.0 == old_ids.0)?;
            if modified {
                require(old_meter.spent() == shared.min(fuel) as u64)?;
                require(
                    old.err().map(translate_error)
                        == Some(if fuel < shared {
                            FUEL
                        } else {
                            Error::Deferred(Feature::Modifiers)
                        }),
                )?;
                require(meter.spent() == total.min(fuel) as u64)?;
                if fuel < total {
                    require(actual.err() == Some(FUEL))?;
                }
                if let (Some(trace), Some(old_trace)) = (&trace, &old_trace) {
                    let prefix = shared.min(fuel).min(trace.len());
                    compare_events(&trace[..prefix], &old_trace[..prefix])?;
                    require(
                        old_trace[prefix..]
                            .iter()
                            .all(|event| *event == previous::Event::Lex),
                    )?;
                }
            } else {
                require(meter.spent() == old_meter.spent())?;
                require(meter.remaining() == old_meter.remaining())?;
                if let (Some(trace), Some(old_trace)) = (&trace, &old_trace) {
                    compare_events(trace, old_trace)?;
                }
                match (actual, old) {
                    (Err(new), Err(old)) => require(new == translate_error(old))?,
                    (Ok(new), Ok(old)) => {
                        require(new.flags() == old.flags())?;
                        require(new.options() == old.options())?;
                        require(new.capture_count() == old.capture_count())?;
                        let old_terms = old
                            .terms(&mut previous::Meter::new(1024, None))
                            .map_err(|_| "unexpected v3 projection failure")?;
                        let translated: Vec<_> =
                            old_terms.into_iter().map(translate_term).collect();
                        project(&new, &translated)?;
                    }
                    _ => return Err("specgraph assertion"),
                }
            }
        }
    }
    Ok(())
}

// check: REFSCOPE-FLAGS-1, REFSCOPE-PATTERN-1, REFSCOPE-ESCAPE-1, REFSCOPE-CLASS-1, REFSCOPE-CONTROL-1, REFSCOPE-CURSOR-1, REFSCOPE-REFERENCE-1, REFSCOPE-UNCHECKED-1, REFSCOPE-TOKEN-1, REFSCOPE-ALIAS-WORK-1, REFSCOPE-NORMAL-1, REFSCOPE-PROJECT-1, REFSCOPE-WORK-1
#[test]
fn retained_admission() -> Result<(), &'static str> {
    for (body, flags) in [
        ("", ""),
        ("abc", ""),
        ("a|b|c", ""),
        ("[a-b-c]", ""),
        ("a{12,19}", ""),
        (r"(?=(a))\1", ""),
        (r"(?:(?!(a)))*\1", ""),
        ("(?<=a)", ""),
        (r"\0８", ""),
        (r"\p{L}", "u"),
        (r"\p{X}", "u"),
        (r"\%", ""),
        (r"\_", ""),
        (r"\k<", "u"),
        ("(?imsi:a)", ""),
        ("(?1:a)", ""),
        ("(?-ii:a)", "u"),
        ("(?-ii:a)", ""),
        ("(?i-i:)", ""),
        ("(?i-ix:)", ""),
        ("(?-:)", ""),
        ("(?i：a)", ""),
        ("(?i:", ""),
        ("(?:(?=a))?", ""),
        ("(?=a)*", ""),
        (r"\1(?i:)", ""),
        (r"\9(?i:a)(?<", ""),
        ("(?ii:(?<", ""),
        (r"(?i:\P{NoSuchProperty})", "u"),
        ("[(?i:)]", ""),
        (r"\(\?i:", ""),
        (r"(?i:[\1])", "u"),
        (r"(?i:\p{L})", "v"),
        (r"(?i:\p{L})", "uv"),
        (r"\%(?:a)\/", ""),
        (r"a\_", ""),
    ] {
        compare_admission(body, flags, false, None)?;
    }
    Ok(())
}

// check: REFSCOPE-OPENER-1, REFSCOPE-CURSOR-1, REFSCOPE-REFERENCE-1, REFSCOPE-NORMAL-1, REFSCOPE-ALIAS-WORK-1, REFSCOPE-WORK-1
#[test]
fn modifier_migration() -> Result<(), &'static str> {
    for (body, flags, shared) in [
        ("(?i-:)", "", 12),
        ("(?i:(?i:))", "", 20),
        (r"(a)(?i:\1)", "", 22),
        ("(?i:(?=a))?", "", 22),
        (r"(?i:(a))\2(?<=(b))", "", 38),
        ("(?i:a{65536})(?<=b)", "", 38),
        (r"(?i:\p{L})", "u", 22),
        ("(?i:😀)", "u", 13),
        ("(?i:😀)", "", 14),
        ("(?i:\0)", "", 12),
        (r"(?s-im:(a)(?!b)(?:c))\1", "imu", 51),
        ("(?mi-s:a)(?im-s:a)", "ims", 39),
        (r"😀(?m:\p{L})", "u", 24),
        (r"\%(?:a)(?i:\%)", "", 28),
    ] {
        compare_admission(body, flags, true, Some(shared))?;
    }
    Ok(())
}

fn scanner(
    source: &[u16],
    goal: Goal,
    expected: Result<Slash, Error>,
    lex: usize,
    callbacks: &[(usize, u32)],
) -> Check {
    let old_goal = match goal {
        Goal::Div => previous::Goal::Div,
        Goal::RegExp => previous::Goal::RegExp,
    };
    for fuel in 0..=lex + 1 {
        for capacity in trace_capacities(lex) {
            let ids = Identifiers::default();
            let old_ids = Identifiers::default();
            let paid = fuel.min(lex);
            let events = vec![Event::Lex; paid];
            let actual = observe(fuel, capacity, &events, |meter| {
                frontend::scan_slash(source, goal, &ids, meter)
            })?;
            let mut old_trace = capacity.map(|n| vec![previous::Event::Flag; n]);
            let mut old_meter = previous::Meter::new(fuel as u64, old_trace.as_deref_mut());
            let old = previous::scan_slash(source, old_goal, &old_ids, &mut old_meter)
                .map(translate_slash)
                .map_err(translate_error);
            require(
                old_meter.spent() == paid as u64 && old_meter.remaining() == (fuel - paid) as u64,
            )?;
            if let Some(old_trace) = old_trace {
                let count = paid.min(old_trace.len());
                compare_events(&events[..count], &old_trace[..count])?;
                require(
                    old_trace[count..]
                        .iter()
                        .all(|event| *event == previous::Event::Flag),
                )?;
            }
            require(actual == if fuel < lex { Err(FUEL) } else { expected })?;
            require(old == actual)?;
            require(ids.0 == old_ids.0)?;
            require(
                ids.0.borrow().iter().copied().eq(callbacks
                    .iter()
                    .filter_map(|&(threshold, cp)| (fuel >= threshold).then_some(cp))),
            )?;
        }
    }
    Ok(())
}

fn literal(body_end: u32, flags_end: u32) -> Slash {
    Slash::Literal(Literal {
        body: Units {
            start: 1,
            end: body_end,
        },
        flags: Units {
            start: body_end + 1,
            end: flags_end,
        },
        end: flags_end,
    })
}

// check: REFSCOPE-GOAL-1, REFSCOPE-LEX-1, REFSCOPE-WORK-1
#[test]
fn scanner_goals_and_boundaries() -> Result<(), &'static str> {
    for goal in [Goal::Div, Goal::RegExp] {
        for text in ["", "a/"] {
            scanner(&units(text), goal, Err(Error::Boundary), 0, &[])?;
        }
        for text in ["//(?i:a)", "/*(?i:a)"] {
            scanner(&units(text), goal, Ok(Slash::Comment), 0, &[])?;
        }
    }
    scanner(
        &units("/=/"),
        Goal::Div,
        Ok(Slash::Division { end: 2 }),
        2,
        &[],
    )?;
    scanner(&units("/=/"), Goal::RegExp, Ok(literal(2, 3)), 3, &[])?;
    scanner(
        &units(r"/(?i:😀)\p{L}/u;"),
        Goal::Div,
        Ok(Slash::Division { end: 1 }),
        1,
        &[],
    )?;
    scanner(
        &units(r"/(?i:😀)\p{L}/u;"),
        Goal::RegExp,
        Ok(literal(13, 15)),
        14,
        &[(13, 0x75), (14, 0x3b)],
    )?;
    scanner(
        &units(r"/a/$u_2\u0069"),
        Goal::RegExp,
        Ok(literal(2, 7)),
        7,
        &[(4, 0x75), (5, 0x5f), (6, 0x32)],
    )?;
    scanner(
        &units("/a/😀"),
        Goal::RegExp,
        Ok(literal(2, 3)),
        3,
        &[(3, 0x1f600)],
    )?;
    scanner(
        &[47, 0xd800, 47, 0xdc00],
        Goal::RegExp,
        Ok(literal(2, 3)),
        3,
        &[(3, 0xdc00)],
    )?;
    scanner(
        &units(r"/[[a]/v]"),
        Goal::RegExp,
        Ok(literal(5, 7)),
        7,
        &[(6, 0x76), (7, 0x5d)],
    )?;
    scanner(&units(r"/[\/\]]/"), Goal::RegExp, Ok(literal(7, 8)), 8, &[])?;
    for text in ["/", "/a", "/a\\", "/[a/"] {
        scanner(
            &units(text),
            Goal::RegExp,
            Err(Error::Lexical),
            text.len(),
            &[],
        )?;
    }
    for line in ['\n', '\r', '\u{2028}', '\u{2029}'] {
        for prefix in ["/(?s:", "/[", "/\\"] {
            scanner(
                &units(&format!("{prefix}{line}]/")),
                Goal::RegExp,
                Err(Error::Lexical),
                prefix.len(),
                &[],
            )?;
        }
    }
    vector(
        "(?s:\n)",
        "",
        6,
        6,
        "EE",
        Ok((&[scope("s")?, lit('\n')], 0)),
    )?;
    Ok(())
}

// check: REFSCOPE-LEX-1, REFSCOPE-FLAGS-1, REFSCOPE-PROJECT-1, REFSCOPE-WORK-1
#[test]
fn literal_constructor_and_matcher_handoff() -> Result<(), &'static str> {
    for (body, terms, capture_count) in [
        ("(?i-:)", vec![scope("i-")?, Term::Empty], 0),
        ("(?i:(?i:))", vec![scope("i")?, scope("i")?, Term::Empty], 0),
        (
            r"(a)(?i:\1)",
            vec![
                Term::Seq,
                Term::Capture,
                lit('a'),
                scope("i")?,
                Term::Backreference { slot: 0 },
            ],
            1,
        ),
    ] {
        let source = units(&format!("/{body}/"));
        let lex = source.len();
        scanner(
            &source,
            Goal::RegExp,
            Ok(literal((lex - 1) as u32, lex as u32)),
            lex,
            &[],
        )?;
        let mut meter = Meter::new(128, None);
        let ids = Identifiers::default();
        let Ok(Slash::Literal(lexed)) =
            frontend::scan_slash(&source, Goal::RegExp, &ids, &mut meter)
        else {
            return Err("specgraph assertion");
        };
        let admitted = frontend::admit(
            &source[lexed.body.start as usize..lexed.body.end as usize],
            &source[lexed.flags.start as usize..lexed.flags.end as usize],
            &ids,
            &mut meter,
        )
        .map_err(|_| "specgraph assertion")?;
        require(admitted.capture_count() == capture_count)?;
        project(&admitted, &terms)?;
    }

    let source = units(r"/(?i:😀)\p{L}/u;");
    let members = [letter()?];
    let expected = [
        Term::Seq,
        scope("i")?,
        Term::Literal(0x1f600),
        class(&members),
    ];
    let mut events = vec![Event::Lex; 14];
    events.extend(expected_trace(1, 11, 11, "@EEEEE"));
    events.extend([Event::Project; 4]);
    let matched = observe(53, Some(55), &events, |meter| -> Check {
        let ids = Identifiers::default();
        let Ok(Slash::Literal(lexed)) = frontend::scan_slash(&source, Goal::RegExp, &ids, meter)
        else {
            return Err("specgraph assertion");
        };
        require(Slash::Literal(lexed) == literal(13, 15))?;
        let body = &source[lexed.body.start as usize..lexed.body.end as usize];
        let flags = &source[lexed.flags.start as usize..lexed.flags.end as usize];
        let admitted =
            frontend::admit(body, flags, &ids, meter).map_err(|_| "specgraph assertion")?;
        require(admitted.flags() == 0x20 && admitted.capture_count() == 0)?;
        require(
            admitted.options()
                == Options {
                    mode: Mode::Unicode,
                    i: false,
                    m: false,
                    s: false,
                },
        )?;
        let projected = admitted.terms(meter).map_err(|_| "specgraph assertion")?;
        require(projected == expected)?;
        require(*ids.0.borrow() == [0x75, 0x3b])?;
        use matcher::Event::{BuildMember, BuildTerm, ValidateMember, ValidateTerm};
        let expected_build = [
            ValidateTerm,
            ValidateTerm,
            ValidateTerm,
            ValidateTerm,
            ValidateMember,
            BuildTerm,
            BuildTerm,
            BuildTerm,
            BuildTerm,
            BuildMember,
        ];
        for fuel in 0..=expected_build.len() + 1 {
            let mut build_trace = [matcher::Event::Decode; 12];
            let mut build = matcher::Meter::new(fuel as u64, Some(&mut build_trace));
            let result = matcher::compile(&projected, admitted.options(), &mut build);
            let count = fuel.min(expected_build.len());
            require(build.spent() == count as u64 && build.remaining() == (fuel - count) as u64)?;
            require(build_trace[..count] == expected_build[..count])?;
            require(
                build_trace[count..]
                    .iter()
                    .all(|event| *event == matcher::Event::Decode),
            )?;
            if count < expected_build.len() {
                require(result.err() == Some(matcher::Error::Resource(matcher::Resource::Fuel)))?;
            } else {
                require(result.is_ok())?;
            }
            require(meter.spent() == 47 && meter.remaining() == 6)?;
        }
        Ok(())
    })?;
    matched?;
    vector(r"(?i:😀)\p{L}", "u", 11, 11, "@EEEEE", Ok((&expected, 0)))
}

fn limit_case(
    body: &str,
    decoded: usize,
    consumed: usize,
    tail: &str,
    emits: usize,
    expected: Expected<'_>,
) -> Check {
    let body = units(body);
    let mut trace = expected_trace(0, decoded, consumed, tail);
    trace.extend(vec![Event::Emit; emits]);
    for fuel in [trace.len() - 1, trace.len(), trace.len() + 1] {
        check_at(&body, &[], &trace, expected, fuel, Some(trace.len() + 1))?;
    }
    Ok(())
}

// check: REFSCOPE-REFERENCE-1, REFSCOPE-DECIMAL-1, REFSCOPE-NORMAL-1, REFSCOPE-LIMIT-1, REFSCOPE-WORK-1
#[test]
fn capture_limit_and_deferral_order() -> Result<(), &'static str> {
    let group = |count| format!("{}{}", "(".repeat(count), ")".repeat(count));
    let wrapped = |look: &str, count| format!("(?:{look}(?i:{})))", group(count));
    let mut terms = vec![
        Term::Seq,
        Term::Backreference { slot: 63 },
        POSITIVE,
        scope("i")?,
    ];
    terms.extend([Term::Capture; 64]);
    terms.push(Term::Empty);
    limit_case(
        &format!(r"\64{}", wrapped("(?=", 64)),
        144,
        144,
        "KDD",
        69,
        Ok((&terms, 64)),
    )?;
    limit_case(
        &format!(r"\65{}", wrapped("(?=", 65)),
        146,
        146,
        "KDD",
        69,
        Err(PROGRAM),
    )?;
    limit_case(
        &format!(r"\66{}", wrapped("(?=", 65)),
        146,
        146,
        "KDD",
        0,
        Err(PATTERN),
    )?;
    limit_case(
        &format!(r"\65{}", wrapped("(?<=", 65)),
        147,
        147,
        "KDD",
        0,
        Err(Error::Deferred(Feature::Lookaround)),
    )
}

// check: REFSCOPE-OPENER-1, REFSCOPE-CURSOR-1, REFSCOPE-CONTROL-1, REFSCOPE-LIMIT-1, REFSCOPE-WORK-1
#[test]
fn scope_depth_and_opener_precedence() -> Result<(), &'static str> {
    let nested = |n, child: &str| format!("{}{child}{}", "(?:".repeat(n), ")".repeat(n));
    let terms = [scope("i")?, Term::Empty];
    limit_case(&nested(255, "(?i:)"), 1025, 1025, "", 2, Ok((&terms, 0)))?;
    limit_case(&nested(256, "(?i:)"), 1029, 772, "", 0, Err(DEPTH))?;
    limit_case(&nested(256, "(?ii:)"), 1030, 773, "", 0, Err(PATTERN))?;
    let mut openers = String::new();
    let mut asserted = Vec::new();
    for i in 0..255 {
        let (opener, term) = if i % 2 == 0 {
            ("(?=", POSITIVE)
        } else {
            ("(?!", NEGATIVE)
        };
        openers.push_str(opener);
        asserted.push(term);
    }
    asserted.extend(terms);
    limit_case(
        &format!("{openers}(?i:){}", ")".repeat(255)),
        1025,
        1025,
        "",
        257,
        Ok((&asserted, 0)),
    )
}

// check: REFSCOPE-NORMAL-1, REFSCOPE-PROJECT-1, REFSCOPE-LIMIT-1, REFSCOPE-WORK-1, REFSCOPE-OPERAND-1
#[test]
fn normalized_term_and_class_limits() -> Result<(), &'static str> {
    let mut terms = vec![scope("i")?];
    terms.extend([Term::Seq; 511]);
    terms.extend([lit('a'); 512]);
    limit_case(
        &format!("(?i:{})", "a".repeat(512)),
        517,
        517,
        "",
        1024,
        Ok((&terms, 0)),
    )?;
    limit_case(
        &format!("(?i:{})", "a".repeat(513)),
        518,
        518,
        "",
        1025,
        Err(PROGRAM),
    )?;
    let members = vec![ClassMember::Range(97, 97); 1024];
    let bracket = |n| format!("(?i:[{}])", "a".repeat(n));
    limit_case(
        &bracket(1024),
        1031,
        1031,
        "",
        1026,
        Ok((&[scope("i")?, class(&members)], 0)),
    )?;
    limit_case(&bracket(1025), 1032, 1032, "", 1027, Err(PROGRAM))
}

// check: REFSCOPE-LIMIT-1, REFSCOPE-LEX-1, REFSCOPE-FLAGS-1, REFSCOPE-WORK-1
#[test]
fn source_limits_precede_debit() -> Result<(), &'static str> {
    const LIMIT: usize = 1_048_576;
    let oversized = vec![97; LIMIT + 1];
    let ids = Identifiers::default();
    for (body, flags) in [(&oversized[..], &[][..]), (&[][..], &oversized[..])] {
        let result = observe(0, Some(2), &[], |meter| {
            frontend::admit(body, flags, &ids, meter)
        })?;
        require(result.err() == Some(SOURCE))?;
    }
    let mut source = vec![97; LIMIT + 1];
    source[0] = 47;
    source[LIMIT - 1] = 47;
    source[LIMIT] = 103;
    for (fuel, error) in [(LIMIT - 1, FUEL), (LIMIT, SOURCE), (LIMIT + 1, SOURCE)] {
        let ids = Identifiers::default();
        let events = vec![Event::Lex; fuel.min(LIMIT)];
        let result = observe(fuel, Some(7), &events, |meter| {
            frontend::scan_slash(&source, Goal::RegExp, &ids, meter)
        })?;
        require(result == Err(error))?;
        if fuel < LIMIT {
            require(ids.0.borrow().is_empty())?;
        } else {
            require(*ids.0.borrow() == [103])?;
        }
    }
    let events = vec![Event::Lex; LIMIT];
    let result = observe(LIMIT, Some(2), &events, |meter| {
        frontend::scan_slash(&source[..LIMIT], Goal::RegExp, &ids, meter)
    })?;
    require(result == Ok(literal((LIMIT - 1) as u32, LIMIT as u32)))
}

// check: REFSCOPE-FLAGS-1, REFSCOPE-ESCAPE-1, REFSCOPE-WORK-1
#[test]
fn identifier_callbacks_and_flag_order() -> Result<(), &'static str> {
    for (body, calls, error) in [
        (r"(?i:\%)", vec![0x25], None),
        (r"(?i:\_)", vec![0x5f], Some(PATTERN)),
    ] {
        let body = units(body);
        // Decode seven, then five Consume events through the backslash.
        for fuel in 0..=17 {
            let ids = Identifiers::default();
            let result = frontend::admit(&body, &[], &ids, &mut Meter::new(fuel, None));
            require(*ids.0.borrow() == if fuel < 12 { &[][..] } else { &calls[..] })?;
            if fuel < 12 || error.is_none() && fuel < 16 {
                require(result.err() == Some(FUEL))?;
            } else {
                require(result.err() == error)?;
            }
        }
    }
    vector(r"\_", "dgimsuy", 2, 1, "", Err(PATTERN))?;
    vector(
        "(?i:)",
        "ygusmid",
        5,
        5,
        "EE",
        Ok((&[scope("i")?, Term::Empty], 0)),
    )?;
    vector("(?<", "viX", 0, 0, "", Err(Error::Flags))?;
    for flags in ["uu", "vu", "gg", "uſ", "i\0", "gI"] {
        vector("(?<", flags, 0, 0, "", Err(Error::Flags))?;
    }
    Ok(())
}

// check: REFSCOPE-ESCAPE-1, REFSCOPE-PATTERN-1, REFSCOPE-CURSOR-1, REFSCOPE-LEX-1
#[test]
fn utf16_pairing_and_escape_boundaries() -> Result<(), &'static str> {
    for (body, tree) in [
        (r"\uD83D\uDE00", vec![Term::Literal(0x1f600)]),
        (
            r"\u{D83D}\uDE00",
            vec![Term::Seq, Term::Literal(0xd83d), Term::Literal(0xde00)],
        ),
        (
            r"\uD83D\u{DE00}",
            vec![Term::Seq, Term::Literal(0xd83d), Term::Literal(0xde00)],
        ),
        (r"\u{10FFFF}", vec![Term::Literal(0x10ffff)]),
    ] {
        let wrapped = format!("(?m:{body})");
        let mut expected = vec![scope("m")?];
        expected.extend(tree);
        let decoded = wrapped.len();
        let tail = "E".repeat(expected.len());
        vector(&wrapped, "u", decoded, decoded, &tail, Ok((&expected, 0)))?;
    }
    vector(r"(?m:\u{110000})", "u", 15, 13, "", Err(PATTERN))?;
    vector(r"(?m:\u{})", "u", 9, 7, "", Err(PATTERN))?;
    let ends = [Term::Literal(0xd83d), Term::Literal(0xde00)];
    for (body, decoded) in [
        (
            &[40, 63, 109, 58, 0xd83d, 92, 117, 68, 69, 48, 48, 41][..],
            12,
        ),
        (
            &[40, 63, 109, 58, 92, 117, 68, 56, 51, 68, 0xde00, 41][..],
            12,
        ),
    ] {
        let expected = [scope("m")?, Term::Seq, ends[0], ends[1]];
        let trace = expected_trace(1, decoded, decoded, "EEEE");
        for fuel in 0..=trace.len() + 1 {
            check_at(
                body,
                &units("u"),
                &trace,
                Ok((&expected, 0)),
                fuel,
                Some(trace.len() + 2),
            )?;
        }
    }
    Ok(())
}

// check: REFSCOPE-DECIMAL-1, REFSCOPE-REFERENCE-1, REFSCOPE-UNCHECKED-1, REFSCOPE-NORMAL-1, REFSCOPE-TOKEN-1, REFSCOPE-CLASS-1, REFSCOPE-ALIAS-WORK-1
#[test]
fn early_error_and_payload_order() -> Result<(), &'static str> {
    for (body, flags, consumed, tail, error) in [
        (r"\3(?i:a{9,8}?)(?<", "", 12, "D", PATTERN),
        (
            r"(?i:a{18446744073709551617,18446744073709551616}?)(?<",
            "",
            48,
            "DDDDDDDDDDDDDDDDDDDD",
            PATTERN,
        ),
        (r"(?i:[z-a])(?<", "", 8, "", PATTERN),
        (r"(?i:[a-\p{L}])(?<", "u", 12, "@", PATTERN),
        (r"(?i:\p{g1=L})", "u", 9, "", PATTERN),
        (r"(?i:\p{L-})", "u", 8, "", PATTERN),
        (r"(?i:\000)(?<", "", 6, "", PATTERN),
        (
            r"(?i:\k<)(?:",
            "u",
            7,
            "",
            Error::Unchecked(Unchecked::NamedReference),
        ),
        (
            r"(?<=a)(?i:a{65536})",
            "",
            19,
            "",
            Error::Deferred(Feature::Lookaround),
        ),
    ] {
        vector(
            body,
            flags,
            body.chars().count(),
            consumed,
            tail,
            Err(error),
        )?;
    }
    Ok(())
}

// check: REFSCOPE-FLAGS-1, REFSCOPE-OPENER-1, REFSCOPE-NORMAL-1
#[test]
fn lexical_operands_preserve_root_options() -> Result<(), &'static str> {
    let ids = Identifiers::default();
    let mut meter = Meter::new(128, None);
    let admitted = frontend::admit(
        &units("(?mi-s:a)(?im-s:a)"),
        &units("ims"),
        &ids,
        &mut meter,
    )
    .map_err(|_| "specgraph assertion")?;
    let terms = admitted
        .terms(&mut meter)
        .map_err(|_| "specgraph assertion")?;
    let [
        Term::Seq,
        Term::Scope(left),
        Term::Literal(97),
        Term::Scope(right),
        Term::Literal(97),
    ] = terms.as_slice()
    else {
        return Err("specgraph assertion");
    };
    require(admitted.flags() == 0x1c)?;
    require(
        admitted.options()
            == Options {
                mode: Mode::Unit,
                i: true,
                m: true,
                s: true,
            },
    )?;
    require(left == right)?;
    for i in [false, true] {
        for m in [false, true] {
            for s in [false, true] {
                let inherited = ScopedFlags { i, m, s };
                let expected = ScopedFlags {
                    i: true,
                    m: true,
                    s: false,
                };
                require(left.apply(inherited) == expected && right.apply(inherited) == expected)?;
            }
        }
    }
    require(scope("i-")? == scope("i")?)
}

fn next(seed: &mut u32) -> u32 {
    *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    *seed
}

// check: REFSCOPE-OPENER-1, REFSCOPE-CURSOR-1, REFSCOPE-FLAGS-1, REFSCOPE-PATTERN-1, REFSCOPE-CONTROL-1, REFSCOPE-NORMAL-1, REFSCOPE-WORK-1
#[test]
fn seeded_scope_tree_model() -> Result<(), &'static str> {
    let mut seed = 0x3c45_a1d0;
    let lists = ["i", "s-m", "-i", "mi-s", "m-", "sim"];
    for _ in 0..48 {
        let flags = ["", "u", "imsu"][((next(&mut seed) >> 16) % 3) as usize];
        let depth = 1 + ((next(&mut seed) >> 16) % 5) as usize;
        let mut body = String::new();
        let mut terms = Vec::new();
        for level in 0..depth {
            let list = lists[((next(&mut seed) >> 16) % (lists.len() as u32)) as usize];
            if level == 0 && next(&mut seed) >> 31 == 1 {
                terms.push(repeat(0, Some(1), true));
            }
            if level != 0 && next(&mut seed) >> 31 == 1 {
                body.push_str("(?!");
                terms.push(NEGATIVE);
            } else {
                body.push_str("(?");
                body.push_str(list);
                body.push(':');
                terms.push(scope(list)?);
            }
        }

        let decoded_atom = if next(&mut seed) >> 31 == 0 {
            body.push('x');
            terms.push(lit('x'));
            1
        } else {
            body.push('😀');
            if flags.contains('u') {
                terms.push(Term::Literal(0x1f600));
                1
            } else {
                terms.extend([Term::Seq, Term::Literal(0xd83d), Term::Literal(0xde00)]);
                2
            }
        };
        let atom_width = if body.ends_with('x') { 1 } else { 2 };
        body.push_str(&")".repeat(depth));
        if matches!(terms[0], Term::Repeat { .. }) {
            body.push_str("??");
        }
        let decoded = body.encode_utf16().count() - atom_width + decoded_atom;
        vector(
            &body,
            flags,
            decoded,
            decoded,
            &"E".repeat(terms.len()),
            Ok((&terms, 0)),
        )?;

        let colon = body
            .find(':')
            .ok_or("scope model constructed an invalid fixture")?;
        let mut invalid = body.clone();
        invalid.replace_range(colon..colon + 1, "：");
        vector(&invalid, flags, decoded, colon, "", Err(PATTERN))?;
    }
    Ok(())
}
