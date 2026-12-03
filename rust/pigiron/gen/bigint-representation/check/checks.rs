#![forbid(unsafe_code)]

use pigiron_bigint_representation::{export_width, view_limbs, view_payload, CodecError};

type Verdict = Result<(), &'static str>;

fn require(condition: bool) -> Verdict {
    if condition {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

fn round_trip(negative: bool, words: &[u32], bytes: &[u8]) -> Verdict {
    let payload = view_payload(bytes).map_err(|_| "specgraph assertion")?;
    let limbs = view_limbs(negative, words).map_err(|_| "specgraph assertion")?;
    require(std::ptr::eq(payload.as_bytes(), bytes))?;
    require(std::ptr::eq(limbs.as_limbs(), words))?;
    require(payload.is_negative() == negative && limbs.is_negative() == negative)?;
    require(payload.limb_count() == words.len() as u64)?;
    require(limbs.payload_len() == bytes.len() as u64)?;
    require(
        export_width(words.len() as u64, words.last().copied().unwrap_or(0))
            == Ok(bytes.len() as u64),
    )?;

    let mut imported = vec![0xa5a5_a5a5; words.len() + 2];
    let mut exported = vec![0xa5; bytes.len() + 2];
    require(payload.import_window(0, &mut imported[1..1 + words.len()]) == Ok(()))?;
    require(limbs.export_window(0, &mut exported[1..1 + bytes.len()]) == Ok(()))?;
    require(&imported[1..1 + words.len()] == words && &exported[1..1 + bytes.len()] == bytes)?;
    require(imported[0] == 0xa5a5_a5a5 && imported[words.len() + 1] == 0xa5a5_a5a5)?;
    require(exported[0] == 0xa5 && exported[bytes.len() + 1] == 0xa5)
}

// check: BIGINT-REPR-BYTES-1, BIGINT-REPR-BOUNDS-1, BIGINT-REPR-CHECK-1
#[test]
fn directed_mathematical_values() -> Result<(), &'static str> {
    let vectors: &[(bool, &[u32], &[u8])] = &[
        (false, &[], &[0]),
        (false, &[1], &[0, 1]),
        (true, &[1], &[1, 1]),
        (false, &[128], &[0, 0x80]),
        (true, &[128], &[1, 0x80]),
        (false, &[256], &[0, 1, 0]),
        (true, &[256], &[1, 1, 0]),
        (
            false,
            &[0x1122_3344, 0xaabb],
            &[0, 0xaa, 0xbb, 0x11, 0x22, 0x33, 0x44],
        ),
        (true, &[0, 1], &[1, 1, 0, 0, 0, 0]),
        (false, &[u32::MAX], &[0, 0xff, 0xff, 0xff, 0xff]),
        (
            true,
            &[0x1122_3344, 0x80_0000],
            &[1, 0x80, 0, 0, 0x11, 0x22, 0x33, 0x44],
        ),
    ];
    for &(negative, words, bytes) in vectors {
        round_trip(negative, words, bytes)?;
    }
    Ok(())
}

// check: BIGINT-REPR-BYTES-1, BIGINT-REPR-BOUNDS-1, BIGINT-REPR-CHECK-1
#[test]
fn canonicality_at_input_edges() -> Result<(), &'static str> {
    let malformed: &[&[u8]] = &[&[], &[1], &[2, 1], &[0, 0], &[1, 0, 0x80], &[0, 0, 1]];
    for bytes in malformed {
        require(view_payload(bytes).err() == Some(CodecError::Malformed))?;
    }
    for sign in 2..=u8::MAX {
        require(view_payload(&[sign]).err() == Some(CodecError::Malformed))?;
        require(view_payload(&[sign, 0x80]).err() == Some(CodecError::Malformed))?;
    }
    for (negative, words) in [
        (true, &[][..]),
        (false, &[1, 0]),
        (true, &[1, 0]),
        (false, &[0]),
    ] {
        require(view_limbs(negative, words).err() == Some(CodecError::Malformed))?;
    }
    Ok(())
}

// check: BIGINT-REPR-BYTES-1, BIGINT-REPR-BOUNDS-1, BIGINT-REPR-CHECK-1
#[test]
fn zero_preserves_nondefault_empty_slice_and_logical_endpoints() -> Result<(), &'static str> {
    let backing = [0x1234, 0x5678, 0xabcd];
    let first_empty = &backing[1..1];
    let second_empty = &backing[2..2];
    require(!std::ptr::eq(first_empty, second_empty))?;

    let bytes = [0xff, 0, 0xff];
    round_trip(false, first_empty, &bytes[1..2])?;
    round_trip(false, second_empty, &bytes[1..2])?;

    let limbs = view_limbs(false, first_empty).map_err(|_| "specgraph assertion")?;
    let payload = view_payload(&bytes[1..2]).map_err(|_| "specgraph assertion")?;
    let mut byte = [0xa5];
    let mut word = [0xa5a5_a5a5];
    require(limbs.export_window(0, &mut byte[..0]) == Ok(()) && byte == [0xa5])?;
    require(limbs.export_window(0, &mut byte) == Ok(()) && byte == [0])?;
    require(limbs.export_window(1, &mut byte[..0]) == Ok(()))?;
    require(limbs.export_window(2, &mut byte[..0]) == Err(CodecError::InvalidRange))?;
    require(limbs.export_window(1, &mut byte) == Err(CodecError::InvalidRange) && byte == [0])?;
    require(payload.import_window(0, &mut word[..0]) == Ok(()))?;
    require(payload.import_window(1, &mut word[..0]) == Err(CodecError::InvalidRange))?;
    require(payload.import_window(0, &mut word) == Err(CodecError::InvalidRange))?;
    require(word == [0xa5a5_a5a5])
}

// check: BIGINT-REPR-BYTES-1, BIGINT-REPR-BOUNDS-1, BIGINT-REPR-CHECK-1
#[test]
fn independent_directed_windows() -> Result<(), &'static str> {
    let bytes = [0, 0xaa, 0xbb, 0x11, 0x22, 0x33, 0x44];
    let words = [0x1122_3344, 0xaabb];
    let payload = view_payload(&bytes).map_err(|_| "specgraph assertion")?;
    let limbs = view_limbs(false, &words).map_err(|_| "specgraph assertion")?;
    let mut output = [0xa5; 9];
    for (start, end) in [(0, 2), (2, 4), (4, 7)] {
        require(limbs.export_window(start, &mut output[start as usize + 1..end + 1]) == Ok(()))?;
        require(output[start as usize + 1..end + 1] == bytes[start as usize..end])?;
        require(output[end + 1..].iter().all(|&b| b == 0xa5))?;
    }
    require(output[..1] == [0xa5] && output[8..] == [0xa5])?;

    for order in [[0, 1], [1, 0]] {
        for index in order {
            let mut output = [0xfeed_beef; 3];
            require(payload.import_window(index as u64, &mut output[1..2]) == Ok(()))?;
            require(output == [0xfeed_beef, words[index], 0xfeed_beef])?;
        }
    }
    Ok(())
}

// check: BIGINT-REPR-BOUNDS-1, BIGINT-REPR-CHECK-1
#[test]
fn window_failures_are_ordered_and_atomic() -> Result<(), &'static str> {
    use CodecError::{InvalidRange, SizeOverflow};

    let payload = view_payload(&[0, 0xaa, 0xbb, 0x11, 0x22, 0x33, 0x44])
        .map_err(|_| "specgraph assertion")?;
    let limbs = view_limbs(false, &[0x1122_3344, 0xaabb]).map_err(|_| "specgraph assertion")?;
    let mut words = [0x1144_55ff, 0xa5a5_a5a5, 0xdeca_fbad, 0x900d_cafe];
    let mut bytes = [0x11, 0xa5, 0xde, 0x90];
    let saved_words = words;
    let saved_bytes = bytes;
    // The directed views have two limbs and seven octets, respectively.
    for (import_start, export_start, len, expected) in [
        (1, 6, 0, Ok(())),
        (2, 7, 0, Ok(())),
        (3, 8, 0, Err(InvalidRange)),
        (1, 6, 2, Err(InvalidRange)),
        (2, 7, 1, Err(InvalidRange)),
        (u64::MAX, u64::MAX, 0, Err(InvalidRange)),
        (u64::MAX, u64::MAX, 1, Err(SizeOverflow)),
        (u64::MAX - 1, u64::MAX - 1, 1, Err(InvalidRange)),
        (u64::MAX - 1, u64::MAX - 1, 2, Err(SizeOverflow)),
    ] {
        require(payload.import_window(import_start, &mut words[1..1 + len]) == expected)?;
        require(limbs.export_window(export_start, &mut bytes[1..1 + len]) == expected)?;
        require(words == saved_words && bytes == saved_bytes)?;
    }
    Ok(())
}

// check: BIGINT-REPR-BOUNDS-1, BIGINT-REPR-CHECK-1
#[test]
fn export_width_uses_logical_u64_and_checks_shape_first() -> Result<(), &'static str> {
    use CodecError::{Malformed, SizeOverflow};

    let n = 1u64 << 62;
    for (count, top, expected) in [
        (0, 0, Ok(1)),
        (0, 1, Err(Malformed)),
        (0, u32::MAX, Err(Malformed)),
        (1, 0, Err(Malformed)),
        (1, 0xff, Ok(2)),
        (1, 0x100, Ok(3)),
        (1, 0xff_ff, Ok(3)),
        (1, 0x1_0000, Ok(4)),
        (1, 0xff_ffff, Ok(4)),
        (1, 0x100_0000, Ok(5)),
        (1, u32::MAX, Ok(5)),
        (1u64 << 32, 1, Ok((1u64 << 34) - 2)),
        (n - 1, u32::MAX, Ok(u64::MAX - 2)),
        (n, 1, Ok(u64::MAX - 1)),
        (n, 0x100, Ok(u64::MAX)),
        (n, 0x1_0000, Err(SizeOverflow)),
        (n, u32::MAX, Err(SizeOverflow)),
        (n + 1, 1, Err(SizeOverflow)),
        (n + 1, 0, Err(Malformed)),
        (u64::MAX, 1, Err(SizeOverflow)),
        (u64::MAX, 0, Err(Malformed)),
    ] {
        require(export_width(count, top) == expected)?;
    }

    let mut random = 0xb9a8_d1ca_b538_5f21;
    for index in 0..256 {
        let top = (next(&mut random) as u32) >> (8 * (index % 4));
        for count in [next(&mut random), n - 16 + index % 32, index] {
            let significant = top
                .to_be_bytes()
                .into_iter()
                .skip_while(|byte| *byte == 0)
                .count();
            let expected = match (count, significant) {
                (0, 0) => Ok(1),
                (0, _) | (_, 0) => Err(Malformed),
                _ => u64::try_from(1 + 4 * u128::from(count - 1) + significant as u128)
                    .map_err(|_| SizeOverflow),
            };
            require(export_width(count, top) == expected)?;
        }
    }
    Ok(())
}

// check: BIGINT-REPR-BYTES-1, BIGINT-REPR-BOUNDS-1, BIGINT-REPR-CHECK-1
#[test]
fn widths_cross_the_large_directed_boundary() -> Result<(), &'static str> {
    for (magnitude_len, top_word) in [(131_071, 0x0080_0000), (131_072, 0x8000_0000)] {
        let mut bytes = vec![0; magnitude_len + 1];
        bytes[1] = 0x80;
        bytes[magnitude_len] = 1;
        let mut words = vec![0; 32_768];
        words[0] = 1;
        words[32_767] = top_word;
        round_trip(false, &words, &bytes)?;

        let payload = view_payload(&bytes).map_err(|_| "specgraph assertion")?;
        let limbs = view_limbs(false, &words).map_err(|_| "specgraph assertion")?;
        let mut top = [0xa5a5_a5a5; 3];
        let mut tail = [0xa5; 4];
        require(payload.import_window(32_767, &mut top[1..2]) == Ok(()))?;
        require(top == [0xa5a5_a5a5, top_word, 0xa5a5_a5a5])?;
        require(limbs.export_window(magnitude_len as u64 - 1, &mut tail[1..3]) == Ok(()))?;
        require(tail == [0xa5, 0, 1, 0xa5])?;
    }
    Ok(())
}

fn next(random: &mut u64) -> u64 {
    *random ^= *random << 13;
    *random ^= *random >> 7;
    *random ^= *random << 17;
    *random
}

// The oracle starts with a complete arithmetic value and uses the standard
// integer byte representation. Window expectations are ordinary slice ranges.
fn arithmetic_oracle(magnitude: u128, negative: bool) -> (Vec<u32>, Vec<u8>) {
    let mut bytes = vec![u8::from(negative)];
    bytes.extend(
        magnitude
            .to_be_bytes()
            .into_iter()
            .skip_while(|byte| *byte == 0),
    );
    let mut words = Vec::new();
    let mut value = magnitude;
    while value != 0 {
        words.push(value as u32);
        value /= 1u128 << 32;
    }
    (words, bytes)
}

// check: BIGINT-REPR-BYTES-1, BIGINT-REPR-BOUNDS-1, BIGINT-REPR-CHECK-1
#[test]
fn single_value_oracle_and_all_small_contiguous_windows() -> Result<(), &'static str> {
    let mut random = 0x80e4_4699_7a39_1e8b;
    for trailing_bits in (0..128).cycle().take(512) {
        let value = (u128::from(next(&mut random)) << 64) | u128::from(next(&mut random));
        let magnitude = value >> trailing_bits;
        let negative = magnitude != 0 && next(&mut random) % 2 == 1;
        let (words, bytes) = arithmetic_oracle(magnitude, negative);
        round_trip(negative, &words, &bytes)?;

        let payload = view_payload(&bytes).map_err(|_| "specgraph assertion")?;
        let limbs = view_limbs(negative, &words).map_err(|_| "specgraph assertion")?;

        for end in 0..=bytes.len() {
            for start in 0..=end {
                let mut window = [0xaa; 19];
                let window_end = end - start + 1;
                require(limbs.export_window(start as u64, &mut window[1..window_end]) == Ok(()))?;
                require(window[1..window_end] == bytes[start..end])?;
                require(window[0] == 0xaa && window[window_end..].iter().all(|&b| b == 0xaa))?;
            }
        }
        for end in 0..=words.len() {
            for start in 0..=end {
                let mut window = [0x55aa_55aa; 6];
                let window_end = end - start + 1;
                require(payload.import_window(start as u64, &mut window[1..window_end]) == Ok(()))?;
                require(window[1..window_end] == words[start..end])?;
                require(
                    window[0] == 0x55aa_55aa
                        && window[window_end..].iter().all(|&w| w == 0x55aa_55aa),
                )?;
            }
        }

        let mut noncanonical = bytes;
        noncanonical.insert(1, 0);
        require(view_payload(&noncanonical).err() == Some(CodecError::Malformed))?;
        let mut noncanonical = words;
        noncanonical.push(0);
        require(view_limbs(negative, &noncanonical).err() == Some(CodecError::Malformed))?;
    }
    Ok(())
}
