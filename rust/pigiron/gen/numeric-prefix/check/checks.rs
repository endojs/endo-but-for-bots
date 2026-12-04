#![forbid(unsafe_code)]

use pigiron_numeric_prefix::{parse_float, parse_int, trim_start};

const NAN: u64 = 0x7ff8_0000_0000_0000;
const SIGN: u64 = 1 << 63;
type Verdict = Result<(), &'static str>;

#[track_caller]
fn check(condition: bool) -> Verdict {
    if condition {
        Ok(())
    } else {
        eprintln!(
            "Behavioral verdict failed at {}",
            std::panic::Location::caller()
        );
        Err("specgraph assertion")
    }
}

fn units(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn i(s: &str, radix: i32) -> u64 {
    parse_int(trim_start(&units(s)), radix)
}

fn f(s: &str) -> u64 {
    parse_float(trim_start(&units(s)))
}

fn whitespace(unit: u16) -> bool {
    matches!(
        unit,
        0x0009..=0x000d | 0x0020 | 0x00a0 | 0x1680 | 0x2000..=0x200a
            | 0x2028 | 0x2029 | 0x202f | 0x205f | 0x3000 | 0xfeff
    )
}

// Vector literals extracted from the node; UTF-16 surrogate vectors use explicit code units.
const INTEGER_PREFIX_VECTORS: &[(&str, i32, u64)] = &[
    ("0x10", 0, 16.0_f64.to_bits()),
    ("0x10", 10, 0.0_f64.to_bits()),
    ("0x10", 16, 16.0_f64.to_bits()),
    ("0x10", 36, 42804.0_f64.to_bits()),
    ("0b11", 0, 0.0_f64.to_bits()),
    ("08", 0, 8.0_f64.to_bits()),
];
const INTEGER_DOMAIN_VECTORS: &[(&str, i32, u64)] = &[
    ("zZ!", 36, 1295.0_f64.to_bits()),
    ("12", -1, NAN),
    ("12", 1, NAN),
    ("12", 37, NAN),
    ("-0x", 0, NAN),
    ("-000z", 10, SIGN),
];
const INTEGER_ROUND_VECTORS: &[(&str, i32, u64)] = &[
    ("9007199254740993", 10, 9007199254740992.0_f64.to_bits()),
    (
        "1121202011211211122211100012101122",
        3,
        9007199254740996.0_f64.to_bits(),
    ),
    ("2gosa7pa2gz", 36, 9007199254740996.0_f64.to_bits()),
];
const FLOAT_PREFIX_VECTORS: &[(&str, u64)] = &[
    (".1e+2tail", 10.0_f64.to_bits()),
    ("1.e-", 1.0_f64.to_bits()),
    ("-Infinitymore", f64::NEG_INFINITY.to_bits()),
    ("infinity", NAN),
    ("0x10", 0.0_f64.to_bits()),
    ("1_2", 1.0_f64.to_bits()),
    ("+.e0", NAN),
    ("1e+ 2", 1.0_f64.to_bits()),
];
const FLOAT_RANGE_VECTORS: &[(&str, u64)] = &[
    ("-0.0", SIGN),
    ("-2e-324", SIGN),
    ("3e-324", 1),
    ("1.7976931348623159e308", f64::INFINITY.to_bits()),
];
const ONE_MIDPOINT: &str = "1.00000000000000011102230246251565404236316680908203125";

// check: NUMPREFIX-TRIM-1, NUMPREFIX-INTEGER-1
#[test]
fn trim_maximal_borrowed_suffix() -> Result<(), &'static str> {
    let prefix: Vec<u16> = (0..=u16::MAX).filter(|&unit| whitespace(unit)).collect();
    let suffix = units("-0XfZ");
    let mut input = prefix.clone();
    input.extend_from_slice(&suffix);
    let result = trim_start(&input);
    check(result == suffix)?;
    check(std::ptr::eq(result, &input[prefix.len()..]))?;
    check(parse_int(result, 0) == (-15.0_f64).to_bits())?;
    check(trim_start(&prefix).is_empty())?;
    check(trim_start(&[]).is_empty())
}

// check: NUMPREFIX-TRIM-1
#[test]
fn trim_exact_code_unit_domain() -> Result<(), &'static str> {
    for unit in 0..=u16::MAX {
        let input = [unit, u16::from(b'1'), 0x0009];
        let expected = &input[usize::from(whitespace(unit))..];
        check(std::ptr::eq(trim_start(&input), expected))?;
    }
    Ok(())
}

// check: NUMPREFIX-TRIM-1, NUMPREFIX-FLOAT-1
#[test]
fn trim_exclusions_and_direct_parser_contract() -> Result<(), &'static str> {
    for unit in [0x0085, 0x180e, 0x200b, 0xd800] {
        check(parse_float(trim_start(&[unit, 0x0031, 0x0032])) == NAN)?;
    }
    check(parse_float(trim_start(&[0x0031, 0x0032, 0xd800, 0x0033])) == 12.0_f64.to_bits())?;
    for unit in (0..=u16::MAX).filter(|&unit| whitespace(unit)) {
        let input = [unit, u16::from(b'1')];
        check(parse_int(&input, 0) == NAN && parse_float(&input) == NAN)?;
    }
    Ok(())
}

// check: NUMPREFIX-INTEGER-1
#[test]
fn integer_prefix_vectors() -> Result<(), &'static str> {
    for &(input, radix, expected) in INTEGER_PREFIX_VECTORS.iter().chain(INTEGER_DOMAIN_VECTORS) {
        check(i(input, radix) == expected)?;
    }
    Ok(())
}

// check: NUMPREFIX-INTEGER-1
#[test]
fn integer_exact_rounding_vectors() -> Result<(), &'static str> {
    for &(input, radix, expected) in INTEGER_ROUND_VECTORS {
        check(i(input, radix) == expected)?;
    }
    Ok(())
}

// check: NUMPREFIX-INTEGER-1, NUMPREFIX-SPACE-1
#[test]
fn integer_overflow_midpoint_and_neighbors() -> Result<(), &'static str> {
    let at = format!("{}c{}", "f".repeat(13), "0".repeat(242));
    let below = format!("{}b{}", "f".repeat(13), "f".repeat(242));
    let above = format!("{}1", &at[..at.len() - 1]);
    for (input, expected) in [
        (below, f64::MAX.to_bits()),
        (at, f64::INFINITY.to_bits()),
        (above, f64::INFINITY.to_bits()),
    ] {
        check(i(&input, 16) == expected)?;
        check(i(&format!("-0X{input}"), 0) == expected | SIGN)?;
    }
    let overflowing = "Z".repeat(100_000);
    check(i(&overflowing, 36) == f64::INFINITY.to_bits())?;
    check(i(&format!("-{}1", "0".repeat(100_000)), 2) == (-1.0_f64).to_bits())
}

// check: NUMPREFIX-FLOAT-1
#[test]
fn float_prefix_vectors_and_ascii_grammar() -> Result<(), &'static str> {
    for &(input, expected) in FLOAT_PREFIX_VECTORS.iter().chain(FLOAT_RANGE_VECTORS) {
        check(f(input) == expected)?;
    }
    for input in [
        "", "+", "-", ".", "++1", "--1", "+ 1", "−1", "１", "١", "Infin", "INFINITY",
    ] {
        check(f(input) == NAN)?;
    }
    for (input, expected) in [
        ("1.E+2!", 100.0),
        ("+.1", 0.1),
        ("000.125.8", 0.125),
        ("-0E+99999", -0.0),
        ("+Infinity!", f64::INFINITY),
        ("1e−2", 1.0),
        ("1e-1e2", 0.1),
        ("1e２", 1.0),
    ] {
        check(f(input) == expected.to_bits())?;
    }
    Ok(())
}

// Decimal digits, least significant first. Multiplication by a small factor
// constructs exact terminating decimal spellings of powers of two.
fn decimal_multiply(digits: &mut Vec<u8>, factor: u8) {
    let mut carry = 0;
    for digit in digits.iter_mut() {
        let value = *digit * factor + carry;
        *digit = value % 10;
        carry = value / 10;
    }
    while carry != 0 {
        digits.push(carry % 10);
        carry /= 10;
    }
}

fn decimal_text(digits: &[u8]) -> String {
    digits
        .iter()
        .rev()
        .map(|&digit| char::from(b'0' + digit))
        .collect()
}

fn zero_midpoint() -> String {
    let mut digits = vec![1];
    for _ in 0..1075 {
        decimal_multiply(&mut digits, 5);
    }
    format!("0.{:0>1075}", decimal_text(&digits))
}

// check: NUMPREFIX-FLOAT-1, NUMPREFIX-ROUND-1, NUMPREFIX-SPACE-1
#[test]
fn decimal_rounding_vector_midpoints_and_discarded_tail() -> Result<(), &'static str> {
    let zero_midpoint = zero_midpoint();
    for (midpoint, lower) in [(ONE_MIDPOINT, 0x3ff0_0000_0000_0000), (&zero_midpoint, 0)] {
        let above = format!("{midpoint}{}1", "0".repeat(800));
        let mut below = midpoint[..midpoint.len() - 1].to_owned();
        let last_digit = midpoint.as_bytes()[midpoint.len() - 1];
        below.push(char::from(last_digit - 1));
        below.push_str(&"9".repeat(801));
        for (input, expected) in [(midpoint, lower), (&above, lower + 1), (&below, lower)] {
            check(f(input) == expected)?;
            check(f(&format!("-{input}")) == expected | SIGN)?;
        }
    }
    Ok(())
}

fn decimal_difference(left: &mut Vec<u8>, right: &[u8]) {
    let mut borrow = 0;
    for (index, digit) in left.iter_mut().enumerate() {
        let value = *digit as i8 - right.get(index).copied().unwrap_or(0) as i8 - borrow;
        borrow = i8::from(value < 0);
        *digit = (value + borrow * 10) as u8;
    }
}

// check: NUMPREFIX-FLOAT-1, NUMPREFIX-ROUND-1, NUMPREFIX-SPACE-1
#[test]
fn decimal_overflow_midpoint_and_neighbors() -> Result<(), &'static str> {
    let mut power = vec![1];
    for _ in 0..970 {
        decimal_multiply(&mut power, 2);
    }
    let mut midpoint = power.clone();
    for _ in 970..1024 {
        decimal_multiply(&mut midpoint, 2);
    }
    decimal_difference(&mut midpoint, &power);
    let midpoint_text = decimal_text(&midpoint);
    let above = format!("{midpoint_text}.{}1", "0".repeat(800));
    decimal_difference(&mut midpoint, &[1]);
    let below = format!("{}.{}", decimal_text(&midpoint), "9".repeat(801));
    check(f(&below) == f64::MAX.to_bits())?;
    check(f(&midpoint_text) == f64::INFINITY.to_bits())?;
    check(f(&above) == f64::INFINITY.to_bits())?;
    check(f(&format!("-{below}")) == (-f64::MAX).to_bits())?;
    check(f(&format!("-{midpoint_text}")) == f64::NEG_INFINITY.to_bits())
}

// check: NUMPREFIX-FLOAT-1, NUMPREFIX-SPACE-1
#[test]
fn long_significands_and_exponents_cancel_in_both_directions() -> Result<(), &'static str> {
    for length in [100_000, 800_000] {
        let zeros = "0".repeat(length);
        let nines = "9".repeat(length);
        check(f(&format!("1{zeros}e-{length}")) == 1.0_f64.to_bits())?;
        check(f(&format!("0.{zeros}125e+{length}")) == 0.125_f64.to_bits())?;
        check(f(&format!("-125{zeros}e-{length}")) == (-125.0_f64).to_bits())?;
        check(f(&format!("-0.{zeros}125e+{length}")) == (-0.125_f64).to_bits())?;
        check(f(&format!("-1e{nines}")) == f64::NEG_INFINITY.to_bits())?;
        check(f(&format!("-1e-{nines}")) == SIGN)?;
        check(f(&format!("-0e+{nines}")) == SIGN)?;
        check(f(&format!("1e+{zeros}1")) == 10.0_f64.to_bits())?;
    }
    Ok(())
}

fn random(state: &mut u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}

fn radix_text(mut value: u128, radix: u8, uppercase: bool) -> String {
    let alphabet = if uppercase {
        b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ"
    } else {
        b"0123456789abcdefghijklmnopqrstuvwxyz"
    };
    let mut reverse = Vec::new();
    loop {
        reverse.push(alphabet[(value % u128::from(radix)) as usize]);
        value /= u128::from(radix);
        if value == 0 {
            break;
        }
    }
    reverse.into_iter().rev().map(char::from).collect()
}

// check: NUMPREFIX-INTEGER-1
#[test]
fn integer_radix_roundtrip_and_prefix_termination() -> Result<(), &'static str> {
    let mut state = 0xec2e_59bf_8f55_aac3;
    for radix in 2..=36 {
        let invalid_digit = if radix == 36 {
            '!'
        } else {
            char::from(b"0123456789abcdefghijklmnopqrstuvwxyz"[usize::from(radix)])
        };
        for index in 0..128 {
            let value = match index {
                0 => 0,
                1..=16 => (1_u128 << 53) + index - 8,
                _ => u128::from(random(&mut state)) << 64 | u128::from(random(&mut state)),
            };
            let negative = index % 2 == 0;
            let sign = if negative { "-" } else { "+" };
            let text = radix_text(value, radix, index % 3 == 0);
            let expected = (value as f64).to_bits() | if negative { SIGN } else { 0 };
            let typed_radix = i32::from(radix);
            check(i(&format!("{sign}{text}{invalid_digit}01"), typed_radix) == expected)?;
            check(i(&format!("{sign}{invalid_digit}{text}"), typed_radix) == NAN)?;
            check(i(&format!("{sign} {text}"), typed_radix) == NAN)?;
            if radix == 10 {
                check(i(&format!("{sign}{text}!"), 0) == expected)?;
            }
            if radix == 16 {
                let prefixed = format!("{sign}0x{text}!");
                check(i(&prefixed, 0) == expected && i(&prefixed, 16) == expected)?;
            }
        }
    }
    for radix in [i32::MIN, -36, -2, 1, 37, i32::MAX] {
        check(i("0x10", radix) == NAN)?;
    }
    for text in ["", "+", "-", "--1", "++1", "+-1", "１", "١", "−1"] {
        check(i(text, 0) == NAN)?;
    }
    Ok(())
}

fn decimal_digits(state: &mut u64, length: usize) -> String {
    (0..length)
        .map(|_| char::from(b'0' + (random(state) % 10) as u8))
        .collect()
}

fn oracle_float(accepted: &str) -> Result<u64, &'static str> {
    accepted
        .parse::<f64>()
        .map(f64::to_bits)
        .map_err(|_| "decimal oracle rejected generated valid prefix")
}

// check: NUMPREFIX-FLOAT-1, NUMPREFIX-ROUND-1
#[test]
fn decimal_random_prefixes_against_whole_number_oracle() -> Result<(), &'static str> {
    let mut state = 0xab37_f720_cda6_5ccf;
    for index in 0..2500 {
        let sign = ["", "+", "-"][index % 3];
        let left_length = (random(&mut state) % 70 + 1) as usize;
        let right_length = (random(&mut state) % 900 + 1) as usize;
        let left = decimal_digits(&mut state, left_length);
        let right = decimal_digits(&mut state, right_length);
        let significand = match index % 4 {
            0 => format!("{sign}{left}"),
            1 => format!("{sign}{left}."),
            2 => format!("{sign}.{right}"),
            _ => format!("{sign}{left}.{right}"),
        };
        let letter = if index % 2 == 0 { 'e' } else { 'E' };
        let exponent = (random(&mut state) % 800) as i32 - 400;
        let accepted = format!("{significand}{letter}{exponent:+}");
        let suffix = ["!", "_e+1", ".3", "∞", " 1"][index % 5];
        let text = format!("{accepted}{suffix}");
        check(f(&text) == oracle_float(&accepted)?)?;

        let incomplete = ["e", "E+", "e-", "E--2", "e+ 2"][index % 5];
        check(f(&format!("{significand}{incomplete}")) == oracle_float(&significand)?)?;

        let mut invalid = units(sign);
        invalid.push([0x0085, 0x00b2, 0x0660, 0xdfff, 0xff10][index % 5]);
        invalid.extend(units(&left));
        check(parse_float(&invalid) == NAN)?;
    }
    Ok(())
}

// check: NUMPREFIX-FLOAT-1, NUMPREFIX-ROUND-1
#[test]
fn decimal_tie_between_odd_and_even_rounds_up() -> Result<(), &'static str> {
    let midpoint = "1.00000000000000033306690738754696212708950042724609375";
    let below = "1.000000000000000333066907387546962127089500427246093749";
    check(f(midpoint) == 0x3ff0_0000_0000_0002)?;
    check(f(below) == 0x3ff0_0000_0000_0001)?;
    check(f(&format!("-{midpoint}")) == 0xbff0_0000_0000_0002)
}

// check: NUMPREFIX-FLOAT-1, NUMPREFIX-ROUND-1, NUMPREFIX-SPACE-1
#[test]
fn decimal_transition_from_subnormal_to_normal() -> Result<(), &'static str> {
    // The boundary is (2^53 - 1) * 2^-1075, with the even neighbor normal.
    let mut half_unit = vec![1];
    for _ in 0..1075 {
        decimal_multiply(&mut half_unit, 5);
    }
    let mut digits = half_unit.clone();
    for _ in 0..53 {
        decimal_multiply(&mut digits, 2);
    }
    decimal_difference(&mut digits, &half_unit);
    let midpoint = format!("0.{:0>1075}", decimal_text(&digits));
    decimal_difference(&mut digits, &[1]);
    let below = format!("0.{:0>1075}{}", decimal_text(&digits), "9".repeat(801));
    let above = format!("{midpoint}{}1", "0".repeat(800));
    let first_normal = f64::MIN_POSITIVE.to_bits();
    for (input, expected) in [
        (&below, first_normal - 1),
        (&midpoint, first_normal),
        (&above, first_normal),
    ] {
        check(f(input) == expected)?;
        check(f(&format!("-{input}")) == expected | SIGN)?;
    }
    Ok(())
}
