#![forbid(unsafe_code)]

use pigiron_regexp_modifier_prefix::{Modifiers, PrefixError, parse_prefix};

fn check(condition: bool) -> Result<(), &'static str> {
    condition.then_some(()).ok_or("specgraph assertion")
}

// check: REMOD-DISPATCH-1
#[test]
fn global_only_flags_decline_without_charging() -> Result<(), &'static str> {
    for &letter in b"dguvy" {
        let mut calls = 0;
        let result = parse_prefix(&[u32::from(letter), u32::from(b':')], || {
            calls += 1;
            Err("unexpected charge")
        });
        check(result == Ok(None) && calls == 0)?;
    }
    Ok(())
}

// check: REMOD-SYNTAX-1, REMOD-CHARGE-1
#[test]
fn delimiter_lookalikes_are_left_unconsumed() -> Result<(), &'static str> {
    for delimiter in [0x2212, 0xff1a] {
        let mut calls = 0;
        let input = [u32::from(b'i'), delimiter, u32::from(b':')];
        let result = parse_prefix(&input, || {
            calls += 1;
            if calls == 1 {
                Ok(())
            } else {
                Err("charged the mismatch")
            }
        });
        check(result == Err(PrefixError::Pattern) && calls == 1)?;
    }
    Ok(())
}

fn update(text: &str) -> Result<Modifiers, &'static str> {
    let input: Vec<_> = text.bytes().map(u32::from).collect();
    match parse_prefix(&input, || Ok::<(), ()>(())) {
        Ok(Some(prefix)) => Ok(prefix.modifiers),
        _ => Err("expected a valid modifier prefix"),
    }
}

// check: REMOD-SCOPE-1
#[test]
fn equivalent_mixed_lists_have_equal_updates() -> Result<(), &'static str> {
    check(update("i-ms:")? == update("i-sm:")?)?;
    check(update("im-s:")? == update("mi-s:")?)
}

// check: REMOD-SYNTAX-1, REMOD-CHARGE-1, REMOD-WORK-1
#[test]
fn opener_ends_before_a_nul_in_the_body() -> Result<(), &'static str> {
    let mut calls = 0;
    let input = [u32::from(b'i'), u32::from(b':'), 0];
    let result = parse_prefix(&input, || {
        calls += 1;
        if calls <= 2 {
            Ok(())
        } else {
            Err("charged the body")
        }
    });
    check(matches!(result, Ok(Some(prefix)) if prefix.body_start == 2) && calls == 2)
}
