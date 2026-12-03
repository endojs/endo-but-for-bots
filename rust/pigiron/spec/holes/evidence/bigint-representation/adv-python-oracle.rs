#![forbid(unsafe_code)]

use pigiron_bigint_representation::{CodecError, export_width, view_limbs, view_payload};
use std::{hint::black_box, time::{Duration, Instant}};

const WORD_CANARY: u32 = 0xdec0_de01;
const BYTE_CANARY: u8 = 0xa5;

fn check_windows<T: Copy + PartialEq>(
    mut invoke: impl FnMut(u64, &mut [T]) -> Result<(), CodecError>,
    source: &[T],
    canary: T,
    seed: usize,
) -> bool {
    let width = source.len();
    let selected = seed.wrapping_mul(3_245_283) % (width + 1);
    let rest = width - selected;
    let cases = [
        (0, width), (selected as u64, rest.min(11)),
        (selected as u64, 0), (width as u64, 0),
        (width as u64 + 1, 0), (width as u64, 1),
        (width.saturating_sub(1) as u64, 2),
        (u64::MAX, 0), (u64::MAX, 1), (u64::MAX - 1, 1),
        (u64::MAX - 1, 2), (u64::MAX - 2, 3),
    ];
    for (start, count) in cases {
        let mut out = vec![canary; count + 2];
        let end = u128::from(start) + count as u128;
        let expected = if end > u128::from(u64::MAX) {
            Err(CodecError::SizeOverflow)
        } else if end > width as u128 {
            Err(CodecError::InvalidRange)
        } else {
            Ok(())
        };
        if invoke(start, &mut out[1..1 + count]) != expected
            || out[0] != canary || out[count + 1] != canary
        {
            return false;
        }
        if expected.is_ok() {
            if out[1..1 + count] != source[start as usize..end as usize] {
                return false;
            }
        } else if out.iter().any(|&unit| unit != canary) {
            return false;
        }
    }
    true
}

// check: BIGINT-REPR-BYTES-1, BIGINT-REPR-BOUNDS-1
#[test]
fn python_arbitrary_precision_values() -> Result<(), &'static str> {
    let vectors = std::fs::read_to_string(std::env::var_os("ORACLE_TSV").unwrap()).unwrap();
    for (i, line) in vectors.lines().enumerate() {
        let (first, rest) = line.split_once('\t').unwrap();
        if let Some((top, expected)) = rest.split_once('\t') {
            let expected = match expected {
                "M" => Err(CodecError::Malformed),
                "O" => Err(CodecError::SizeOverflow),
                n => Ok(n.parse().unwrap()),
            };
            if export_width(first.parse().unwrap(), top.parse().unwrap()) != expected {
                eprintln!("Width case {i}: {line}");
                return Err("specgraph assertion");
            }
            continue;
        }
        let bytes: Vec<u8> = (0..first.len()).step_by(2)
            .map(|offset| u8::from_str_radix(&first[offset..offset + 2], 16).unwrap()).collect();
        let words: Vec<u32> = rest.split(',').filter(|part| !part.is_empty())
            .map(|part| u32::from_str_radix(part, 16).unwrap()).collect();
        let negative = bytes[0] != 0;
        let payload = view_payload(&bytes).map_err(|_| "specgraph assertion")?;
        let limbs = view_limbs(negative, &words).map_err(|_| "specgraph assertion")?;
        if !std::ptr::eq(payload.as_bytes(), bytes.as_slice())
            || !std::ptr::eq(limbs.as_limbs(), words.as_slice())
            || payload.is_negative() != negative || limbs.is_negative() != negative
            || payload.limb_count() != words.len() as u64
            || limbs.payload_len() != bytes.len() as u64
            || !check_windows(|start, out| payload.import_window(start, out), &words, WORD_CANARY, i)
            || !check_windows(|start, out| limbs.export_window(start, out), &bytes, BYTE_CANARY, i)
        {
            eprintln!("Conversion case {i}: {line}");
            return Err("specgraph assertion");
        }
    }
    Ok(())
}

// check: BIGINT-REPR-BYTES-1, BIGINT-REPR-BOUNDS-1
#[test]
fn exhaustive_short_payload_shapes() -> Result<(), &'static str> {
    for sign in 0..=255 {
        for first in 0..=255 {
            let shorter = [sign, first];
            let longer = [sign, first, 0x80, 0x00, 0xff, 0x01];
            for bytes in [&shorter[..0], &shorter[..1], &shorter[..], &longer[..]] {
                let accepted = bytes == [0] || (bytes.len() > 1 && sign < 2 && first != 0);
                if view_payload(bytes).is_ok() != accepted {
                    return Err("specgraph assertion");
                }
            }
        }
    }
    Ok(())
}

fn small_window_timing(size: usize) -> Duration {
    let bytes = vec![1u8; size + 1];
    let words = vec![0x0101_0101u32; size / 4];
    let before = Instant::now();
    let mut byte = [0];
    let mut word = [0];
    for _ in 0..100_000 {
        let payload = view_payload(black_box(&bytes)).unwrap();
        let limbs = view_limbs(true, black_box(&words)).unwrap();
        let word_end = black_box(payload.limb_count());
        let byte_end = black_box(limbs.payload_len());
        payload.import_window(word_end, black_box(&mut word[..0])).unwrap();
        limbs.export_window(byte_end, black_box(&mut byte[..0])).unwrap();
        payload.import_window(word_end - 1, black_box(&mut word)).unwrap();
        limbs.export_window(byte_end - 1, black_box(&mut byte)).unwrap();
    }
    assert_eq!(word, [0x0101_0101]);
    assert_eq!(byte, [1]);
    before.elapsed()
}

// check: BIGINT-REPR-BOUNDS-1
#[test]
fn tiny_window_scaling_observation() -> Result<(), &'static str> {
    for size in [32_768, 262_144, 2_097_152] {
        let samples: Vec<_> = (0..3).map(|_| small_window_timing(size)).collect();
        eprintln!("Magnitude {size}, 100,000 iterations: {samples:?}");
    }
    Ok(())
}
