#![forbid(unsafe_code)]

use std::borrow::Cow;

use pigiron_json_text_parser::{Error, Event, Kind, MAX_INPUT_UNITS, Parser, Span, StringToken};

type Verdict = Result<(), &'static str>;

fn expect(satisfied: bool) -> Verdict {
    if satisfied {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn start(input: &[u16], depth: u32) -> Result<Parser<'_>, &'static str> {
    Parser::new(input, depth).map_err(|_| "specgraph assertion")
}

fn event(kind: Kind<'_>, start: u32, end: u32) -> Result<Option<Event<'_>>, Error> {
    Ok(Some(Event {
        kind,
        span: Span { start, end },
    }))
}

fn terminal(input: &[u16], depth: u32, fuel: &mut u64) -> Result<(), Error> {
    let mut parser = Parser::new(input, depth)?;
    loop {
        if parser.advance(fuel)?.is_none() {
            return Ok(());
        }
    }
}

fn string_event<'a>(
    parser: &mut Parser<'a>,
    fuel: &mut u64,
    is_name: bool,
    start: u32,
    end: u32,
) -> Result<StringToken<'a>, &'static str> {
    match parser.advance(fuel) {
        Ok(Some(Event { span, kind })) if span == (Span { start, end }) => match (is_name, kind) {
            (true, Kind::MemberName(token)) | (false, Kind::String(token)) => Ok(token),
            _ => Err("specgraph assertion"),
        },
        _ => Err("specgraph assertion"),
    }
}

// check: JSONTEXT-INPUT-1, JSONTEXT-FUEL-1
#[test]
fn enforces_input_boundary_and_exact_completion_fuel() -> Result<(), &'static str> {
    expect(MAX_INPUT_UNITS == 65_536)?;
    let mut input = vec![u16::from(b' '); 65_535];
    input.push(u16::from(b'0'));
    let mut parser = start(&input, 0)?;
    let mut fuel = 65_536;
    expect(parser.advance(&mut fuel) == event(Kind::Number(&input[65_535..]), 65_535, 65_536))?;
    expect(fuel == 0)?;
    expect(parser.advance(&mut fuel) == Ok(None))?;
    expect(terminal(&input, 0, &mut 65_535) == Err(Error::Fuel))?;
    input.push(u16::from(b' '));
    expect(matches!(
        Parser::new(&input, u32::MAX),
        Err(Error::InputLimit)
    ))?;
    let mut empty = start(&[], u32::MAX)?;
    expect(empty.advance(&mut 0) == Err(Error::Syntax { offset: 0 }))
}

// check: JSONTEXT-INPUT-1, JSONTEXT-FUEL-1
#[test]
fn depth_is_active_and_over_limit_openers_are_charged() -> Result<(), &'static str> {
    expect(terminal(&units("null"), 0, &mut 4) == Ok(()))?;
    for text in ["[]", "{}"] {
        let input = units(text);
        expect(terminal(&input, 0, &mut 0) == Err(Error::Fuel))?;
        let mut fuel = 2;
        expect(terminal(&input, 0, &mut fuel) == Err(Error::DepthLimit { offset: 0 }))?;
        expect(fuel == 1)?;
    }
    let siblings = units(r#"[{},[],{"k":0}]"#);
    let mut fuel = 15;
    expect(terminal(&siblings, 2, &mut fuel) == Ok(()) && fuel == 0)?;
    let input = units("[[]]");
    expect(terminal(&input, 1, &mut 1) == Err(Error::Fuel))?;
    let mut parser = start(&input, 1)?;
    let mut fuel = 2;
    expect(parser.advance(&mut fuel) == event(Kind::StartArray, 0, 1))?;
    expect(parser.advance(&mut fuel) == Err(Error::DepthLimit { offset: 1 }))?;
    expect(fuel == 0)?;
    fuel = 9;
    expect(parser.advance(&mut fuel) == Err(Error::DepthLimit { offset: 1 }))?;
    expect(fuel == 9)
}

// check: JSONTEXT-INPUT-1, JSONTEXT-EVENTS-1, JSONTEXT-FUEL-1
#[test]
fn maximum_deep_document_has_the_expected_boundaries() -> Result<(), &'static str> {
    let mut input = vec![u16::from(b'['); 32_768];
    input.resize(65_536, u16::from(b']'));
    let mut parser = start(&input, 32_768)?;
    let mut fuel = 65_536;
    for offset in 0..65_536 {
        let kind = if offset < 32_768 {
            Kind::StartArray
        } else {
            Kind::EndArray
        };
        expect(parser.advance(&mut fuel) == event(kind, offset, offset + 1))?;
        expect(fuel == 65_535 - u64::from(offset))?;
    }
    expect(parser.advance(&mut fuel) == Ok(None))?;
    let mut fuel = 65_536;
    expect(terminal(&input, 32_767, &mut fuel) == Err(Error::DepthLimit { offset: 32_767 }))?;
    expect(fuel == 32_768)?;
    expect(terminal(&input, u32::MAX, &mut 65_535) == Err(Error::Fuel))
}

// check: JSONTEXT-GRAMMAR-1, JSONTEXT-FUEL-1
#[test]
fn accepts_each_json_whitespace_and_rejects_other_grammar() -> Result<(), &'static str> {
    let valid = units(" \t\r\n{\t\"a\"\n:\r[\t], \"b\": [ true, false, null ] } \r\n\t");
    let mut fuel = valid.len() as u64;
    expect(terminal(&valid, 3, &mut fuel) == Ok(()) && fuel == 0)?;
    let mut short = valid.len() as u64 - 1;
    expect(terminal(&valid, 3, &mut short) == Err(Error::Fuel) && short == 0)?;
    for (text, offset) in [
        ("\u{feff}null", 0),
        ("\u{000b}1", 0),
        ("\u{000c}1", 0),
        ("\u{00a0}{}", 0),
        ("\u{2028}[]", 0),
        ("null\u{2029}", 4),
        ("[0,,1]", 3),
        ("[0,]", 3),
        (r#"{"x":0,}"#, 7),
        (r#"{"x"0}"#, 4),
        ("{x:0}", 1),
        ("[true", 5),
        ("[falsX]", 5),
        ("nu", 2),
        ("{]", 1),
        ("truefalse", 4),
        ("null\r \\", 6),
    ] {
        let input = units(text);
        let inspected = (offset + 1).min(input.len() as u32);
        let mut fuel = 99;
        expect(terminal(&input, 3, &mut fuel) == Err(Error::Syntax { offset }))?;
        expect(fuel == 99 - u64::from(inspected))?;
    }
    Ok(())
}

// check: JSONTEXT-EVENTS-1, JSONTEXT-STRING-1, JSONTEXT-FUEL-1
#[test]
fn duplicate_member_names_and_containers_have_exact_events() -> Result<(), &'static str> {
    let input = units(r#"{"a":1,"\u0061":[null]}"#);
    let mut parser = start(&input, 2)?;
    let mut fuel = 23;
    expect(parser.advance(&mut fuel) == event(Kind::StartObject, 0, 1))?;
    expect(fuel == 22)?;
    let first = string_event(&mut parser, &mut fuel, true, 1, 4)?;
    expect(fuel == 19 && first.raw() == &input[2..3] && first.decoded_len() == 1)?;
    expect(parser.advance(&mut fuel) == event(Kind::Number(&input[5..6]), 5, 6))?;
    expect(fuel == 16)?;
    let second = string_event(&mut parser, &mut fuel, true, 7, 15)?;
    expect(fuel == 8 && second.raw() == &input[8..14] && second.decoded_len() == 1)?;
    expect(parser.advance(&mut fuel) == event(Kind::StartArray, 16, 17))?;
    expect(parser.advance(&mut fuel) == event(Kind::Null, 17, 21))?;
    expect(parser.advance(&mut fuel) == event(Kind::EndArray, 21, 22))?;
    expect(parser.advance(&mut fuel) == event(Kind::EndObject, 22, 23))?;
    expect(fuel == 0 && parser.advance(&mut fuel) == Ok(None))?;
    fuel = 5;
    expect(parser.advance(&mut fuel) == Ok(None) && fuel == 5)?;
    let first_name = first.decode(&mut 0).map_err(|_| "specgraph assertion")?;
    let second_name = second.decode(&mut 6).map_err(|_| "specgraph assertion")?;
    expect(first_name == second_name && second_name.as_ref() == [0x61])
}

// check: JSONTEXT-GRAMMAR-1, JSONTEXT-EVENTS-1, JSONTEXT-FUEL-1
#[test]
fn prefix_events_do_not_certify_the_suffix() -> Result<(), &'static str> {
    let literal = units("truefalse");
    let mut parser = start(&literal, 0)?;
    let mut fuel = 4;
    expect(parser.advance(&mut fuel) == event(Kind::True, 0, 4) && fuel == 0)?;
    fuel = 4;
    expect(parser.advance(&mut fuel) == Err(Error::Syntax { offset: 4 }) && fuel == 3)?;
    expect(parser.advance(&mut fuel) == Err(Error::Syntax { offset: 4 }) && fuel == 3)?;
    let member = units(r#"{"x""#);
    let mut parser = start(&member, 1)?;
    let mut fuel = 4;
    expect(parser.advance(&mut fuel) == event(Kind::StartObject, 0, 1))?;
    let key = string_event(&mut parser, &mut fuel, true, 1, 4)?;
    expect(fuel == 0 && key.raw() == [0x78])?;
    expect(parser.advance(&mut fuel) == Err(Error::Syntax { offset: 4 }))?;
    fuel = 17;
    expect(parser.advance(&mut fuel) == Err(Error::Syntax { offset: 4 }) && fuel == 17)
}

// check: JSONTEXT-NUMBER-1, JSONTEXT-EVENTS-1, JSONTEXT-FUEL-1
#[test]
fn number_lookahead_is_charged_once_and_refusal_is_terminal() -> Result<(), &'static str> {
    let input = units("[0]");
    for (budget, successful_number) in [(3, true), (2, false)] {
        let mut parser = start(&input, 1)?;
        let mut fuel = budget;
        expect(parser.advance(&mut fuel) == event(Kind::StartArray, 0, 1) && fuel == budget - 1)?;
        if successful_number {
            expect(
                parser.advance(&mut fuel) == event(Kind::Number(&input[1..2]), 1, 2) && fuel == 0,
            )?;
            expect(parser.advance(&mut fuel) == event(Kind::EndArray, 2, 3) && fuel == 0)?;
            expect(parser.advance(&mut fuel) == Ok(None))?;
        } else {
            expect(parser.advance(&mut fuel) == Err(Error::Fuel) && fuel == 0)?;
            fuel = u64::MAX;
            expect(parser.advance(&mut fuel) == Err(Error::Fuel) && fuel == u64::MAX)?;
        }
    }
    let input = units("0x");
    let mut parser = start(&input, 0)?;
    let mut fuel = 2;
    expect(parser.advance(&mut fuel) == event(Kind::Number(&input[..1]), 0, 1) && fuel == 0)?;
    expect(parser.advance(&mut fuel) == Err(Error::Syntax { offset: 1 }) && fuel == 0)
}

// check: JSONTEXT-NUMBER-1, JSONTEXT-FUEL-1
#[test]
fn preserves_number_lexemes_and_rejects_incomplete_extensions() -> Result<(), &'static str> {
    let input = units("[ -0,0.0,1e-2,2E+400 ]");
    let mut parser = start(&input, 1)?;
    let mut fuel = 22;
    expect(parser.advance(&mut fuel) == event(Kind::StartArray, 0, 1))?;
    for (start, end) in [(2, 4), (5, 8), (9, 13), (14, 20)] {
        let payload = &input[start as usize..end as usize];
        match parser.advance(&mut fuel) {
            Ok(Some(Event {
                span,
                kind: Kind::Number(actual),
            })) => {
                expect(span == (Span { start, end }) && actual == payload)?;
                expect(std::ptr::eq(actual, payload))?;
            }
            _ => return Err("specgraph assertion"),
        }
    }
    expect(parser.advance(&mut fuel) == event(Kind::EndArray, 21, 22))?;
    expect(parser.advance(&mut fuel) == Ok(None) && fuel == 0)?;
    for (text, offset) in [
        ("01", 1),
        ("-01", 2),
        ("-.1", 1),
        ("1.", 2),
        ("1e+", 3),
        ("+1", 0),
        ("--1", 1),
        ("0.e1", 2),
        ("1e--1", 3),
        ("\u{0661}", 0),
        ("1e\u{0661}", 2),
    ] {
        expect(terminal(&units(text), 0, &mut 25) == Err(Error::Syntax { offset }))?;
    }
    let mut giant = units("1e-");
    giant.resize(65_536, u16::from(b'9'));
    let mut parser = start(&giant, 0)?;
    let mut fuel = 65_536;
    expect(parser.advance(&mut fuel) == event(Kind::Number(&giant), 0, 65_536))?;
    expect(parser.advance(&mut fuel) == Ok(None) && fuel == 0)
}

// check: JSONTEXT-STRING-1, JSONTEXT-FUEL-1
#[test]
fn escaped_decode_is_exact_owned_and_independently_precharged() -> Result<(), &'static str> {
    let input = units(r#""\ud800\uDFFF\n\/""#);
    let mut parser = start(&input, 0)?;
    let mut fuel = 18;
    let token = string_event(&mut parser, &mut fuel, false, 0, 18)?;
    expect(fuel == 0 && token.raw() == &input[1..17] && token.decoded_len() == 4)?;
    fuel = 15;
    expect(token.decode(&mut fuel) == Err(Error::Fuel) && fuel == 15)?;
    for initial_fuel in [16, 31] {
        fuel = initial_fuel;
        let decoded = token.decode(&mut fuel).map_err(|_| "specgraph assertion")?;
        expect(matches!(decoded, Cow::Owned(value) if value == [0xd800, 0xdfff, 0x000a, 0x002f]))?;
        expect(fuel == initial_fuel - 16)?;
    }
    expect(parser.advance(&mut 0) == Ok(None))?;
    let input = units(r#""\"\\\/\b\f\n\r\t\u001F\uD800x\udfff""#);
    let end = input.len() as u32;
    let mut parser = start(&input, 0)?;
    let token = string_event(&mut parser, &mut u64::from(end), false, 0, end)?;
    let expected = [
        0x22, 0x5c, 0x2f, 0x08, 0x0c, 0x0a, 0x0d, 0x09, 0x1f, 0xd800, 0x78, 0xdfff,
    ];
    expect(token.decoded_len() == 12)?;
    let decoded = token
        .decode(&mut u64::from(end - 2))
        .map_err(|_| "specgraph assertion")?;
    expect(decoded.as_ref() == expected)
}

// check: JSONTEXT-STRING-1, JSONTEXT-GRAMMAR-1, JSONTEXT-FUEL-1
#[test]
fn strings_preserve_units_and_validate_escapes() -> Result<(), &'static str> {
    let input = [0x22, 0xd800, 0x2028, 0x2029, 0xdc00, 0xd800, 0xdfff, 0x22];
    let mut parser = start(&input, 0)?;
    let mut fuel = 8;
    let token = string_event(&mut parser, &mut fuel, false, 0, 8)?;
    expect(fuel == 0 && token.decoded_len() == 6 && std::ptr::eq(token.raw(), &input[1..7]))?;
    let decoded = token.decode(&mut fuel).map_err(|_| "specgraph assertion")?;
    expect(fuel == 0 && matches!(decoded, Cow::Borrowed(raw) if std::ptr::eq(raw, &input[1..7])))?;
    let empty = units("\"\"");
    let mut parser = start(&empty, 0)?;
    let token = string_event(&mut parser, &mut 2, false, 0, 2)?;
    expect(token.decoded_len() == 0 && matches!(token.decode(&mut 0), Ok(Cow::Borrowed([]))))?;
    for (text, offset) in [
        (r#""\u12g4""#, 5),
        (r#""\u１２３４""#, 3),
        (r#""\U1234""#, 2),
        (r#""\x41""#, 2),
        (r#""\u123"#, 6),
        (r#""\"#, 2),
        (r#""text"#, 5),
    ] {
        expect(terminal(&units(text), 0, &mut 20) == Err(Error::Syntax { offset }))?;
    }
    for control in 0..0x20 {
        let mut fuel = 2;
        expect(terminal(&[0x22, control, 0x22], 0, &mut fuel) == Err(Error::Syntax { offset: 1 }))?;
        expect(fuel == 0)?;
    }
    Ok(())
}

// check: JSONTEXT-NUMBER-1, JSONTEXT-EVENTS-1, JSONTEXT-FUEL-1
#[test]
fn leading_zero_never_emits_a_number_event() -> Result<(), &'static str> {
    for (source, offset, array) in [("00", 1, false), ("-00", 2, false), ("[00]", 2, true)] {
        let input = units(source);
        for (balance, error) in [
            (u64::from(offset), Error::Fuel),
            (u64::from(offset) + 1, Error::Syntax { offset }),
        ] {
            let mut parser = start(&input, 1)?;
            let mut fuel = balance;
            if array {
                expect(parser.advance(&mut fuel) == event(Kind::StartArray, 0, 1))?;
            }
            expect(parser.advance(&mut fuel) == Err(error) && fuel == 0)?;
            fuel = 4;
            expect(parser.advance(&mut fuel) == Err(error) && fuel == 4)?;
        }
    }
    Ok(())
}
