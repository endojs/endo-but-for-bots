//! Number-to-string conversion shared by Script compilation and execution.

fn legacy_decimal(value: f64) -> String {
    if value.is_nan() {
        "NaN".into()
    } else if value == f64::INFINITY {
        "Infinity".into()
    } else if value == f64::NEG_INFINITY {
        "-Infinity".into()
    } else if value == 0.0 {
        "0".into()
    } else if value.abs() >= 1e21 || value.abs() < 1e-6 {
        let exponent = format!("{value:e}");
        if let Some((number, power)) = exponent.split_once('e') {
            if !power.starts_with('-') {
                return format!("{number}e+{power}");
            }
        }
        exponent
    } else {
        value.to_string()
    }
}

pub(crate) fn decimal(value: f64, profile: crate::compiler::ScriptProfile) -> String {
    let mut text = legacy_decimal(value);
    if !profile.has_object_methods() {
        return text;
    }
    if let Some(index) = decimal_tie(value, &text) {
        let digit = text.as_bytes()[index];
        text.replace_range(index..index + 1, &char::from(digit - 1).to_string());
    }
    text
}

fn decimal_tie(value: f64, text: &str) -> Option<usize> {
    let (mantissa, exponent) = match text.split_once('e') {
        Some((mantissa, exponent)) => (mantissa, exponent.parse::<i32>().ok()?),
        None => (text, 0),
    };
    let index = mantissa.len().checked_sub(1)?;
    if !matches!(mantissa.as_bytes()[index], b'1' | b'3' | b'5' | b'7' | b'9') {
        return None;
    }

    // Rust's shortest formatting rounds exact decimal midpoints away from zero.
    // In that case ECMAScript chooses the even coefficient instead.
    let fraction = mantissa
        .split_once('.')
        .map_or(0, |(_, digits)| digits.len());
    let power = exponent - fraction as i32;
    let coefficient = mantissa
        .bytes()
        .filter(u8::is_ascii_digit)
        .fold(0u128, |digits, digit| {
            digits * 10 + u128::from(digit - b'0')
        });
    let midpoint = coefficient * 2 - 1;
    let factor = 5u128.checked_pow(power.unsigned_abs())?;
    let midpoint = if power >= 0 {
        midpoint.checked_mul(factor)?
    } else {
        if midpoint % factor != 0 {
            return None;
        }
        midpoint / factor
    };

    let bits = value.abs().to_bits();
    let biased = ((bits >> 52) & 0x7ff) as i32;
    let mut binary = bits & ((1 << 52) - 1);
    if biased != 0 {
        binary |= 1 << 52;
    }
    let binary_power = biased.max(1) - 1075;
    let midpoint_zeroes = midpoint.trailing_zeros();
    let binary_zeroes = binary.trailing_zeros();
    (midpoint >> midpoint_zeroes == u128::from(binary >> binary_zeroes)
        && power - 1 + midpoint_zeroes as i32 == binary_power + binary_zeroes as i32)
        .then_some(index)
}
