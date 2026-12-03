#![forbid(unsafe_code)]

use pigiron_regexp_frontend::{
    admit, scan_slash, Admitted, Error, Event, Goal, IdentifierContinue16, Literal, Meter,
    Resource, Slash, Unchecked, Units,
};
use pigiron_regexp_matcher::{
    self as matcher, Canonicalize16, Feature, Member, Mode, Options, Set, Term,
};

use Event::{CheckReference, CompareDigit, Consume, Decode, Emit, Flag, Lex, Project};
use Term::{Alt, Begin, Capture, Class, Dot, Empty, End, Repeat, Seq, WordBoundary};

const ASSERTION: &str = "specgraph assertion";
const FUEL: Error = Error::Resource(Resource::Fuel);

struct Ids;

impl IdentifierContinue16 for Ids {
    // The non-ASCII entries are the pinned Unicode 16 values exercised here.
    fn id_continue(&self, cp: u32) -> bool {
        matches!(
            cp,
            0x30..=0x39 | 0x41..=0x5a | 0x5f | 0x61..=0x7a | 0x301 | 0x37a | 0x3c0 | 0x10400
        )
    }
}

fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn l(ch: char) -> Term<'static> {
    Term::Literal(u32::from(ch))
}

fn range(first: char, last: char) -> Member {
    Member::Range(u32::from(first), u32::from(last))
}

fn verdict(ok: bool) -> Result<(), &'static str> {
    if ok {
        Ok(())
    } else {
        Err(ASSERTION)
    }
}

fn literal(body_end: u32, flag_end: u32) -> Slash {
    Slash::Literal(Literal {
        body: Units {
            start: 1,
            end: body_end,
        },
        flags: Units {
            start: body_end + 1,
            end: flag_end,
        },
        end: flag_end,
    })
}

fn check_prefix<T: PartialEq>(
    expected: &[Event],
    outcome: Result<T, Error>,
    action: impl Fn(&mut Meter<'_>) -> Result<T, Error>,
) -> Result<(), &'static str> {
    let total = expected.len();
    let untouched = if expected.contains(&Project) {
        Flag
    } else {
        Project
    };
    for fuel in 0..=total + 1 {
        let mut trace = vec![untouched; total + 1];
        let spent = fuel.min(total);
        {
            let mut meter = Meter::new(fuel as u64, Some(&mut trace));
            verdict(meter.spent() == 0 && meter.remaining() == fuel as u64)?;
            let actual = action(&mut meter);
            if fuel < total {
                verdict(actual == Err(FUEL))?;
            } else {
                verdict(actual == outcome)?;
            }
            verdict(meter.spent() == spent as u64 && meter.remaining() == (fuel - spent) as u64)?;
        }
        verdict(trace[..spent] == expected[..spent])?;
        verdict(trace[spent..].iter().all(|&event| event == untouched))?;
    }
    Ok(())
}

fn pattern_trace(flags: usize, decoded: usize, consumed: usize, tail: &[Event]) -> Vec<Event> {
    let mut trace = vec![Flag; flags];
    trace.extend(vec![Decode; decoded]);
    trace.extend(vec![Consume; consumed]);
    trace.extend_from_slice(tail);
    trace
}

fn admission(
    body: &str,
    flags: &str,
    trace: &[Event],
    outcome: Result<(), Error>,
) -> Result<(), &'static str> {
    let (body, flags) = (units(body), units(flags));
    check_prefix(trace, outcome, |meter| {
        admit(&body, &flags, &Ids, meter).map(|_| ())
    })
}

fn admitted(body: &[u16], flags: &[u16]) -> Result<Admitted, &'static str> {
    admit(body, flags, &Ids, &mut Meter::new(u64::MAX, None))
        .map_err(|_| "unexpected helper admission failure")
}

fn terms(body: &[u16], flags: &str, expected: &[Term<'_>]) -> Result<(), &'static str> {
    // Force semantic mismatches to the graph assertion marker.
    let Ok(artifact) = admit(body, &units(flags), &Ids, &mut Meter::new(u64::MAX, None)) else {
        return Err(ASSERTION);
    };
    let actual = artifact.terms(&mut Meter::new(u64::MAX, None));
    verdict(actual.as_deref() == Ok(expected))
}

// check: REFRONT-GOAL-1, REFRONT-LEX-1, REFRONT-WORK-1
#[test]
fn slash_goals_and_exact_prefixes() -> Result<(), &'static str> {
    for goal in [Goal::Div, Goal::RegExp] {
        for (text, expected) in [
            ("", Err(Error::Boundary)),
            ("x/", Err(Error::Boundary)),
            ("//x", Ok(Slash::Comment)),
            ("/*x", Ok(Slash::Comment)),
        ] {
            check_prefix(&[], expected, |meter| {
                scan_slash(&units(text), goal, &Ids, meter)
            })?;
        }
    }
    for (text, goal, lexes, expected) in [
        ("/=x/g", Goal::Div, 2, Ok(Slash::Division { end: 2 })),
        ("/x/g", Goal::Div, 1, Ok(Slash::Division { end: 1 })),
        ("/=x/g", Goal::RegExp, 5, Ok(literal(3, 5))),
        ("/a/;", Goal::RegExp, 3, Ok(literal(2, 3))),
        (r"/[\/\]]/gu", Goal::RegExp, 10, Ok(literal(7, 10))),
        ("/[a[b]/v", Goal::RegExp, 8, Ok(literal(6, 8))),
        ("/x/π9$́;", Goal::RegExp, 7, Ok(literal(2, 7))),
        (r"/x/\u0067", Goal::RegExp, 3, Ok(literal(2, 3))),
        ("/x/𐐀", Goal::RegExp, 4, Ok(literal(2, 5))),
        ("/x/\u{37a}", Goal::RegExp, 4, Ok(literal(2, 4))),
        ("/x/😀", Goal::RegExp, 3, Ok(literal(2, 3))),
        ("/😀/", Goal::RegExp, 3, Ok(literal(3, 4))),
        (r"/\😀/", Goal::RegExp, 4, Ok(literal(4, 5))),
        (r"/\*/", Goal::RegExp, 4, Ok(literal(3, 4))),
        ("/", Goal::RegExp, 1, Err(Error::Lexical)),
        ("/[a/", Goal::RegExp, 4, Err(Error::Lexical)),
        ("/a\\", Goal::RegExp, 3, Err(Error::Lexical)),
    ] {
        let source = units(text);
        check_prefix(&vec![Lex; lexes], expected, |meter| {
            scan_slash(&source, goal, &Ids, meter)
        })?;
    }
    check_prefix(&[Lex; 3], Ok(literal(2, 3)), |meter| {
        scan_slash(&[0x2f, 0xd800, 0x2f, 0xdc00], Goal::RegExp, &Ids, meter)
    })?;
    for newline in ['\n', '\r', '\u{2028}', '\u{2029}'] {
        for (before, lexes) in [("/", 1), ("/[", 2), ("/\\", 2), ("/[\\", 3)] {
            let source = units(&format!("{before}{newline}]/"));
            check_prefix(&vec![Lex; lexes], Err(Error::Lexical), |meter| {
                scan_slash(&source, Goal::RegExp, &Ids, meter)
            })?;
        }
    }
    Ok(())
}

// check: REFRONT-FLAGS-1, REFRONT-UNCHECKED-1, REFRONT-WORK-1
#[test]
fn flag_order_and_unchecked_precedence() -> Result<(), &'static str> {
    for (flags, count, err) in [
        ("uv", 2, Error::Flags),
        ("vu", 2, Error::Flags),
        ("vv", 2, Error::Flags),
        ("vX", 2, Error::Flags),
        ("dgga", 3, Error::Flags),
        ("\\g", 1, Error::Flags),
        ("π", 1, Error::Flags),
        ("𐐀", 1, Error::Flags),
        ("v", 1, Error::Unchecked(Unchecked::UnicodeSets)),
        ("yvid", 4, Error::Unchecked(Unchecked::UnicodeSets)),
    ] {
        admission("[", flags, &vec![Flag; count], Err(err))?;
    }
    for (flags, bits, mode, i, m, s) in [
        ("", 0, Mode::Unit, false, false, false),
        ("ygd", 0x83, Mode::Unit, false, false, false),
        ("i", 0x04, Mode::Unit, true, false, false),
        ("m", 0x08, Mode::Unit, false, true, false),
        ("s", 0x10, Mode::Unit, false, false, true),
        ("yusmigd", 0xbf, Mode::Unicode, true, true, true),
    ] {
        admission(
            "a",
            flags,
            &pattern_trace(flags.len(), 1, 1, &[Emit]),
            Ok(()),
        )?;
        let result = admitted(&units("a"), &units(flags))?;
        verdict(result.flags() == bits && result.options() == Options { mode, i, m, s })?;
    }
    Ok(())
}

// check: REFRONT-PATTERN-1, REFRONT-NORMAL-1, REFRONT-WORK-1
#[test]
fn grammar_and_nested_prefix_normalization() -> Result<(), &'static str> {
    for (body, expected) in [
        ("", &[Empty][..]),
        ("a/b", &[Seq, Seq, l('a'), l('/'), l('b')]),
        ("a|", &[Alt, l('a'), Empty]),
        ("|a||", &[Alt, Alt, Alt, Empty, l('a'), Empty, Empty]),
        ("abc", &[Seq, Seq, l('a'), l('b'), l('c')]),
        ("a|b|c", &[Alt, Alt, l('a'), l('b'), l('c')]),
        ("a(?:bc)", &[Seq, l('a'), Seq, l('b'), l('c')]),
        ("a|(?:b|c)", &[Alt, l('a'), Alt, l('b'), l('c')]),
        ("(?:)", &[Empty]),
        ("((a)|())", &[Capture, Alt, Capture, l('a'), Capture, Empty]),
        (
            r"^\.\b\B.$",
            &[
                Seq,
                Seq,
                Seq,
                Seq,
                Seq,
                Begin,
                l('.'),
                WordBoundary { negate: false },
                WordBoundary { negate: true },
                Dot,
                End,
            ],
        ),
        (
            "\r\n\u{2028}\u{2029}\0",
            &[
                Seq,
                Seq,
                Seq,
                Seq,
                l('\r'),
                l('\n'),
                l('\u{2028}'),
                l('\u{2029}'),
                l('\0'),
            ],
        ),
        (
            "(a)*?",
            &[
                Repeat {
                    min: 0,
                    max: None,
                    lazy: true,
                },
                Capture,
                l('a'),
            ],
        ),
        (
            "a+",
            &[
                Repeat {
                    min: 1,
                    max: None,
                    lazy: false,
                },
                l('a'),
            ],
        ),
        (
            "a??",
            &[
                Repeat {
                    min: 0,
                    max: Some(1),
                    lazy: true,
                },
                l('a'),
            ],
        ),
        (
            "a{0000,000}",
            &[
                Repeat {
                    min: 0,
                    max: Some(0),
                    lazy: false,
                },
                l('a'),
            ],
        ),
        (
            "a{65535,}",
            &[
                Repeat {
                    min: 65535,
                    max: None,
                    lazy: false,
                },
                l('a'),
            ],
        ),
    ] {
        for flags in ["", "u"] {
            terms(&units(body), flags, expected)?;
        }
    }
    let captured = admitted(&units("((a)|())"), &[])?;
    verdict(captured.capture_count() == 3)?;
    for (body, consumed) in [
        ("^*", 1),
        (r"\b+", 2),
        ("a)", 1),
        ("]", 0),
        ("}", 0),
        ("{1}", 0),
        ("*a", 0),
        ("a**", 2),
        ("a???", 3),
        ("a{1}+", 4),
        ("a{,1}", 2),
        ("a{1x}", 3),
        ("a{2,1}?", 6),
        ("(", 1),
        ("(?X)", 2),
        ("[a", 2),
    ] {
        let tail: &[Event] = if body == "a{2,1}?" {
            &[CompareDigit]
        } else {
            &[]
        };
        admission(
            body,
            "",
            &pattern_trace(0, body.len(), consumed, tail),
            Err(Error::Pattern),
        )?;
    }
    Ok(())
}

// check: REFRONT-ESCAPE-1, REFRONT-PATTERN-1, REFRONT-WORK-1
#[test]
fn escapes_and_raw_utf16_modes() -> Result<(), &'static str> {
    for (body, ch) in [
        (r"\f", '\x0c'),
        (r"\n", '\n'),
        (r"\r", '\r'),
        (r"\t", '\t'),
        (r"\v", '\x0b'),
        (r"\cZ", '\x1a'),
        (r"\ca", '\x01'),
        (r"\0", '\0'),
        (r"\xAf", '\u{af}'),
        (r"\u0041", 'A'),
        (r"\/", '/'),
        (r"\\", '\\'),
    ] {
        for flags in ["", "u"] {
            terms(&units(body), flags, &[l(ch)])?;
        }
    }
    for (body, consumed) in [
        (r"\01", 2),
        (r"\xG0", 2),
        (r"\x1", 3),
        (r"\u12Z4", 4),
        (r"\c0", 2),
        (r"\q", 1),
        (r"\_", 1),
        ("\\π", 1),
        ("\\\u{37a}", 1),
        ("\\\u{301}", 1),
        ("\\", 1),
    ] {
        for flags in ["", "u"] {
            admission(
                body,
                flags,
                &pattern_trace(flags.len(), body.chars().count(), consumed, &[]),
                Err(Error::Pattern),
            )?;
        }
    }
    terms(&units(r"\-"), "", &[l('-')])?;
    terms(&units(r"\$"), "", &[l('$')])?;
    terms(&units(r"\!"), "", &[l('!')])?;
    terms(&units("\\\u{2028}"), "", &[l('\u{2028}')])?;
    admission(
        r"\-",
        "u",
        &pattern_trace(1, 2, 1, &[]),
        Err(Error::Pattern),
    )?;
    admission(
        r"\!",
        "u",
        &pattern_trace(1, 2, 1, &[]),
        Err(Error::Pattern),
    )?;
    admission(
        r"\u{41}",
        "",
        &pattern_trace(0, 6, 2, &[]),
        Err(Error::Pattern),
    )?;
    for (body, consumed) in [(r"\u{}", 3), (r"\u{1_0}", 4)] {
        admission(
            body,
            "u",
            &pattern_trace(1, body.len(), consumed, &[]),
            Err(Error::Pattern),
        )?;
    }
    terms(&units(r"\u{0000010FFFF}"), "u", &[Term::Literal(0x10ffff)])?;
    terms(&units(r"\u{D800}"), "u", &[Term::Literal(0xd800)])?;
    let separate = [Seq, Term::Literal(0xd83d), Term::Literal(0xde00)];
    let joined = [Term::Literal(0x1f600)];
    terms(&[0xd83d, 0xde00], "", &separate)?;
    terms(&[0xd83d, 0xde00], "u", &joined)?;
    admission("😀", "", &pattern_trace(0, 2, 2, &[Emit; 3]), Ok(()))?;
    admission("😀", "u", &pattern_trace(1, 1, 1, &[Emit]), Ok(()))?;
    terms(&units(r"\uD83D\uDE00"), "", &separate)?;
    terms(&units(r"\uD83D\uDE00"), "u", &joined)?;
    admission(
        r"\uD83D\uDE00",
        "u",
        &pattern_trace(1, 12, 12, &[Emit]),
        Ok(()),
    )?;
    admission(
        r"\uD83D\uDE0Z",
        "u",
        &pattern_trace(1, 12, 11, &[]),
        Err(Error::Pattern),
    )?;
    terms(&units(r"\u{D83D}\uDE00"), "u", &separate)?;
    let mut mixed = vec![0xd83d];
    mixed.extend(units(r"\uDE00"));
    terms(&mixed, "u", &separate)?;
    let mut mixed = units(r"\uD83D");
    mixed.push(0xde00);
    terms(&mixed, "u", &separate)?;
    Ok(())
}

// check: REFRONT-ESCAPE-1, REFRONT-DECIMAL-1, REFRONT-WORK-1
#[test]
fn brace_escape_checks_code_point_before_closer() -> Result<(), &'static str> {
    // At 19 fuel the last hex digit is untouched. At 20 the checked value
    // is invalid and the closing brace is untouched.
    let trace = pattern_trace(1, 10, 9, &[]);
    for body in [r"\u{110000}", r"\u{110001}"] {
        admission(body, "u", &trace, Err(Error::Pattern))?;
    }
    admission(
        r"\u{110000000}",
        "u",
        &pattern_trace(1, 13, 12, &[]),
        Err(Error::Pattern),
    )?;
    admission(
        r"\u{10FFFF}",
        "u",
        &pattern_trace(1, 10, 10, &[Emit]),
        Ok(()),
    )?;
    terms(&units(r"\u{10FFFF}"), "u", &[Term::Literal(0x10ffff)])
}

// check: REFRONT-CLASS-1, REFRONT-ESCAPE-1, REFRONT-NORMAL-1, REFRONT-WORK-1
#[test]
fn class_members_and_dash_continuations() -> Result<(), &'static str> {
    for (body, negate, members) in [
        ("[]", false, &[][..]),
        ("[^]", true, &[][..]),
        (
            "[a-b-c]",
            false,
            &[range('a', 'b'), range('-', '-'), range('c', 'c')],
        ),
        ("[--a]", false, &[range('-', 'a')]),
        ("[a-b--c]", false, &[range('a', 'b'), range('-', 'c')]),
        (
            "[ab-]",
            false,
            &[range('a', 'a'), range('b', 'b'), range('-', '-')],
        ),
        (r"[a\--b]", false, &[range('a', 'a'), range('-', 'b')]),
        (
            r"[^a\b[/aa]",
            true,
            &[
                range('a', 'a'),
                range('\x08', '\x08'),
                range('[', '['),
                range('/', '/'),
                range('a', 'a'),
                range('a', 'a'),
            ],
        ),
        (
            r"[\d\D\w\W\s\S]",
            false,
            &[
                Member::Set(Set::Digit),
                Member::NotSet(Set::Digit),
                Member::Set(Set::Word),
                Member::NotSet(Set::Word),
                Member::Set(Set::Space),
                Member::NotSet(Set::Space),
            ],
        ),
        (r"[\-]", false, &[range('-', '-')]),
    ] {
        for flags in ["", "u"] {
            terms(&units(body), flags, &[Class { negate, members }])?;
            admission(
                body,
                flags,
                &pattern_trace(
                    flags.len(),
                    body.len(),
                    body.len(),
                    &vec![Emit; 1 + members.len()],
                ),
                Ok(()),
            )?;
        }
    }
    terms(
        &units(r"\W"),
        "u",
        &[Class {
            negate: false,
            members: &[Member::NotSet(Set::Word)],
        }],
    )?;
    for (body, consumed) in [
        (r"[\B]", 2),
        (r"[\1]", 2),
        (r"[\k<x>]", 2),
        (r"[a-\d]", 5),
        (r"[\w-a]", 5),
        ("[z-a]", 4),
        ("[a--b]", 4),
        ("[a-Z]", 4),
    ] {
        for flags in ["i", "iu"] {
            admission(
                body,
                flags,
                &pattern_trace(flags.len(), body.len(), consumed, &[]),
                Err(Error::Pattern),
            )?;
        }
    }
    let source = [0x5b, 0xd83d, 0xde00, 0xd800, 0x5d];
    terms(
        &source,
        "u",
        &[Class {
            negate: false,
            members: &[
                Member::Range(0x1f600, 0x1f600),
                Member::Range(0xd800, 0xd800),
            ],
        }],
    )?;
    terms(
        &source,
        "",
        &[Class {
            negate: false,
            members: &[
                Member::Range(0xd83d, 0xd83d),
                Member::Range(0xde00, 0xde00),
                Member::Range(0xd800, 0xd800),
            ],
        }],
    )
}

// check: REFRONT-CONTROL-1, REFRONT-UNCHECKED-1, REFRONT-NORMAL-1, REFRONT-WORK-1
#[test]
fn syntax_validation_and_first_feature() -> Result<(), &'static str> {
    use Error::{Deferred, Pattern, Unchecked as Unknown};

    for (body, flags, consumed, tail, outcome) in [
        (
            r"\1(a)",
            "",
            5,
            &[CheckReference, CompareDigit][..],
            Deferred(Feature::Backreference),
        ),
        (r"\2(a)", "", 5, &[CheckReference, CompareDigit], Pattern),
        (r"\1", "", 2, &[CheckReference], Pattern),
        (
            r"\1\1(a)",
            "",
            7,
            &[CheckReference, CompareDigit, CheckReference, CompareDigit],
            Deferred(Feature::Backreference),
        ),
        (r"\2\1(a)", "", 7, &[CheckReference, CompareDigit], Pattern),
        (
            r"(?=(a))\1",
            "",
            9,
            &[CheckReference, CompareDigit],
            Deferred(Feature::Lookaround),
        ),
        (
            r"\1(?<!(a))",
            "u",
            10,
            &[CheckReference, CompareDigit],
            Deferred(Feature::Backreference),
        ),
        (
            r"(?<=(a))\1",
            "u",
            10,
            &[CheckReference, CompareDigit],
            Deferred(Feature::Lookaround),
        ),
        (
            r"\1(?i:(a))",
            "",
            10,
            &[CheckReference, CompareDigit],
            Deferred(Feature::Backreference),
        ),
        (
            r"(?i:(a))\1",
            "",
            10,
            &[CheckReference, CompareDigit],
            Deferred(Feature::Modifiers),
        ),
        (
            r"(?i:(a))\2",
            "",
            10,
            &[CheckReference, CompareDigit],
            Pattern,
        ),
        ("(?im-s:a)", "u", 9, &[], Deferred(Feature::Modifiers)),
        ("(?-i:)", "", 6, &[], Deferred(Feature::Modifiers)),
        ("(?i-:)", "", 6, &[], Deferred(Feature::Modifiers)),
        ("(?-:a)", "", 4, &[], Pattern),
        ("(?ii:a)", "", 5, &[], Pattern),
        ("(?i-mi:a)", "", 7, &[], Pattern),
        ("(?im-X:a)", "", 5, &[], Pattern),
        ("(?=a)*", "", 5, &[], Pattern),
        ("(?<!a)+", "u", 6, &[], Pattern),
        ("(?=a", "", 4, &[], Pattern),
        ("(?i:a", "", 5, &[], Pattern),
        ("(?=a)[z-a]", "", 9, &[], Pattern),
        ("a{65536})", "", 8, &[], Pattern),
        ("a{65536}(?!b)", "", 13, &[], Deferred(Feature::RepeatBound)),
        ("(?!b)a{65536}", "", 13, &[], Deferred(Feature::Lookaround)),
        ("(?<", "", 3, &[], Unknown(Unchecked::NamedCapture)),
        ("(?<x)[", "u", 3, &[], Unknown(Unchecked::NamedCapture)),
        ("(?=a)(?<", "", 8, &[], Unknown(Unchecked::NamedCapture)),
        (")(?<", "", 0, &[], Pattern),
        (r"\k<", "", 3, &[], Unknown(Unchecked::NamedReference)),
        (r"\k<", "u", 3, &[], Unknown(Unchecked::NamedReference)),
        (r"\kX", "", 2, &[], Pattern),
        (r"\k", "u", 2, &[], Pattern),
        (r"\p{", "u", 3, &[], Unknown(Unchecked::Property)),
        (r"[\P{", "u", 4, &[], Unknown(Unchecked::Property)),
        (r"\pX", "u", 2, &[], Pattern),
        (r"[\P]", "u", 3, &[], Pattern),
        (r"\P{L}", "", 1, &[], Pattern),
        (r"[\p{L}]", "", 2, &[], Pattern),
    ] {
        admission(
            body,
            flags,
            &pattern_trace(flags.len(), body.len(), consumed, tail),
            Err(outcome),
        )?;
    }
    terms(&units(r"\(\?<"), "u", &[Seq, Seq, l('('), l('?'), l('<')])?;
    terms(
        &units("[(?<]"),
        "u",
        &[Class {
            negate: false,
            members: &[range('(', '('), range('?', '?'), range('<', '<')],
        }],
    )
}

// check: REFRONT-DECIMAL-1, REFRONT-CONTROL-1, REFRONT-WORK-1
#[test]
fn decimal_order_and_thresholds() -> Result<(), &'static str> {
    use Error::{Deferred, Pattern};

    for (body, compared, emitted, outcome) in [
        ("a{12,19}", 2, 2, Ok(())),
        ("a{0,00}", 0, 2, Ok(())),
        ("a{009,0010}", 0, 2, Ok(())),
        ("a{20,03}", 0, 0, Err(Pattern)),
        ("a{65535,65536}", 5, 0, Err(Deferred(Feature::RepeatBound))),
        ("a{65536,65535}", 5, 0, Err(Pattern)),
        ("a{65535,}", 0, 2, Ok(())),
        ("a{000065535}", 0, 2, Ok(())),
        ("a{65536}", 0, 0, Err(Deferred(Feature::RepeatBound))),
        ("a{999999999999999999999,0001}", 0, 0, Err(Pattern)),
        (
            "a{100000000000000000002,100000000000000000001}",
            21,
            0,
            Err(Pattern),
        ),
        (
            "a{100000000000000000001,100000000000000000002}",
            21,
            0,
            Err(Deferred(Feature::RepeatBound)),
        ),
        (
            "a{100000000000000000000,200000000000000000000}",
            1,
            0,
            Err(Deferred(Feature::RepeatBound)),
        ),
    ] {
        let mut tail = vec![CompareDigit; compared];
        tail.extend(vec![Emit; emitted]);
        admission(
            body,
            "",
            &pattern_trace(0, body.len(), body.len(), &tail),
            outcome,
        )?;
    }
    let mut trace = pattern_trace(0, 9, 8, &[CompareDigit, CompareDigit]);
    trace.extend([Consume, Emit, Emit]);
    admission("a{12,19}?", "", &trace, Ok(()))?;
    terms(
        &units("a{000065535}"),
        "",
        &[
            Repeat {
                min: 65535,
                max: Some(65535),
                lazy: false,
            },
            l('a'),
        ],
    )?;

    let body = format!("a{{{}1}}", "0".repeat(4096));
    let mut meter = Meter::new((body.len() * 2 + 2) as u64, None);
    let result = admit(&units(&body), &[], &Ids, &mut meter);
    verdict(result.is_ok() && meter.remaining() == 0)?;
    let body = format!("a{{1{}2,1{}1}}", "0".repeat(4096), "0".repeat(4096));
    let expected = body.len() * 2 + 4098;
    for (budget, error) in [(expected - 1, FUEL), (expected, Pattern)] {
        let mut meter = Meter::new(budget as u64, None);
        let result = admit(&units(&body), &[], &Ids, &mut meter);
        verdict(result.err() == Some(error) && meter.remaining() == 0)?;
    }
    let body = r"\99999999999999999999999999999999999999(a)";
    admission(
        body,
        "",
        &pattern_trace(0, body.len(), body.len(), &[CheckReference]),
        Err(Pattern),
    )?;
    for (reference, expected) in [(10, Deferred(Feature::Backreference)), (12, Pattern)] {
        let body = format!("\\{reference}{}", "()".repeat(11));
        admission(
            &body,
            "",
            &pattern_trace(
                0,
                body.len(),
                body.len(),
                &[CheckReference, CompareDigit, CompareDigit],
            ),
            Err(expected),
        )?;
    }
    Ok(())
}

fn exact_admit(
    body: &[u16],
    spent: usize,
    error: Option<Error>,
    last: Event,
) -> Result<(), &'static str> {
    for (budget, outcome) in [(spent - 1, Some(FUEL)), (spent, error)] {
        let mut trace = vec![Flag; spent + 1];
        let mut meter = Meter::new(budget as u64, Some(&mut trace));
        let actual = admit(body, &[], &Ids, &mut meter);
        verdict(actual.err() == outcome && meter.spent() == budget as u64)?;
        verdict(trace[spent] == Flag)?;
        if budget == spent {
            verdict(trace[spent - 1] == last)?;
        } else {
            verdict(trace[spent - 1] == Flag)?;
        }
    }
    Ok(())
}

// check: REFRONT-FLAGS-1, REFRONT-LIMIT-1, REFRONT-GOAL-1, REFRONT-LEX-1, REFRONT-WORK-1
#[test]
fn source_depth_and_output_quotas() -> Result<(), &'static str> {
    const CAP: usize = 1_048_576;
    let source_error = Error::Resource(Resource::Source);
    let program_error = Error::Resource(Resource::Program);
    let mut input = vec![u16::from(b'a'); CAP + 1];
    for (body, flags) in [(&input[..], &[][..]), (&[][..], &input[..])] {
        let mut meter = Meter::new(0, None);
        verdict(admit(body, flags, &Ids, &mut meter).err() == Some(source_error))?;
        verdict(meter.spent() == 0)?;
    }
    let mut meter = Meter::new(0, None);
    verdict(admit(&input[..CAP], &[], &Ids, &mut meter).err() == Some(FUEL))?;
    verdict(admit(&[], &input[..CAP], &Ids, &mut meter).err() == Some(FUEL))?;
    input[0] = u16::from(b'/');
    input[CAP - 1] = u16::from(b'/');
    input[CAP] = u16::from(b';');
    let mut meter = Meter::new(CAP as u64, None);
    verdict(
        scan_slash(&input, Goal::RegExp, &Ids, &mut meter)
            == Ok(literal(CAP as u32 - 1, CAP as u32))
            && meter.remaining() == 0,
    )?;
    input[CAP] = u16::from(b'g');
    let mut meter = Meter::new(CAP as u64, None);
    verdict(
        scan_slash(&input, Goal::RegExp, &Ids, &mut meter) == Err(source_error)
            && meter.remaining() == 0,
    )?;
    input[CAP - 1] = 0xd801;
    input[CAP] = 0xdc00;
    let mut meter = Meter::new((CAP - 1) as u64, None);
    verdict(
        scan_slash(&input, Goal::RegExp, &Ids, &mut meter) == Err(source_error)
            && meter.remaining() == 0,
    )?;

    let nested = |depth, opener: &str| format!("{}{}", opener.repeat(depth), ")".repeat(depth));
    let body = nested(256, "(?:");
    exact_admit(&units(&body), body.len() * 2 + 1, None, Emit)?;
    for opener in ["(", "(?:", "(?=", "(?<!", "(?i:"] {
        let body = nested(257, opener);
        exact_admit(
            &units(&body),
            body.len() + opener.len() * 257,
            Some(Error::Resource(Resource::Depth)),
            Consume,
        )?;
    }
    let body = nested(64, "(");
    exact_admit(&units(&body), body.len() * 2 + 65, None, Emit)?;
    let body = nested(65, "(");
    exact_admit(
        &units(&body),
        body.len() * 2 + 65,
        Some(program_error),
        Emit,
    )?;
    let body = format!("a?{}", "b".repeat(511));
    exact_admit(&units(&body), body.len() * 2 + 1024, None, Emit)?;
    let body = "a".repeat(513);
    exact_admit(
        &units(&body),
        body.len() * 2 + 1025,
        Some(program_error),
        Emit,
    )?;
    for (count, error) in [(1024, None), (1025, Some(program_error))] {
        let body = format!("[{}]", "a".repeat(count));
        exact_admit(&units(&body), body.len() * 2 + count + 1, error, Emit)?;
    }
    for (suffix, expected) in [
        (")", Error::Pattern),
        ("a{65536}", Error::Deferred(Feature::RepeatBound)),
    ] {
        let body = format!("{}{suffix}", "a".repeat(513));
        let mut meter = Meter::new((body.len() * 2) as u64, None);
        verdict(admit(&units(&body), &[], &Ids, &mut meter).err() == Some(expected))?;
    }
    Ok(())
}

// check: REFRONT-PROJECT-1, REFRONT-NORMAL-1, REFRONT-WORK-1
#[test]
fn owned_admission_projection_and_shared_balance() -> Result<(), &'static str> {
    let classes = [range('a', 'a'), range('b', 'b')];
    let expected = [
        Seq,
        Class {
            negate: false,
            members: &classes,
        },
        l('c'),
    ];
    let artifact = {
        let (body, flags, ids) = (units("[ab]c"), units("g"), Ids);
        let mut meter = Meter::new(16, None);
        let actual = admit(&body, &flags, &ids, &mut meter);
        verdict(meter.spent() == 16)?;
        actual.map_err(|_| ASSERTION)?
    };
    check_prefix(&[Project; 3], Ok(expected.to_vec()), |meter| {
        artifact.terms(meter)
    })?;
    let mut trace = [Flag; 4];
    let mut meter = Meter::new(6, Some(&mut trace));
    let first = artifact.terms(&mut meter).map_err(|_| ASSERTION)?;
    let second = artifact.terms(&mut meter).map_err(|_| ASSERTION)?;
    verdict(meter.spent() == 6 && meter.remaining() == 0 && trace == [Project; 4])?;
    verdict(first == expected && second == expected)?;
    match (first[1], second[1]) {
        (Class { members: a, .. }, Class { members: b, .. }) => verdict(core::ptr::eq(a, b))?,
        _ => return Err(ASSERTION),
    }
    use matcher::Event::{BuildMember, BuildTerm, ValidateMember, ValidateTerm};
    let expected_compile = [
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
    for budget in 3..=13 {
        let mut front = Meter::new(budget, None);
        let projection = artifact.terms(&mut front).map_err(|_| ASSERTION)?;
        let mut trace = [matcher::Event::Accept; 10];
        let mut matching = matcher::Meter::new(front.remaining(), Some(&mut trace));
        let actual = matcher::compile(&projection, artifact.options(), &mut matching);
        let compile_count = (budget - 3) as usize;
        verdict(front.spent() == 3 && matching.spent() == compile_count as u64)?;
        if budget == 13 {
            verdict(actual.is_ok())?;
        } else {
            verdict(actual.err() == Some(matcher::Error::Resource(matcher::Resource::Fuel)))?;
        }
        verdict(trace[..compile_count] == expected_compile[..compile_count])?;
        verdict(
            trace[compile_count..]
                .iter()
                .all(|&event| event == matcher::Event::Accept),
        )?;
    }
    let mut trace = [Project; 4];
    {
        let meter = Meter::new(4, Some(&mut trace));
        verdict(meter.spent() == 0 && meter.remaining() == 4)?;
    }
    verdict(trace == [Project; 4])?;
    let mut trace = [Lex; 4];
    {
        let _meter = Meter::new(4, Some(&mut trace));
    }
    verdict(trace == [Lex; 4])
}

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

// check: REFRONT-NORMAL-1, REFRONT-PROJECT-1
#[test]
fn left_association_has_matcher_execution_witnesses() -> Result<(), &'static str> {
    use matcher::Event::{Accept, Compare, Fork, Read, Resume, Start, Visit};

    let seq_trace = [
        Start, Visit, Visit, Visit, Read, Compare, Visit, Read, Compare, Visit, Read, Compare,
        Accept,
    ];
    let alt_trace = [
        Start, Visit, Fork, Visit, Fork, Visit, Read, Compare, Resume, Visit, Read, Compare,
        Resume, Visit, Read, Compare, Accept,
    ];
    for (body, explicit, input, expected) in [
        (
            "abc",
            &[Seq, Seq, l('a'), l('b'), l('c')][..],
            "abc",
            &seq_trace[..],
        ),
        (
            "a|b|c",
            &[Alt, Alt, l('a'), l('b'), l('c')][..],
            "c",
            &alt_trace[..],
        ),
    ] {
        let artifact = admitted(&units(body), &[])?;
        let projection = artifact
            .terms(&mut Meter::new(5, None))
            .map_err(|_| ASSERTION)?;
        verdict(projection == explicit)?;
        let from_frontend = matcher::compile(
            &projection,
            artifact.options(),
            &mut matcher::Meter::new(10, None),
        )
        .map_err(|_| ASSERTION)?;
        let independent = matcher::compile(
            explicit,
            artifact.options(),
            &mut matcher::Meter::new(10, None),
        )
        .map_err(|_| "unexpected explicit program compile failure")?;
        drop(projection);
        drop(artifact);
        let prepared = matcher::prepare(
            &units(input),
            Mode::Unit,
            &mut matcher::Meter::new(input.len() as u64, None),
        )
        .map_err(|_| "unexpected input prepare failure")?;
        for program in [&from_frontend, &independent] {
            for budget in 0..=expected.len() {
                let mut trace = vec![matcher::Event::Emit; expected.len()];
                let mut meter = matcher::Meter::new(budget as u64, Some(&mut trace));
                let result = matcher::attempt(program, &prepared, 0, &Identity, &mut meter);
                verdict(meter.spent() == budget as u64)?;
                if budget == expected.len() {
                    let matched = result.map_err(|_| ASSERTION)?.ok_or(ASSERTION)?;
                    verdict(
                        matched.span()
                            == matcher::Span {
                                start: 0,
                                end: input.len() as u32,
                            },
                    )?;
                } else {
                    verdict(
                        result.err() == Some(matcher::Error::Resource(matcher::Resource::Fuel)),
                    )?;
                }
                verdict(trace[..budget] == expected[..budget])?;
                verdict(
                    trace[budget..]
                        .iter()
                        .all(|&event| event == matcher::Event::Emit),
                )?;
            }
        }
    }
    Ok(())
}
