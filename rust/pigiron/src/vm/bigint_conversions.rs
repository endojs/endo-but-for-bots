//! Metered numeric and text conversions for the BigInt object profile.

use pigiron_bigint_representation::{self as representation, Payload};

use crate::{
    compiler::bigint_literal::MAX_BIGINT_PAYLOAD,
    heap::BigInt,
    store::{problem, StoreErrorKind, StoreGroup},
};

use super::{invalid_code, values::js_space, Stop, Vm, VmResult, MAX_STRING_UNITS};

mod comparison;

const MAX_MAGNITUDE_BITS: u64 = (MAX_BIGINT_PAYLOAD as u64 - 1) * 8;
const FRACTION_BITS: u32 = 52;
const FRACTION_MASK: u64 = (1 << FRACTION_BITS) - 1;
const HIDDEN_BIT: u64 = 1 << FRACTION_BITS;
const EXPONENT_BIAS: i32 = 1023;

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn number_to_bigint(&mut self, value: f64) -> VmResult<BigInt> {
        number_to_bigint(value, |work| self.charge(work))
    }

    pub(super) fn bigint_to_number(&mut self, value: &BigInt) -> VmResult<f64> {
        bigint_to_number(value, |work| self.charge(work))
    }

    pub(super) fn parse_bigint_string(&mut self, units: &[u16]) -> VmResult<BigInt> {
        parse_bigint_string(units, |work| self.charge(work))
    }

    pub(super) fn compare_bigint_string(
        &mut self,
        left: &BigInt,
        right: &[u16],
    ) -> VmResult<Option<core::cmp::Ordering>> {
        comparison::compare(left, right, |work| self.charge(work))
    }

    pub(super) fn bigint_resize(
        &mut self,
        value: &BigInt,
        bits: u64,
        signed: bool,
    ) -> VmResult<BigInt> {
        bigint_resize(value, bits, signed, |work| self.charge(work))
    }

    pub(super) fn bigint_radix(&mut self, value: &BigInt, radix: u8) -> VmResult<Vec<u16>> {
        if radix == 10 {
            return self.bigint_decimal(value);
        }
        bigint_radix(value, radix, |work| self.charge(work))
    }
}

fn buffer<T>(width: usize) -> VmResult<Vec<T>> {
    let mut result = Vec::new();
    result.try_reserve_exact(width).map_err(|_| {
        problem(
            StoreErrorKind::Storage,
            "BigInt conversion allocation failed",
        )
    })?;
    Ok(result)
}

fn payload(value: &BigInt) -> VmResult<Payload<'_>> {
    representation::view_payload(value)
        .map_err(|_| invalid_code("noncanonical BigInt conversion operand"))
}

fn magnitude_bits(bytes: &[u8]) -> u64 {
    bytes.first().map_or(0, |first| {
        bytes.len() as u64 * 8 - u64::from(first.leading_zeros())
    })
}

fn export_limbs(
    negative: bool,
    limbs: &[u32],
    debit: &mut impl FnMut(u64) -> VmResult<()>,
) -> VmResult<BigInt> {
    let view = representation::view_limbs(negative, limbs)
        .map_err(|_| invalid_code("noncanonical BigInt conversion result"))?;
    if view.payload_len() > MAX_BIGINT_PAYLOAD as u64 {
        return Err(Stop::Resource("bigint-magnitude-bytes"));
    }
    debit(view.payload_len() + 1)?;
    let width = view.payload_len() as usize;
    let mut bytes = buffer(width)?;
    bytes.resize(width, 0);
    view.export_window(0, &mut bytes)
        .map_err(|_| invalid_code("invalid prepaid BigInt conversion export"))?;
    Ok(BigInt::from_shared(bytes.into())?)
}

// req: BIGINT-OBJECT-CALL-1, BIGINT-OBJECT-WORK-1
fn number_to_bigint(value: f64, mut debit: impl FnMut(u64) -> VmResult<()>) -> VmResult<BigInt> {
    debit(1)?;
    if !value.is_finite() || value.fract() != 0.0 {
        return Err(Stop::RANGE_ERROR);
    }
    if value == 0.0 {
        return export_limbs(false, &[], &mut debit);
    }

    let bits = value.to_bits();
    // A nonzero integral binary64 is normal and its unbiased exponent is nonnegative.
    let exponent = ((bits >> FRACTION_BITS) & 0x7ff) as u32 - EXPONENT_BIAS as u32;
    let significand = (bits & FRACTION_MASK) | HIDDEN_BIT;
    let integer = significand >> FRACTION_BITS.saturating_sub(exponent);
    let shift = exponent.saturating_sub(FRACTION_BITS);
    let width = (exponent + 1).div_ceil(32) as usize;
    debit(4 * width as u64)?;
    let mut limbs = buffer(width)?;
    limbs.resize(width, 0);
    let lane = u128::from(integer) << (shift % 32);
    for (index, limb) in limbs[(shift / 32) as usize..].iter_mut().enumerate() {
        // A 53-bit significand plus the sub-limb shift spans at most three limbs.
        *limb = (lane >> (32 * index)) as u32;
    }
    export_limbs(bits >> 63 != 0, &limbs, &mut debit)
}

fn be_bit(bytes: &[u8], index: usize) -> u64 {
    u64::from((bytes[index / 8] >> (7 - index % 8)) & 1)
}

// req: BIGINT-OBJECT-NUMBER-1, BIGINT-OBJECT-WORK-1
fn bigint_to_number(value: &BigInt, mut debit: impl FnMut(u64) -> VmResult<()>) -> VmResult<f64> {
    debit(1)?;
    let view = payload(value)?;
    let magnitude = &view.as_bytes()[1..];
    let count = magnitude_bits(magnitude);
    if count == 0 {
        return Ok(0.0);
    }
    let sign = u64::from(view.is_negative()) << 63;
    if count > 1024 {
        return Ok(f64::from_bits(sign | f64::INFINITY.to_bits()));
    }
    debit(magnitude.len() as u64)?;
    let padding = magnitude[0].leading_zeros() as usize;
    let selected = count.min(u64::from(FRACTION_BITS) + 1) as usize;
    let mut significand = 0;
    for index in padding..padding + selected {
        significand = (significand << 1) | be_bit(magnitude, index);
    }
    if count <= u64::from(FRACTION_BITS) + 1 {
        // All integers at this width are exactly representable.
        let rounded = significand as f64;
        return Ok(f64::from_bits(sign | rounded.to_bits()));
    }

    let mut exponent = count - 1 + EXPONENT_BIAS as u64;
    let halfway = padding + selected;
    let round = be_bit(magnitude, halfway);
    let sticky = (halfway + 1..magnitude.len() * 8).any(|index| be_bit(magnitude, index) != 0);
    if round != 0 && (sticky || significand & 1 != 0) {
        significand += 1;
        if significand > (HIDDEN_BIT | FRACTION_MASK) {
            exponent += 1;
            significand = HIDDEN_BIT;
        }
    }
    Ok(f64::from_bits(
        sign | (exponent << FRACTION_BITS) | (significand & FRACTION_MASK),
    ))
}

fn space(unit: u16) -> bool {
    char::from_u32(u32::from(unit)).is_some_and(js_space)
}

fn digit(unit: u16, radix: u32) -> VmResult<u32> {
    char::from_u32(u32::from(unit))
        .and_then(|character| character.to_digit(radix))
        .ok_or(Stop::SYNTAX_ERROR)
}

struct IntegerText<'a> {
    negative: bool,
    radix: u32,
    digits: &'a [u16],
}

fn integer_text(mut units: &[u16]) -> VmResult<IntegerText<'_>> {
    while units.first().copied().is_some_and(space) {
        units = &units[1..];
    }
    while units.last().copied().is_some_and(space) {
        units = &units[..units.len() - 1];
    }
    let (negative, radix, digits) = match units {
        [43, digits @ ..] => (false, 10, digits),
        [45, digits @ ..] => (true, 10, digits),
        [48, 66 | 98, digits @ ..] => (false, 2, digits),
        [48, 79 | 111, digits @ ..] => (false, 8, digits),
        [48, 88 | 120, digits @ ..] => (false, 16, digits),
        digits => (false, 10, digits),
    };
    if digits.is_empty() && !units.is_empty() {
        return Err(Stop::SYNTAX_ERROR);
    }

    let mut first = None;
    for (index, &unit) in digits.iter().enumerate() {
        if digit(unit, radix)? != 0 && first.is_none() {
            first = Some(index);
        }
    }
    Ok(IntegerText {
        negative,
        radix,
        digits: &digits[first.unwrap_or(digits.len())..],
    })
}

fn decimal_width(digit_count: u64) -> u64 {
    (10 * digit_count).div_ceil(3)
}

fn import_decimal_digits(digits: &[u16], limbs: &mut [u32]) {
    for chunk in digits.chunks(9) {
        let mut carry = 0;
        for &unit in chunk {
            carry = 10 * carry + u64::from(unit - u16::from(b'0'));
        }
        let base = 10u64.pow(chunk.len() as u32);
        for limb in &mut *limbs {
            carry += u64::from(*limb) * base;
            *limb = carry as u32;
            carry >>= 32;
        }
        debug_assert_eq!(carry, 0, "decimal fits the reserved limbs");
    }
}

// req: BIGINT-OBJECT-CALL-1, BIGINT-OBJECT-WORK-1
fn parse_bigint_string(
    units: &[u16],
    mut debit: impl FnMut(u64) -> VmResult<()>,
) -> VmResult<BigInt> {
    debit(1 + 2 * units.len() as u64)?;
    let IntegerText {
        negative,
        radix,
        digits,
    } = integer_text(units)?;
    if digits.is_empty() {
        return export_limbs(false, &[], &mut debit);
    }

    let digits_count = digits.len() as u64;
    let bits = if radix == 10 {
        decimal_width(digits_count)
    } else {
        digits_count * u64::from(radix.trailing_zeros())
    };
    let width = bits.div_ceil(32);
    let blocked = if radix == 10 {
        digits_count.div_ceil(9)
    } else {
        0
    };
    debit(digits_count + 4 * width + width * blocked)?;
    let mut limbs = buffer(width as usize)?;
    limbs.resize(width as usize, 0);

    if radix == 10 {
        import_decimal_digits(digits, &mut limbs);
    } else {
        let width = radix.trailing_zeros() as usize;
        for (index, &unit) in digits.iter().rev().enumerate() {
            let value = digit(unit, radix)?;
            let offset = index * width;
            let limb = offset / 32;
            let bit = offset % 32;
            limbs[limb] |= value << bit;
            if bit + width > 32 {
                limbs[limb + 1] |= value >> (32 - bit);
            }
        }
    }

    while limbs.last() == Some(&0) {
        limbs.pop();
    }
    export_limbs(negative, &limbs, &mut debit)
}

fn twos_complement(bytes: &mut [u8], top_mask: u8) {
    let mut carry = 1u16;
    for value in bytes.iter_mut() {
        carry += u16::from(!*value);
        *value = carry as u8;
        carry >>= 8;
    }
    *bytes.last_mut().expect("nonempty residue") &= top_mask;
}

// req: BIGINT-OBJECT-STATIC-1, BIGINT-OBJECT-WORK-1
fn bigint_resize(
    value: &BigInt,
    bits: u64,
    signed: bool,
    mut debit: impl FnMut(u64) -> VmResult<()>,
) -> VmResult<BigInt> {
    debit(1)?;
    let view = payload(value)?;
    let negative = view.is_negative();
    let magnitude = &view.as_bytes()[1..];
    let count = magnitude_bits(magnitude);
    if count == 0 || (signed && bits > count) || (!signed && !negative && bits >= count) {
        return Ok(value.clone());
    }
    if bits == 0 {
        return export_limbs(false, &[], &mut debit);
    }
    if bits > MAX_MAGNITUDE_BITS {
        // Only a negative input under unsigned reduction can reach this branch.
        // The result 2^bits - magnitude necessarily occupies bits bits.
        return Err(Stop::Resource("bigint-magnitude-bytes"));
    }

    let width = bits.div_ceil(8) as usize;
    debit(4 * width as u64)?;
    let mut residue = buffer(width)?;
    residue.extend(magnitude.iter().rev().copied().take(width));
    residue.resize(width, 0);
    let high_bit = 1 << ((bits - 1) % 8);
    let top_mask = (u16::from(high_bit) * 2 - 1) as u8;
    *residue.last_mut().expect("nonempty residue") &= top_mask;
    if negative {
        twos_complement(&mut residue, top_mask);
    }
    let negative_result = signed && residue.last().expect("nonempty residue") & high_bit != 0;
    if negative_result {
        twos_complement(&mut residue, top_mask);
    }
    while residue.last() == Some(&0) {
        residue.pop();
    }

    let width = 1 + residue.len();
    debit(width as u64 + 1)?;
    let mut encoded = buffer(width)?;
    encoded.push(u8::from(negative_result));
    encoded.extend(residue.into_iter().rev());
    Ok(BigInt::from_shared(encoded.into())?)
}

fn push_digits(output: &mut Vec<u16>, mut chunk: u32, width: usize, radix: u32) {
    const DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let start = output.len();
    output.resize(start + width, 0);
    for unit in output[start..].iter_mut().rev() {
        *unit = u16::from(DIGITS[(chunk % radix) as usize]);
        chunk /= radix;
    }
}

// req: BIGINT-OBJECT-TEXT-1, BIGINT-OBJECT-WORK-1
fn bigint_radix(
    value: &BigInt,
    radix: u8,
    mut debit: impl FnMut(u64) -> VmResult<()>,
) -> VmResult<Vec<u16>> {
    debug_assert!((2..=36).contains(&radix) && radix != 10);
    let view = payload(value)?;
    let width = view.limb_count();
    if width == 0 {
        debit(2)?;
        return Ok(vec![u16::from(b'0')]);
    }

    debit(4 * width)?;
    let mut magnitude = buffer(width as usize)?;
    magnitude.resize(width as usize, 0);
    view.import_window(0, &mut magnitude)
        .map_err(|_| invalid_code("invalid prepaid BigInt radix import"))?;
    let radix = u32::from(radix);
    let mut base = radix;
    let mut digits = 1;
    while let Some(power) = base.checked_mul(radix) {
        base = power;
        digits += 1;
    }

    // Each chunk accounts for at least floor(log2(base)) bits. Cap scratch
    // at the maximum number of result chunks and one lookahead.
    let capacity = (width * 32)
        .div_ceil(u64::from(base.ilog2()))
        .min(MAX_STRING_UNITS.div_ceil(digits) as u64 + 1);
    debit(4 * capacity)?;
    let mut chunks = buffer(capacity as usize)?;
    let sign = usize::from(view.is_negative());
    while !magnitude.is_empty() {
        debit(width)?;
        let mut carry = 0;
        for limb in magnitude.iter_mut().rev() {
            let combined = (carry << 32) | u64::from(*limb);
            *limb = (combined / u64::from(base)) as u32;
            carry = combined % u64::from(base);
        }
        debit(4)?;
        debug_assert!(chunks.len() < capacity as usize);
        chunks.push(carry as u32);
        if magnitude.last() == Some(&0) {
            magnitude.pop();
        }
        if (chunks.len() - 1) * digits + 1 + sign > MAX_STRING_UNITS {
            return Err(Stop::Resource("string-code-units"));
        }
    }

    let leading = chunks.pop().expect("nonzero magnitude");
    let leading_digits = 1 + leading.ilog(radix) as usize;
    let width = sign + leading_digits + chunks.len() * digits;
    if width > MAX_STRING_UNITS {
        return Err(Stop::Resource("string-code-units"));
    }
    debit(2 * width as u64)?;
    let mut output = buffer(width)?;
    if sign != 0 {
        output.push(u16::from(b'-'));
    }
    push_digits(&mut output, leading, leading_digits, radix);
    for chunk in chunks.into_iter().rev() {
        push_digits(&mut output, chunk, digits, radix);
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vm::GuestError;

    fn unlimited(_: u64) -> VmResult<()> {
        Ok(())
    }

    fn parse(text: &str) -> BigInt {
        parse_bigint_string(&text.encode_utf16().collect::<Vec<_>>(), unlimited)
            .unwrap_or_else(|error| panic!("{text:?}: {error:?}"))
    }

    fn spent<T>(
        limit: u64,
        operation: impl FnOnce(&mut dyn FnMut(u64) -> VmResult<()>) -> VmResult<T>,
    ) -> (VmResult<T>, u64) {
        let mut balance = limit;
        let mut debit = |cost| {
            balance = balance.checked_sub(cost).ok_or(Stop::Fuel)?;
            Ok(())
        };
        let result = operation(&mut debit);
        (result, limit - balance)
    }

    #[test]
    fn runtime_integer_grammar_and_decimal_blocks_are_exact() {
        for (text, expected) in [
            ("", "0"),
            ("\u{feff}\u{3000}\r\n", "0"),
            ("+0001", "1"),
            ("-000", "0"),
            ("0O177", "127"),
            ("0B100000000000000000000000000000001", "0x100000001"),
            ("0X1000000012345678", "1152921504912266872"),
        ] {
            assert_eq!(parse(text), parse(expected), "{text:?}");
        }
        assert_eq!(
            parse("\u{2028}-000123456789012345678901234567890\u{00a0}"),
            parse("0x18ee90ff6c373e0ee4e3f0ad2").negated(),
        );
        for text in [
            "+",
            "-",
            "+0x10",
            "-0b01",
            "0o",
            "0x",
            "0b2",
            "1_n",
            "1n",
            "1.0",
            "1e3",
            "1 2",
            "1_2",
            "\u{0085}1",
            "١",
        ] {
            let units: Vec<_> = text.encode_utf16().collect();
            let validation = 1 + 2 * units.len() as u64;
            let (result, used) = spent(validation, |meter| parse_bigint_string(&units, meter));
            assert!(
                matches!(result, Err(Stop::Abrupt(GuestError::SyntaxError))),
                "{text:?}"
            );
            assert_eq!(used, validation);
            let (result, used) = spent(validation - 1, |meter| parse_bigint_string(&units, meter));
            assert!(matches!(result, Err(Stop::Fuel)), "{text:?}");
            assert_eq!(used, 0);
        }
        assert!(matches!(
            parse_bigint_string(&[0xd800], unlimited),
            Err(Stop::Abrupt(GuestError::SyntaxError))
        ));
    }

    #[test]
    fn parsing_prepays_validation_conversion_and_result_independently() {
        let units: Vec<_> = "123456789".encode_utf16().collect();
        for (budget, used) in [(18, 0), (32, 19), (38, 33)] {
            let (outcome, observed) = spent(budget, |debit| parse_bigint_string(&units, debit));
            assert!(matches!(outcome, Err(Stop::Fuel)), "budget {budget}");
            assert_eq!(observed, used);
        }
        let (result, used) = spent(39, |debit| parse_bigint_string(&units, debit));
        assert_eq!(used, 39);
        assert_eq!(
            result.unwrap(),
            BigInt::from_payload(&[0, 7, 91, 205, 21]).unwrap()
        );

        let units: Vec<_> = "0x10".encode_utf16().collect();
        let (result, used) = spent(18, |debit| parse_bigint_string(&units, debit));
        assert_eq!(result.unwrap(), parse("16"));
        assert_eq!(used, 18);
    }

    #[test]
    fn binary64_conversion_preserves_exact_magnitude_and_ties_even() {
        for number in [
            -0.0,
            0.0,
            1.0,
            -1.0,
            4294967297.0,
            2f64.powi(100),
            2f64.powi(1023),
            f64::MAX,
        ] {
            let integer = number_to_bigint(number, unlimited).unwrap();
            assert_eq!(bigint_to_number(&integer, unlimited).unwrap(), number);
        }
        assert_eq!(
            number_to_bigint(2f64.powi(100), unlimited).unwrap(),
            parse("1267650600228229401496703205376")
        );
        for number in [0.25, -1.5, f64::INFINITY, f64::NEG_INFINITY, f64::NAN] {
            let (result, used) = spent(1, |meter| number_to_bigint(number, meter));
            assert!(matches!(result, Err(Stop::Abrupt(GuestError::RangeError))));
            assert_eq!(used, 1);
        }
        let one = 2f64.powi(53);
        for (shown, expected) in [
            ("9007199254740993", one),
            ("9007199254740995", one + 4.0),
            ("-9007199254740995", -(one + 4.0)),
        ] {
            let value = parse(shown);
            assert_eq!(bigint_to_number(&value, unlimited).unwrap(), expected);
        }
        let mut threshold = vec![0; 129];
        threshold[1..7].fill(255);
        threshold[7] = 0xfc;
        let tie = BigInt::from_payload(&threshold).unwrap();
        assert_eq!(bigint_to_number(&tie, unlimited).unwrap(), f64::INFINITY);
        threshold[7] = 0xfb;
        threshold[8..].fill(255);
        let below = BigInt::from_payload(&threshold).unwrap();
        assert_eq!(bigint_to_number(&below, unlimited).unwrap(), f64::MAX);

        let mut wide = vec![0; 130];
        wide[..2].copy_from_slice(&[1, 1]);
        let huge = BigInt::from_payload(&wide).unwrap();
        let (result, used) = spent(1, |meter| bigint_to_number(&huge, meter));
        assert_eq!(result.unwrap(), f64::NEG_INFINITY);
        assert_eq!(used, 1);
        let (result, used) = spent(128, |meter| bigint_to_number(&below, meter));
        assert!(matches!(result, Err(Stop::Fuel)));
        assert_eq!(used, 1);
    }

    #[test]
    fn width_reduction_handles_every_partial_byte_and_wide_requests() {
        for input in [
            -65537i64, -32768, -129, -128, -1, 0, 1, 127, 128, 32767, 65537,
        ] {
            let value = parse(&input.to_string());
            for bits in 0..=18 {
                let ceiling = 1 << bits;
                let unsigned = input.rem_euclid(ceiling);
                let signed = if bits != 0 && unsigned >= ceiling / 2 {
                    unsigned - ceiling
                } else {
                    unsigned
                };
                assert_eq!(
                    bigint_resize(&value, bits, false, unlimited).unwrap(),
                    parse(&unsigned.to_string())
                );
                assert_eq!(
                    bigint_resize(&value, bits, true, unlimited).unwrap(),
                    parse(&signed.to_string())
                );
            }
        }
        let minus_one = parse("-1");
        let huge = (1 << 53) - 1;
        for (value, signed) in [(minus_one.clone(), true), (parse("3"), false)] {
            let (result, used) = spent(1, |meter| bigint_resize(&value, huge, signed, meter));
            assert_eq!(result.unwrap(), value);
            assert_eq!(used, 1);
        }
        let (result, used) = spent(1, |meter| bigint_resize(&minus_one, huge, false, meter));
        assert!(matches!(
            result,
            Err(Stop::Resource("bigint-magnitude-bytes"))
        ));
        assert_eq!(used, 1);
        let width = MAX_BIGINT_PAYLOAD as u64 - 1;
        let exact = 1 + 4 * width + MAX_BIGINT_PAYLOAD as u64 + 1;
        let (result, used) = spent(exact - 1, |meter| {
            bigint_resize(&minus_one, MAX_MAGNITUDE_BITS, false, meter)
        });
        assert!(matches!(result, Err(Stop::Fuel)));
        assert_eq!(used, 1 + 4 * width);
        let (result, used) = spent(exact, |meter| {
            bigint_resize(&minus_one, MAX_MAGNITUDE_BITS, false, meter)
        });
        let result = result.unwrap();
        assert_eq!(used, exact);
        assert_eq!(result.len(), MAX_BIGINT_PAYLOAD);
        assert_eq!(result[0], 0);
        assert!(result[1..].iter().all(|&byte| byte == 255));
    }

    #[test]
    fn radix_chunks_preserve_digits_and_the_exact_string_limit() {
        let value = parse("-123456789012345678901234567890");
        for (radix, expected) in [
            (
                3,
                "-2220122002021101200211000020222201221211022210022221220222000",
            ),
            (16, "-18ee90ff6c373e0ee4e3f0ad2"),
            (35, "-jukwca2sruj23ym3kt0"),
            (36, "-byw97um9s91dlz68tsi"),
        ] {
            let units = bigint_radix(&value, radix, unlimited).unwrap();
            assert_eq!(String::from_utf16(&units).unwrap(), expected);
        }
        let one = parse("1");
        let exact = 4 + 4 * 2 + 1 + 4 + 2;
        let (result, used) = spent(exact - 1, |meter| bigint_radix(&one, 2, meter));
        assert!(matches!(result, Err(Stop::Fuel)));
        assert_eq!(used, exact - 2);
        let (result, used) = spent(exact, |meter| bigint_radix(&one, 2, meter));
        assert_eq!(result.unwrap(), vec![49]);
        assert_eq!(used, exact);

        let mut at_limit = vec![0; 1 + MAX_STRING_UNITS / 8];
        at_limit[1] = 128;
        let text = bigint_radix(&BigInt::from_payload(&at_limit).unwrap(), 2, unlimited).unwrap();
        assert_eq!(text.len(), MAX_STRING_UNITS);
        assert_eq!(text[0], 49);
        assert!(text[1..].iter().all(|&unit| unit == 48));
        at_limit[0] = 1;
        assert!(matches!(
            bigint_radix(&BigInt::from_payload(&at_limit).unwrap(), 2, unlimited),
            Err(Stop::Resource("string-code-units"))
        ));
    }
}
