#![forbid(unsafe_code)]

use matcher::{Feature, Member, Mode, Span, Term};
use pigiron_regexp_frontend as predecessor;
use pigiron_regexp_frontend_properties_v3::{
    Error, Event, Goal, IdentifierContinue16, Literal, Meter, Resource, Slash, Unchecked, Units,
    admit, scan_slash,
};
use pigiron_regexp_matcher_properties_v3 as matcher;

type Verdict = Result<(), &'static str>;

fn check(condition: bool) -> Verdict {
    condition.then_some(()).ok_or("specgraph assertion")
}

struct Ids;

// The exercised inputs query only these ASCII and explicitly listed non-ASCII
// cases. No fallback Unicode or locale predicate is used for the test corpus.
impl IdentifierContinue16 for Ids {
    fn id_continue(&self, cp: u32) -> bool {
        matches!(cp, 0x30..=0x39 | 0x41..=0x5a | 0x5f | 0x61..=0x7a | 0x3c0 | 0xff18 | 0x10400 | 0x301 | 0xb7)
    }
}

impl predecessor::IdentifierContinue16 for Ids {
    fn id_continue(&self, cp: u32) -> bool {
        IdentifierContinue16::id_continue(self, cp)
    }
}

fn utf16(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn look(negate: bool) -> Term<'static> {
    Term::LookAhead { negate }
}

fn back(slot: u32) -> Term<'static> {
    Term::Backreference { slot }
}

fn repeat(min: u32, max: Option<u32>, lazy: bool) -> Term<'static> {
    Term::Repeat { min, max, lazy }
}

fn literal(value: char) -> Term<'static> {
    Term::Literal(u32::from(value))
}

fn events(flags: &str, decode: usize, consume: usize, tail: &str) -> Vec<Event> {
    let mut trace = vec![Event::Flag; flags.len()];
    trace.extend(std::iter::repeat_n(Event::Decode, decode));
    trace.extend(std::iter::repeat_n(Event::Consume, consume));
    trace.extend(tail.bytes().map(|letter| match letter {
        b'R' => Event::ResolveProperty,
        b'K' => Event::CheckReference,
        b'D' => Event::CompareDigit,
        b'E' => Event::Emit,
        _ => unreachable!("invalid scripted event"),
    }));
    trace
}

fn admission(
    body: &[u16],
    flags: &str,
    schedule: &[Event],
    outcome: Result<&[Term<'_>], Error>,
    budgets: impl IntoIterator<Item = u64>,
) -> Verdict {
    let units = utf16(flags);
    let total = schedule.len() as u64;
    for fuel in budgets {
        let spent = fuel.min(total);
        for capacity in [None, Some(0), Some(2), Some(schedule.len() + 3)] {
            let mut trace = vec![Event::Lex; capacity.unwrap_or(0)];
            let mut meter = Meter::new(fuel, capacity.map(|_| trace.as_mut_slice()));
            check(meter.spent() == 0 && meter.remaining() == fuel)?;
            let result = admit(body, &units, &Ids, &mut meter);
            check(meter.spent() == spent && meter.remaining() == fuel - spent)?;
            let visible = trace.len().min(spent as usize);
            check(trace[..visible] == schedule[..visible])?;
            check(trace[visible..].iter().all(|event| *event == Event::Lex))?;
            match (fuel < total, result, outcome) {
                (true, Err(Error::Resource(Resource::Fuel)), _) => {}
                (false, Err(actual), Err(expected)) => check(actual == expected)?,
                (false, Ok(admitted), Ok(terms)) => {
                    let mask = flags.bytes().fold(0, |bits, flag| {
                        let bit = b"dgimsuvy".iter().position(|value| *value == flag).unwrap();
                        bits | 1 << bit
                    });
                    check(admitted.flags() == mask)?;
                    let options = admitted.options();
                    check(
                        options.mode
                            == if flags.contains('u') {
                                Mode::Unicode
                            } else {
                                Mode::Unit
                            },
                    )?;
                    check(
                        options.i == flags.contains('i')
                            && options.m == flags.contains('m')
                            && options.s == flags.contains('s'),
                    )?;
                    check(
                        admitted.capture_count() as usize
                            == terms.iter().filter(|term| **term == Term::Capture).count(),
                    )?;
                    for budget in [
                        0,
                        terms.len().saturating_sub(1),
                        terms.len(),
                        terms.len() + 1,
                    ] {
                        let mut projected_trace = vec![Event::Lex; terms.len() + 1];
                        let mut projection_meter =
                            Meter::new(budget as u64, Some(&mut projected_trace));
                        let projection = admitted.terms(&mut projection_meter);
                        let projected = budget.min(terms.len());
                        check(projection_meter.spent() as usize == projected)?;
                        if budget < terms.len() {
                            check(projection == Err(Error::Resource(Resource::Fuel)))?;
                        } else {
                            check(projection.as_deref() == Ok(terms))?;
                        }
                        check(
                            projected_trace[..projected]
                                .iter()
                                .all(|event| *event == Event::Project),
                        )?;
                        check(
                            projected_trace[projected..]
                                .iter()
                                .all(|event| *event == Event::Lex),
                        )?;
                    }
                }
                _ => return Err("specgraph assertion"),
            }
        }
    }
    Ok(())
}

fn all_cuts(
    body: &[u16],
    flags: &str,
    decode: usize,
    consume: usize,
    tail: &str,
    total: usize,
    outcome: Result<&[Term<'_>], Error>,
) -> Verdict {
    let schedule = events(flags, decode, consume, tail);
    check(total == schedule.len())?;
    admission(body, flags, &schedule, outcome, 0..=total as u64 + 2).map_err(|error| {
        eprintln!("admission body={body:?} flags={flags:?} total={total} outcome={outcome:?}");
        error
    })
}

// check: REFPROP-WORK-1, REFPROP-CONTROL-1, REFPROP-REFERENCE-1, REFPROP-UNCHECKED-1, REFPROP-DECIMAL-1, REFPROP-ESCAPE-1, REFPROP-CLASS-1, REFPROP-NORMAL-1, REFPROP-PROJECT-1
#[test]
fn successor_trace_vectors() -> Result<(), &'static str> {
    use Term::{Alt, Capture, Empty, Literal as L, Seq};
    all_cuts(
        &utf16("(?=)"),
        "",
        4,
        4,
        "EE",
        10,
        Ok(&[look(false), Empty]),
    )?;
    all_cuts(
        &utf16("(?!(a|))\\1"),
        "",
        10,
        10,
        "KDEEEEEEE",
        29,
        Ok(&[
            Seq,
            look(true),
            Capture,
            Alt,
            L(b'a' as u32),
            Empty,
            back(0),
        ]),
    )?;
    all_cuts(
        &utf16("\\1(?=(a))"),
        "",
        9,
        9,
        "KDEEEEE",
        25,
        Ok(&[Seq, back(0), look(false), Capture, L(b'a' as u32)]),
    )?;
    all_cuts(
        &utf16("(\\1a)"),
        "",
        5,
        5,
        "KDEEEE",
        16,
        Ok(&[Capture, Seq, back(0), L(b'a' as u32)]),
    )?;
    all_cuts(
        &utf16("(?=(a))\\1{2}?"),
        "",
        13,
        13,
        "KDEEEEEE",
        34,
        Ok(&[
            Seq,
            look(false),
            Capture,
            L(b'a' as u32),
            repeat(2, Some(2), true),
            back(0),
        ]),
    )?;
    all_cuts(
        &utf16("(?:(?=(a)))*\\1"),
        "",
        14,
        14,
        "KDEEEEEE",
        36,
        Ok(&[
            Seq,
            repeat(0, None, false),
            look(false),
            Capture,
            L(b'a' as u32),
            back(0),
        ]),
    )?;
    all_cuts(
        &utf16("((?!a))*"),
        "",
        8,
        8,
        "EEEE",
        20,
        Ok(&[repeat(0, None, false), Capture, look(true), L(b'a' as u32)]),
    )?;
    all_cuts(&utf16("(?=a)*"), "", 6, 5, "", 11, Err(Error::Pattern))?;
    all_cuts(&utf16("(?!){bad}"), "u", 9, 4, "", 14, Err(Error::Pattern))?;
    all_cuts(&utf16("(?=(a)"), "", 6, 6, "", 12, Err(Error::Pattern))?;
    all_cuts(
        &utf16("(?=(a))\\2"),
        "",
        9,
        9,
        "KD",
        20,
        Err(Error::Pattern),
    )?;
    all_cuts(
        &utf16("\\1\\2(a)"),
        "",
        7,
        7,
        "KDKD",
        18,
        Err(Error::Pattern),
    )?;
    all_cuts(&utf16("\\10(a)"), "", 6, 6, "K", 13, Err(Error::Pattern))?;
    all_cuts(
        &utf16("\\1(?<=(a))"),
        "",
        10,
        10,
        "KD",
        22,
        Err(Error::Deferred(Feature::Lookaround)),
    )?;
    all_cuts(
        &utf16("(?<=(a))\\2"),
        "",
        10,
        10,
        "KD",
        22,
        Err(Error::Pattern),
    )?;
    all_cuts(
        &utf16("\\2(?<=(a))(?i:(b))"),
        "",
        18,
        18,
        "KD",
        38,
        Err(Error::Deferred(Feature::Lookaround)),
    )?;
    all_cuts(
        &utf16("(?i:(a))\\2(?<=(b))"),
        "",
        18,
        18,
        "KD",
        38,
        Err(Error::Deferred(Feature::Modifiers)),
    )?;
    all_cuts(
        &utf16("a{65536}(?=(b))\\1(?<=c)"),
        "",
        23,
        23,
        "KD",
        48,
        Err(Error::Deferred(Feature::RepeatBound)),
    )?;
    all_cuts(
        &utf16("(?=(a{65536}))(?<=b)"),
        "",
        20,
        20,
        "",
        40,
        Err(Error::Deferred(Feature::RepeatBound)),
    )?;
    all_cuts(
        &utf16("(?<=a{65536})"),
        "",
        13,
        13,
        "",
        26,
        Err(Error::Deferred(Feature::Lookaround)),
    )?;
    all_cuts(&utf16("(?=a)[z-a]"), "", 10, 9, "", 19, Err(Error::Pattern))?;
    all_cuts(
        &utf16("\\9(?<=x)(?<"),
        "",
        11,
        11,
        "",
        22,
        Err(Error::Unchecked(Unchecked::NamedCapture)),
    )?;
    all_cuts(
        &utf16("(?=\\k<"),
        "",
        6,
        6,
        "",
        12,
        Err(Error::Unchecked(Unchecked::NamedReference)),
    )?;
    all_cuts(&utf16("(?=[\\p{"), "u", 7, 7, "", 15, Err(Error::Pattern))?;
    all_cuts(&utf16("[z-a](?<"), "", 8, 4, "", 12, Err(Error::Pattern))?;
    all_cuts(&utf16("[\\d-\\p{"), "u", 7, 7, "", 15, Err(Error::Pattern))?;
    all_cuts(&utf16("a{2,1}(?<"), "", 9, 6, "D", 16, Err(Error::Pattern))?;
    all_cuts(&utf16("(?ii:(?<"), "", 8, 5, "", 13, Err(Error::Pattern))?;
    all_cuts(&utf16("\\kX(?<"), "", 6, 2, "", 8, Err(Error::Pattern))?;
    all_cuts(&utf16("\\pX(?<"), "u", 6, 2, "", 9, Err(Error::Pattern))?;
    all_cuts(&utf16("\\pX(?<"), "", 6, 1, "", 7, Err(Error::Pattern))?;
    all_cuts(&utf16("\\9[\\p{"), "", 6, 4, "", 10, Err(Error::Pattern))?;
    all_cuts(&utf16("(a)[\\1]"), "", 7, 5, "", 12, Err(Error::Pattern))?;
    all_cuts(&utf16("(a)[\\B]"), "u", 7, 5, "", 13, Err(Error::Pattern))?;
    all_cuts(
        &utf16("(?=[\\0])"),
        "u",
        8,
        8,
        "EEE",
        20,
        Ok(&[
            look(false),
            Term::Class {
                negate: false,
                members: &[Member::Range(0, 0)],
            },
        ]),
    )?;
    all_cuts(&utf16("(?=[\\01])"), "u", 9, 6, "", 16, Err(Error::Pattern))?;
    all_cuts(
        &utf16("\\0８"),
        "u",
        3,
        3,
        "EEE",
        10,
        Ok(&[Seq, L(0x0), L(0xFF18)]),
    )?;
    all_cuts(
        &utf16("(?=\\uDBFF\\uDFFF)"),
        "u",
        16,
        16,
        "EE",
        35,
        Ok(&[look(false), L(0x10FFFF)]),
    )?;
    all_cuts(
        &utf16("(?=\\uDBFF\\uDFFF)"),
        "",
        16,
        16,
        "EEEE",
        36,
        Ok(&[look(false), Seq, L(0xDBFF), L(0xDFFF)]),
    )?;
    all_cuts(
        &[0x28, 0x3f, 0x3d, 0xdbff, 0xdfff, 0x29],
        "u",
        5,
        5,
        "EE",
        13,
        Ok(&[look(false), L(0x10FFFF)]),
    )?;
    all_cuts(
        &[0x28, 0x3f, 0x3d, 0xdbff, 0xdfff, 0x29],
        "",
        6,
        6,
        "EEEE",
        16,
        Ok(&[look(false), Seq, L(0xDBFF), L(0xDFFF)]),
    )?;
    all_cuts(
        &[
            0x28, 0x3f, 0x3d, 0xdbff, 0x5c, 0x75, 0x44, 0x46, 0x46, 0x46, 0x29,
        ],
        "u",
        11,
        11,
        "EEEE",
        27,
        Ok(&[look(false), Seq, L(0xDBFF), L(0xDFFF)]),
    )?;
    all_cuts(
        &utf16("(?=\\u{DBFF}\\uDFFF)"),
        "u",
        18,
        18,
        "EEEE",
        41,
        Ok(&[look(false), Seq, L(0xDBFF), L(0xDFFF)]),
    )?;
    all_cuts(
        &utf16("(?=\\uD800\\uD801\\uDC00)"),
        "u",
        22,
        22,
        "EEEE",
        49,
        Ok(&[look(false), Seq, L(0xD800), L(0x10400)]),
    )?;
    Ok(())
}

fn scan(source: &[u16], goal: Goal, cost: usize, expected: Result<Slash, Error>) -> Verdict {
    for fuel in 0..=cost + 1 {
        let mut trace = vec![Event::Flag; cost + 1];
        let mut meter = Meter::new(fuel as u64, Some(&mut trace));
        let output = scan_slash(source, goal, &Ids, &mut meter);
        check(
            output
                == if fuel < cost {
                    Err(Error::Resource(Resource::Fuel))
                } else {
                    expected
                },
        )?;
        let spent = fuel.min(cost);
        check(meter.spent() == spent as u64)?;
        check(trace[..spent].iter().all(|event| *event == Event::Lex))?;
        check(trace[spent..].iter().all(|event| *event == Event::Flag))?;
    }
    Ok(())
}

fn extent(body_end: u32, flags_end: u32) -> Result<Slash, Error> {
    Ok(Slash::Literal(Literal {
        body: Units {
            start: 1,
            end: body_end,
        },
        flags: Units {
            start: body_end + 1,
            end: flags_end,
        },
        end: flags_end,
    }))
}

// check: REFPROP-GOAL-1, REFPROP-LEX-1, REFPROP-WORK-1, REFPROP-FLAGS-1
#[test]
fn scanner_goals_and_lexical_vectors() -> Result<(), &'static str> {
    for goal in [Goal::Div, Goal::RegExp] {
        scan(&[], goal, 0, Err(Error::Boundary))?;
        scan(&utf16("a/"), goal, 0, Err(Error::Boundary))?;
        scan(&utf16("//"), goal, 0, Ok(Slash::Comment))?;
        scan(&utf16("/*"), goal, 0, Ok(Slash::Comment))?;
    }
    scan(
        &utf16("/=x/g"),
        Goal::Div,
        2,
        Ok(Slash::Division { end: 2 }),
    )?;
    scan(&utf16("/a/"), Goal::Div, 1, Ok(Slash::Division { end: 1 }))?;
    scan(&utf16("/=x/g"), Goal::RegExp, 5, extent(3, 5))?;
    scan(&utf16(r"/[\/\]]/gu"), Goal::RegExp, 10, extent(7, 10))?;
    scan(&utf16("/[a[b]/v"), Goal::RegExp, 8, extent(6, 8))?;
    scan(&utf16("/x/π9$"), Goal::RegExp, 6, extent(2, 6))?;
    scan(&utf16(r"/x/\u0067"), Goal::RegExp, 3, extent(2, 3))?;
    scan(&utf16("/x/𐐀"), Goal::RegExp, 4, extent(2, 5))?;
    scan(
        &[47, 0xd83d, 0xde00, 0xd800, 47, 0xdfff],
        Goal::RegExp,
        4,
        extent(4, 5),
    )?;
    scan(&utf16("/a/;"), Goal::RegExp, 3, extent(2, 3))?;
    scan(&utf16("/a"), Goal::RegExp, 2, Err(Error::Lexical))?;
    scan(&[47, 92], Goal::RegExp, 2, Err(Error::Lexical))?;
    scan(&utf16("/[a/"), Goal::RegExp, 4, Err(Error::Lexical))?;
    for newline in [10, 13, 0x2028, 0x2029] {
        scan(&[47, newline, 47], Goal::RegExp, 1, Err(Error::Lexical))?;
        scan(&[47, 92, newline, 47], Goal::RegExp, 2, Err(Error::Lexical))?;
        scan(
            &[47, 91, newline, 93, 47],
            Goal::RegExp,
            2,
            Err(Error::Lexical),
        )?;
        all_cuts(
            &[92, newline],
            "",
            2,
            2,
            "E",
            5,
            Ok(&[Term::Literal(newline.into())]),
        )?;
    }
    for flags in ["π9$", "𐐀"] {
        let mut meter = Meter::new(1, None);
        check(matches!(
            admit(&[120], &utf16(flags), &Ids, &mut meter),
            Err(Error::Flags)
        ))?;
        check(meter.spent() == 1)?;
    }
    Ok(())
}

fn class(negate: bool, members: &[Member]) -> Term<'_> {
    Term::Class { negate, members }
}

fn singleton(c: char) -> Member {
    Member::Range(c.into(), c.into())
}

fn plain(body: &str, flags: &str, expected: Result<&[Term<'_>], Error>) -> Verdict {
    let mut meter = Meter::new(1_000_000, None);
    match (
        admit(&utf16(body), &utf16(flags), &Ids, &mut meter),
        expected,
    ) {
        (Ok(admitted), Ok(terms)) => check(admitted.terms(&mut meter).as_deref() == Ok(terms)),
        (Err(actual), Err(expected)) => check(actual == expected),
        _ => Err("specgraph assertion"),
    }
    .map_err(|error| {
        eprintln!("grammar body={body:?} flags={flags:?} expected={expected:?}");
        error
    })
}

// check: REFPROP-FLAGS-1, REFPROP-PATTERN-1, REFPROP-ESCAPE-1, REFPROP-CLASS-1, REFPROP-CONTROL-1, REFPROP-DECIMAL-1, REFPROP-NORMAL-1
#[test]
fn inherited_grammar_vectors_and_options() -> Result<(), &'static str> {
    use Term::{Alt, Empty, Seq};
    use matcher::Set::{Digit, Space, Word};
    let a = literal('a');
    let b = literal('b');
    all_cuts(&utf16("a"), "i", 1, 1, "E", 4, Ok(&[a]))?;
    all_cuts(&utf16("a"), "ygd", 1, 1, "E", 6, Ok(&[a]))?;
    all_cuts(&utf16("a"), "ygdsmui", 1, 1, "E", 10, Ok(&[a]))?;
    all_cuts(
        &utf16("["),
        "v",
        0,
        0,
        "",
        1,
        Err(Error::Unchecked(Unchecked::UnicodeSets)),
    )?;
    all_cuts(
        &utf16("[a[b]"),
        "v",
        0,
        0,
        "",
        1,
        Err(Error::Unchecked(Unchecked::UnicodeSets)),
    )?;
    for flags in ["vv", "vu", "uv", "gg", "dX"] {
        all_cuts(&utf16("["), flags, 0, 0, "", 2, Err(Error::Flags))?;
    }
    for flags in ["", "u"] {
        plain("", flags, Ok(&[Empty]))?;
        plain("a/b", flags, Ok(&[Seq, Seq, a, literal('/'), b]))?;
        plain("a|", flags, Ok(&[Alt, a, Empty]))?;
        plain(r"a\|", flags, Ok(&[Seq, a, literal('|')]))?;
        plain("[]", flags, Ok(&[class(false, &[])]))?;
        plain("[^]", flags, Ok(&[class(true, &[])]))?;
        plain(
            "[a-b-c]",
            flags,
            Ok(&[class(
                false,
                &[Member::Range(97, 98), singleton('-'), singleton('c')],
            )]),
        )?;
        plain(
            "[--a]",
            flags,
            Ok(&[class(false, &[Member::Range(45, 97)])]),
        )?;
        plain(
            "[[/a-]",
            flags,
            Ok(&[class(
                false,
                &[
                    singleton('['),
                    singleton('/'),
                    singleton('a'),
                    singleton('-'),
                ],
            )]),
        )?;
        plain(
            r"[\d\D\w\W\s\S]",
            flags,
            Ok(&[class(
                false,
                &[
                    Member::Set(Digit),
                    Member::NotSet(Digit),
                    Member::Set(Word),
                    Member::NotSet(Word),
                    Member::Set(Space),
                    Member::NotSet(Space),
                ],
            )]),
        )?;
        plain(r"\D", flags, Ok(&[class(false, &[Member::NotSet(Digit)])]))?;
        plain(r"\cZ", flags, Ok(&[Term::Literal(26)]))?;
        plain(r"[\b]", flags, Ok(&[class(false, &[Member::Range(8, 8)])]))?;
        plain(r"[\-]", flags, Ok(&[class(false, &[singleton('-')])]))?;
        for (escape, value) in [
            (r"\f", 12),
            (r"\n", 10),
            (r"\r", 13),
            (r"\t", 9),
            (r"\v", 11),
            (r"\cz", 26),
            (r"\0", 0),
            (r"\x4A", 74),
            (r"\u00aF", 175),
            (r"\/", 47),
        ] {
            plain(escape, flags, Ok(&[Term::Literal(value)]))?;
        }
        for body in [
            r"[a-\d]",
            "[z-a]",
            r"[\B]",
            r"\01",
            r"\q",
            r"\c1",
            r"\xＡ0",
            r"\u000",
            r"\u{1_0}",
            "a??+",
            ")x",
            "]",
            "{}",
            "(?",
            "(?:a",
            "a{1,2",
            "^?",
            r"\B{bad}",
            "(?<=a){",
            "(?ii:a)",
            "(?i-mi:a)",
            "(?-:a)",
            "(?i-a:a)",
        ] {
            plain(body, flags, Err(Error::Pattern))?;
        }
        plain(
            r"^.$",
            flags,
            Ok(&[Seq, Seq, Term::Begin, Term::Dot, Term::End]),
        )?;
        plain(
            r"\b\B",
            flags,
            Ok(&[
                Seq,
                Term::WordBoundary { negate: false },
                Term::WordBoundary { negate: true },
            ]),
        )?;
        plain("a+?", flags, Ok(&[repeat(1, None, true), a]))?;
        plain("a?", flags, Ok(&[repeat(0, Some(1), false), a]))?;
        plain(
            "a{000065535}",
            flags,
            Ok(&[repeat(65535, Some(65535), false), a]),
        )?;
        plain(
            "a{65536}",
            flags,
            Err(Error::Deferred(Feature::RepeatBound)),
        )?;
        plain("a{999999999999999999999,0001}", flags, Err(Error::Pattern))?;
        plain("a{65536})", flags, Err(Error::Pattern))?;
        plain(r"\1(a)", flags, Ok(&[Seq, back(0), Term::Capture, a]))?;
        plain(r"\2(a)", flags, Err(Error::Pattern))?;
        plain(
            r"(?=(a))\1",
            flags,
            Ok(&[Seq, look(false), Term::Capture, a, back(0)]),
        )?;
        plain(
            "(?<x",
            flags,
            Err(Error::Unchecked(Unchecked::NamedCapture)),
        )?;
        plain(
            r"\k<x",
            flags,
            Err(Error::Unchecked(Unchecked::NamedReference)),
        )?;
        plain("(?im-s:a)", flags, Err(Error::Deferred(Feature::Modifiers)))?;
        plain("(?-s:a)", flags, Err(Error::Deferred(Feature::Modifiers)))?;
        plain("(?<!a)", flags, Err(Error::Deferred(Feature::Lookaround)))?;
    }
    plain(r"\-", "", Ok(&[literal('-')]))?;
    plain(r"\-", "u", Err(Error::Pattern))?;
    plain(r"\p{wrong}", "u", Err(Error::Pattern))?;
    plain(r"\P{", "u", Err(Error::Pattern))?;
    plain(r"\π", "", Err(Error::Pattern))?;
    plain(r"\·", "", Err(Error::Pattern))?;
    plain(r"\$", "u", Ok(&[literal('$')]))?;
    plain(
        r"\uD83D\uDE00",
        "",
        Ok(&[Seq, Term::Literal(0xd83d), Term::Literal(0xde00)]),
    )?;
    plain(r"\uD83D\uDE00", "u", Ok(&[Term::Literal(0x1f600)]))?;
    plain(
        r"\u{D83D}\uDE00",
        "u",
        Ok(&[Seq, Term::Literal(0xd83d), Term::Literal(0xde00)]),
    )?;
    let raw = [0xd83d, 0xde00, 0xd800];
    all_cuts(
        &raw,
        "",
        3,
        3,
        "EEEEE",
        11,
        Ok(&[
            Seq,
            Seq,
            Term::Literal(0xd83d),
            Term::Literal(0xde00),
            Term::Literal(0xd800),
        ]),
    )?;
    all_cuts(
        &raw,
        "u",
        2,
        2,
        "EEE",
        8,
        Ok(&[Seq, Term::Literal(0x1f600), Term::Literal(0xd800)]),
    )?;
    all_cuts(
        &utf16("a{12,19}"),
        "",
        8,
        8,
        "DDEE",
        20,
        Ok(&[repeat(12, Some(19), false), a]),
    )?;
    all_cuts(
        &utf16("a{65535,65536}"),
        "",
        14,
        14,
        "DDDDD",
        33,
        Err(Error::Deferred(Feature::RepeatBound)),
    )?;
    all_cuts(
        &utf16("a{65536,65535}"),
        "",
        14,
        14,
        "DDDDD",
        33,
        Err(Error::Pattern),
    )?;
    all_cuts(
        &utf16("a{65535,}"),
        "",
        9,
        9,
        "EE",
        20,
        Ok(&[repeat(65535, None, false), a]),
    )?;
    all_cuts(
        &utf16(r"\1(a)"),
        "",
        5,
        5,
        "KDEEEE",
        16,
        Ok(&[Seq, back(0), Term::Capture, a]),
    )?;
    all_cuts(&utf16("^*"), "", 2, 1, "", 3, Err(Error::Pattern))?;
    all_cuts(&utf16(r"\xG0"), "", 4, 2, "", 6, Err(Error::Pattern))?;
    all_cuts(&utf16("a)"), "", 2, 1, "", 3, Err(Error::Pattern))?;
    all_cuts(
        &utf16(r"\u{110000}"),
        "u",
        10,
        9,
        "",
        20,
        Err(Error::Pattern),
    )?;
    Ok(())
}

// check: REFPROP-REFERENCE-1, REFPROP-LIMIT-1, REFPROP-DECIMAL-1, REFPROP-NORMAL-1, REFPROP-WORK-1
#[test]
fn reference_and_program_limits() -> Result<(), &'static str> {
    let groups = |n| "(".repeat(n) + &")".repeat(n);
    let reference = |n: &str, group: &str| format!(r"\{n}{group}");
    let mut terms = vec![Term::Seq, back(63)];
    terms.extend([Term::Capture; 64]);
    terms.push(Term::Empty);
    for (body, decode, consume, tail, outcome) in [
        (
            reference("64", &groups(64)),
            131,
            131,
            format!("KDD{}", "E".repeat(67)),
            Ok(terms.as_slice()),
        ),
        (
            reference("65", &groups(65)),
            133,
            133,
            format!("KDD{}", "E".repeat(67)),
            Err(Error::Resource(Resource::Program)),
        ),
        (
            reference("66", &groups(65)),
            133,
            133,
            "KDD".into(),
            Err(Error::Pattern),
        ),
        (
            reference("65", &format!("(?<={})", groups(65))),
            138,
            138,
            "KDD".into(),
            Err(Error::Deferred(Feature::Lookaround)),
        ),
        (
            reference("66", &format!("(?<={})", groups(65))),
            138,
            138,
            "KDD".into(),
            Err(Error::Pattern),
        ),
        (
            reference("20", &groups(11)),
            25,
            25,
            "KD".into(),
            Err(Error::Pattern),
        ),
        (
            reference(&"9".repeat(100_000), "(a)"),
            100_004,
            100_004,
            "K".into(),
            Err(Error::Pattern),
        ),
    ] {
        let schedule = events("", decode, consume, &tail);
        check(body.encode_utf16().count() == decode)?;
        let n = schedule.len() as u64;
        admission(&utf16(&body), "", &schedule, outcome, [0, n - 1, n, n + 5])?;
    }
    let mut eleven = vec![Term::Seq, back(9)];
    eleven.extend([Term::Capture; 11]);
    eleven.push(Term::Empty);
    all_cuts(
        &utf16(&reference("10", &groups(11))),
        "",
        25,
        25,
        "KDDEEEEEEEEEEEEEE",
        67,
        Ok(&eleven),
    )?;

    let mut sequence = vec![Term::Capture];
    sequence.extend([Term::Seq; 511]);
    sequence.extend([literal('a'); 512]);
    let schedule = events("", 514, 514, &"E".repeat(1024));
    admission(
        &utf16(&format!("({})", "a".repeat(512))),
        "",
        &schedule,
        Ok(&sequence),
        [2051, 2052],
    )?;
    let schedule = events("", 513, 513, &"E".repeat(1025));
    admission(
        &utf16(&"a".repeat(513)),
        "",
        &schedule,
        Err(Error::Resource(Resource::Program)),
        [2050, 2051],
    )?;
    let members = vec![singleton('a'); 1024];
    let schedule = events("", 1026, 1026, &"E".repeat(1025));
    admission(
        &utf16(&format!("[{}]", "a".repeat(1024))),
        "",
        &schedule,
        Ok(&[class(false, &members)]),
        [3076, 3077],
    )?;
    let schedule = events("", 1027, 1027, &"E".repeat(1026));
    admission(
        &utf16(&format!("[{}]", "a".repeat(1025))),
        "",
        &schedule,
        Err(Error::Resource(Resource::Program)),
        [3079, 3080],
    )?;

    let mut tree = vec![look(false); 256];
    tree.push(Term::Empty);
    let schedule = events("", 1024, 1024, &"E".repeat(257));
    admission(
        &utf16(&("(?=".repeat(256) + &")".repeat(256))),
        "",
        &schedule,
        Ok(&tree),
        [2304, 2305],
    )?;
    let schedule = events("", 1028, 771, "");
    admission(
        &utf16(&("(?=".repeat(257) + &")".repeat(257))),
        "",
        &schedule,
        Err(Error::Resource(Resource::Depth)),
        [1798, 1799],
    )?;
    for (opener, n) in [("(", 1), ("(?:", 3), ("(?i:", 4), ("(?<!", 4)] {
        let body = opener.repeat(257) + &")".repeat(257);
        let schedule = events("", (n + 1) * 257, n * 257, "");
        let spent = schedule.len() as u64;
        admission(
            &utf16(&body),
            "",
            &schedule,
            Err(Error::Resource(Resource::Depth)),
            [spent - 1, spent],
        )?;
    }
    Ok(())
}

// check: REFPROP-LEX-1, REFPROP-FLAGS-1, REFPROP-LIMIT-1, REFPROP-WORK-1
#[test]
fn source_limits() -> Result<(), &'static str> {
    const LIMIT: usize = 1_048_576;
    let huge = vec![97; LIMIT + 1];
    for (body, flags) in [(&huge[..], &[][..]), (&[][..], &huge[..])] {
        let mut meter = Meter::new(0, None);
        check(matches!(
            admit(body, flags, &Ids, &mut meter),
            Err(Error::Resource(Resource::Source))
        ))?;
        check(meter.spent() == 0)?;
    }
    let mut literal = vec![97; LIMIT];
    literal[0] = 47;
    literal[LIMIT - 1] = 47;
    let mut meter = Meter::new(LIMIT as u64, None);
    check(
        scan_slash(&literal, Goal::RegExp, &Ids, &mut meter)
            == extent((LIMIT - 1) as u32, LIMIT as u32),
    )?;
    check(meter.spent() == LIMIT as u64)?;
    literal.push(103);
    let mut meter = Meter::new(LIMIT as u64, None);
    check(
        scan_slash(&literal, Goal::RegExp, &Ids, &mut meter)
            == Err(Error::Resource(Resource::Source)),
    )?;
    check(meter.spent() == LIMIT as u64)?;
    let mut meter = Meter::new((LIMIT - 1) as u64, None);
    check(
        scan_slash(&literal, Goal::RegExp, &Ids, &mut meter)
            == Err(Error::Resource(Resource::Fuel)),
    )?;
    literal.truncate(LIMIT - 1);
    literal.extend([0xd801, 0xdc00, 47]);
    let mut meter = Meter::new(LIMIT as u64, None);
    check(
        scan_slash(&literal, Goal::RegExp, &Ids, &mut meter)
            == Err(Error::Resource(Resource::Source)),
    )?;
    check(meter.spent() == (LIMIT - 1) as u64)?;
    Ok(())
}

fn differential(
    body: &str,
    flags: &str,
    prefix_cost: usize,
    old_feature: Option<Feature>,
) -> Verdict {
    let source = utf16(body);
    let flags = utf16(flags);
    for capacity in [0, 1, 9, prefix_cost + 50] {
        for fuel in 0..=prefix_cost as u64 + 50 {
            let mut old_trace = vec![predecessor::Event::Lex; capacity];
            let mut new_trace = vec![Event::Lex; capacity];
            let mut old_meter = predecessor::Meter::new(fuel, Some(&mut old_trace));
            let mut new_meter = Meter::new(fuel, Some(&mut new_trace));
            let old = predecessor::admit(&source, &flags, &Ids, &mut old_meter);
            let new = admit(&source, &flags, &Ids, &mut new_meter);
            let old_spent = old_meter.spent() as usize;
            let new_spent = new_meter.spent() as usize;
            let equal = old_feature.is_none() || fuel < prefix_cost as u64;
            let compared = if equal { old_spent } else { prefix_cost };
            if equal {
                check(old_spent == new_spent)?;
            } else {
                check(old_spent == prefix_cost && new_spent >= prefix_cost)?;
            }
            let visible = compared.min(capacity);
            for (old, new) in old_trace[..visible].iter().zip(&new_trace[..visible]) {
                check(translate_event(*old) == *new)?;
            }
            if equal {
                match (old, new) {
                    (Ok(old), Ok(new)) => {
                        check(
                            old.flags() == new.flags()
                                && old.options() == new.options()
                                && old.capture_count() == new.capture_count(),
                        )?;
                        let old = old
                            .terms(&mut predecessor::Meter::new(2048, None))
                            .map_err(|_| "predecessor projection failed")?;
                        let new = new
                            .terms(&mut Meter::new(2048, None))
                            .map_err(|_| "successor projection failed")?;
                        check(format!("{old:?}") == format!("{new:?}"))?;
                    }
                    (Err(old), Err(new)) => check(translate_error(old) == new)?,
                    _ => return Err("specgraph assertion"),
                }
            } else {
                check(
                    matches!(old, Err(predecessor::Error::Deferred(feature)) if Some(feature) == old_feature),
                )?;
                if fuel > prefix_cost as u64 + 10 {
                    match body {
                        r"\1(a)" | "(?=a)" => check(new.is_ok())?,
                        r"\1(?<=(a))" => {
                            check(matches!(new, Err(Error::Deferred(Feature::Lookaround))))?
                        }
                        "(?=(a{65536}))(?<=b)" => {
                            check(matches!(new, Err(Error::Deferred(Feature::RepeatBound))))?
                        }
                        _ => unreachable!("unlisted differential change"),
                    }
                }
            }
        }
    }
    Ok(())
}

fn translate_error(error: predecessor::Error) -> Error {
    use predecessor::Error as Old;
    match error {
        Old::Boundary => Error::Boundary,
        Old::Lexical => Error::Lexical,
        Old::Flags => Error::Flags,
        Old::Pattern => Error::Pattern,
        Old::Deferred(feature) => Error::Deferred(feature),
        Old::Unchecked(unchecked) => Error::Unchecked(match unchecked {
            predecessor::Unchecked::NamedCapture => Unchecked::NamedCapture,
            predecessor::Unchecked::NamedReference => Unchecked::NamedReference,
            predecessor::Unchecked::Property => return Error::Pattern,
            predecessor::Unchecked::UnicodeSets => Unchecked::UnicodeSets,
        }),
        Old::Resource(resource) => Error::Resource(match resource {
            predecessor::Resource::Fuel => Resource::Fuel,
            predecessor::Resource::Source => Resource::Source,
            predecessor::Resource::Depth => Resource::Depth,
            predecessor::Resource::Program => Resource::Program,
            predecessor::Resource::Allocation => Resource::Allocation,
        }),
    }
}

fn translate_slash(slash: predecessor::Slash) -> Slash {
    let units = |units: predecessor::Units| Units {
        start: units.start,
        end: units.end,
    };
    match slash {
        predecessor::Slash::Comment => Slash::Comment,
        predecessor::Slash::Division { end } => Slash::Division { end },
        predecessor::Slash::Literal(literal) => Slash::Literal(Literal {
            body: units(literal.body),
            flags: units(literal.flags),
            end: literal.end,
        }),
    }
}

fn translate_event(event: predecessor::Event) -> Event {
    match event {
        predecessor::Event::Lex => Event::Lex,
        predecessor::Event::Flag => Event::Flag,
        predecessor::Event::Decode => Event::Decode,
        predecessor::Event::Consume => Event::Consume,
        predecessor::Event::CompareDigit => Event::CompareDigit,
        predecessor::Event::CheckReference => Event::CheckReference,
        predecessor::Event::Emit => Event::Emit,
        predecessor::Event::Project => Event::Project,
    }
}

// check: REFPROP-GOAL-1, REFPROP-LEX-1, REFPROP-FLAGS-1, REFPROP-REFERENCE-1, REFPROP-CONTROL-1, REFPROP-NORMAL-1, REFPROP-WORK-1
#[test]
fn predecessor_equivalence_and_changed_classifications() -> Result<(), &'static str> {
    for flags in ["", "u"] {
        for source in [
            "abc",
            "a|b|c",
            r"a\|",
            "[ab]c",
            "a{12,19}",
            "a{65536}",
            "(?i:a)",
            "(?<=a)",
            r"(?=(a))\2",
            "(?=a)*",
            r"\9(?<=x)(?<",
        ] {
            differential(source, flags, 0, None)?;
        }
        for (body, cost, feature) in [
            (r"\1(a)", 12, Feature::Backreference),
            ("(?=a)", 10, Feature::Lookaround),
            (r"\1(?<=(a))", 22, Feature::Backreference),
            ("(?=(a{65536}))(?<=b)", 40, Feature::Lookaround),
        ] {
            differential(body, flags, cost + flags.len(), Some(feature))?;
        }
    }
    for source in [
        "",
        "A",
        "//",
        "/*",
        "/=x/g",
        r"/[\/\]]/gu",
        "/[a[b]/v",
        "/x/π9$",
        r"/x/\u0067",
        "/x/𐐀",
        "/x/;",
    ] {
        for (old_goal, new_goal) in [
            (predecessor::Goal::Div, Goal::Div),
            (predecessor::Goal::RegExp, Goal::RegExp),
        ] {
            for fuel in 0..=13 {
                let mut old_trace = [predecessor::Event::Flag; 6];
                let mut new_trace = [Event::Flag; 6];
                let mut old_meter = predecessor::Meter::new(fuel, Some(&mut old_trace));
                let mut new_meter = Meter::new(fuel, Some(&mut new_trace));
                let old = predecessor::scan_slash(&utf16(source), old_goal, &Ids, &mut old_meter);
                let new = scan_slash(&utf16(source), new_goal, &Ids, &mut new_meter);
                check(old_meter.spent() == new_meter.spent())?;
                check(old_trace.map(translate_event) == new_trace)?;
                check(old.map(translate_slash).map_err(translate_error) == new)?;
            }
        }
    }
    Ok(())
}

struct Canonical;

impl matcher::Canonicalize16 for Canonical {
    fn canonicalize(&self, _: Mode, ch: u32) -> u32 {
        ch
    }
    fn variants(&self, _: Mode, ch: u32, out: &mut [u32; 4]) -> usize {
        out[0] = ch;
        1
    }
}

// check: REFPROP-PROJECT-1, REFPROP-NORMAL-1, REFPROP-WORK-1
#[test]
fn projection_and_left_association_through_matcher() -> Result<(), &'static str> {
    use matcher::Event as M;
    let mut meter = Meter::new(100, None);
    let class_admitted =
        admit(&utf16("[ab]c"), &[], &Ids, &mut meter).map_err(|_| "class admission failed")?;
    for total in 0..=14 {
        let mut projection_trace = [Event::Lex; 4];
        let mut projection_meter = Meter::new(total, Some(&mut projection_trace));
        let terms = class_admitted.terms(&mut projection_meter);
        if total < 3 {
            check(terms == Err(Error::Resource(Resource::Fuel)))?;
        } else {
            let terms = terms.map_err(|_| "class projection failed")?;
            check(
                terms
                    == [
                        Term::Seq,
                        class(false, &[singleton('a'), singleton('b')]),
                        literal('c'),
                    ],
            )?;
            let mut trace = [M::Start; 11];
            let mut meter = matcher::Meter::new(total - 3, Some(&mut trace));
            let program = matcher::compile(&terms, class_admitted.options(), &mut meter);
            let expected = [
                M::ValidateTerm,
                M::ValidateTerm,
                M::ValidateMember,
                M::ValidateMember,
                M::ValidateTerm,
                M::BuildTerm,
                M::BuildTerm,
                M::BuildMember,
                M::BuildMember,
                M::BuildTerm,
            ];
            let spent = (total as usize - 3).min(expected.len());
            check(meter.spent() == spent as u64)?;
            check(trace[..spent] == expected[..spent])?;
            check(trace[spent..].iter().all(|event| *event == M::Start))?;
            check(if total < 13 {
                matches!(
                    program,
                    Err(matcher::Error::Resource(matcher::Resource::Fuel))
                )
            } else {
                program.is_ok()
            })?;
        }
        let spent = total.min(3) as usize;
        check(projection_meter.spent() == spent as u64)?;
        check(
            projection_trace[..spent]
                .iter()
                .all(|event| *event == Event::Project),
        )?;
        check(
            projection_trace[spent..]
                .iter()
                .all(|event| *event == Event::Lex),
        )?;
    }
    for (body, input, join, expected, matched) in [
        (
            "abc",
            b'x',
            Term::Seq,
            &[M::Start, M::Visit, M::Visit, M::Visit, M::Read, M::Compare][..],
            None,
        ),
        (
            "a|b|c",
            b'a',
            Term::Alt,
            &[
                M::Start,
                M::Visit,
                M::Fork,
                M::Visit,
                M::Fork,
                M::Visit,
                M::Read,
                M::Compare,
                M::Accept,
            ][..],
            Some(Span { start: 0, end: 1 }),
        ),
    ] {
        let mut meter = Meter::new(100, None);
        let admitted =
            admit(&utf16(body), &[], &Ids, &mut meter).map_err(|_| "sequence admission failed")?;
        let terms = admitted
            .terms(&mut meter)
            .map_err(|_| "sequence projection failed")?;
        check(terms == [join, join, literal('a'), literal('b'), literal('c')])?;
        let mut meter = matcher::Meter::new(100, None);
        let program = matcher::compile(&terms, admitted.options(), &mut meter)
            .map_err(|_| "sequence compilation failed")?;
        let input = matcher::prepare(&[input.into()], Mode::Unit, &mut meter)
            .map_err(|_| "matcher preparation failed")?;
        for fuel in 0..=expected.len() + 1 {
            let mut trace = vec![M::BuildTerm; expected.len() + 1];
            let mut meter = matcher::Meter::new(fuel as u64, Some(&mut trace));
            let actual = matcher::attempt(&program, &input, 0, &Canonical, &mut meter);
            let spent = fuel.min(expected.len());
            check(meter.spent() == spent as u64)?;
            check(trace[..spent] == expected[..spent])?;
            check(trace[spent..].iter().all(|event| *event == M::BuildTerm))?;
            if fuel < expected.len() {
                check(matches!(
                    actual,
                    Err(matcher::Error::Resource(matcher::Resource::Fuel))
                ))?;
            } else {
                check(
                    actual
                        .map_err(|_| "sequence match failed")?
                        .as_ref()
                        .map(matcher::Matched::span)
                        == matched,
                )?;
            }
        }
    }
    Ok(())
}

// check: REFPROP-LEX-1, REFPROP-FLAGS-1, REFPROP-REFERENCE-1, REFPROP-PROJECT-1, REFPROP-WORK-1
#[test]
fn cumulative_source_projection_compile_and_execution() -> Result<(), &'static str> {
    use matcher::Event as M;
    let source = utf16(r"/(?=(a))\1/dgu;");
    let mut expected = vec![Event::Lex; 14];
    expected.extend(events("dgu", 9, 9, "KDEEEEE"));
    expected.extend([Event::Project; 5]);
    check(expected.len() == 47)?;
    for fuel in 0..=49 {
        let mut trace = [Event::Project; 50];
        let mut meter = Meter::new(fuel, Some(&mut trace));
        let mut drive = || -> Result<(), Error> {
            let token = scan_slash(&source, Goal::RegExp, &Ids, &mut meter)?;
            if Ok(token) != extent(10, 14) {
                return Err(Error::Boundary);
            }
            let Slash::Literal(literal_token) = token else {
                return Err(Error::Boundary);
            };
            let units = |range: Units| &source[range.start as usize..range.end as usize];
            let admitted = admit(
                units(literal_token.body),
                units(literal_token.flags),
                &Ids,
                &mut meter,
            )?;
            let terms = admitted.terms(&mut meter)?;
            if admitted.flags() != 0x23
                || admitted.options().mode != Mode::Unicode
                || admitted.capture_count() != 1
                || terms != [Term::Seq, look(false), Term::Capture, literal('a'), back(0)]
            {
                return Err(Error::Pattern);
            }
            for balance in 47..=59 {
                let mut trace = [M::Start; 12];
                let mut meter = matcher::Meter::new(balance - 47, Some(&mut trace));
                let program = matcher::compile(&terms, admitted.options(), &mut meter);
                let schedule = [
                    M::ValidateTerm,
                    M::ValidateTerm,
                    M::ValidateTerm,
                    M::ValidateTerm,
                    M::ValidateTerm,
                    M::ValidateReference,
                    M::BuildTerm,
                    M::BuildTerm,
                    M::BuildTerm,
                    M::BuildTerm,
                    M::BuildTerm,
                ];
                let spent = ((balance - 47) as usize).min(schedule.len());
                if meter.spent() != spent as u64
                    || trace[..spent] != schedule[..spent]
                    || !trace[spent..].iter().all(|event| *event == M::Start)
                {
                    return Err(Error::Pattern);
                }
                if balance < 58 {
                    if !matches!(
                        program,
                        Err(matcher::Error::Resource(matcher::Resource::Fuel))
                    ) {
                        return Err(Error::Pattern);
                    }
                    continue;
                }
                let program = program.map_err(|_| Error::Pattern)?;
                let mut meter = matcher::Meter::new(100, None);
                let input = matcher::prepare(&[97], Mode::Unicode, &mut meter)
                    .map_err(|_| Error::Pattern)?;
                let outcome = matcher::attempt(&program, &input, 0, &Canonical, &mut meter)
                    .map_err(|_| Error::Pattern)?
                    .ok_or(Error::Pattern)?;
                let span = Span { start: 0, end: 1 };
                if outcome.span() != span || outcome.captures() != [Some(span)] {
                    return Err(Error::Pattern);
                }
            }
            Ok(())
        };
        check(
            drive()
                == if fuel < 47 {
                    Err(Error::Resource(Resource::Fuel))
                } else {
                    Ok(())
                },
        )?;
        let spent = fuel.min(47) as usize;
        check(meter.spent() == spent as u64)?;
        check(trace[..spent] == expected[..spent])?;
        check(trace[spent..].iter().all(|event| *event == Event::Project))?;
    }
    Ok(())
}

fn append_left(terms: &mut Vec<Term<'static>>, join: Term<'static>, chunks: &[Vec<Term<'static>>]) {
    terms.extend(std::iter::repeat_n(join, chunks.len().saturating_sub(1)));
    for chunk in chunks {
        terms.extend_from_slice(chunk);
    }
}

fn draw(state: &mut u32, range: usize) -> usize {
    *state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    ((*state >> 12) as usize) % range
}

// check: REFPROP-PATTERN-1, REFPROP-REFERENCE-1, REFPROP-CONTROL-1, REFPROP-NORMAL-1, REFPROP-DECIMAL-1, REFPROP-WORK-1
#[test]
fn generated_grammar_trees_and_reference_order() -> Result<(), &'static str> {
    let mut state = 0x23ec_9725;
    for _ in 0..128 {
        let mut branches = Vec::new();
        let mut body = String::new();
        let n_alternatives = 1 + draw(&mut state, 5);
        let mut captures = 0;
        for branch in 0..n_alternatives {
            if branch != 0 {
                body.push('|');
            }
            let n_terms = draw(&mut state, 6);
            let mut chunks = Vec::new();
            for _ in 0..n_terms {
                let ch = char::from(b'a' + draw(&mut state, 26) as u8);
                let tag = literal(ch);
                let (source, terms) = match draw(&mut state, 5) {
                    0 => (ch.to_string(), vec![tag]),
                    1 => (format!("({ch})"), {
                        captures += 1;
                        vec![Term::Capture, tag]
                    }),
                    2 => (format!("(?!{ch})"), vec![look(true), tag]),
                    3 => (format!("(?={ch})"), vec![look(false), tag]),
                    _ => (
                        format!("{ch}{{0001,002}}?"),
                        vec![repeat(1, Some(2), true), tag],
                    ),
                };
                body.push_str(&source);
                chunks.push(terms);
            }
            let mut terms = Vec::new();
            if chunks.is_empty() {
                terms.push(Term::Empty);
            } else {
                append_left(&mut terms, Term::Seq, &chunks);
            }
            branches.push(terms);
        }
        let mut terms = Vec::new();
        append_left(&mut terms, Term::Alt, &branches);
        let flags = if draw(&mut state, 2) == 0 { "" } else { "u" };
        plain(&body, flags, Ok(&terms))?;
        if captures > 0 {
            let slot = draw(&mut state, captures);
            let forward = format!(r"\{}(?:{body})", slot + 1);
            let mut reference = vec![Term::Seq, back(slot as u32)];
            reference.extend_from_slice(&terms);
            plain(&forward, flags, Ok(&reference))?;
        }
        plain(
            &format!(r"\{}(?:{body})", captures + 1),
            flags,
            Err(Error::Pattern),
        )?;
        plain(
            &format!(r"\{}(?:{body})(?<", captures + 1),
            flags,
            Err(Error::Unchecked(Unchecked::NamedCapture)),
        )?;
        plain(
            &format!(r"\{}(?:{body})]", captures + 1),
            flags,
            Err(Error::Pattern),
        )?;
    }
    Ok(())
}

// check: REFPROP-DECIMAL-1, REFPROP-WORK-1, REFPROP-ESCAPE-1, REFPROP-REFERENCE-1, REFPROP-NORMAL-1
#[test]
fn comparison_actions_and_maximal_radix_runs() -> Result<(), &'static str> {
    let a = literal('a');
    for (body, comparisons, outcome) in [
        (
            "a{000019,00120}",
            "",
            Ok(&[repeat(19, Some(120), false), a][..]),
        ),
        (
            "a{000019,00019}",
            "DD",
            Ok(&[repeat(19, Some(19), false), a][..]),
        ),
        (
            "a{0000000,00000}",
            "",
            Ok(&[repeat(0, Some(0), false), a][..]),
        ),
        ("a{000020,00019}", "D", Err(Error::Pattern)),
        (
            "a{999999999999999999990,999999999999999999991}",
            "DDDDDDDDDDDDDDDDDDDDD",
            Err(Error::Deferred(Feature::RepeatBound)),
        ),
        (
            "a{999999999999999999991,999999999999999999990}",
            "DDDDDDDDDDDDDDDDDDDDD",
            Err(Error::Pattern),
        ),
        ("a{19,1}", "", Err(Error::Pattern)),
    ] {
        let mut tail = comparisons.to_owned();
        if outcome.is_ok() {
            tail.push_str("EE");
        }
        all_cuts(
            &utf16(body),
            "",
            body.len(),
            body.len(),
            &tail,
            body.len() * 2 + tail.len(),
            outcome,
        )?;
    }
    for (body, digits_consumed) in [
        (r"\u{}", 0),
        (r"\u{11000000}", 8),
        (r"\u{012345678abcdef}", 15),
    ] {
        all_cuts(
            &utf16(body),
            "u",
            body.len(),
            3 + digits_consumed,
            "",
            4 + body.len() + digits_consumed,
            Err(Error::Pattern),
        )?;
    }
    all_cuts(
        &utf16(r"\u{000010FFFF}"),
        "u",
        14,
        14,
        "E",
        30,
        Ok(&[Term::Literal(0x10ffff)]),
    )?;
    let check_reference = r"\1\20(a)";
    all_cuts(
        &utf16(check_reference),
        "",
        8,
        8,
        "KDK",
        19,
        Err(Error::Pattern),
    )?;
    let check_reference = r"\20\1(a)";
    all_cuts(
        &utf16(check_reference),
        "",
        8,
        8,
        "K",
        17,
        Err(Error::Pattern),
    )?;
    Ok(())
}

// check: REFPROP-TOKEN-1, REFPROP-ALIAS-WORK-1, REFPROP-OPERAND-1
#[test]
fn property_alias_resolution_exact_cuts() -> Result<(), &'static str> {
    use pigiron_regexp_property_data::resolve_lone;
    let members = [Member::Property {
        property: resolve_lone(&utf16("Letter")).unwrap(),
        negate: false,
    }];
    all_cuts(
        &utf16(r"\p{L}"),
        "u",
        5,
        5,
        "REE",
        14,
        Ok(&[class(false, &members)]),
    )?;
    for (body, consume, tail) in [
        (r"\p{X}", 5, "R"),
        (r"\p{a0}", 6, "R"),
        (r"\p{L-}", 4, ""),
        (r"\p{}", 3, ""),
        (r"\p{1=L}", 4, ""),
        (r"\p{gc=}", 6, ""),
        (r"\p{gc=L=L}", 7, ""),
        (r"\p{L#}", 4, ""),
        (r"\p{L", 4, ""),
        (r"\p{letter}", 10, "R"),
        (r"\p{sc=Bad0}", 11, "R"),
        (r"\p{ASCII=Yes}", 13, "R"),
    ] {
        all_cuts(
            &utf16(body),
            "u",
            body.len(),
            consume,
            tail,
            1 + body.len() + consume + tail.len(),
            Err(Error::Pattern),
        )?;
    }
    plain(r"\p{L}", "", Err(Error::Pattern))?;
    plain(r"\p{L}", "v", Err(Error::Unchecked(Unchecked::UnicodeSets)))?;
    plain(r"\p{L}", "uu", Err(Error::Flags))?;
    Ok(())
}

// check: REFPROP-OPERAND-1, REFPROP-TOKEN-1, REFPROP-ALIAS-WORK-1
#[test]
fn property_operand_aliases_and_source_order() -> Result<(), &'static str> {
    use pigiron_regexp_property_data::{resolve_lone, resolve_pair};
    let prop = |property, negate| Member::Property { property, negate };
    let ll = resolve_lone(&utf16("Ll")).unwrap();
    plain(r"\P{gc=Ll}", "iu", Ok(&[class(false, &[prop(ll, true)])]))?;
    plain(
        r"[^a\P{Lowercase_Letter}0]",
        "iu",
        Ok(&[class(
            true,
            &[singleton('a'), prop(ll, true), singleton('0')],
        )]),
    )?;
    let white = resolve_lone(&utf16("White_Space")).unwrap();
    plain(
        r"\p{space}",
        "u",
        Ok(&[class(false, &[prop(white, false)])]),
    )?;
    for (name, alias) in [("Script", "sc"), ("Script_Extensions", "scx")] {
        let dsrt = resolve_pair(&utf16(name), &utf16("Deseret")).unwrap();
        plain(
            &format!("😀\\p{{{alias}=Dsrt}}"),
            "iu",
            Ok(&[
                Term::Seq,
                Term::Literal(0x1f600),
                class(false, &[prop(dsrt, false)]),
            ]),
        )?;
    }
    let hrkt = resolve_pair(&utf16("sc"), &utf16("Hrkt")).unwrap();
    for body in [r"[\p{sc=Hrkt}-]", r"[\p{sc=Hrkt}\-]"] {
        plain(
            body,
            "u",
            Ok(&[class(false, &[prop(hrkt, false), singleton('-')])]),
        )?;
    }
    for body in [r"[a-\p{Any}]", r"[\P{Any}-a]"] {
        plain(body, "u", Err(Error::Pattern))?;
    }
    for count in [1024, 1025] {
        let body = format!("[{}]", r"\p{Ll}".repeat(count));
        let members = vec![prop(ll, false); count];
        if count == 1024 {
            plain(&body, "u", Ok(&[class(false, &members)]))?
        } else {
            plain(&body, "u", Err(Error::Resource(Resource::Program)))?
        }
    }
    Ok(())
}
