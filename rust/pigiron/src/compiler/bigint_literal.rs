use std::{cell::OnceCell, collections::BTreeMap, rc::Rc, sync::Arc};

use super::CompileError::{self, SourceLimit};

pub(crate) const MAX_BIGINT_PAYLOAD: usize = 131_072;
pub(crate) const MAX_BIGINT_LITERAL_WIDTH: u64 = 1_048_576;

pub(crate) fn operand_width(payload_len: usize) -> u64 {
    // Only used for an already bounded, nonempty payload.
    1 + 4 * ((payload_len - 1) as u64).div_ceil(4)
}

pub(super) struct SourceBudget {
    literals: BTreeMap<usize, Rc<BigIntLiteral>>,
    conversion: u64,
    rendering: u64,
}

impl Default for SourceBudget {
    fn default() -> Self {
        Self {
            literals: BTreeMap::new(),
            conversion: 60_000_000,
            rendering: 75_000_000,
        }
    }
}

#[derive(Debug)]
pub(super) struct BigIntLiteral {
    pub(super) payload: Arc<[u8]>,
    digits: u64,
    decimal: OnceCell<Vec<u16>>,
}

impl SourceBudget {
    // req: BIGINT-GUEST-LEX-1, BIGINT-GUEST-BOUNDS-1
    pub(super) fn literal(
        &mut self,
        offset: usize,
        spelling: &str,
        radix: u32,
    ) -> Result<Rc<BigIntLiteral>, CompileError> {
        if let Some(literal) = self.literals.get(&offset) {
            return Ok(literal.clone());
        }
        let bytes = if radix == 10 {
            spelling
        } else {
            &spelling[2..]
        }
        .as_bytes();
        let digits = bytes.iter().filter(|&&byte| byte != b'_').count() as u64;
        let limbs = digits.div_ceil(8);
        let work = digits
            + limbs
            + if radix == 10 {
                limbs * digits.div_ceil(9)
            } else {
                0
            };
        self.conversion = self.conversion.checked_sub(work).ok_or(SourceLimit)?;
        let mut words = vec![0; usize::try_from(limbs).map_err(|_| SourceLimit)?];
        let digits_iter = bytes
            .iter()
            .filter_map(|&byte| char::from(byte).to_digit(radix));
        if radix == 10 {
            let mut block = 0;
            let mut block_digits = 0;
            let mut used = 0;
            for digit in digits_iter {
                block = block * 10 + digit;
                block_digits += 1;
                if block_digits == 9 {
                    multiply_add(&mut words, &mut used, 1_000_000_000, block);
                    block = 0;
                    block_digits = 0;
                }
            }
            if block_digits != 0 {
                multiply_add(&mut words, &mut used, 10_u32.pow(block_digits), block);
            }
        } else {
            let width = radix.trailing_zeros() as usize;
            for (index, digit) in digits_iter.rev().enumerate() {
                let bit = index * width;
                let word = bit / 32;
                let shift = bit % 32;
                words[word] |= digit << shift;
                if shift + width > 32 {
                    words[word + 1] |= digit >> (32 - shift);
                }
            }
        }
        let mut payload = vec![0];
        let mut nonzero = false;
        for byte in words.iter().rev().flat_map(|word| word.to_be_bytes()) {
            nonzero |= byte != 0;
            if nonzero {
                payload.push(byte);
            }
        }
        if payload.len() > MAX_BIGINT_PAYLOAD {
            return Err(SourceLimit);
        }
        let literal = Rc::new(BigIntLiteral {
            payload: payload.into(),
            digits,
            decimal: OnceCell::new(),
        });
        self.literals.insert(offset, literal.clone());
        Ok(literal)
    }

    // req: BIGINT-GUEST-LEX-1, BIGINT-GUEST-BOUNDS-1
    pub(super) fn static_name(
        &mut self,
        literal: &BigIntLiteral,
    ) -> Result<Vec<u16>, CompileError> {
        if let Some(decimal) = literal.decimal.get() {
            return Ok(decimal.clone());
        }
        let limbs = literal.digits.div_ceil(8);
        let digits = (4 * literal.digits * 30_103).div_ceil(100_000).max(1);
        let chunks = digits.div_ceil(9);
        let work = 4 * limbs + limbs * chunks + 4 * chunks + 2 * digits;
        self.rendering = self.rendering.checked_sub(work).ok_or(SourceLimit)?;

        let mut words = Vec::new();
        for bytes in literal.payload[1..].rchunks(4) {
            let mut word = [0; 4];
            word[4 - bytes.len()..].copy_from_slice(bytes);
            words.push(u32::from_be_bytes(word));
        }
        let mut chunks = Vec::new();
        while !words.is_empty() {
            let mut remainder = 0;
            for word in words.iter_mut().rev() {
                let n = (remainder << 32) | u64::from(*word);
                *word = (n / 1_000_000_000) as u32;
                remainder = n % 1_000_000_000;
            }
            if words.last() == Some(&0) {
                words.pop();
            }
            chunks.push(remainder as u32);
        }
        let leading = chunks.pop().unwrap_or(0).to_string();
        let length = leading.len() + 9 * chunks.len();
        if length > crate::heap::MAX_STRING_UNITS {
            return Err(SourceLimit);
        }
        let mut units = Vec::with_capacity(length);
        units.extend(leading.encode_utf16());
        for chunk in chunks.into_iter().rev() {
            let mut digits = [u16::from(b'0'); 9];
            let mut number = chunk;
            for digit in digits.iter_mut().rev() {
                *digit += (number % 10) as u16;
                number /= 10;
            }
            units.extend(digits);
        }
        let _ = literal.decimal.set(units.clone());
        Ok(units)
    }
}

fn multiply_add(words: &mut [u32], used: &mut usize, base: u32, digits: u32) {
    let mut carry = u64::from(digits);
    for word in &mut words[..*used] {
        let value = u64::from(*word) * u64::from(base) + carry;
        *word = value as u32;
        carry = value >> 32;
    }
    if carry != 0 {
        words[*used] = carry as u32;
        *used += 1;
    }
}
