//! Fixed-width Math kernels and their ordinary ToNumber dispatch.

use super::{native::argument, StoreGroup, Value, Vm, VmResult};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum MathOperation {
    Abs,
    Ceil,
    Clz32,
    Floor,
    Fround,
    F16round,
    Imul,
    Max,
    Min,
    Pow,
    Round,
    Sign,
    Sqrt,
    Trunc,
}

impl MathOperation {
    pub(super) fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "Math.abs" => Self::Abs,
            "Math.ceil" => Self::Ceil,
            "Math.clz32" => Self::Clz32,
            "Math.floor" => Self::Floor,
            "Math.fround" => Self::Fround,
            "Math.f16round" => Self::F16round,
            "Math.imul" => Self::Imul,
            "Math.max" => Self::Max,
            "Math.min" => Self::Min,
            "Math.pow" => Self::Pow,
            "Math.round" => Self::Round,
            "Math.sign" => Self::Sign,
            "Math.sqrt" => Self::Sqrt,
            "Math.trunc" => Self::Trunc,
            _ => return None,
        })
    }
}

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn call_exact_math(
        &mut self,
        operation: MathOperation,
        args: &[Value],
    ) -> VmResult<Value> {
        use MathOperation::*;

        if matches!(operation, Max | Min) {
            return self.math_extremum(args, operation == Max);
        }

        if operation == Pow {
            let base = argument(args, 0);
            let exponent = argument(args, 1);
            let (base, exponent) = if self.profile.has_bigint_operators() {
                (self.metered_number(base)?, self.metered_number(exponent)?)
            } else {
                self.numeric_pair(base, exponent, true, false)?
            };
            return self.number_power_result(base, exponent);
        }

        let first = self.metered_number(argument(args, 0))?;
        if operation == Imul {
            let second = self.metered_number(argument(args, 1))?;
            self.charge(1)?;
            let product = to_uint32(first).wrapping_mul(to_uint32(second));
            return Ok(Value::Number(f64::from(product as i32)));
        }

        self.charge(1)?;
        let result = match operation {
            Abs => first.abs(),
            Ceil => first.ceil(),
            Clz32 => f64::from(to_uint32(first).leading_zeros()),
            Floor => first.floor(),
            Fround => round_binary(first, 23, -126, 127),
            F16round => round_binary(first, 10, -14, 15),
            Round => round_integer(first),
            Sign if first.is_nan() || first == 0.0 => first,
            Sign => 1.0_f64.copysign(first),
            Sqrt => sqrt(first),
            Trunc => first.trunc(),
            Imul | Max | Min | Pow => unreachable!("separate arity path"),
        };
        Ok(Value::Number(result))
    }

    pub(super) fn number_power_result(&mut self, base: f64, exponent: f64) -> VmResult<Value> {
        self.charge(1)?;
        let bits = pigiron_number_power::exponentiate(base.to_bits(), exponent.to_bits());
        Ok(Value::Number(f64::from_bits(bits)))
    }

    fn math_extremum(&mut self, args: &[Value], max: bool) -> VmResult<Value> {
        let mut result = if max {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
        let mut saw_nan = false;
        for input in args {
            let number = self.metered_number(input)?;
            self.charge(1)?;
            if number.is_nan() {
                saw_nan = true;
            } else {
                let order = number.total_cmp(&result);
                if if max { order.is_gt() } else { order.is_lt() } {
                    result = number;
                }
            }
        }
        Ok(Value::Number(if saw_nan { f64::NAN } else { result }))
    }
}

const F64_FRAC_BITS: u32 = 52;
const HIDDEN_BIT: u64 = 1 << F64_FRAC_BITS;
const FRAC_MASK: u64 = HIDDEN_BIT - 1;
const BIAS: i32 = 1023;

pub(super) fn to_uint32(value: f64) -> u32 {
    let bits = value.to_bits();
    let exponent = ((bits >> F64_FRAC_BITS) & 0x7ff) as i32 - BIAS;
    // Above this range the binary64 spacing is a multiple of 2^32.
    // The same bound excludes NaN and infinity.
    if !(0..84).contains(&exponent) {
        return 0;
    }
    let significand = HIDDEN_BIT | (bits & FRAC_MASK);
    let exponent = exponent as u32;
    let low = if exponent >= F64_FRAC_BITS {
        (significand as u32) << (exponent - F64_FRAC_BITS)
    } else {
        (significand >> (F64_FRAC_BITS - exponent)) as u32
    };
    if value.is_sign_negative() {
        low.wrapping_neg()
    } else {
        low
    }
}

fn round_integer(value: f64) -> f64 {
    if !value.is_finite() || value == 0.0 {
        return value;
    }
    let integer = value.trunc();
    let fraction = value - integer;
    if fraction >= 0.5 {
        integer + 1.0
    } else if fraction < -0.5 {
        integer - 1.0
    } else {
        integer
    }
}

// A positive finite nonzero binary64 magnitude is significand * 2^(exponent - 52).
// Normalize a subnormal so the significand has exactly 53 bits.
fn normalized(value: f64) -> (u64, i32) {
    let bits = value.to_bits();
    let exponent = ((bits >> F64_FRAC_BITS) & 0x7ff) as i32;
    let fraction = bits & FRAC_MASK;
    if exponent != 0 {
        return (HIDDEN_BIT | fraction, exponent - BIAS);
    }
    let shift = fraction.leading_zeros() - HIDDEN_BIT.leading_zeros();
    (fraction << shift, 1 - BIAS - shift as i32)
}

fn power_of_two(exponent: i32) -> f64 {
    f64::from_bits(((exponent + BIAS) as u64) << F64_FRAC_BITS)
}

fn round_binary(value: f64, fraction_bits: i32, min_exp: i32, max_exp: i32) -> f64 {
    if !value.is_finite() || value == 0.0 {
        return value;
    }
    let (significand, exponent) = normalized(value);
    if exponent > max_exp {
        return f64::INFINITY.copysign(value);
    }
    let scale = exponent.max(min_exp) - fraction_bits;
    let shift = (scale - exponent + F64_FRAC_BITS as i32) as u32;
    let rounded = if shift >= 64 {
        0
    } else {
        let whole = significand >> shift;
        let midpoint = 1_u64 << (shift - 1);
        let remainder = significand & ((midpoint << 1) - 1);
        whole + u64::from(remainder > midpoint || remainder == midpoint && whole & 1 == 1)
    };
    if exponent == max_exp && rounded == 2 << fraction_bits {
        return f64::INFINITY.copysign(value);
    }
    // At most 24 significant bits survive. The power of two and result are
    // exactly representable in binary64, including target subnormals.
    (f64::from(rounded as u32) * power_of_two(scale)).copysign(value)
}

fn sqrt(value: f64) -> f64 {
    if value == 0.0 || value.is_nan() || value == f64::INFINITY {
        return value;
    }
    if value.is_sign_negative() {
        return f64::NAN;
    }
    let (mut significand, mut exponent) = normalized(value);
    if exponent & 1 == 1 {
        significand <<= 1;
        exponent -= 1;
    }
    let radicand = u128::from(significand) << F64_FRAC_BITS;
    let integral = radicand.isqrt();
    // The exact midpoint between r and r+1 squares to r²+r+1/4.
    // An integer radicand never ties.
    let round_up = radicand - integral * integral > integral;
    let rounded = (integral + u128::from(round_up)) as u64;
    // At most 53 significant bits survive, or the carry 2^53. The smallest
    // positive root is 2^-537, so scaling is exact in binary64.
    rounded as f64 * power_of_two(exponent / 2 - F64_FRAC_BITS as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integer_reduction_and_rounding_cover_the_full_binary64_range() {
        for (value, expected) in [
            (f64::NAN, 0),
            (f64::INFINITY, 0),
            (-0.0, 0),
            (4294967297.75, 1),
            (-4294967297.75, u32::MAX),
            (9007199254740994.0, 2),
            (power_of_two(83) + power_of_two(31), 1 << 31),
            (power_of_two(84) + power_of_two(32), 0),
            (f64::MAX, 0),
        ] {
            assert_eq!(to_uint32(value), expected, "{value}");
        }

        let below_half = 0.5_f64.next_down();
        for (value, expected) in [
            (below_half, 0.0_f64),
            (-below_half, -0.0),
            (-0.5, -0.0),
            ((-0.5_f64).next_down(), -1.0),
            (0.5, 1.0),
            (1.5, 2.0),
            (-1.5, -1.0),
            (-0.0, -0.0),
            (f64::MAX, f64::MAX),
            (f64::NEG_INFINITY, f64::NEG_INFINITY),
        ] {
            assert_eq!(
                round_integer(value).to_bits(),
                expected.to_bits(),
                "{value}"
            );
        }
    }

    #[test]
    fn narrow_rounding_preserves_ties_sign_and_overflow() {
        let tie = 1.0 + power_of_two(-11);
        let discriminator = tie + power_of_two(-25);
        assert_eq!(round_binary(tie, 10, -14, 15), 1.0);
        assert_eq!(
            round_binary(discriminator, 10, -14, 15),
            1.0 + power_of_two(-10)
        );
        assert_eq!(
            round_binary(-discriminator, 10, -14, 15),
            -1.0 - power_of_two(-10)
        );
        assert_eq!(
            round_binary(f64::from(discriminator as f32), 10, -14, 15),
            1.0
        );
        assert_eq!(round_binary(65520.0, 10, -14, 15), f64::INFINITY);
        assert_eq!(round_binary(65520.0_f64.next_down(), 10, -14, 15), 65504.0);
        assert_eq!(
            round_binary(power_of_two(-25), 10, -14, 15).to_bits(),
            0.0_f64.to_bits()
        );
        assert_eq!(
            round_binary(-power_of_two(-25), 10, -14, 15).to_bits(),
            (-0.0_f64).to_bits()
        );
        assert_eq!(
            round_binary(power_of_two(-25).next_up(), 10, -14, 15),
            power_of_two(-24)
        );

        assert_eq!(round_binary(1.0 + power_of_two(-24), 23, -126, 127), 1.0);
        assert_eq!(
            round_binary(-power_of_two(-150), 23, -126, 127).to_bits(),
            (-0.0_f64).to_bits()
        );
        assert_eq!(
            round_binary(power_of_two(-150).next_up(), 23, -126, 127),
            power_of_two(-149)
        );
        let threshold = power_of_two(128) - power_of_two(103);
        assert_eq!(round_binary(threshold, 23, -126, 127), f64::INFINITY);
        assert_eq!(
            round_binary(threshold.next_down(), 23, -126, 127),
            f64::from(f32::MAX)
        );
    }

    #[test]
    fn exact_sqrt_matches_correctly_rounded_native_results_across_exponents() {
        assert_eq!(sqrt(f64::from_bits(1)), power_of_two(-537));
        assert_eq!(sqrt(-0.0).to_bits(), (-0.0_f64).to_bits());
        assert_eq!(sqrt(f64::INFINITY), f64::INFINITY);
        assert!(sqrt(-1.0).is_nan());
        assert!(sqrt(f64::NEG_INFINITY).is_nan());
        assert!(sqrt(f64::NAN).is_nan());

        // Cover both exponent parities and each transition, using native sqrt
        // only as a test oracle. The runtime kernel uses exact integer work.
        for exponent in 0..0x7ff_u64 {
            for fraction in [
                0,
                1,
                0x5432_10fe_dcba,
                HIDDEN_BIT / 2,
                FRAC_MASK - 1,
                FRAC_MASK,
            ] {
                let value = f64::from_bits((exponent << F64_FRAC_BITS) | fraction);
                assert_eq!(sqrt(value).to_bits(), value.sqrt().to_bits(), "{value:e}");
                assert_eq!(
                    round_binary(value, 23, -126, 127).to_bits(),
                    f64::from(value as f32).to_bits(),
                    "{value:e}"
                );
            }
        }
    }
}
