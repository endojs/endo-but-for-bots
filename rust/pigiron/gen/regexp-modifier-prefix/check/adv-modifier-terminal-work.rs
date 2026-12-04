#![forbid(unsafe_code)]

use std::hint::black_box;
use std::time::{Duration, Instant};

use pigiron_regexp_modifier_prefix::{PrefixError, parse_prefix};

const I: u32 = b'i' as u32;
const M: u32 = b'm' as u32;
const MINUS: u32 = b'-' as u32;
const COLON: u32 = b':' as u32;
const LARGE: usize = 4 * 1024 * 1024;
const RUNS: usize = 256;

type Verdict = Result<(), &'static str>;

fn check_unread_suffix(
    prefix: &[u32],
    unread: u32,
    expected_calls: usize,
    refused_at: Option<usize>,
    expected_outcome: Result<(), PrefixError<usize>>,
) -> Verdict {
    let check = |input: &[u32]| {
        let mut calls = 0;
        let outcome = match parse_prefix(black_box(input), || {
            calls += 1;
            if refused_at == Some(calls) {
                Err(calls)
            } else {
                Ok(())
            }
        }) {
            Ok(None) => Ok(()),
            Ok(Some(_)) => return Err("specgraph assertion"),
            Err(error) => Err(error),
        };
        if outcome == expected_outcome && calls == expected_calls {
            Ok(())
        } else {
            Err("specgraph assertion")
        }
    };

    let short = prefix.to_vec();
    let mut long = short.clone();
    long.resize(LARGE, unread);
    check(&short)?;
    check(&long)?;
    for _ in 0..3 {
        let start = Instant::now();
        for _ in 0..RUNS {
            check(&short)?;
            black_box(start.elapsed());
        }
        let allowance = start.elapsed() * 32 + Duration::from_millis(40);
        let start = Instant::now();
        let mut within_allowance = true;
        for _ in 0..RUNS {
            check(&long)?;
            if start.elapsed() > allowance {
                within_allowance = false;
                break;
            }
        }
        if within_allowance {
            return Ok(());
        }
    }
    Err("specgraph assertion")
}

// check: REMOD-DISPATCH-1, REMOD-WORK-1
#[test]
fn declining_dispatch_leaves_the_rest_of_the_slice_unread() -> Result<(), &'static str> {
    for starter in [COLON, u32::from(b'='), u32::from(b'<'), u32::MAX] {
        check_unread_suffix(&[starter], I, 0, None, Ok(()))?;
    }
    Ok(())
}

// check: REMOD-CHARGE-1, REMOD-WORK-1
#[test]
fn refusing_minus_or_colon_leaves_the_rest_of_the_slice_unread() -> Result<(), &'static str> {
    for (prefix, unread) in [(&[I, MINUS][..], M), (&[I, COLON][..], I)] {
        let stopped_at = prefix.len();
        check_unread_suffix(
            prefix,
            unread,
            stopped_at,
            Some(stopped_at),
            Err(PrefixError::Charge(stopped_at)),
        )?;
    }
    Ok(())
}

// check: REMOD-EARLY-1, REMOD-WORK-1
#[test]
fn producing_a_list_early_error_leaves_the_body_unread() -> Result<(), &'static str> {
    for prefix in [
        &[I, I, COLON][..],
        &[I, MINUS, I, COLON][..],
        &[MINUS, COLON][..],
    ] {
        check_unread_suffix(prefix, M, prefix.len(), None, Err(PrefixError::Pattern))?;
    }
    Ok(())
}
