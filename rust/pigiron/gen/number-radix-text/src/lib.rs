#![forbid(unsafe_code)]

use std::cmp::Ordering;

// req: RADIX-TEXT-BOUND-1
// In units of 2^-1075, a binary64 magnitude occupies at most 2099 bits.
// Normalizing the radix bucket scales one side to at most 36 times the other.
// Searching 57 grids can then add at most 56 * 6 bits to a midpoint distance.
const LIMBS: usize = 40;

#[derive(Clone, Copy)]
struct Wide {
    limbs: [u64; LIMBS],
    used: usize,
}

impl Wide {
    fn shifted(value: u64, shift: usize) -> Self {
        let mut limbs = [0; LIMBS];
        let index = shift / 64;
        let offset = shift % 64;
        limbs[index] = value << offset;
        let mut used = index + 1;
        if offset != 0 {
            limbs[index + 1] = value >> (64 - offset);
            used += usize::from(limbs[index + 1] != 0);
        }
        Self { limbs, used }
    }

    fn cmp(&self, other: &Self) -> Ordering {
        self.used.cmp(&other.used).then_with(|| {
            self.limbs[..self.used]
                .iter()
                .rev()
                .cmp(other.limbs[..other.used].iter().rev())
        })
    }

    fn multiply(&mut self, factor: u8) {
        let mut carry = 0;
        for limb in &mut self.limbs[..self.used] {
            let scaled = u128::from(*limb) * u128::from(factor) + carry;
            *limb = scaled as u64;
            carry = scaled >> 64;
        }
        if carry != 0 {
            self.limbs[self.used] = carry as u64;
            self.used += 1;
        }
    }

    fn subtract(&mut self, other: &Self) {
        let mut borrow = false;
        for index in 0..self.used {
            let (difference, first_borrow) = self.limbs[index].overflowing_sub(other.limbs[index]);
            let (difference, second_borrow) = difference.overflowing_sub(u64::from(borrow));
            self.limbs[index] = difference;
            borrow = first_borrow || second_borrow;
        }
        while self.used != 0 && self.limbs[self.used - 1] == 0 {
            self.used -= 1;
        }
    }
}

// req: RADIX-TEXT-ROUND-1
fn shortest(exponent: usize, fraction: u64, radix: u8) -> (u64, i32) {
    let significand = if exponent == 0 {
        fraction
    } else {
        (1 << 52) | fraction
    };
    let shift = exponent.max(1);
    let mut remainder = Wide::shifted(significand, shift);
    let mut denominator = Wide::shifted(1, 1075);
    // Both midpoint distances are half an ulp except on the low side
    // of a normal power of two above the subnormal transition.
    let mut lower = Wide::shifted(1, shift - 1 - usize::from(exponent > 1 && fraction == 0));
    let mut upper = Wide::shifted(1, shift - 1);
    let inclusive = significand % 2 == 0;

    let mut power = 0;
    while remainder.cmp(&denominator) == Ordering::Less {
        remainder.multiply(radix);
        lower.multiply(radix);
        upper.multiply(radix);
        power -= 1;
    }
    loop {
        let mut next = denominator;
        next.multiply(radix);
        if remainder.cmp(&next) == Ordering::Less {
            break;
        }
        denominator = next;
        power += 1;
    }

    let base = u64::from(radix);
    let mut floor = 0;
    // req: RADIX-TEXT-BOUND-1
    for _ in 0..57 {
        // If the previous grid failed, its spacing exceeded the lower
        // midpoint distance (at least x / 2^54). Thus this grid's floor
        // significand is below radix * 2^54. The first grid needs one digit.
        floor *= base;
        while remainder.cmp(&denominator) != Ordering::Less {
            remainder.subtract(&denominator);
            floor += 1;
        }

        let mut above_distance = denominator;
        above_distance.subtract(&remainder);
        let admissible = |distance: &Wide, limit: &Wide| match distance.cmp(limit) {
            Ordering::Less => true,
            Ordering::Equal => inclusive,
            Ordering::Greater => false,
        };
        let below_ok = admissible(&remainder, &lower);
        let above_ok = admissible(&above_distance, &upper);
        if below_ok || above_ok {
            let below_candidate = normalize(floor, power, base);
            let above_candidate = normalize(floor + 1, power, base);
            if !below_ok {
                return above_candidate;
            }
            if above_ok {
                let (below, _) = below_candidate;
                let (above, _) = above_candidate;
                match remainder.cmp(&above_distance) {
                    Ordering::Greater => return above_candidate,
                    Ordering::Equal if below % 2 != 0 && above % 2 == 0 => {
                        return above_candidate;
                    }
                    _ => {}
                }
            }
            return below_candidate;
        }

        remainder.multiply(radix);
        lower.multiply(radix);
        upper.multiply(radix);
        power -= 1;
    }
    unreachable!("the 57-digit grid contains an admissible floor");
}

fn normalize(mut significand: u64, mut power: i32, radix: u64) -> (u64, i32) {
    while significand.is_multiple_of(radix) {
        significand /= radix;
        power += 1;
    }
    (significand, power)
}

// req: RADIX-TEXT-ROUND-1, RADIX-TEXT-BOUND-1
pub fn number_radix_text(bits: u64, radix: u8) -> Option<String> {
    if !(2..=36).contains(&radix) {
        return None;
    }
    let negative = bits >> 63 != 0;
    let exponent = ((bits >> 52) & 0x7ff) as usize;
    let fraction = bits & ((1 << 52) - 1);

    if exponent == 0x7ff {
        return match (fraction, negative) {
            (0, false) => Some(String::from("Infinity")),
            (0, true) => Some(String::from("-Infinity")),
            _ if bits == 0x7ff8_0000_0000_0000 => Some(String::from("NaN")),
            _ => None,
        };
    }
    if exponent == 0 && fraction == 0 {
        return Some(String::from("0"));
    }

    let (mut significand, power) = shortest(exponent, fraction, radix);
    let alphabet = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let base = u64::from(radix);
    let mut storage = [0; 57];
    let mut start = storage.len();
    while significand != 0 {
        start -= 1;
        storage[start] = alphabet[(significand % base) as usize];
        significand /= base;
    }
    let digits = std::str::from_utf8(&storage[start..]).expect("radix digits are ASCII");
    let n = power + digits.len() as i32;
    let mut result = String::new();
    if negative {
        result.push('-');
    }
    if radix == 10 && !(-5..=21).contains(&n) {
        result.push_str(&digits[..1]);
        if digits.len() > 1 {
            result.push('.');
            result.push_str(&digits[1..]);
        }
        result.push('e');
        let exponent = n - 1;
        result.push(if exponent < 0 { '-' } else { '+' });
        result.push_str(&exponent.unsigned_abs().to_string());
    } else if n <= 0 {
        result.push_str("0.");
        result.extend(std::iter::repeat_n('0', n.unsigned_abs() as usize));
        result.push_str(digits);
    } else {
        let split = n as usize;
        if split >= digits.len() {
            result.push_str(digits);
            result.extend(std::iter::repeat_n('0', split - digits.len()));
        } else {
            result.push_str(&digits[..split]);
            result.push('.');
            result.push_str(&digits[split..]);
        }
    }
    Some(result)
}
