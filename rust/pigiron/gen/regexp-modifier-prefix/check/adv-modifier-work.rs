#![forbid(unsafe_code)]

use std::hint::black_box;
use std::time::{Duration, Instant};

use pigiron_regexp_modifier_prefix::{PrefixError, parse_prefix};

const I: u32 = b'i' as u32;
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
fn a_refused_first_consume_does_not_scan_later_constituents() -> Result<(), &'static str> {
    let mut long = vec![I; LARGE];
    long.push(COLON);

    check_scale(&[I, COLON], &long, |input| {
        let mut calls = 0;
        let result = parse_prefix(input, || {
            calls += 1;
            Err("refused")
        });
        if result == Err(PrefixError::Charge("refused")) && calls == 1 {
            Ok(())
        } else {
            Err("specgraph assertion")
        }
    })
}

// check: REMOD-CHARGE-1, REMOD-WORK-1
#[test]
fn child_suffix_length_does_not_affect_prefix_work() -> Result<(), &'static str> {
    let mut long = vec![I, COLON];
    long.resize(LARGE, OTHER);

    check_scale(&[I, COLON, OTHER], &long, |input| {
        let mut calls = 0;
        let result = parse_prefix(input, || {
            calls += 1;
            Ok::<(), ()>(())
        });
        if matches!(result, Ok(Some(prefix)) if prefix.body_start == 2) && calls == 2 {
            Ok(())
        } else {
            Err("specgraph assertion")
        }
    })
}
