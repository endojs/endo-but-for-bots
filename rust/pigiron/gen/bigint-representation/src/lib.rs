#![forbid(unsafe_code)]
#![no_std]

// req-none: BIGINT-REPR-CHECK-1 — Native qualification is supplied by independent checks.

use pigiron_bigint_arithmetic::{Int, view};

pub struct Payload<'a> {
    bytes: &'a [u8],
    magnitude_len: u64,
    limb_count: u64,
}

pub struct Limbs<'a> {
    integer: Int<'a>,
    payload_len: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodecError {
    Malformed,
    SizeOverflow,
    InvalidRange,
}

fn logical_len(len: usize) -> Result<u64, CodecError> {
    u64::try_from(len).map_err(|_| CodecError::SizeOverflow)
}

// req: BIGINT-REPR-BYTES-1, BIGINT-REPR-BOUNDS-1
pub fn view_payload(bytes: &[u8]) -> Result<Payload<'_>, CodecError> {
    let (&sign, magnitude) = bytes.split_first().ok_or(CodecError::Malformed)?;
    match (sign, magnitude.first()) {
        (0, None) | (0 | 1, Some(1..=255)) => {}
        _ => return Err(CodecError::Malformed),
    }

    let magnitude_len = logical_len(bytes.len())? - 1;
    Ok(Payload {
        bytes,
        magnitude_len,
        limb_count: magnitude_len.div_ceil(4),
    })
}

// req: BIGINT-REPR-BYTES-1, BIGINT-REPR-BOUNDS-1
pub fn view_limbs(negative: bool, words: &[u32]) -> Result<Limbs<'_>, CodecError> {
    let integer = view(negative, words).ok_or(CodecError::Malformed)?;
    let top_word = words.last().copied().unwrap_or(0);
    Ok(Limbs {
        integer,
        payload_len: export_width(logical_len(words.len())?, top_word)?,
    })
}

// req: BIGINT-REPR-BOUNDS-1
pub fn export_width(word_count: u64, top_word: u32) -> Result<u64, CodecError> {
    match (word_count, top_word) {
        (0, 0) => return Ok(1),
        (0, _) | (_, 0) => return Err(CodecError::Malformed),
        _ => {}
    }
    let top_bytes = u64::from((u32::BITS - top_word.leading_zeros()).div_ceil(8));
    (word_count - 1)
        .checked_mul(4)
        .and_then(|lower_bytes| lower_bytes.checked_add(1 + top_bytes))
        .ok_or(CodecError::SizeOverflow)
}

// req: BIGINT-REPR-BOUNDS-1
fn window_end(start: u64, len: usize, width: u64) -> Result<u64, CodecError> {
    let end = start
        .checked_add(logical_len(len)?)
        .ok_or(CodecError::SizeOverflow)?;
    if end > width {
        return Err(CodecError::InvalidRange);
    }
    Ok(end)
}

impl<'a> Payload<'a> {
    // req: BIGINT-REPR-BYTES-1
    pub fn as_bytes(&self) -> &'a [u8] {
        self.bytes
    }

    // req: BIGINT-REPR-BYTES-1
    pub fn is_negative(&self) -> bool {
        self.bytes[0] == 1
    }

    // req: BIGINT-REPR-BOUNDS-1
    pub fn limb_count(&self) -> u64 {
        self.limb_count
    }

    // req: BIGINT-REPR-BYTES-1, BIGINT-REPR-BOUNDS-1
    pub fn import_window(&self, start: u64, out: &mut [u32]) -> Result<(), CodecError> {
        let end = window_end(start, out.len(), self.limb_count)?;
        for (offset, word) in (start..end).zip(out) {
            // Each requested limb starts within the magnitude, so its first
            // byte significance and the number of remaining bytes both fit.
            let significance = offset * 4;
            let present = (self.magnitude_len - significance).min(4) as usize;
            // The significance is bounded by the original byte slice length.
            let byte_end = self.bytes.len() - significance as usize;
            let mut octets = [0; 4];
            for (octet, &byte) in octets
                .iter_mut()
                .zip(self.bytes[byte_end - present..byte_end].iter().rev())
            {
                *octet = byte;
            }
            *word = u32::from_le_bytes(octets);
        }
        Ok(())
    }
}

impl<'a> Limbs<'a> {
    // req: BIGINT-REPR-BYTES-1
    pub fn as_limbs(&self) -> &'a [u32] {
        self.integer.limbs()
    }

    // req: BIGINT-REPR-BYTES-1
    pub fn is_negative(&self) -> bool {
        self.integer.is_negative()
    }

    // req: BIGINT-REPR-BOUNDS-1
    pub fn payload_len(&self) -> u64 {
        self.payload_len
    }

    // req: BIGINT-REPR-BYTES-1, BIGINT-REPR-BOUNDS-1
    pub fn export_window(&self, start: u64, out: &mut [u8]) -> Result<(), CodecError> {
        let end = window_end(start, out.len(), self.payload_len)?;
        for (offset, byte) in (start..end).zip(out) {
            *byte = if offset == 0 {
                u8::from(self.integer.is_negative())
            } else {
                let significance = self.payload_len - 1 - offset;
                // A validated magnitude offset identifies a limb in the view.
                let word = self.integer.limbs()[(significance / 4) as usize];
                word.to_le_bytes()[(significance % 4) as usize]
            };
        }
        Ok(())
    }
}
