#![forbid(unsafe_code)]

use std::io::Write;

const NAN: u64 = 0x7ff8_0000_0000_0000;
const INFINITY: u64 = f64::INFINITY.to_bits();
const SIGN: u64 = 1 << 63;

// req: NUMPREFIX-TRIM-1
pub fn trim_start(input: &[u16]) -> &[u16] {
    let start = input
        .iter()
        .position(|unit| {
            !matches!(
                unit,
                0x0009..=0x000d
                    | 0x0020
                    | 0x00a0
                    | 0x1680
                    | 0x2000..=0x200a
                    | 0x2028
                    | 0x2029
                    | 0x202f
                    | 0x205f
                    | 0x3000
                    | 0xfeff
            )
        })
        .unwrap_or(input.len());
    &input[start..]
}

// req: NUMPREFIX-INTEGER-1, NUMPREFIX-FLOAT-1
fn split_sign(input: &[u16]) -> (u64, &[u16]) {
    match input {
        [0x2b, rest @ ..] => (0, rest),
        [0x2d, rest @ ..] => (SIGN, rest),
        _ => (0, input),
    }
}

// req: NUMPREFIX-INTEGER-1
fn radix_digit(unit: u16) -> Option<u64> {
    match unit {
        0x30..=0x39 => Some(u64::from(unit - 0x30)),
        0x41..=0x5a => Some(u64::from(unit - 0x41) + 10),
        0x61..=0x7a => Some(u64::from(unit - 0x61) + 10),
        _ => None,
    }
}

// req: NUMPREFIX-INTEGER-1, NUMPREFIX-SPACE-1
pub fn parse_int(trimmed: &[u16], radix: i32) -> u64 {
    let (sign, mut input) = split_sign(trimmed);
    let mut base = if radix == 0 { 10 } else { radix };
    if matches!(radix, 0 | 16) {
        if let [0x30, 0x78 | 0x58, rest @ ..] = input {
            input = rest;
            base = 16;
        }
    }
    if !(2..=36).contains(&base) {
        return NAN;
    }
    let base = base as u64;

    let mut magnitude = [0_u64; 16];
    let mut has_digit = false;
    for &unit in input {
        let Some(digit) = radix_digit(unit).filter(|&digit| digit < base) else {
            break;
        };
        has_digit = true;
        let mut carry = u128::from(digit);
        for limb in &mut magnitude {
            let product = u128::from(*limb) * u128::from(base) + carry;
            *limb = product as u64;
            carry = product >> 64;
        }
        // A nonzero carry puts the magnitude at or above 2^1024.
        if carry != 0 {
            return sign | INFINITY;
        }
    }
    if has_digit {
        sign | round_integer(&magnitude)
    } else {
        NAN
    }
}

// req: NUMPREFIX-INTEGER-1, NUMPREFIX-SPACE-1
fn round_integer(magnitude: &[u64; 16]) -> u64 {
    let Some(top) = magnitude.iter().rposition(|&limb| limb != 0) else {
        return 0;
    };
    let width = top * 64 + (64 - magnitude[top].leading_zeros()) as usize;
    if width <= 53 {
        return (magnitude[0] as f64).to_bits();
    }

    let bit = |index: usize| (magnitude[index / 64] >> (index % 64)) & 1;
    let discarded = width - 53;
    let mut significand = 0;
    for index in (discarded..width).rev() {
        significand = (significand << 1) | bit(index);
    }
    if bit(discarded - 1) != 0
        && (significand & 1 != 0 || (0..discarded - 1).any(|index| bit(index) != 0))
    {
        significand += 1;
    }

    // Adding the implicit leading bit to one less than the biased exponent
    // encodes the normal value. A carry out of the significand increments the
    // exponent, including at the 1024-bit overflow midpoint.
    (((width as u64 - 1 + 1023) - 1) << 52) + significand
}

const RETAINED_DIGITS: usize = 800;

// req: NUMPREFIX-FLOAT-1
fn decimal_digit(unit: u16) -> Option<u8> {
    match unit {
        0x30..=0x39 => Some(unit as u8),
        _ => None,
    }
}

// req: NUMPREFIX-FLOAT-1, NUMPREFIX-SPACE-1
fn decimal_exponent(input: &[u16], limit: u128) -> i128 {
    let [0x65 | 0x45, rest @ ..] = input else {
        return 0;
    };
    let (sign, digits) = split_sign(rest);
    let mut magnitude = 0_u128;
    for digit in digits.iter().map_while(|&unit| decimal_digit(unit)) {
        magnitude = (10 * magnitude + u128::from(digit - b'0')).min(limit);
    }
    // An absent digit leaves the exponent at zero, as if there were no e.
    if sign == 0 {
        magnitude as i128
    } else {
        -(magnitude as i128)
    }
}

// req: NUMPREFIX-FLOAT-1, NUMPREFIX-ROUND-1, NUMPREFIX-SPACE-1
pub fn parse_float(trimmed: &[u16]) -> u64 {
    let (sign, input) = split_sign(trimmed);
    const INFINITY_TOKEN: [u16; 8] = [0x49, 0x6e, 0x66, 0x69, 0x6e, 0x69, 0x74, 0x79];
    if input.starts_with(&INFINITY_TOKEN) {
        return sign | INFINITY;
    }

    let mut digits = [0; RETAINED_DIGITS + 1];
    let mut retained = 0;
    let mut discarded_nonzero = false;
    let mut digit_count = 0;
    let mut first_nonzero = None;
    let mut decimal_point = None;
    let mut suffix = &input[input.len()..];
    for (index, &unit) in input.iter().enumerate() {
        if unit == 0x2e && decimal_point.is_none() {
            decimal_point = Some(digit_count);
            continue;
        }
        let Some(digit) = decimal_digit(unit) else {
            suffix = &input[index..];
            break;
        };
        if digit != b'0' && first_nonzero.is_none() {
            first_nonzero = Some(digit_count);
        }
        digit_count += 1;
        if first_nonzero.is_some() {
            if retained < RETAINED_DIGITS {
                digits[retained] = digit;
                retained += 1;
            } else {
                discarded_nonzero |= digit != b'0';
            }
        }
    }
    if digit_count == 0 {
        return NAN;
    }
    let Some(first_nonzero) = first_nonzero else {
        return sign;
    };

    // The decimal point and first nonzero positions can cancel an exponent
    // by at most the input length. Count in i128 to cover the entire slice
    // domain even on a 64-bit target, including the margin used for clamping.
    let exponent = decimal_exponent(suffix, input.len() as u128 + 400);
    let order = exponent + decimal_point.unwrap_or(digit_count) as i128 - first_nonzero as i128 - 1;
    if order < -324 {
        return sign;
    }
    if order > 308 {
        return sign | INFINITY;
    }

    // req: NUMPREFIX-ROUND-1, NUMPREFIX-SPACE-1
    // Every rounding boundary has at most 800 significant decimal digits.
    // Any nonzero tail is therefore rounding-equivalent to a single 1 in
    // the first discarded position: both values are strictly between the
    // same consecutive 800-digit truncation points. A zero tail preserves
    // the exact retained value, including any midpoint tie.
    if discarded_nonzero {
        digits[retained] = b'1';
        retained += 1;
    }
    let scale = order - retained as i128 + 1;
    let mut text = [0; RETAINED_DIGITS + 8];
    text[..retained].copy_from_slice(&digits[..retained]);
    let capacity = text.len();
    let mut tail = &mut text[retained..];
    write!(&mut tail, "e{scale}").expect("fixed buffer holds the bounded exponent");
    let length = capacity - tail.len();
    let decimal = str::from_utf8(&text[..length]).expect("decimal notation is ASCII");
    // The rounded result determines the specified 20-digit endpoint choice,
    // so rounding the equivalent bounded decimal gives the same result.
    sign | decimal
        .parse::<f64>()
        .expect("constructed decimal is valid")
        .to_bits()
}
