#![forbid(unsafe_code)]

use std::hint::black_box;
use std::time::{Duration, Instant};

use pigiron_regexp_modifier_prefix::{PrefixError, parse_prefix};

const I: u32 = b'i' as u32;
const M: u32 = b'm' as u32;
const MINUS: u32 = b'-' as u32;
const COLON: u32 = b':' as u32;
const OTHER: u32 = b'x' as u32;
const LARGE: usize = 4 * 1024 * 1024;
const RUNS: usize = 256;

fn check_scale(
    short: &[u32],
    long: &[u32],
    mut run: impl FnMut(&[u32]) -> Result<(), &'static str>,
) -> Result<(), &'static str> {
    fn elapsed(
        input: &[u32],
        run: &mut impl FnMut(&[u32]) -> Result<(), &'static str>,
    ) -> Result<Duration, &'static str> {
        let start = Instant::now();
        for _ in 0..RUNS {
            run(black_box(input))?;
            black_box(start.elapsed());
        }
        Ok(start.elapsed())
    }

    // Warm both inputs. Requiring three slow batches discounts a transient
    // scheduling delay. The fixed allowance is much larger than constant
    // parser work yet small relative to scanning or copying 4 GiB.
    run(short)?;
    run(long)?;
    for _ in 0..3 {
        let control = elapsed(short, &mut run)?;
        let allowance = control * 32 + Duration::from_millis(40);
        let start = Instant::now();
        let mut finished = true;
        for _ in 0..RUNS {
            run(black_box(long))?;
            if start.elapsed() > allowance {
                finished = false;
                break;
            }
        }
        if finished {
            return Ok(());
        }
    }
    Err("specgraph assertion")
}

// check: REMOD-CHARGE-1, REMOD-WORK-1
#[test]
fn refusal_stops_recognition_in_either_list() -> Result<(), &'static str> {
    let cases: &[(&[u32], usize)] = &[
        (&[], 0),
        (&[I], 1),
        (&[MINUS], 1),
        (&[I, MINUS], 2),
        (&[MINUS, I], 2),
        (&[I, MINUS, I], 3),
    ];
    for &(opener, budget) in cases {
        let mut short = opener.to_vec();
        short.extend([M, COLON]);
        let mut long = opener.to_vec();
        long.resize(LARGE, M);
        long.push(COLON);
        check_scale(&short, &long, |input| {
            let mut calls = 0;
            let result = parse_prefix(input, || {
                calls += 1;
                if calls <= budget { Ok(()) } else { Err("refused") }
            });
            if result == Err(PrefixError::Charge("refused")) && calls == budget + 1 {
                Ok(())
            } else {
                Err("specgraph assertion")
            }
        })?;
    }
    Ok(())
}

// check: REMOD-SYNTAX-1, REMOD-WORK-1
#[test]
fn mismatching_delimiter_ends_recognition_in_either_list() -> Result<(), &'static str> {
    let cases: &[(&[u32], usize)] = &[(&[I], 1), (&[MINUS, I], 2), (&[I, MINUS, M], 3)];
    for &(opener, budget) in cases {
        let mut short = opener.to_vec();
        short.extend([OTHER, COLON]);
        let mut long = opener.to_vec();
        long.resize(LARGE, OTHER);
        long.push(COLON);
        check_scale(&short, &long, |input| {
            let mut calls = 0;
            let result = parse_prefix(input, || {
                calls += 1;
                Ok::<(), ()>(())
            });
            if result == Err(PrefixError::Pattern) && calls == budget {
                Ok(())
            } else {
                Err("specgraph assertion")
            }
        })?;
    }
    Ok(())
}
