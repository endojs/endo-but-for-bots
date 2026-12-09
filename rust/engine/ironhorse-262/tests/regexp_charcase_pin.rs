//! Pins the `i`-flag case-canonicalization tables in
//! `ironhorse-regexp/src/charcase.rs` (`gxCharCaseFold0`, `gxCharCaseFold1`,
//! `gxCharCaseIgnore0`, transcribed by hand from the pin) against the XS pin.
//!
//! - The transcription pin parses the three table initializers out of
//!   `c/moddable/xs/sources/xsre.c` and compares them row by row with the
//!   Rust tables, so a slip in one row's `count`, `operand` or `delta` fails
//!   here even when no sampled pattern touches the code points it covers.
//! - The behavioral pin checks every row boundary (the row's first code
//!   point, its last, and one past it) on both engines, under `i` and `iu`:
//!   `new RegExp(p, flags)` must match `canonicalize(p)` and the reverse
//!   exactly as the oracle does.

use std::path::PathBuf;

use ironhorse_262::{dual_run, Agreement};
use ironhorse_regexp::{case_canonicalize, case_tables_for_pin, PinRow};

fn xsre_source() -> String {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../c/moddable/xs/sources/xsre.c");
    std::fs::read_to_string(&path).unwrap_or_else(|error| {
        panic!(
            "the pin's xsre.c is required (this crate's tests run with c/moddable checked out): {}: {error}",
            path.display()
        )
    })
}

/// The `{ code, count, operand, delta }` rows of the pin's `name[]`
/// initializer, and the row count its `#define mxCharCase*Count` declares.
fn parse_pin_table(source: &str, name: &str) -> (Vec<PinRow>, usize) {
    let count_name = format!("#define mx{}Count ", name.trim_start_matches("gx"));
    let declared = source
        .lines()
        .find_map(|line| line.strip_prefix(count_name.as_str()))
        .unwrap_or_else(|| panic!("no `{count_name}` in xsre.c"))
        .trim()
        .parse::<usize>()
        .expect("a decimal row count");
    let opening = format!("{name}[");
    let mut lines = source.lines().skip_while(|line| !line.contains(&opening));
    assert!(lines.next().is_some(), "no `{opening}` in xsre.c");
    let mut rows = Vec::new();
    for line in lines.take_while(|line| line.trim() != "};") {
        for literal in line.split('{').skip(1) {
            let fields: Vec<u32> = literal
                .split('}')
                .next()
                .expect("a row literal")
                .split(',')
                .map(|field| {
                    let digits = field.trim().trim_start_matches("0x");
                    u32::from_str_radix(digits, 16)
                        .unwrap_or_else(|_| panic!("a hex field in {name}: {line}"))
                })
                .collect();
            let [code, count, operand, delta] = fields[..] else {
                panic!("a four-field row in {name}: {line}");
            };
            rows.push((
                u16::try_from(code).expect("code fits u16"),
                u8::try_from(count).expect("count fits u8"),
                u8::try_from(operand).expect("operand fits u8"),
                u16::try_from(delta).expect("delta fits u16"),
            ));
        }
    }
    (rows, declared)
}

/// The first difference between a pin table and the Rust transcription.
fn compare_tables(name: &str, pin: &[PinRow], rust: &[PinRow]) -> Result<(), String> {
    for (index, (pin_row, rust_row)) in pin.iter().zip(rust).enumerate() {
        if pin_row != rust_row {
            return Err(format!(
                "{name} row {index}: pin {pin_row:04X?}, charcase.rs {rust_row:04X?}"
            ));
        }
    }
    if pin.len() != rust.len() {
        return Err(format!(
            "{name}: pin has {} rows, charcase.rs has {}",
            pin.len(),
            rust.len()
        ));
    }
    Ok(())
}

#[test]
fn charcase_tables_match_the_pin_row_by_row() {
    let source = xsre_source();
    let mut total = 0;
    for (name, rust_rows) in case_tables_for_pin() {
        let (pin_rows, declared) = parse_pin_table(&source, name);
        assert_eq!(
            pin_rows.len(),
            declared,
            "{name}: parsed rows vs. its Count"
        );
        compare_tables(name, &pin_rows, &rust_rows).unwrap_or_else(|error| panic!("{error}"));

        // Negative control: the comparison fails on a one-field slip.
        let mut slipped = pin_rows.clone();
        slipped[declared / 2].3 ^= 1;
        assert!(
            compare_tables(name, &slipped, &rust_rows).is_err(),
            "{name}: a mutated delta must not compare equal"
        );
        let mut short = pin_rows.clone();
        short.pop();
        assert!(
            compare_tables(name, &short, &rust_rows).is_err(),
            "{name}: a missing row must not compare equal"
        );
        total += declared;
    }
    assert_eq!(total, 405, "rows in the three pin tables");
}

/// Escape a code point as a one-character pattern valid with and without `u`.
const GUEST_PRELUDE: &str = r"
function pattern(c) {
  var s = String.fromCodePoint(c);
  return '^$\\.*+?()[]{}|/'.indexOf(s) >= 0 ? '\\' + s : s;
}
function check(a, b, flags) {
  var forward = new RegExp(pattern(a), flags).test(String.fromCodePoint(b));
  var backward = new RegExp(pattern(b), flags).test(String.fromCodePoint(a));
  return (forward ? '1' : '0') + (backward ? '1' : '0');
}
var out = [];
";

const BATCH: usize = 50;

#[test]
fn charcase_row_boundaries_agree_with_the_oracle() {
    let started = std::time::Instant::now();
    let mut boundaries = Vec::new();
    for (name, rows) in case_tables_for_pin() {
        // `gxCharCaseFold1` is keyed by the low 16 bits of an astral code
        // point; its rows hold letters in plane 1.
        let plane: u32 = if name == "gxCharCaseFold1" {
            0x1_0000
        } else {
            0
        };
        for (code, count, _, _) in rows {
            let first = plane + u32::from(code);
            let last = first + u32::from(count) - 1;
            boundaries.extend([first, last, last + 1]);
        }
    }
    let mut cases = Vec::new();
    for &point in &boundaries {
        for (flags, unicode) in [("i", false), ("iu", true)] {
            let canonical = case_canonicalize(i64::from(point), unicode);
            let canonical = u32::try_from(canonical).expect("a code point");
            cases.push((point, canonical, flags));
        }
    }

    let mut programs = 0;
    for batch in cases.chunks(BATCH) {
        let mut source = String::from(GUEST_PRELUDE);
        for (point, canonical, flags) in batch {
            source.push_str(&format!(
                "out.push(check(0x{point:X}, 0x{canonical:X}, '{flags}'));\n"
            ));
        }
        source.push_str("out.join(',')");
        let run = dual_run(&source).expect("pinned XS oracle is available");
        programs += 1;
        assert_eq!(
            run.agreement,
            Agreement::BothComplete,
            "oracle_error={:?}, ironhorse_halt={:?}",
            run.oracle_error,
            run.ironhorse_halt
        );
        if !run.result_agrees {
            let oracle: Vec<&str> = run.oracle_result.split(',').collect();
            let ironhorse: Vec<&str> = run.ironhorse_result.split(',').collect();
            let diverging: Vec<String> = batch
                .iter()
                .zip(oracle.iter().zip(&ironhorse))
                .filter(|(_, (o, i))| o != i)
                .map(|((point, canonical, flags), (o, i))| {
                    format!("U+{point:04X} ~ U+{canonical:04X} /{flags}: oracle {o}, ironhorse {i}")
                })
                .collect();
            panic!(
                "case folding diverges from the pin:\n{}",
                diverging.join("\n")
            );
        }
    }
    eprintln!(
        "charcase pin: {} boundary points, {} pairs, {programs} programs, {:?}",
        boundaries.len(),
        cases.len(),
        started.elapsed()
    );
    assert_eq!(cases.len(), 405 * 3 * 2, "boundary pairs checked");
}
