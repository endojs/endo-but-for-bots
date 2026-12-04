#![forbid(unsafe_code)]

use pigiron_regexp_modifier_prefix::{PrefixError, parse_prefix};

const I: u32 = b'i' as u32;
const M: u32 = b'm' as u32;
const S: u32 = b's' as u32;
const MINUS: u32 = b'-' as u32;
const COLON: u32 = b':' as u32;

#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    Declined,
    Pattern,
    Body(usize),
    Charge(usize),
}

fn is_letter(element: &u32) -> bool {
    matches!(*element, I | M | S)
}

// Compute the two maximal letter slices before evaluating any early errors.
fn reference(input: &[u32]) -> (usize, Outcome) {
    if !input
        .first()
        .is_some_and(|element| *element == MINUS || is_letter(element))
    {
        return (0, Outcome::Declined);
    }
    let additions_end = input
        .iter()
        .take_while(|element| is_letter(element))
        .count();
    let (additions, tail) = input.split_at(additions_end);
    let (removals, tail) = if let Some(tail) = tail.strip_prefix(&[MINUS]) {
        let end = tail.iter().take_while(|element| is_letter(element)).count();
        tail.split_at(end)
    } else {
        (&[][..], tail)
    };
    let calls = input.len() - tail.len();
    if tail.first() != Some(&COLON) {
        return (calls, Outcome::Pattern);
    }
    let letters = additions.iter().chain(removals);
    let invalid = letters.clone().next().is_none()
        || [I, M, S]
            .iter()
            .any(|flag| letters.clone().filter(|element| *element == flag).count() > 1);
    let calls = calls + 1;
    (
        calls,
        if invalid {
            Outcome::Pattern
        } else {
            Outcome::Body(calls)
        },
    )
}

fn check_budgets(input: &[u32]) -> Result<(), &'static str> {
    let (count, expected) = reference(input);
    for budget in 0..=count {
        let mut calls = 0;
        let actual = match parse_prefix(input, || {
            calls += 1;
            (calls <= budget).then_some(()).ok_or(calls)
        }) {
            Ok(None) => Outcome::Declined,
            Ok(Some(prefix)) => Outcome::Body(prefix.body_start),
            Err(PrefixError::Pattern) => Outcome::Pattern,
            Err(PrefixError::Charge(error)) => Outcome::Charge(error),
        };
        if budget < count {
            if actual != Outcome::Charge(budget + 1) || calls != budget + 1 {
                return Err("specgraph assertion");
            }
        } else if actual != expected || calls != count {
            return Err("specgraph assertion");
        }
    }
    Ok(())
}

// check: REMOD-DISPATCH-1, REMOD-SYNTAX-1, REMOD-EARLY-1, REMOD-CHARGE-1
#[test]
fn exact_terminals_at_each_list_and_delimiter_state() -> Result<(), &'static str> {
    let states: &[&[u32]] = &[
        &[],
        &[I],
        &[I, M, S],
        &[MINUS],
        &[I, MINUS],
        &[MINUS, M],
        &[I, MINUS, M, S],
    ];
    let wide = [0x11_0000, 0x7fff_ffff, 0x8000_0000, u32::MAX];
    let alias_units = [I, M, S, MINUS, COLON, 0x20, 0x0a, 0x0d, 0x2028, 0x2029];
    let alias_high = [0x1_0000, 0x10_0000, 0x11_0000, 0x8000_0000, 0xffff_0000];
    let aliases = alias_high
        .into_iter()
        .flat_map(|high| alias_units.map(|low| high | low));
    for state in states {
        check_budgets(state)?;
        let mut input = [0; 7];
        input[..state.len()].copy_from_slice(state);
        for element in (0..=0xffff).chain(wide).chain(aliases.clone()) {
            input[state.len()] = element;
            input[state.len() + 1] = COLON;
            check_budgets(&input[..state.len() + 2])?;
        }
    }
    Ok(())
}

// check: REMOD-DISPATCH-1, REMOD-SYNTAX-1, REMOD-CHARGE-1
#[test]
fn callback_can_parse_an_independent_prefix_before_returning() -> Result<(), &'static str> {
    for refuses in [false, true] {
        let mut outer_calls = 0;
        let mut inner_calls = 0;
        let mut nested_succeeded = true;
        let refusal = String::from("outer refused");
        let result = parse_prefix(&[M, COLON], || {
            outer_calls += 1;
            let nested = parse_prefix(&[MINUS, S, COLON], || {
                inner_calls += 1;
                Ok::<(), ()>(())
            });
            nested_succeeded &= matches!(nested, Ok(Some(prefix)) if prefix.body_start == 3);
            if refuses { Err(&refusal) } else { Ok(()) }
        });
        let outer_succeeded = if refuses {
            result == Err(PrefixError::Charge(&refusal)) && outer_calls == 1
        } else {
            matches!(result, Ok(Some(prefix)) if prefix.body_start == 2) && outer_calls == 2
        };
        if !nested_succeeded || !outer_succeeded || inner_calls != outer_calls * 3 {
            return Err("specgraph assertion");
        }
    }
    Ok(())
}

// check: REMOD-SYNTAX-1, REMOD-EARLY-1, REMOD-CHARGE-1, REMOD-WORK-1
#[test]
fn offset_is_relative_to_the_opener_across_compact_word_boundaries() -> Result<(), &'static str> {
    for opener in [&[I, COLON][..], &[M, MINUS, I, S, COLON][..]] {
        let mut input = opener.to_vec();
        for boundary in [256, 65_536] {
            for len in (boundary - opener.len() - 1)..=(boundary + opener.len() + 1) {
                input.resize(len, u32::MAX);
                check_budgets(&input)?;
            }
        }
    }
    Ok(())
}
