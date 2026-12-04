#![forbid(unsafe_code)]

use pigiron_regexp_modifier_prefix::{PrefixError, parse_prefix};

// check: REMOD-SYNTAX-1, REMOD-EARLY-1, REMOD-CHARGE-1
#[test]
fn long_additions_still_charge_the_colon_before_rejecting_repeats() -> Result<(), &'static str> {
    let letters = 131_073;
    let mut input = vec![u32::from(b'i'); letters];
    input.push(u32::from(b':'));

    let mut calls = 0;
    let result = parse_prefix(&input, || {
        calls += 1;
        (calls <= letters).then_some(()).ok_or(calls)
    });
    if result != Err(PrefixError::Charge(letters + 1)) || calls != letters + 1 {
        return Err("specgraph assertion");
    }
    Ok(())
}

// check: REMOD-SYNTAX-1, REMOD-EARLY-1, REMOD-CHARGE-1
#[test]
fn opener_accepts_a_slash_as_the_first_body_element() -> Result<(), &'static str> {
    let input = [u32::from(b'i'), u32::from(b':'), u32::from(b'/')];
    let mut calls = 0;
    let result = parse_prefix(&input, || {
        calls += 1;
        (calls <= 2).then_some(()).ok_or(calls)
    });
    if !matches!(result, Ok(Some(prefix)) if prefix.body_start == 2) || calls != 2 {
        return Err("specgraph assertion");
    }
    Ok(())
}
