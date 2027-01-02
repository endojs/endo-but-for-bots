//! The deterministic ECMA-402 `Intl.NumberFormat` number-formatting core.
//!
//! The pinned Moddable XS oracle has no ECMA-402 host, so every Intl case is
//! proven by requiring ironhorse to run it to completion with the exact CLDR
//! value while the oracle reports the missing `Intl` binding (the host-only
//! exclusion `oracle-host-missing-intl`). This module is the value engine that
//! makes those completions correct: it takes a fully resolved option record and
//! a `f64`, and produces either the formatted string or the typed part list
//! that `format`/`formatToParts` return.
//!
//! The rounding operates on the **exact** decimal expansion of the double
//! (`format!("{:.1100}", x)` yields the terminating exact value, since every
//! finite `f64` is a dyadic rational), so `ApplyUnsignedRoundingMode` matches
//! the reference engines bit-for-bit rather than rounding a shortest-round-trip
//! approximation.

/// The resolved `[[Style]]` of a NumberFormat.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Style {
    Decimal,
    Percent,
    Currency,
    Unit,
}

/// The resolved `[[Notation]]`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Notation {
    Standard,
    Scientific,
    Engineering,
    Compact,
}

/// The resolved `[[UseGrouping]]` value (already normalized from the option).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Grouping {
    /// `"always"` — group whenever there is a thousands boundary.
    Always,
    /// `"auto"` — group, but honor the locale's minimum-grouping-digits.
    Auto,
    /// `"min2"` — group only when the integer part has at least two digits
    /// before the first group separator.
    Min2,
    /// `false` — never group.
    Never,
}

/// The rounding family that governs which digit bounds apply.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RoundingType {
    FractionDigits,
    SignificantDigits,
    MorePrecision,
    LessPrecision,
}

/// A fully resolved NumberFormat option record — everything the value engine
/// needs, decoupled from the VM's slot representation.
#[derive(Clone, Debug)]
pub struct NfResolved {
    pub locale: String,
    pub numbering_system: String,
    pub style: Style,
    pub notation: Notation,
    pub compact_display: CompactDisplay,
    pub sign_display: SignDisplay,
    pub grouping: Grouping,
    pub currency: Option<String>,
    pub currency_display: CurrencyDisplay,
    pub currency_sign: CurrencySign,
    pub unit: Option<String>,
    pub unit_display: UnitDisplay,
    pub min_integer_digits: u32,
    pub min_fraction_digits: u32,
    pub max_fraction_digits: u32,
    pub min_significant_digits: Option<u32>,
    pub max_significant_digits: Option<u32>,
    pub rounding_type: RoundingType,
    pub rounding_increment: u32,
    pub rounding_mode: RoundingMode,
    pub trailing_zero_display: TrailingZeroDisplay,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CompactDisplay {
    Short,
    Long,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SignDisplay {
    Auto,
    Always,
    Never,
    ExceptZero,
    Negative,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CurrencyDisplay {
    Symbol,
    NarrowSymbol,
    Code,
    Name,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CurrencySign {
    Standard,
    Accounting,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum UnitDisplay {
    Short,
    Narrow,
    Long,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TrailingZeroDisplay {
    Auto,
    StripIfInteger,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RoundingMode {
    Ceil,
    Floor,
    Expand,
    Trunc,
    HalfCeil,
    HalfFloor,
    HalfExpand,
    HalfTrunc,
    HalfEven,
}

impl RoundingMode {
    pub fn from_str(s: &str) -> Option<RoundingMode> {
        Some(match s {
            "ceil" => RoundingMode::Ceil,
            "floor" => RoundingMode::Floor,
            "expand" => RoundingMode::Expand,
            "trunc" => RoundingMode::Trunc,
            "halfCeil" => RoundingMode::HalfCeil,
            "halfFloor" => RoundingMode::HalfFloor,
            "halfExpand" => RoundingMode::HalfExpand,
            "halfTrunc" => RoundingMode::HalfTrunc,
            "halfEven" => RoundingMode::HalfEven,
            _ => return None,
        })
    }
}

/// The `[[Type]]` of a formatToParts part.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PartType {
    Literal,
    Integer,
    Group,
    Decimal,
    Fraction,
    MinusSign,
    PlusSign,
    PercentSign,
    Currency,
    Unit,
    Nan,
    Infinity,
    ExponentSeparator,
    ExponentMinusSign,
    ExponentInteger,
    Compact,
    ApproximatelySign,
}

impl PartType {
    pub fn as_str(self) -> &'static str {
        match self {
            PartType::Literal => "literal",
            PartType::Integer => "integer",
            PartType::Group => "group",
            PartType::Decimal => "decimal",
            PartType::Fraction => "fraction",
            PartType::MinusSign => "minusSign",
            PartType::PlusSign => "plusSign",
            PartType::PercentSign => "percentSign",
            PartType::Currency => "currency",
            PartType::Unit => "unit",
            PartType::Nan => "nan",
            PartType::Infinity => "infinity",
            PartType::ExponentSeparator => "exponentSeparator",
            PartType::ExponentMinusSign => "exponentMinusSign",
            PartType::ExponentInteger => "exponentInteger",
            PartType::Compact => "compact",
            PartType::ApproximatelySign => "approximatelySign",
        }
    }
}

/// One formatToParts part: its type and its (already numbering-system-mapped)
/// string value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub kind: PartType,
    pub value: String,
}

impl Part {
    fn new(kind: PartType, value: impl Into<String>) -> Part {
        Part {
            kind,
            value: value.into(),
        }
    }
}

/// The exact non-negative decimal value of `x.abs()`, normalized to a leading
/// significant digit and its power-of-ten position. `digits` carries every
/// significant digit (no leading zeros, trailing zeros trimmed); the value is
/// `Σ digits[i] * 10^(exponent - i)`. Zero is `digits == []`, `exponent == 0`.
#[derive(Clone, Debug)]
pub(crate) struct Decimal {
    digits: Vec<u8>,
    exponent: i32,
}

impl Decimal {
    fn zero() -> Decimal {
        Decimal {
            digits: Vec::new(),
            exponent: 0,
        }
    }

    fn is_zero(&self) -> bool {
        self.digits.is_empty()
    }

    /// The exact decimal expansion of a finite, non-negative double.
    fn from_f64(x: f64) -> Decimal {
        debug_assert!(x.is_finite() && x >= 0.0);
        if x == 0.0 {
            return Decimal::zero();
        }
        // `format!("{:.1100}")` prints the correctly-rounded value to 1100
        // fractional places; since every finite double terminates within 1074
        // fractional digits, this is the exact value.
        let s = format!("{x:.1100}");
        let (int_str, frac_str) = match s.split_once('.') {
            Some((i, f)) => (i, f),
            None => (s.as_str(), ""),
        };
        let int_trimmed = int_str.trim_start_matches('0');
        if !int_trimmed.is_empty() {
            // value >= 1: leading digit sits at 10^(len(int)-1).
            let exponent = int_trimmed.len() as i32 - 1;
            let mut digits: Vec<u8> = int_trimmed
                .bytes()
                .chain(frac_str.bytes())
                .map(|b| b - b'0')
                .collect();
            trim_trailing_zeros(&mut digits);
            Decimal { digits, exponent }
        } else {
            // value < 1: find the first nonzero fractional digit.
            let first_nz = frac_str.bytes().position(|b| b != b'0');
            match first_nz {
                None => Decimal::zero(),
                Some(k) => {
                    let exponent = -(k as i32) - 1;
                    let mut digits: Vec<u8> = frac_str[k..].bytes().map(|b| b - b'0').collect();
                    trim_trailing_zeros(&mut digits);
                    Decimal { digits, exponent }
                }
            }
        }
    }

    /// An exact non-negative decimal integer. `digits` contains only ASCII
    /// decimal digits and may contain leading or trailing zeroes.
    fn from_integer_ascii(digits: &str) -> Decimal {
        let digits = digits.trim_start_matches('0');
        if digits.is_empty() {
            return Decimal::zero();
        }
        let exponent = digits.len() as i32 - 1;
        let mut digits: Vec<u8> = digits.bytes().map(|b| b - b'0').collect();
        trim_trailing_zeros(&mut digits);
        Decimal { digits, exponent }
    }

    /// Multiply by `10^shift` — just moves the point.
    fn scale_pow10(&mut self, shift: i32) {
        if !self.is_zero() {
            self.exponent += shift;
        }
    }
}

/// The value ECMA-402's `ToIntlMathematicalValue` gives `format` and
/// `formatToParts`: a Number, or the exact decimal value of a BigInt or of a
/// numeric string, which is rounded without first being narrowed to the
/// nearest double (`format("1.15")` is a tie at two digits, while the double
/// nearest 1.15 lies below it).
#[derive(Clone, Debug)]
pub(crate) enum MathValue {
    Number(f64),
    /// A finite exact value; `negative` with a zero magnitude is the
    /// negative zero a string such as `"-0"` denotes.
    Exact {
        negative: bool,
        magnitude: Decimal,
    },
}

/// The bound on an exact string value's leading-digit exponent. A literal
/// outside it (`"1e400"`) takes the Number path instead, so a short string
/// cannot ask for an unbounded number of rendered digits; within it the
/// rendering is at most a few hundred digits, like the widest double's.
const EXACT_EXPONENT_LIMIT: i64 = 400;

impl MathValue {
    /// The exact value of a BigInt from its sign and its decimal digits.
    pub(crate) fn from_bigint(negative: bool, digits: &str) -> MathValue {
        let magnitude = Decimal::from_integer_ascii(digits);
        MathValue::Exact {
            negative: negative && !magnitude.is_zero(),
            magnitude,
        }
    }

    /// The exact value of a string already trimmed of ECMAScript white
    /// space, when it is a finite `StringNumericLiteral`: a
    /// `StrDecimalLiteral` (sign, digits, fraction, exponent) or a
    /// `NonDecimalIntegerLiteral` (`0x`, `0o`, `0b`). `None` for anything
    /// else (the empty string, `Infinity`, a non-literal, or an exponent past
    /// [`EXACT_EXPONENT_LIMIT`]), where the caller applies ToNumber, whose
    /// result (0, an infinity or NaN) is then exact.
    pub(crate) fn from_numeric_literal(text: &str) -> Option<MathValue> {
        let bytes = text.as_bytes();
        if bytes.len() > 2 && bytes[0] == b'0' {
            let radix = match bytes[1] {
                b'x' | b'X' => 16,
                b'o' | b'O' => 8,
                b'b' | b'B' => 2,
                _ => 0,
            };
            if radix != 0 {
                // Decimal digits, most significant first, of the integer read
                // so far: multiply by the radix and add each digit.
                let mut digits: Vec<u8> = Vec::new();
                for &b in &bytes[2..] {
                    let mut carry = (b as char).to_digit(radix)?;
                    for digit in digits.iter_mut().rev() {
                        let value = u32::from(*digit) * radix + carry;
                        *digit = (value % 10) as u8;
                        carry = value / 10;
                    }
                    while carry > 0 {
                        digits.insert(0, (carry % 10) as u8);
                        carry /= 10;
                    }
                }
                let ascii: String = digits.iter().map(|d| char::from(b'0' + d)).collect();
                return Some(MathValue::from_bigint(false, &ascii));
            }
        }
        let (negative, unsigned) = match bytes.first() {
            Some(b'-') => (true, &text[1..]),
            Some(b'+') => (false, &text[1..]),
            _ => (false, text),
        };
        let (mantissa, exponent) = match unsigned.find(['e', 'E']) {
            Some(at) => (&unsigned[..at], Some(&unsigned[at + 1..])),
            None => (unsigned, None),
        };
        let (integer, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
        let all_digits = |part: &str| part.bytes().all(|b| b.is_ascii_digit());
        if (integer.is_empty() && fraction.is_empty())
            || !all_digits(integer)
            || !all_digits(fraction)
        {
            return None;
        }
        let exponent: i64 = match exponent {
            None => 0,
            Some(written) => {
                let (sign, magnitude) = match written.as_bytes().first() {
                    Some(b'-') => (-1, &written[1..]),
                    Some(b'+') => (1, &written[1..]),
                    _ => (1, written),
                };
                if magnitude.is_empty() || !all_digits(magnitude) {
                    return None;
                }
                // Saturate: any exponent this large is past the limit below.
                let magnitude = magnitude.trim_start_matches('0');
                if magnitude.len() > 9 {
                    return None;
                }
                sign * magnitude.parse::<i64>().unwrap_or(0)
            }
        };
        let mut magnitude = Decimal::from_integer_ascii(&format!("{integer}{fraction}"));
        if !magnitude.is_zero() {
            let leading = i64::from(magnitude.exponent) + exponent - fraction.len() as i64;
            if leading.abs() > EXACT_EXPONENT_LIMIT {
                return None;
            }
            magnitude.scale_pow10((exponent - fraction.len() as i64) as i32);
        }
        Some(MathValue::Exact {
            negative,
            magnitude,
        })
    }
}

fn trim_trailing_zeros(digits: &mut Vec<u8>) {
    while digits.last() == Some(&0) {
        digits.pop();
    }
}

/// Round `dec` to keep exactly `keep` leading significant digits (>= 0),
/// applying `mode` with the sign of the original value. Returns the rounded,
/// **fixed-width** digit vector (length == `keep`, may include trailing zeros)
/// paired with the exponent of its leading digit. `keep == 0` rounds to either
/// zero or one (a leading 1 from carrying).
fn round_to_significant(dec: &Decimal, keep: usize, mode: RoundingMode, negative: bool) -> Decimal {
    if dec.is_zero() {
        return Decimal {
            digits: vec![0; keep],
            exponent: dec.exponent,
        };
    }
    if dec.digits.len() <= keep {
        // Exact — pad with trailing zeros to the fixed width.
        let mut digits = dec.digits.clone();
        digits.resize(keep, 0);
        return Decimal {
            digits,
            exponent: dec.exponent,
        };
    }
    let mut kept: Vec<u8> = dec.digits[..keep].to_vec();
    let first_dropped = dec.digits[keep];
    let rest_nonzero = dec.digits[keep + 1..].iter().any(|&d| d != 0);
    let round_up = decide_round_up(
        mode,
        negative,
        first_dropped,
        rest_nonzero,
        kept.last().copied().unwrap_or(0),
    );
    if keep == 0 {
        // Rounding to NO significant digits: the cut is at the leading
        // digit's own place, so rounding up produces a single `1` one place
        // ABOVE it (0.999999 to zero fraction digits is 1, not 0), and
        // rounding down produces the empty digit string the caller lays out
        // as zero.
        //
        // The general path below cannot express this: it preserves the
        // fixed width `keep`, and at width zero a carry has nowhere to
        // land — `increment_digits` on the empty slice reports a carry,
        // `insert(0, 1)` then `pop()` puts it straight back, and the value
        // renders as 0. A magnitude in [0.1, 1) that rounds up to 1 was
        // reported as 0 by `maximumFractionDigits: 0`, a silent wrong value
        // at exactly the oracle-blind seam F062 is about; the
        // compact-notation exponent re-check reaches this path on every
        // 999,999-shaped input.
        //
        // This handles the cut at the leading digit's own place. A cut
        // BELOW it (`keep < 0`: 0.0001 at two fraction digits) is the
        // caller's to place, in `to_raw_fixed`, because only the caller
        // knows `max_frac` — see the note there.
        return if round_up {
            Decimal {
                digits: vec![1],
                exponent: dec.exponent + 1,
            }
        } else {
            Decimal {
                digits: Vec::new(),
                exponent: dec.exponent,
            }
        };
    }
    let mut exponent = dec.exponent;
    if round_up {
        if increment_digits(&mut kept) {
            // Carry rippled past the front: [1, 0, 0, ...]; drop the new last
            // digit to keep the fixed width and bump the exponent.
            kept.insert(0, 1);
            kept.pop();
            exponent += 1;
        }
    }
    Decimal {
        digits: kept,
        exponent,
    }
}

/// Decide whether to round the retained value up by one unit in the last kept
/// place. `first_dropped` is the digit just past the cut; `rest_nonzero` is
/// whether anything nonzero follows it; `last_kept` is the retained last digit
/// (for half-even).
fn decide_round_up(
    mode: RoundingMode,
    negative: bool,
    first_dropped: u8,
    rest_nonzero: bool,
    last_kept: u8,
) -> bool {
    // Compare the dropped tail to one half of a unit.
    let cmp_half = if first_dropped > 5 {
        std::cmp::Ordering::Greater
    } else if first_dropped < 5 {
        std::cmp::Ordering::Less
    } else if rest_nonzero {
        std::cmp::Ordering::Greater
    } else {
        std::cmp::Ordering::Equal
    };
    use std::cmp::Ordering::*;
    match mode {
        RoundingMode::Ceil => !negative,
        RoundingMode::Floor => negative,
        RoundingMode::Expand => true,
        RoundingMode::Trunc => false,
        RoundingMode::HalfCeil => match cmp_half {
            Greater => true,
            Less => false,
            Equal => !negative,
        },
        RoundingMode::HalfFloor => match cmp_half {
            Greater => true,
            Less => false,
            Equal => negative,
        },
        RoundingMode::HalfExpand => match cmp_half {
            Greater => true,
            Less => false,
            Equal => true,
        },
        RoundingMode::HalfTrunc => match cmp_half {
            Greater => true,
            Less => false,
            Equal => false,
        },
        RoundingMode::HalfEven => match cmp_half {
            Greater => true,
            Less => false,
            Equal => last_kept % 2 == 1,
        },
    }
}

/// Increment a big-endian decimal digit vector by one. Returns `true` if the
/// increment overflowed the current width (i.e. all digits were 9).
fn increment_digits(digits: &mut [u8]) -> bool {
    for d in digits.iter_mut().rev() {
        if *d == 9 {
            *d = 0;
        } else {
            *d += 1;
            return false;
        }
    }
    true
}

/// The intermediate result of rounding to the resolved digit options: the fixed
/// integer/fraction digit strings (ASCII, latn) plus, for exponential/compact
/// notation, the chosen scaling exponent.
struct Rendered {
    int_digits: String,
    frac_digits: String,
}

/// Apply the fraction-digit rounding (ToRawFixed) to `dec` with a fraction cap
/// of `max_frac` and floor of `min_frac`, honoring `rounding_increment` and
/// `trailing_zero_display`.
fn to_raw_fixed(
    dec: &Decimal,
    min_frac: u32,
    max_frac: u32,
    mode: RoundingMode,
    negative: bool,
    rounding_increment: u32,
    trailing_zero: TrailingZeroDisplay,
) -> Rendered {
    // Round to `max_frac` fraction places. The digit index in `dec.digits` that
    // sits at 10^(-max_frac) is `exponent + max_frac`. `keep` counts leading
    // significant digits to retain.
    let keep = dec.exponent + max_frac as i32 + 1;
    let rounded = if keep == 0 {
        // The cut sits exactly at the leading digit's own place, which is
        // what `round_to_significant(_, 0, …)` is for: it compares that digit
        // against the boundary and places any carry one decade above it.
        round_to_significant(dec, 0, mode, negative)
    } else if keep < 0 {
        // The cut sits BELOW the leading digit — 0.0001 at two fraction
        // digits, `keep == -2`. Two things differ from the case above, and
        // getting either wrong is a silent wrong value.
        //
        // WHERE a carry lands: at `10^-max_frac`, the least place being
        // kept. `round_to_significant`'s carry goes one decade above the
        // LEADING digit, which here is below the layout's floor, so it
        // renders as zero — `$0.0001` under `roundingMode: 'expand'` was
        // reported as `$0.00`.
        //
        // WHETHER it carries at all: decided at the real boundary, not at
        // the leading digit. Every kept digit is zero and so is the first
        // DISCARDED one, since `keep < 0` puts the whole value strictly
        // below that place; what remains is a nonzero tail. Asking
        // `round_to_significant(_, 0, …)` instead asks about the leading
        // SIGNIFICANT digit, which reads 9 for 0.09 and rounds up under
        // `halfExpand` — so `maximumFractionDigits: 0` reported 0.09 as `1`
        // where the spec and every other engine say `0`. A nonzero tail
        // under a zero boundary digit is a DIRECTED-mode carry only.
        let round_up = decide_round_up(mode, negative, 0, true, 0);
        if round_up {
            Decimal {
                digits: vec![1],
                exponent: -(max_frac as i32),
            }
        } else {
            Decimal {
                digits: Vec::new(),
                exponent: dec.exponent,
            }
        }
    } else {
        round_to_significant(dec, keep as usize, mode, negative)
    };
    let mut r = layout_fixed(&rounded, max_frac);
    if rounding_increment != 1 {
        r = apply_rounding_increment(dec, min_frac, max_frac, mode, negative, rounding_increment);
    }
    // Trim to at least min_frac, honoring stripIfInteger.
    trim_fraction(
        &mut r.frac_digits,
        min_frac as usize,
        trailing_zero,
        &r.int_digits,
    );
    r
}

/// Render a rounded `Decimal` as fixed integer/fraction ASCII strings, where
/// the fraction has exactly `frac_places` digits before trimming.
fn layout_fixed(rounded: &Decimal, frac_places: u32) -> Rendered {
    if rounded.digits.iter().all(|&d| d == 0) {
        return Rendered {
            int_digits: "0".to_string(),
            frac_digits: "0".repeat(frac_places as usize),
        };
    }
    // Place value of leading digit is 10^exponent. Build a fixed-point string.
    let exp = rounded.exponent;
    let digits = &rounded.digits;
    let mut int_str = String::new();
    let mut frac_str = String::new();
    // Iterate positions from the highest place down to 10^(-frac_places).
    let high = exp.max(0);
    let low = -(frac_places as i32);
    let mut pos = high;
    while pos >= low {
        // digit at place 10^pos is digits[exp - pos] when in range.
        let idx = exp - pos;
        let d = if idx >= 0 && (idx as usize) < digits.len() {
            digits[idx as usize]
        } else {
            0
        };
        if pos >= 0 {
            int_str.push((b'0' + d) as char);
        } else {
            frac_str.push((b'0' + d) as char);
        }
        pos -= 1;
    }
    if int_str.is_empty() {
        int_str.push('0');
    }
    Rendered {
        int_digits: int_str,
        frac_digits: frac_str,
    }
}

/// Round `dec` to a multiple of `increment * 10^(-max_frac)`.
fn apply_rounding_increment(
    dec: &Decimal,
    _min_frac: u32,
    max_frac: u32,
    mode: RoundingMode,
    negative: bool,
    increment: u32,
) -> Rendered {
    // Work in units of 10^(-max_frac). Scale the value up, round to an integer
    // multiple of `increment`, then lay it back out.
    let mut scaled = dec.clone();
    scaled.scale_pow10(max_frac as i32);
    // Long division keeps the unbounded magnitude in decimal digits. Only the
    // remainder is numeric: it is below the ECMA-402 increment (at most 5000).
    // Do not first round to an integer: that double-rounds values near a tie.
    let integer_len = (scaled.exponent + 1).max(0) as usize;
    let mut digits = Vec::with_capacity(integer_len.max(1));
    let mut rem = 0u32;
    let mut quotient_odd = false;
    for i in 0..integer_len {
        let digit = scaled.digits.get(i).copied().unwrap_or(0);
        digits.push(digit);
        let partial = rem * 10 + u32::from(digit);
        quotient_odd = (partial / increment) % 2 == 1;
        rem = partial % increment;
    }
    if digits.is_empty() {
        digits.push(0);
    }
    let fractional_nonzero = scaled
        .digits
        .iter()
        .enumerate()
        .any(|(i, &d)| i as i32 > scaled.exponent && d != 0);
    let first_fraction = if scaled.exponent < -1 {
        0
    } else {
        scaled.digits.get(integer_len).copied().unwrap_or(0)
    };
    let later_fraction = scaled
        .digits
        .iter()
        .enumerate()
        .any(|(i, &d)| i as i32 > scaled.exponent + 1 && d != 0);
    use std::cmp::Ordering::*;
    let twice = rem * 2;
    let ord = if twice == increment && fractional_nonzero {
        Greater
    } else if twice + 1 == increment {
        // An odd increment puts the half-way point at a fractional .5.
        match first_fraction.cmp(&5) {
            Equal if later_fraction => Greater,
            other => other,
        }
    } else {
        twice.cmp(&increment)
    };
    let up = if rem == 0 && !fractional_nonzero {
        false
    } else {
        match mode {
            RoundingMode::Ceil => !negative,
            RoundingMode::Floor => negative,
            RoundingMode::Expand => true,
            RoundingMode::Trunc => false,
            RoundingMode::HalfCeil => matches!(ord, Greater) || (ord == Equal && !negative),
            RoundingMode::HalfFloor => matches!(ord, Greater) || (ord == Equal && negative),
            RoundingMode::HalfExpand => matches!(ord, Greater | Equal),
            RoundingMode::HalfTrunc => matches!(ord, Greater),
            RoundingMode::HalfEven => matches!(ord, Greater) || (ord == Equal && quotient_odd),
        }
    };
    // Adjust by a bounded remainder, carrying/borrowing in decimal. This also
    // handles a carry beyond f64::MAX without any machine-integer overflow.
    if up {
        let mut carry = increment - rem;
        for digit in digits.iter_mut().rev() {
            let sum = u32::from(*digit) + carry;
            *digit = (sum % 10) as u8;
            carry = sum / 10;
        }
        while carry != 0 {
            digits.insert(0, (carry % 10) as u8);
            carry /= 10;
        }
    } else {
        let mut borrow = rem;
        for digit in digits.iter_mut().rev() {
            let subtract = borrow % 10;
            borrow /= 10;
            if u32::from(*digit) < subtract {
                *digit = (u32::from(*digit) + 10 - subtract) as u8;
                borrow += 1;
            } else {
                *digit -= subtract as u8;
            }
        }
        debug_assert_eq!(borrow, 0);
    }
    // Lay the rounded digits back out with `max_frac` fraction places.
    let mut s: String = digits.iter().map(|&d| char::from(b'0' + d)).collect();
    let first = s.find(|c| c != '0').unwrap_or(s.len() - 1);
    s.drain(..first);
    while (s.len() as u32) <= max_frac {
        s.insert(0, '0');
    }
    let split = s.len() - max_frac as usize;
    let int_digits = s[..split].to_string();
    let frac_digits = s[split..].to_string();
    Rendered {
        int_digits,
        frac_digits,
    }
}

/// ToRawPrecision: round `dec` to at most `max_sig` significant digits, keep at
/// least `min_sig`, honoring `trailing_zero_display`.
fn to_raw_precision(
    dec: &Decimal,
    min_sig: u32,
    max_sig: u32,
    mode: RoundingMode,
    negative: bool,
    trailing_zero: TrailingZeroDisplay,
) -> Rendered {
    let rounded = round_to_significant(dec, max_sig as usize, mode, negative);
    // Determine how many of the max_sig digits to actually show: strip trailing
    // zeros down to min_sig significant digits.
    let mut significant = max_sig as usize;
    while significant > min_sig as usize
        && rounded.digits.get(significant - 1).copied().unwrap_or(0) == 0
    {
        significant -= 1;
    }
    // Build a Decimal with just the shown significant digits.
    let shown = Decimal {
        digits: rounded.digits[..significant.min(rounded.digits.len())].to_vec(),
        exponent: rounded.exponent,
    };
    // The number of fraction places is max(0, significant-1 - exponent).
    let frac_places = (significant as i32 - 1 - shown.exponent).max(0) as u32;
    let mut r = layout_fixed(
        &Decimal {
            digits: {
                let mut d = shown.digits.clone();
                d.resize(significant, 0);
                d
            },
            exponent: shown.exponent,
        },
        frac_places,
    );
    if trailing_zero == TrailingZeroDisplay::StripIfInteger
        && r.frac_digits.bytes().all(|b| b == b'0')
    {
        r.frac_digits.clear();
    }
    r
}

/// ToRawPrecision's [[RoundingMagnitude]]: `e - p + 1`, where `p` is the
/// maximum significant digits and `e` the exponent of the value rounded to
/// `p` significant digits (a carry such as 9.99 to 10.0 raises it), and `e`
/// is 0 for zero.
fn precision_rounding_magnitude(
    dec: &Decimal,
    max_sig: u32,
    mode: RoundingMode,
    negative: bool,
) -> i64 {
    let e = if dec.is_zero() {
        0
    } else {
        round_to_significant(dec, max_sig as usize, mode, negative).exponent
    };
    i64::from(e) - i64::from(max_sig) + 1
}

/// Trim a fixed fraction string down to `min_frac` digits (dropping trailing
/// zeros beyond the floor), applying stripIfInteger.
fn trim_fraction(
    frac: &mut String,
    min_frac: usize,
    trailing_zero: TrailingZeroDisplay,
    int_digits: &str,
) {
    while frac.len() > min_frac && frac.ends_with('0') {
        frac.pop();
    }
    if trailing_zero == TrailingZeroDisplay::StripIfInteger
        && frac.bytes().all(|b| b == b'0')
        && !int_digits.is_empty()
    {
        frac.clear();
    }
}

/// The compact scaling decision: the power of ten to divide by and the CLDR
/// affix (prefix, suffix) for the chosen magnitude in the given locale.
///
/// The scaling exponent is the caller's — `compute_notation_exponent`
/// already computed it and the re-check may have moved it — so this carries
/// only the affix.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Compact {
    prefix: String,
    suffix: String,
    /// Whether the affix is separated from the mantissa by a space, which
    /// is a `literal` part rather than part of the affix.
    spaced: bool,
}

/// Whether this engine models compact-decimal data for `locale`.
///
/// Compact notation is *per-locale data*, not an algorithm: the affixes
/// differ (`K`/`M` against `Tsd.`/`Mio.`), and so do the magnitudes the
/// patterns sit on — Japanese groups by ten thousands, so a K/M divisor
/// would be a wrong value rather than a wrong word. Only `en` is modeled
/// here, and `Intl.NumberFormat` REFUSES `notation: 'compact'` for any
/// other locale at construction rather than formatting it with the wrong
/// data (architecture finding F062: an honest named skip, never a silent
/// wrong value, and `Intl` is oracle-blind so no differential test would
/// catch the wrong value).
pub fn compact_locale_is_modeled(locale: &str) -> bool {
    // `und` is the undetermined locale, which falls back to the default —
    // `en` here — so it carries the data it resolves to rather than none.
    matches!(locale_language(locale).as_str(), "en" | "und")
}

/// The pattern exponent for a magnitude, per `ComputeExponentForMagnitude`:
/// the largest modeled compact pattern at or below `magnitude`.
///
/// `en` carries patterns at 10^3, 10^6, 10^9 and 10^12 and stops there, so
/// a quadrillion renders as `1000T` rather than growing a new affix — which
/// is what CLDR says and what other engines produce.
fn compact_exponent_for_magnitude(magnitude: i32) -> i32 {
    if magnitude < 3 {
        0
    } else {
        (magnitude / 3 * 3).min(12)
    }
}

/// The CLDR compact affix for `exponent` in `locale`.
///
/// Returns `None` for an exponent with no pattern (below a thousand), which
/// is the standard-notation case; the caller has already decided the
/// locale is modeled.
fn compact_affix(
    locale: &str,
    display: CompactDisplay,
    style: Style,
    exponent: i32,
) -> Option<Compact> {
    debug_assert!(compact_locale_is_modeled(locale));
    // CLDR `en` carries no LONG compact CURRENCY patterns, so ICU falls back
    // to the short ones: `$1.2K`, never `$1.2 thousand`. Following that
    // fallback is the difference between matching the reference engines and
    // inventing an affix.
    let display = if style == Style::Currency {
        CompactDisplay::Short
    } else {
        display
    };
    let suffix = match (display, exponent) {
        (_, e) if e < 3 => return None,
        (CompactDisplay::Short, 3) => "K",
        (CompactDisplay::Short, 6) => "M",
        (CompactDisplay::Short, 9) => "B",
        (CompactDisplay::Short, _) => "T",
        // A regular space, as CLDR's `en` long patterns carry: `12 thousand`.
        // No leading space: `PartitionNotationSubPattern` makes the
        // pattern's literal text its own `literal` part, so the separator is
        // pushed separately below. Folding it into the affix produced a
        // `compact` part of `" thousand"` where the reference engines
        // produce `literal " "` then `compact "thousand"` — the same string,
        // a different part list, and `formatToParts` exists to be read.
        (CompactDisplay::Long, 3) => "thousand",
        (CompactDisplay::Long, 6) => "million",
        (CompactDisplay::Long, 9) => "billion",
        (CompactDisplay::Long, _) => "trillion",
    };
    Some(Compact {
        prefix: String::new(),
        suffix: suffix.to_string(),
        spaced: display == CompactDisplay::Long,
    })
}

/// The ten digits of a numbering system, as the code points that replace the
/// latin `0`..=`9`. Only the systems the pinned test corpus exercises are
/// modeled; an unmodeled system falls back to latin.
fn numbering_digits(nu: &str) -> Option<[&'static str; 10]> {
    Some(match nu {
        "latn" => ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"],
        "arab" => ["٠", "١", "٢", "٣", "٤", "٥", "٦", "٧", "٨", "٩"],
        "arabext" => ["۰", "۱", "۲", "۳", "۴", "۵", "۶", "۷", "۸", "۹"],
        "beng" => ["০", "১", "২", "৩", "৪", "৫", "৬", "৭", "৮", "৯"],
        "deva" => ["०", "१", "२", "३", "४", "५", "६", "७", "८", "९"],
        "thai" => ["๐", "๑", "๒", "๓", "๔", "๕", "๖", "๗", "๘", "๙"],
        "hanidec" => ["〇", "一", "二", "三", "四", "五", "六", "七", "八", "九"],
        "fullwide" => ["０", "１", "２", "３", "４", "５", "６", "７", "８", "９"],
        _ => return None,
    })
}

/// Map an ASCII digit string to the numbering system's digits.
fn map_digits(ascii: &str, nu: &str) -> String {
    match numbering_digits(nu) {
        None => ascii.to_string(),
        Some(map) => {
            let mut out = String::new();
            for b in ascii.bytes() {
                if b.is_ascii_digit() {
                    out.push_str(map[(b - b'0') as usize]);
                } else {
                    out.push(b as char);
                }
            }
            out
        }
    }
}

/// The decimal separator for a locale (used between integer and fraction).
fn decimal_separator(locale: &str) -> &'static str {
    if locale_uses_comma_decimal(locale) {
        ","
    } else {
        "."
    }
}

/// The grouping separator for a locale.
fn group_separator(locale: &str) -> &'static str {
    let lang = locale_language(locale);
    if is_european_portuguese(locale) {
        "\u{a0}"
    } else if locale_uses_comma_decimal(locale) {
        // de-DE etc. group with '.' (and a few with the narrow no-break space,
        // not exercised by the corpus).
        "."
    } else if lang == "en" || lang == "ja" || lang == "ko" || lang == "zh" {
        ","
    } else {
        ","
    }
}

/// European Portuguese, whose grouping (a no-break space, and a minimum of
/// two grouping digits) differs from Brazilian Portuguese's.
fn is_european_portuguese(locale: &str) -> bool {
    locale_language(locale) == "pt" && locale_region(locale).as_deref() == Some("PT")
}

/// `useGrouping: "auto"` resolved against the locale's CLDR
/// `minimumGroupingDigits`: 2 for European Portuguese, as `min2` groups.
fn locale_grouping(grouping: Grouping, locale: &str) -> Grouping {
    if grouping == Grouping::Auto && is_european_portuguese(locale) {
        Grouping::Min2
    } else {
        grouping
    }
}

/// True for locales that write the decimal point as a comma (de, fr, es, it,
/// ...). Only the corpus-relevant set is modeled precisely.
fn locale_uses_comma_decimal(locale: &str) -> bool {
    matches!(
        locale_language(locale).as_str(),
        "de" | "fr" | "es" | "it" | "nl" | "pt" | "ru" | "tr"
    )
}

/// The primary language subtag of a BCP-47 tag, lowercased.
fn locale_language(locale: &str) -> String {
    locale
        .split(['-', '_'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase()
}

/// The region subtag (uppercased) if present.
fn locale_region(locale: &str) -> Option<String> {
    for part in locale.split(['-', '_']).skip(1) {
        if part.len() == 2 && part.bytes().all(|b| b.is_ascii_alphabetic()) {
            return Some(part.to_ascii_uppercase());
        }
    }
    None
}

/// The primary grouping size and secondary grouping size for a locale. Most
/// locales use (3, 3); the Indian English locale uses (3, 2) — `1,00,000`.
fn grouping_sizes(locale: &str) -> (usize, usize) {
    if locale_language(locale) == "en" && locale_region(locale).as_deref() == Some("IN") {
        (3, 2)
    } else {
        (3, 3)
    }
}

/// Insert grouping separators into an integer digit string per the locale's
/// primary/secondary group sizes, returning the `(digit-run, separator)` parts
/// interleaved as `Part`s of type `integer`/`group`. The `sep` is the raw
/// separator string (already numbering-mapped is not needed — separators are
/// literal).
fn group_integer(
    int_digits: &str,
    primary: usize,
    secondary: usize,
    sep: &str,
    nu: &str,
) -> Vec<Part> {
    let bytes: Vec<u8> = int_digits.bytes().collect();
    let n = bytes.len();
    // Compute the byte positions (from the right) at which a group boundary
    // falls. The first boundary is after `primary` digits; each subsequent one
    // after `secondary` more.
    let mut boundaries = Vec::new();
    let mut pos = primary;
    while pos < n {
        boundaries.push(n - pos);
        pos += secondary;
    }
    boundaries.reverse();
    let mut parts = Vec::new();
    let mut start = 0;
    for &b in &boundaries {
        let run = std::str::from_utf8(&bytes[start..b]).unwrap();
        parts.push(Part::new(PartType::Integer, map_digits(run, nu)));
        parts.push(Part::new(PartType::Group, sep));
        start = b;
    }
    let run = std::str::from_utf8(&bytes[start..]).unwrap();
    parts.push(Part::new(PartType::Integer, map_digits(run, nu)));
    parts
}

/// Whether grouping should be applied for this integer length under the
/// resolved grouping mode.
fn should_group(grouping: Grouping, int_digit_count: usize, notation: Notation) -> bool {
    match grouping {
        Grouping::Never => false,
        // Notation `compact`/`scientific`/`engineering` never group unless
        // explicitly `always` — the mantissa is below the group threshold.
        Grouping::Always => int_digit_count > 3,
        // Compact groups too. Its mantissa is NOT bounded below the group
        // threshold: `en` has no pattern above 10^12, so 1e18 renders as
        // `1,000,000T`. Scientific and engineering keep a single integer
        // digit by construction and are excluded.
        Grouping::Auto => {
            matches!(notation, Notation::Standard | Notation::Compact) && int_digit_count > 3
        }
        Grouping::Min2 => {
            matches!(notation, Notation::Standard | Notation::Compact) && int_digit_count > 4
        }
    }
}

/// Resolve the display sign for a value under signDisplay/currencySign.
/// Returns `Some(true)` for a minus, `Some(false)` for a plus, `None` for no
/// sign.
fn resolve_sign(sign_display: SignDisplay, negative: bool, is_zero: bool) -> Option<bool> {
    match sign_display {
        SignDisplay::Auto => negative.then_some(true),
        SignDisplay::Never => None,
        SignDisplay::Always => Some(negative),
        SignDisplay::ExceptZero => {
            if is_zero {
                None
            } else {
                Some(negative)
            }
        }
        SignDisplay::Negative => (negative && !is_zero).then_some(true),
    }
}

/// The default digit-option bounds a decimal/percent number uses when the user
/// supplied none.
fn effective_bounds(opts: &NfResolved) -> (u32, u32) {
    (opts.min_fraction_digits, opts.max_fraction_digits)
}

/// Format the magnitude of `dec` (already non-negative, notation-scaled) into
/// integer/fraction ASCII strings using the resolved rounding.
fn render_magnitude(opts: &NfResolved, dec: &Decimal, negative: bool) -> Rendered {
    match opts.rounding_type {
        RoundingType::SignificantDigits => to_raw_precision(
            dec,
            opts.min_significant_digits.unwrap_or(1),
            opts.max_significant_digits.unwrap_or(21),
            opts.rounding_mode,
            negative,
            opts.trailing_zero_display,
        ),
        RoundingType::FractionDigits => {
            let (mnf, mxf) = effective_bounds(opts);
            to_raw_fixed(
                dec,
                mnf,
                mxf,
                opts.rounding_mode,
                negative,
                opts.rounding_increment,
                opts.trailing_zero_display,
            )
        }
        RoundingType::MorePrecision | RoundingType::LessPrecision => {
            // Compute both and pick per the priority.
            let frac = {
                let (mnf, mxf) = effective_bounds(opts);
                to_raw_fixed(
                    dec,
                    mnf,
                    mxf,
                    opts.rounding_mode,
                    negative,
                    opts.rounding_increment,
                    opts.trailing_zero_display,
                )
            };
            let sig = to_raw_precision(
                dec,
                opts.min_significant_digits.unwrap_or(1),
                opts.max_significant_digits.unwrap_or(21),
                opts.rounding_mode,
                negative,
                opts.trailing_zero_display,
            );
            // FormatNumericToString step 5: compare the two results'
            // [[RoundingMagnitude]], the power of ten each one rounded at
            // (its maximum digits), not the digits each one shows. The
            // fixed result rounds at -maximumFractionDigits; the precision
            // result at e - maximumSignificantDigits + 1, e the exponent of
            // the value rounded to that many significant digits (0 for
            // zero). Comparing the shown fraction lengths instead dropped
            // the losing setting's minimum digits: lessPrecision with
            // minimumSignificantDigits 2 and minimumFractionDigits 2 gave
            // `1.0` for 1 where the spec gives `1.00`.
            let max_sig = opts.max_significant_digits.unwrap_or(21);
            let sig_magnitude =
                precision_rounding_magnitude(dec, max_sig, opts.rounding_mode, negative);
            let (_, mxf) = effective_bounds(opts);
            let fixed_magnitude = -(mxf as i64);
            let fixed_is_more_precise = fixed_magnitude < sig_magnitude;
            let chosen = match (opts.rounding_type, fixed_is_more_precise) {
                (RoundingType::MorePrecision, true) | (RoundingType::LessPrecision, false) => &frac,
                _ => &sig,
            };
            Rendered {
                int_digits: chosen.int_digits.clone(),
                frac_digits: chosen.frac_digits.clone(),
            }
        }
    }
}

/// Compute the notation exponent for `dec` (non-zero), returning the power of
/// ten to divide the value by before rendering the mantissa.
fn compute_notation_exponent(opts: &NfResolved, dec: &Decimal) -> i32 {
    match opts.notation {
        Notation::Standard => 0,
        // `ComputeExponentForMagnitude` for compact. The construction gate
        // has already refused an unmodeled locale, so reaching here with
        // one would be an engine fault rather than a guest input; fall back
        // to standard rather than pick an affix out of the wrong data.
        Notation::Compact => {
            if compact_locale_is_modeled(&opts.locale) {
                compact_exponent_for_magnitude(dec.exponent)
            } else {
                0
            }
        }
        Notation::Scientific => dec.exponent,
        Notation::Engineering => dec.exponent - dec.exponent.rem_euclid(3),
    }
}

/// Partition a finite number into typed parts (PartitionNumberPattern). This
/// covers decimal, percent, currency, unit, scientific and engineering; the
/// mantissa is scaled then rendered, and the resolved style pattern is applied
/// around the resulting number body.
pub fn partition_number(opts: &NfResolved, x: f64) -> Vec<Part> {
    // NaN carries no numeric sign; every other value's sign follows its sign
    // bit (so `-0` is negative).
    let negative = x.is_sign_negative() && !x.is_nan();

    // Build the number body (no sign) and learn whether the *rounded* value is
    // zero — `signDisplay: exceptZero`/`negative` suppress the sign for a value
    // that rounds to zero (`-0.0001` → `0`), while `auto`/`always` follow the
    // mathematical sign regardless of rounding.
    let (mut body, rounded_is_zero) = number_body_parts(opts, x, negative);

    let sign = if x.is_nan() {
        // Only `signDisplay: always` prepends a plus to NaN.
        matches!(opts.sign_display, SignDisplay::Always).then_some(false)
    } else {
        resolve_sign(opts.sign_display, negative, rounded_is_zero)
    };

    let mut parts = Vec::new();
    if let Some(minus) = sign {
        parts.push(Part::new(
            if minus {
                PartType::MinusSign
            } else {
                PartType::PlusSign
            },
            if minus { "-" } else { "+" },
        ));
    }
    parts.append(&mut body);
    apply_style_pattern(opts, parts)
}

/// Build the unsigned number-body parts (integer/group/decimal/fraction/
/// exponent, or the NaN/Infinity token, plus the percent suffix) and report
/// whether the rounded magnitude is zero.
fn number_body_parts(opts: &NfResolved, x: f64, negative: bool) -> (Vec<Part>, bool) {
    let mut parts = Vec::new();

    if x.is_nan() {
        parts.push(Part::new(PartType::Nan, "NaN"));
        return (with_percent_suffix(opts, parts), false);
    }

    let value = x.abs();
    if value.is_infinite() {
        parts.push(Part::new(PartType::Infinity, "∞"));
        return (with_percent_suffix(opts, parts), false);
    }

    finite_body_parts(opts, Decimal::from_f64(value), negative)
}

/// Build the body for an exact finite decimal magnitude. Keeping this path
/// independent of `f64` lets BigInt locale formatting preserve every digit.
fn finite_body_parts(opts: &NfResolved, mut dec: Decimal, negative: bool) -> (Vec<Part>, bool) {
    let mut parts = Vec::new();
    if opts.style == Style::Percent {
        dec.scale_pow10(2);
    }
    let original = dec.clone();
    let notation_exp = if dec.is_zero() {
        0
    } else {
        compute_notation_exponent(opts, &dec)
    };
    if notation_exp != 0 {
        dec.scale_pow10(-notation_exp);
    }

    let mut rendered = render_magnitude(opts, &dec, negative);

    // A mantissa that rounded up past its notation window (e.g. scientific
    // 9.99→10) bumps the exponent and re-scales.
    let mut notation_exp = notation_exp;
    if opts.notation == Notation::Scientific && rendered.int_digits.len() > 1 {
        notation_exp += rendered.int_digits.len() as i32 - 1;
        let mut d2 = original.clone();
        d2.scale_pow10(-notation_exp);
        rendered = render_magnitude(opts, &d2, negative);
    }
    // The same re-check for compact, which `ComputeExponent` spells out: the
    // rounded mantissa can cross into the next pattern (999,999 scales to
    // 999.999, rounds to 1000, and belongs under the million pattern as
    // `1M`, not under the thousand pattern as `1000K`). Only a mantissa that
    // grew past its window triggers it, and a window is at most three digits
    // wide.
    if opts.notation == Notation::Compact
        // `>= 0`, not `> 0`. The transition that STARTS at zero is the one
        // that matters most — 999.9 rounds to 1000 and belongs under the
        // thousand pattern as `1K` — and a `> 0` guard excluded exactly it.
        && notation_exp >= 0
        && rendered.int_digits.len() > 3
        && compact_locale_is_modeled(&opts.locale)
    {
        let bumped = compact_exponent_for_magnitude(original.exponent + 1);
        if bumped > notation_exp {
            notation_exp = bumped;
            let mut d2 = original.clone();
            d2.scale_pow10(-notation_exp);
            rendered = render_magnitude(opts, &d2, negative);
        }
    }

    // Enforce minimum integer digits.
    while (rendered.int_digits.len() as u32) < opts.min_integer_digits {
        rendered.int_digits.insert(0, '0');
    }

    let rounded_is_zero = rendered.int_digits.bytes().all(|b| b == b'0')
        && rendered.frac_digits.bytes().all(|b| b == b'0');

    let nu = &opts.numbering_system;
    let (primary, secondary) = grouping_sizes(&opts.locale);
    let grouping = locale_grouping(opts.grouping, &opts.locale);
    if should_group(grouping, rendered.int_digits.len(), opts.notation) {
        let sep = group_separator(&opts.locale);
        parts.extend(group_integer(
            &rendered.int_digits,
            primary,
            secondary,
            sep,
            nu,
        ));
    } else {
        parts.push(Part::new(
            PartType::Integer,
            map_digits(&rendered.int_digits, nu),
        ));
    }

    if !rendered.frac_digits.is_empty() {
        parts.push(Part::new(
            PartType::Decimal,
            decimal_separator(&opts.locale),
        ));
        parts.push(Part::new(
            PartType::Fraction,
            map_digits(&rendered.frac_digits, nu),
        ));
    }

    // The compact affix, as its own `compact` part so `formatToParts`
    // names it rather than folding it into a literal. `en` carries a
    // suffix only; the prefix arm is there because CLDR has locales that
    // use one, and an empty prefix costs nothing.
    if opts.notation == Notation::Compact && notation_exp != 0 {
        if let Some(compact) =
            compact_affix(&opts.locale, opts.compact_display, opts.style, notation_exp)
        {
            if !compact.prefix.is_empty() {
                // Ahead of the whole number body. `en` never takes this
                // branch; CLDR has locales whose compact pattern is a
                // prefix, and an empty prefix costs nothing.
                parts.insert(0, Part::new(PartType::Compact, compact.prefix));
            }
            if !compact.suffix.is_empty() {
                if compact.spaced {
                    parts.push(Part::new(PartType::Literal, " "));
                }
                parts.push(Part::new(PartType::Compact, compact.suffix));
            }
        }
    }

    // Exponent for scientific/engineering.
    if matches!(opts.notation, Notation::Scientific | Notation::Engineering) {
        parts.push(Part::new(PartType::ExponentSeparator, "E"));
        if notation_exp < 0 {
            parts.push(Part::new(PartType::ExponentMinusSign, "-"));
        }
        let exp_digits = notation_exp.unsigned_abs().to_string();
        parts.push(Part::new(
            PartType::ExponentInteger,
            map_digits(&exp_digits, nu),
        ));
    }

    (with_percent_suffix(opts, parts), rounded_is_zero)
}

/// Partition an exact BigInt magnitude into locale-aware parts.
fn partition_bigint(opts: &NfResolved, negative: bool, digits: &str) -> Vec<Part> {
    partition_math_value(opts, &MathValue::from_bigint(negative, digits))
}

/// Partition a [`MathValue`] into typed parts: a Number as
/// [`partition_number`] does, an exact value without passing through `f64`.
pub(crate) fn partition_math_value(opts: &NfResolved, value: &MathValue) -> Vec<Part> {
    let (negative, dec) = match value {
        MathValue::Number(x) => return partition_number(opts, *x),
        MathValue::Exact {
            negative,
            magnitude,
        } => (*negative, magnitude.clone()),
    };
    let (mut body, rounded_is_zero) = finite_body_parts(opts, dec, negative);
    let sign = resolve_sign(opts.sign_display, negative, rounded_is_zero);
    let mut parts = Vec::new();
    if let Some(minus) = sign {
        parts.push(Part::new(
            if minus {
                PartType::MinusSign
            } else {
                PartType::PlusSign
            },
            if minus { "-" } else { "+" },
        ));
    }
    parts.append(&mut body);
    apply_style_pattern(opts, parts)
}

/// Append the percent sign for a percent-style number: a suffix with no space
/// (CLDR `#,##0%`), or after a no-break space where the locale's pattern is
/// `#,##0\u{a0}%`.
fn with_percent_suffix(opts: &NfResolved, mut parts: Vec<Part>) -> Vec<Part> {
    if opts.style == Style::Percent {
        if percent_sign_is_spaced(&opts.locale) {
            parts.push(Part::new(PartType::Literal, "\u{a0}"));
        }
        parts.push(Part::new(PartType::PercentSign, "%"));
    }
    parts
}

/// Whether the locale's CLDR percent pattern puts a no-break space before the
/// sign: German (`#,##0\u{a0}%`), but not Swiss German (`de_CH`, `#,##0%`).
fn percent_sign_is_spaced(locale: &str) -> bool {
    locale_language(locale) == "de" && locale_region(locale).as_deref() != Some("CH")
}

/// Apply the frozen locale profile's resolved currency or unit pattern to an
/// already signed number. The affixes remain typed parts so `formatToParts`
/// and string formatting share exactly the same path.
fn apply_style_pattern(opts: &NfResolved, mut parts: Vec<Part>) -> Vec<Part> {
    match opts.style {
        Style::Currency => {
            let code = opts.currency.as_deref().unwrap_or("USD");
            let label = currency_label(opts, code, rendered_value_is_one(opts, &parts));
            let language = locale_language(&opts.locale);
            let suffix = opts.currency_display == CurrencyDisplay::Name
                || matches!(
                    language.as_str(),
                    "de" | "es" | "fr" | "it" | "nl" | "pt" | "ru" | "tr"
                );
            if suffix {
                let separator =
                    if opts.currency_display == CurrencyDisplay::Name && language == "en" {
                        " "
                    } else {
                        "\u{00a0}"
                    };
                parts.push(Part::new(PartType::Literal, separator));
                parts.push(Part::new(PartType::Currency, label));
                return parts;
            }

            let insert_at = usize::from(matches!(
                parts.first().map(|part| part.kind),
                Some(PartType::MinusSign | PartType::PlusSign)
            ));
            let mut prefix = vec![Part::new(PartType::Currency, label)];
            if opts.currency_display == CurrencyDisplay::Code {
                prefix.push(Part::new(PartType::Literal, "\u{00a0}"));
            }
            parts.splice(insert_at..insert_at, prefix);

            // In the English frozen profile, accounting replaces a displayed
            // minus sign with parentheses for prefix currency patterns.
            if opts.currency_sign == CurrencySign::Accounting
                && language == "en"
                && matches!(
                    parts.first().map(|part| part.kind),
                    Some(PartType::MinusSign)
                )
            {
                parts[0] = Part::new(PartType::Literal, "(");
                parts.push(Part::new(PartType::Literal, ")"));
            }
            parts
        }
        Style::Unit => {
            let unit = opts.unit.as_deref().unwrap_or("meter");
            let label = unit_label(unit, opts.unit_display, rendered_value_is_one(opts, &parts));
            let separator = unit_separator(opts, unit);
            if !separator.is_empty() {
                parts.push(Part::new(PartType::Literal, separator));
            }
            parts.push(Part::new(PartType::Unit, label));
            parts
        }
        Style::Decimal | Style::Percent => parts,
    }
}

/// Whether the rendered value is exactly the integer one. Currency-name and
/// long-unit plural selection follows the rounded display value and its
/// visible fraction count: `1.2` rounded to `1` is singular, an explicitly
/// rendered `1.00` is plural, and `1E0` remains singular.
fn rendered_value_is_one(opts: &NfResolved, parts: &[Part]) -> bool {
    if opts.notation == Notation::Compact
        || parts.iter().any(|part| part.kind == PartType::Fraction)
    {
        return false;
    }
    let mapped_integer = parts
        .iter()
        .filter(|part| part.kind == PartType::Integer)
        .map(|part| part.value.as_str())
        .collect::<String>();
    let Some(integer) = unmap_digits(&mapped_integer, &opts.numbering_system) else {
        return false;
    };
    let integer = integer.trim_start_matches('0');
    if integer.is_empty()
        || !integer.starts_with('1')
        || !integer[1..].bytes().all(|digit| digit == b'0')
    {
        return false;
    }

    let mapped_exponent = parts
        .iter()
        .filter(|part| part.kind == PartType::ExponentInteger)
        .map(|part| part.value.as_str())
        .collect::<String>();
    let exponent = if mapped_exponent.is_empty() {
        0
    } else {
        let Some(ascii) = unmap_digits(&mapped_exponent, &opts.numbering_system) else {
            return false;
        };
        let Ok(mut exponent) = ascii.parse::<i32>() else {
            return false;
        };
        if parts
            .iter()
            .any(|part| part.kind == PartType::ExponentMinusSign)
        {
            exponent = -exponent;
        }
        exponent
    };
    exponent == -(integer.len() as i32 - 1)
}

/// Convert digits from a supported numbering system back to ASCII for the
/// small amount of exact-value reasoning required by plural selection.
fn unmap_digits(value: &str, nu: &str) -> Option<String> {
    let map = numbering_digits(nu).unwrap_or(["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"]);
    let mut ascii = String::with_capacity(value.len());
    for ch in value.chars() {
        let digit = map
            .iter()
            .position(|mapped| mapped.chars().eq(std::iter::once(ch)))?;
        ascii.push(char::from(b'0' + digit as u8));
    }
    Some(ascii)
}

fn currency_label(opts: &NfResolved, code: &str, singular: bool) -> String {
    match opts.currency_display {
        CurrencyDisplay::Code => code.to_string(),
        CurrencyDisplay::Name => currency_name(code, singular),
        CurrencyDisplay::Symbol | CurrencyDisplay::NarrowSymbol => {
            let narrow = opts.currency_display == CurrencyDisplay::NarrowSymbol;
            let language = locale_language(&opts.locale);
            let region = locale_region(&opts.locale);
            match code {
                "USD" if language == "fr" && !narrow => "$US".to_string(),
                "USD" if language == "en" && region.as_deref() == Some("GB") && !narrow => {
                    "US$".to_string()
                }
                "USD" => "$".to_string(),
                "EUR" => "€".to_string(),
                "GBP" => "£".to_string(),
                "JPY" => "¥".to_string(),
                "CNY" if narrow => "¥".to_string(),
                "CNY" => "CN¥".to_string(),
                "KRW" => "₩".to_string(),
                "INR" => "₹".to_string(),
                "CAD" if narrow => "$".to_string(),
                "CAD" => "CA$".to_string(),
                "AUD" if narrow => "$".to_string(),
                "AUD" => "A$".to_string(),
                "CHF" => "CHF".to_string(),
                _ => code.to_string(),
            }
        }
    }
}

fn currency_name(code: &str, singular: bool) -> String {
    match (code, singular) {
        ("USD", true) => "US dollar".to_string(),
        ("USD", false) => "US dollars".to_string(),
        ("EUR", true) => "euro".to_string(),
        ("EUR", false) => "euros".to_string(),
        ("GBP", true) => "British pound".to_string(),
        ("GBP", false) => "British pounds".to_string(),
        ("JPY", _) => "Japanese yen".to_string(),
        ("CNY", _) => "Chinese yuan".to_string(),
        ("KRW", _) => "South Korean won".to_string(),
        ("INR", true) => "Indian rupee".to_string(),
        ("INR", false) => "Indian rupees".to_string(),
        ("CAD", true) => "Canadian dollar".to_string(),
        ("CAD", false) => "Canadian dollars".to_string(),
        ("AUD", true) => "Australian dollar".to_string(),
        ("AUD", false) => "Australian dollars".to_string(),
        ("CHF", true) => "Swiss franc".to_string(),
        ("CHF", false) => "Swiss francs".to_string(),
        _ => code.to_string(),
    }
}

fn unit_separator(opts: &NfResolved, unit: &str) -> &'static str {
    if opts.unit_display == UnitDisplay::Narrow {
        ""
    } else if locale_language(&opts.locale) == "fr" && opts.unit_display == UnitDisplay::Short {
        "\u{202f}"
    } else if opts.unit_display == UnitDisplay::Short && matches!(unit, "percent" | "celsius") {
        ""
    } else {
        " "
    }
}

fn unit_label(unit: &str, display: UnitDisplay, singular: bool) -> String {
    if let Some((numerator, denominator)) = unit.split_once("-per-") {
        return match display {
            UnitDisplay::Long => format!(
                "{} per {}",
                long_unit_name(numerator, singular),
                long_unit_name(denominator, true),
            ),
            UnitDisplay::Short => format!(
                "{}/{}",
                short_unit_name(numerator, singular),
                denominator_unit_name(denominator),
            ),
            UnitDisplay::Narrow => format!(
                "{}/{}",
                narrow_unit_name(numerator),
                narrow_unit_name(denominator),
            ),
        };
    }
    match display {
        UnitDisplay::Long => long_unit_name(unit, singular),
        UnitDisplay::Short => short_unit_name(unit, singular).to_string(),
        UnitDisplay::Narrow => narrow_unit_name(unit).to_string(),
    }
}

fn denominator_unit_name(unit: &str) -> &str {
    match unit {
        "day" => "d",
        "hour" => "h",
        "second" => "s",
        _ => short_unit_name(unit, true),
    }
}

fn short_unit_name(unit: &str, singular: bool) -> &str {
    if !singular {
        match unit {
            "day" => return "days",
            "week" => return "wks",
            "month" => return "mths",
            "year" => return "yrs",
            _ => {}
        }
    }
    match unit {
        "acre" => "ac",
        "bit" => "bit",
        "byte" => "byte",
        "celsius" => "°C",
        "centimeter" => "cm",
        "day" => "day",
        "degree" => "deg",
        "fahrenheit" => "°F",
        "fluid-ounce" => "fl oz",
        "foot" => "ft",
        "gallon" => "gal",
        "gigabit" => "Gb",
        "gigabyte" => "GB",
        "gram" => "g",
        "hectare" => "ha",
        "hour" => "hr",
        "inch" => "in",
        "kilobit" => "kb",
        "kilobyte" => "kB",
        "kilogram" => "kg",
        "kilometer" => "km",
        "liter" => "L",
        "megabit" => "Mb",
        "megabyte" => "MB",
        "meter" => "m",
        "microsecond" => "μs",
        "mile" => "mi",
        "mile-scandinavian" => "smi",
        "milliliter" => "mL",
        "millimeter" => "mm",
        "millisecond" => "ms",
        "minute" => "min",
        "month" => "mo",
        "nanosecond" => "ns",
        "ounce" => "oz",
        "percent" => "%",
        "petabyte" => "PB",
        "pound" => "lb",
        "second" => "sec",
        "stone" => "st",
        "terabit" => "Tb",
        "terabyte" => "TB",
        "week" => "wk",
        "yard" => "yd",
        "year" => "yr",
        _ => unit,
    }
}

fn narrow_unit_name(unit: &str) -> &str {
    match unit {
        "byte" => "B",
        "day" => "d",
        "degree" => "°",
        "foot" => "′",
        "hour" => "h",
        "inch" => "″",
        "minute" | "month" => "m",
        "second" => "s",
        "week" => "w",
        "year" => "y",
        _ => short_unit_name(unit, true),
    }
}

fn long_unit_name(unit: &str, singular: bool) -> String {
    match (unit, singular) {
        ("celsius", true) => "degree Celsius".to_string(),
        ("celsius", false) => "degrees Celsius".to_string(),
        ("fahrenheit", true) => "degree Fahrenheit".to_string(),
        ("fahrenheit", false) => "degrees Fahrenheit".to_string(),
        ("fluid-ounce", true) => "fluid ounce".to_string(),
        ("fluid-ounce", false) => "fluid ounces".to_string(),
        ("foot", false) => "feet".to_string(),
        ("inch", false) => "inches".to_string(),
        ("mile-scandinavian", true) => "mile-scandinavian".to_string(),
        ("mile-scandinavian", false) => "miles-scandinavian".to_string(),
        ("percent", _) => "percent".to_string(),
        (_, true) => unit.to_string(),
        (_, false) => format!("{unit}s"),
    }
}

/// Format a finite-or-not number to its display string.
pub fn format_to_string(opts: &NfResolved, x: f64) -> String {
    partition_number(opts, x)
        .into_iter()
        .map(|p| p.value)
        .collect()
}

/// Format a [`MathValue`] to its display string.
pub(crate) fn format_math_value_to_string(opts: &NfResolved, value: &MathValue) -> String {
    partition_math_value(opts, value)
        .into_iter()
        .map(|p| p.value)
        .collect()
}

/// Format an exact BigInt magnitude without narrowing through `f64`.
pub fn format_bigint_to_string(opts: &NfResolved, negative: bool, digits: &str) -> String {
    partition_bigint(opts, negative, digits)
        .into_iter()
        .map(|part| part.value)
        .collect()
}

/// The `[[Source]]` of a `formatRangeToParts` part.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RangeSource {
    StartRange,
    EndRange,
    Shared,
}

impl RangeSource {
    pub fn as_str(self) -> &'static str {
        match self {
            RangeSource::StartRange => "startRange",
            RangeSource::EndRange => "endRange",
            RangeSource::Shared => "shared",
        }
    }
}

/// The range separator of the frozen locale profile (CLDR
/// `miscPatterns/range` with its `{0}` and `{1}` removed), or `None` for a
/// locale whose range data is not modeled.
fn range_separator(locale: &str) -> Option<&'static str> {
    match (
        locale_language(locale).as_str(),
        locale_region(locale).as_deref(),
    ) {
        ("en", _) => Some("\u{2013}"),
        ("pt", Some("PT")) => Some(" - "),
        _ => None,
    }
}

/// Whether `formatRange` has range data for this locale.
pub fn range_locale_is_modeled(locale: &str) -> bool {
    range_separator(locale).is_some()
}

/// One side of a range, split as ICU's number range formatter sees it: the
/// outer modifier (a unit or a currency name, with the literal joining it),
/// the middle modifier (signs, currency symbols and codes, percent and
/// compact affixes), and the number itself, whose exponent parts are the
/// inner modifier.
struct RangeSide {
    outer_prefix: Vec<Part>,
    middle_prefix: Vec<Part>,
    number: Vec<Part>,
    middle_suffix: Vec<Part>,
    outer_suffix: Vec<Part>,
}

fn is_number_part(kind: PartType) -> bool {
    matches!(
        kind,
        PartType::Integer
            | PartType::Group
            | PartType::Decimal
            | PartType::Fraction
            | PartType::Nan
            | PartType::Infinity
            | PartType::ExponentSeparator
            | PartType::ExponentMinusSign
            | PartType::ExponentInteger
    )
}

fn is_outer_part(opts: &NfResolved, part: &Part) -> bool {
    part.kind == PartType::Unit
        || (part.kind == PartType::Currency && opts.currency_display == CurrencyDisplay::Name)
}

fn code_point_count(parts: &[Part]) -> usize {
    parts.iter().map(|part| part.value.chars().count()).sum()
}

fn split_range_side(opts: &NfResolved, mut parts: Vec<Part>) -> RangeSide {
    let first = parts
        .iter()
        .position(|part| is_number_part(part.kind))
        .unwrap_or(parts.len());
    let last = parts
        .iter()
        .rposition(|part| is_number_part(part.kind))
        .map_or(first, |at| at + 1);
    let mut suffix = parts.split_off(last);
    let number = parts.split_off(first);
    let mut prefix = parts;
    // The outer prefix runs through the last outer part and a literal after
    // it; the outer suffix from the first outer part and a literal before it.
    let mut outer_prefix_end = prefix
        .iter()
        .rposition(|part| is_outer_part(opts, part))
        .map_or(0, |at| at + 1);
    if outer_prefix_end > 0
        && prefix
            .get(outer_prefix_end)
            .is_some_and(|part| part.kind == PartType::Literal)
    {
        outer_prefix_end += 1;
    }
    let middle_prefix = prefix.split_off(outer_prefix_end);
    let mut outer_suffix_start = suffix
        .iter()
        .position(|part| is_outer_part(opts, part))
        .unwrap_or(suffix.len());
    if outer_suffix_start > 0
        && outer_suffix_start < suffix.len()
        && suffix[outer_suffix_start - 1].kind == PartType::Literal
    {
        outer_suffix_start -= 1;
    }
    let outer_suffix = suffix.split_off(outer_suffix_start);
    RangeSide {
        outer_prefix: prefix,
        middle_prefix,
        number,
        middle_suffix: suffix,
        outer_suffix,
    }
}

/// ECMA-402 PartitionNumberRangePattern steps 2 to 10 for two numbers that
/// are not NaN, or `None` when the locale's range data is not modeled.
///
/// When both ends format alike, FormatApproximately puts the approximately
/// sign where the sign goes, at the front, and every part is shared.
/// Otherwise CollapseNumberRange follows ICU's `auto` collapse, as engines
/// built on ICU do: the outer modifier is shared when both ends have the same
/// one; the middle modifier is shared when, in addition, both ends have the
/// same one and it is more than one code point (`+$2.90–3.10`, but
/// `$3 – $5`); the exponent is never shared. When a nonempty modifier of the
/// start stays repeated, the separator gains a space on each side that lacks
/// one.
pub(crate) fn partition_math_value_range(
    opts: &NfResolved,
    x: &MathValue,
    y: &MathValue,
) -> Option<Vec<(Part, RangeSource)>> {
    let separator = range_separator(&opts.locale)?;
    let x_parts = partition_math_value(opts, x);
    let y_parts = partition_math_value(opts, y);
    let text = |parts: &[Part]| {
        parts
            .iter()
            .map(|part| part.value.as_str())
            .collect::<String>()
    };
    if text(&x_parts) == text(&y_parts) {
        let mut parts = vec![(
            Part::new(PartType::ApproximatelySign, "~"),
            RangeSource::Shared,
        )];
        parts.extend(x_parts.into_iter().map(|part| (part, RangeSource::Shared)));
        return Some(parts);
    }
    let start = split_range_side(opts, x_parts);
    let end = split_range_side(opts, y_parts);
    let collapse_outer =
        start.outer_prefix == end.outer_prefix && start.outer_suffix == end.outer_suffix;
    let start_middle =
        code_point_count(&start.middle_prefix) + code_point_count(&start.middle_suffix);
    let collapse_middle = collapse_outer
        && start.middle_prefix == end.middle_prefix
        && start.middle_suffix == end.middle_suffix
        && start_middle > 1;
    let start_outer = code_point_count(&start.outer_prefix) + code_point_count(&start.outer_suffix);
    let start_inner = code_point_count(
        &start
            .number
            .iter()
            .filter(|part| {
                matches!(
                    part.kind,
                    PartType::ExponentSeparator
                        | PartType::ExponentMinusSign
                        | PartType::ExponentInteger
                )
            })
            .cloned()
            .collect::<Vec<_>>(),
    );
    let spaced = (!collapse_outer && start_outer > 0)
        || (!collapse_middle && start_middle > 0)
        || start_inner > 0;
    let mut separator = separator.to_string();
    if spaced {
        if !separator.starts_with(char::is_whitespace) {
            separator.insert(0, ' ');
        }
        if !separator.ends_with(char::is_whitespace) {
            separator.push(' ');
        }
    }

    let mut result = Vec::new();
    let shared = |parts: &[Part], result: &mut Vec<(Part, RangeSource)>| {
        result.extend(
            parts
                .iter()
                .cloned()
                .map(|part| (part, RangeSource::Shared)),
        );
    };
    if collapse_outer {
        shared(&start.outer_prefix, &mut result);
    }
    if collapse_middle {
        shared(&start.middle_prefix, &mut result);
    }
    for (side, source) in [
        (&start, RangeSource::StartRange),
        (&end, RangeSource::EndRange),
    ] {
        if source == RangeSource::EndRange {
            result.push((
                Part::new(PartType::Literal, separator.clone()),
                RangeSource::Shared,
            ));
        }
        let mut own: Vec<&Part> = Vec::new();
        if !collapse_outer {
            own.extend(&side.outer_prefix);
        }
        if !collapse_middle {
            own.extend(&side.middle_prefix);
        }
        own.extend(&side.number);
        if !collapse_middle {
            own.extend(&side.middle_suffix);
        }
        if !collapse_outer {
            own.extend(&side.outer_suffix);
        }
        result.extend(own.into_iter().cloned().map(|part| (part, source)));
    }
    if collapse_middle {
        shared(&start.middle_suffix, &mut result);
    }
    if collapse_outer {
        shared(&start.outer_suffix, &mut result);
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decimal(locale: &str) -> NfResolved {
        NfResolved {
            locale: locale.to_string(),
            numbering_system: "latn".to_string(),
            style: Style::Decimal,
            notation: Notation::Standard,
            compact_display: CompactDisplay::Short,
            sign_display: SignDisplay::Auto,
            grouping: Grouping::Auto,
            currency: None,
            currency_display: CurrencyDisplay::Symbol,
            currency_sign: CurrencySign::Standard,
            unit: None,
            unit_display: UnitDisplay::Short,
            min_integer_digits: 1,
            min_fraction_digits: 0,
            max_fraction_digits: 3,
            min_significant_digits: None,
            max_significant_digits: None,
            rounding_type: RoundingType::FractionDigits,
            rounding_increment: 1,
            rounding_mode: RoundingMode::HalfExpand,
            trailing_zero_display: TrailingZeroDisplay::Auto,
        }
    }

    #[test]
    fn decimal_grouping_en_us() {
        let f = decimal("en-US");
        assert_eq!(format_to_string(&f, 12345.678), "12,345.678");
        assert_eq!(format_to_string(&f, 1000.0), "1,000");
        assert_eq!(format_to_string(&f, 100.0), "100");
        assert_eq!(format_to_string(&f, -1.0), "-1");
        assert_eq!(format_to_string(&f, 0.0), "0");
    }

    #[test]
    fn decimal_grouping_de_de() {
        let f = decimal("de-DE");
        assert_eq!(format_to_string(&f, 12345.678), "12.345,678");
        assert_eq!(format_to_string(&f, 1000.0), "1.000");
    }

    #[test]
    fn decimal_grouping_en_in() {
        let f = decimal("en-IN");
        assert_eq!(format_to_string(&f, 100000.0), "1,00,000");
        assert_eq!(format_to_string(&f, 10000.0), "10,000");
        assert_eq!(format_to_string(&f, 1000.0), "1,000");
    }

    #[test]
    fn bigint_formatting_preserves_all_digits() {
        let mut f = decimal("en-IN");
        assert_eq!(
            format_bigint_to_string(&f, false, "123456789012345678901234567890"),
            "1,23,45,67,89,01,23,45,67,89,01,23,45,67,890",
        );
        assert_eq!(
            format_bigint_to_string(&f, true, "123456789012345678901234567890"),
            "-1,23,45,67,89,01,23,45,67,89,01,23,45,67,890",
        );
        f.numbering_system = "thai".to_string();
        assert_eq!(
            format_bigint_to_string(&f, false, "12345678901234567890"),
            "๑,๒๓,๔๕,๖๗,๘๙,๐๑,๒๓,๔๕,๖๗,๘๙๐",
        );
    }

    #[test]
    fn negative_zero_and_signdisplay() {
        let mut f = decimal("en-US");
        f.sign_display = SignDisplay::Always;
        assert_eq!(format_to_string(&f, 987.0), "+987");
        assert_eq!(format_to_string(&f, -987.0), "-987");
        assert_eq!(format_to_string(&f, 0.0), "+0");
        assert_eq!(format_to_string(&f, -0.0), "-0");
        f.sign_display = SignDisplay::ExceptZero;
        assert_eq!(format_to_string(&f, 0.0), "0");
        // A value that rounds to zero is treated as zero: no sign under
        // exceptZero (even though -0.0001 is mathematically negative).
        assert_eq!(format_to_string(&f, -0.0001), "0");
        assert_eq!(format_to_string(&f, 0.0001), "0");
        // A non-zero-rounding value still gets its sign.
        assert_eq!(format_to_string(&f, -0.5), "-0.5");
        assert_eq!(format_to_string(&f, 0.5), "+0.5");
    }

    #[test]
    fn percent() {
        let mut f = decimal("en-US");
        f.style = Style::Percent;
        assert_eq!(format_to_string(&f, 0.20), "20%");
        assert_eq!(format_to_string(&f, 0.011), "1.1%");
    }

    #[test]
    fn currency_and_unit_patterns_are_typed_and_shared_by_bigint() {
        let mut currency = decimal("en-US");
        currency.style = Style::Currency;
        currency.currency = Some("USD".to_string());
        currency.min_fraction_digits = 2;
        currency.max_fraction_digits = 2;
        assert_eq!(format_to_string(&currency, 1.0), "$1.00");
        assert_eq!(format_bigint_to_string(&currency, false, "1"), "$1.00");
        assert_eq!(
            partition_number(&currency, -1.0)
                .into_iter()
                .map(|part| (part.kind, part.value))
                .collect::<Vec<_>>(),
            vec![
                (PartType::MinusSign, "-".to_string()),
                (PartType::Currency, "$".to_string()),
                (PartType::Integer, "1".to_string()),
                (PartType::Decimal, ".".to_string()),
                (PartType::Fraction, "00".to_string()),
            ],
        );
        currency.currency_sign = CurrencySign::Accounting;
        assert_eq!(format_to_string(&currency, -1.0), "($1.00)");
        currency.currency_sign = CurrencySign::Standard;
        currency.currency_display = CurrencyDisplay::Name;
        assert_eq!(format_to_string(&currency, 1.0), "1.00 US dollars");

        let mut unit = decimal("en-US");
        unit.style = Style::Unit;
        unit.unit = Some("meter".to_string());
        assert_eq!(format_to_string(&unit, 1.0), "1 m");
        assert_eq!(format_bigint_to_string(&unit, false, "2"), "2 m");
        unit.unit_display = UnitDisplay::Long;
        assert_eq!(format_to_string(&unit, 1.0), "1 meter");
        assert_eq!(format_to_string(&unit, 2.0), "2 meters");
        unit.notation = Notation::Scientific;
        assert_eq!(format_to_string(&unit, 1.0), "1E0 meter");
        unit.notation = Notation::Engineering;
        assert_eq!(format_to_string(&unit, 1.0), "1E0 meter");
        unit.notation = Notation::Standard;
        unit.min_fraction_digits = 2;
        assert_eq!(format_to_string(&unit, 1.0), "1.00 meters");
        unit.min_fraction_digits = 0;
        unit.unit = Some("percent".to_string());
        assert_eq!(format_to_string(&unit, 12.0), "12 percent");
        unit.unit = Some("celsius".to_string());
        assert_eq!(format_to_string(&unit, 12.0), "12 degrees Celsius");
    }

    #[test]
    fn significant_digits() {
        let mut f = decimal("en-US");
        f.grouping = Grouping::Never;
        f.rounding_type = RoundingType::SignificantDigits;
        f.min_significant_digits = Some(3);
        f.max_significant_digits = Some(5);
        assert_eq!(format_to_string(&f, 0.0), "0.00");
        assert_eq!(format_to_string(&f, 123.0), "123");
        assert_eq!(format_to_string(&f, 123.45), "123.45");
        assert_eq!(format_to_string(&f, 123.44499), "123.44");
        assert_eq!(format_to_string(&f, 123.44501), "123.45");
        assert_eq!(format_to_string(&f, 1.2), "1.20");
        assert_eq!(format_to_string(&f, 123445.01), "123450");
        assert_eq!(
            format_to_string(&f, 12344501000000000000000000000000000.0),
            "12345000000000000000000000000000000"
        );
    }

    /// `roundingPriority` picks by [[RoundingMagnitude]] (the maximum
    /// digits), keeping the chosen setting's own minimum digits: test262's
    /// `test-option-roundingPriority-mixed-options.js` rows, with the
    /// defaults `SetNumberFormatDigitOptions` resolves (significant 1 to 21,
    /// fraction 0 to max(3, minimumFractionDigits)).
    #[test]
    fn rounding_priority_compares_rounding_magnitude() {
        // "mnsd mxsd mnfd mxfd; morePrecision of 1 1.625 1.875; lessPrecision"
        let rows = [
            "2 21 2 3; 1.0 1.625 1.875; 1.00 1.625 1.875",
            "1 2 0 2; 1 1.63 1.88; 1 1.6 1.9",
            "3 21 1 3; 1.00 1.625 1.875; 1.0 1.625 1.875",
            "1 21 3 3; 1 1.625 1.875; 1.000 1.625 1.875",
            "3 21 0 1; 1.00 1.625 1.875; 1 1.6 1.9",
            "1 2 3 3; 1.000 1.625 1.875; 1 1.6 1.9",
            "1 3 0 1; 1 1.63 1.88; 1 1.6 1.9",
            "1 4 1 2; 1 1.625 1.875; 1.0 1.63 1.88",
        ];
        for row in rows {
            let fields: Vec<Vec<&str>> = row.split("; ").map(|f| f.split(' ').collect()).collect();
            let digits: Vec<u32> = fields[0].iter().map(|d| d.parse().unwrap()).collect();
            let (mnsd, mxsd, mnfd, mxfd) = (digits[0], digits[1], digits[2], digits[3]);
            for (ty, want) in [
                (RoundingType::MorePrecision, &fields[1]),
                (RoundingType::LessPrecision, &fields[2]),
            ] {
                let mut f = decimal("en-US");
                f.grouping = Grouping::Never;
                f.rounding_type = ty;
                f.min_significant_digits = Some(mnsd);
                f.max_significant_digits = Some(mxsd);
                f.min_fraction_digits = mnfd;
                f.max_fraction_digits = mxfd;
                for (x, w) in [1.0, 1.625, 1.875].into_iter().zip(want.iter()) {
                    assert_eq!(
                        format_to_string(&f, x),
                        *w,
                        "{ty:?} sd {mnsd}..{mxsd} fd {mnfd}..{mxfd} of {x}"
                    );
                }
            }
        }
    }

    #[test]
    fn rounding_modes() {
        let mut f = decimal("en-US");
        f.max_fraction_digits = 0;
        f.min_fraction_digits = 0;
        for (mode, up, down) in [
            (RoundingMode::Ceil, "3", "-2"),
            (RoundingMode::Floor, "2", "-3"),
            (RoundingMode::Expand, "3", "-3"),
            (RoundingMode::Trunc, "2", "-2"),
        ] {
            f.rounding_mode = mode;
            assert_eq!(format_to_string(&f, 2.5), up, "{mode:?} +");
            assert_eq!(format_to_string(&f, -2.5), down, "{mode:?} -");
        }
        f.rounding_mode = RoundingMode::HalfEven;
        assert_eq!(format_to_string(&f, 2.5), "2");
        assert_eq!(format_to_string(&f, 3.5), "4");
    }

    #[test]
    fn scientific_and_engineering() {
        let mut sci = decimal("en-US");
        sci.notation = Notation::Scientific;
        assert_eq!(format_to_string(&sci, 0.000345), "3.45E-4");
        assert_eq!(format_to_string(&sci, 3.45), "3.45E0");
        assert_eq!(format_to_string(&sci, 34.5), "3.45E1");
        assert_eq!(format_to_string(&sci, 543.0), "5.43E2");
        assert_eq!(format_to_string(&sci, 543211.1), "5.432E5");
        let mut eng = decimal("en-US");
        eng.notation = Notation::Engineering;
        assert_eq!(format_to_string(&eng, 0.000345), "345E-6");
        assert_eq!(format_to_string(&eng, 34.5), "34.5E0");
        assert_eq!(format_to_string(&eng, 543.0), "543E0");
        assert_eq!(format_to_string(&eng, 5430.0), "5.43E3");
        assert_eq!(format_to_string(&eng, 543211.1), "543.211E3");
    }

    #[test]
    fn rounding_increment() {
        let mut f = decimal("en-US");
        f.max_fraction_digits = 2;
        f.min_fraction_digits = 2;
        f.rounding_increment = 5;
        // Round to a multiple of 0.05.
        assert_eq!(format_to_string(&f, 1.23), "1.25");
        assert_eq!(format_to_string(&f, 1.22), "1.20");
    }

    fn range_text(f: &NfResolved, x: &MathValue, y: &MathValue) -> String {
        partition_math_value_range(f, x, y)
            .expect("modeled range locale")
            .into_iter()
            .map(|(part, _)| part.value)
            .collect()
    }

    fn currency(locale: &str, code: &str) -> NfResolved {
        let mut f = decimal(locale);
        f.style = Style::Currency;
        f.currency = Some(code.to_string());
        f.min_fraction_digits = 2;
        f.max_fraction_digits = 2;
        f
    }

    /// ECMA-402 PartitionNumberRangePattern with ICU's `auto` collapse, on
    /// test262's `formatRange/en-US.js` and `pt-PT.js` examples: a
    /// one-code-point middle modifier (`$`) repeats and spaces the separator,
    /// a longer one (`+$`, NBSP and euro) is shared, and ends that format
    /// alike are approximate.
    #[test]
    fn format_range_collapses_like_icu_auto() {
        let n = MathValue::Number;
        let mut usd0 = currency("en-US", "USD");
        usd0.min_fraction_digits = 0;
        usd0.max_fraction_digits = 0;
        assert_eq!(range_text(&usd0, &n(3.0), &n(5.0)), "$3 \u{2013} $5");
        assert_eq!(range_text(&usd0, &n(2.9), &n(3.1)), "~$3");
        let mut usd_plus = currency("en-US", "USD");
        usd_plus.sign_display = SignDisplay::Always;
        assert_eq!(
            range_text(&usd_plus, &n(2.9), &n(3.1)),
            "+$2.90\u{2013}3.10"
        );
        let big = |s: &str| MathValue::from_numeric_literal(s).unwrap();
        assert_eq!(
            range_text(
                &decimal("en-US"),
                &big("987654321987654321"),
                &big("987654321987654322")
            ),
            "987,654,321,987,654,321\u{2013}987,654,321,987,654,322"
        );

        let mut eur0 = currency("pt-PT", "EUR");
        eur0.min_fraction_digits = 0;
        eur0.max_fraction_digits = 0;
        assert_eq!(range_text(&eur0, &n(3.0), &n(5.0)), "3 - 5\u{a0}\u{20ac}");
        assert_eq!(range_text(&eur0, &n(2.9), &n(3.1)), "~3\u{a0}\u{20ac}");
        let mut eur_plus = currency("pt-PT", "EUR");
        eur_plus.sign_display = SignDisplay::Always;
        assert_eq!(
            range_text(&eur_plus, &n(2.9), &n(3.1)),
            "+2,90 - 3,10\u{a0}\u{20ac}"
        );

        // A plain decimal has no modifier; a lone minus sign repeats.
        let plain = decimal("en-US");
        assert_eq!(range_text(&plain, &n(3.0), &n(5.0)), "3\u{2013}5");
        assert_eq!(range_text(&plain, &n(-5.0), &n(-3.0)), "-5 \u{2013} -3");
        assert_eq!(range_text(&plain, &n(5.0), &n(-3.0)), "5\u{2013}-3");
        // A unit is the outer modifier and is shared.
        let mut meters = decimal("en-US");
        meters.style = Style::Unit;
        meters.unit = Some("meter".to_string());
        assert_eq!(range_text(&meters, &n(3.0), &n(5.0)), "3\u{2013}5 m");
        // Unmodeled range data is not borrowed from another locale.
        assert!(partition_math_value_range(&decimal("de-DE"), &n(3.0), &n(5.0)).is_none());
    }

    /// formatRangeToParts' sources: the en-US.js example parts.
    #[test]
    fn format_range_parts_carry_sources() {
        let n = MathValue::Number;
        let mut usd0 = currency("en-US", "USD");
        usd0.min_fraction_digits = 0;
        usd0.max_fraction_digits = 0;
        let parts = |x, y| -> Vec<(String, String, String)> {
            partition_math_value_range(&usd0, &n(x), &n(y))
                .unwrap()
                .into_iter()
                .map(|(part, source)| {
                    (
                        part.kind.as_str().to_string(),
                        part.value,
                        source.as_str().to_string(),
                    )
                })
                .collect()
        };
        let row = |t: &str, v: &str, s: &str| (t.to_string(), v.to_string(), s.to_string());
        assert_eq!(
            parts(3.0, 5.0),
            vec![
                row("currency", "$", "startRange"),
                row("integer", "3", "startRange"),
                row("literal", " \u{2013} ", "shared"),
                row("currency", "$", "endRange"),
                row("integer", "5", "endRange"),
            ]
        );
        assert_eq!(
            parts(2.999, 3.001),
            vec![
                row("approximatelySign", "~", "shared"),
                row("currency", "$", "shared"),
                row("integer", "3", "shared"),
            ]
        );
    }

    /// European Portuguese groups with a no-break space, and under
    /// `useGrouping: "auto"` only from five integer digits (CLDR pt-PT
    /// `minimumGroupingDigits` 2): test262's `formatRange/pt-PT.js`.
    #[test]
    fn pt_pt_groups_with_no_break_space_from_five_digits() {
        let f = decimal("pt-PT");
        assert_eq!(format_to_string(&f, 1234.5), "1234,5");
        assert_eq!(format_to_string(&f, 12345.0), "12\u{a0}345");
        let big = MathValue::from_numeric_literal("987654321987654321").unwrap();
        assert_eq!(
            format_math_value_to_string(&f, &big),
            "987\u{a0}654\u{a0}321\u{a0}987\u{a0}654\u{a0}321"
        );
        let mut always = decimal("pt-PT");
        always.grouping = Grouping::Always;
        assert_eq!(format_to_string(&always, 1234.0), "1\u{a0}234");
        // Brazilian Portuguese is unchanged.
        assert_eq!(format_to_string(&decimal("pt-BR"), 1234.0), "1.234");
    }

    #[test]
    fn german_percent_sign_follows_a_no_break_space() {
        let mut f = decimal("de-DE");
        f.style = Style::Percent;
        assert_eq!(format_to_string(&f, 0.2), "20\u{a0}%");
        assert_eq!(format_to_string(&f, -0.2), "-20\u{a0}%");
        assert_eq!(format_to_string(&f, 12.345), "1.234,5\u{a0}%");
        assert_eq!(
            format_bigint_to_string(&f, false, "88776655"),
            "8.877.665.500\u{a0}%"
        );
        let parts: Vec<(&str, String)> = partition_number(&f, 0.5)
            .into_iter()
            .map(|part| (part.kind.as_str(), part.value))
            .collect();
        assert_eq!(
            parts,
            vec![
                ("integer", "50".to_string()),
                ("literal", "\u{a0}".to_string()),
                ("percentSign", "%".to_string()),
            ]
        );
        // Swiss German and English keep the sign against the number.
        let mut swiss = decimal("de-CH");
        swiss.style = Style::Percent;
        assert_eq!(format_to_string(&swiss, 0.2), "20%");
        let mut english = decimal("en-US");
        english.style = Style::Percent;
        assert_eq!(format_to_string(&english, 0.2), "20%");
    }
}
