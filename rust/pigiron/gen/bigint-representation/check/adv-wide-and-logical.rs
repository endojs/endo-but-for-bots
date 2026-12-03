#![forbid(unsafe_code)]

use pigiron_bigint_representation::{CodecError, export_width, view_limbs, view_payload};

fn require(condition: bool) -> Result<(), &'static str> {
    if condition {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

// check: BIGINT-REPR-BYTES-1, BIGINT-REPR-BOUNDS-1
#[test]
fn wide_windows_keep_interior_words() -> Result<(), &'static str> {
    const POSITION: usize = 8_193;
    const WORDS: usize = 32_769;
    const BYTES: usize = 131_074;
    let mut words = vec![0; WORDS];
    words[WORDS - 1] = 0x80;
    words[POSITION] = 0x12_34_56_78;
    let mut bytes = vec![0; BYTES];
    bytes[..2].copy_from_slice(&[1, 0x80]);
    let start = BYTES - 4 * (POSITION + 1);
    bytes[start..start + 4].copy_from_slice(&[0x12, 0x34, 0x56, 0x78]);

    let payload = view_payload(&bytes).map_err(|_| "specgraph assertion")?;
    let limbs = view_limbs(true, &words).map_err(|_| "specgraph assertion")?;
    require(payload.limb_count() == WORDS as u64 && limbs.payload_len() == BYTES as u64)?;
    let mut imported = [0xcafe; 3];
    let mut exported = [0xff; 6];
    require(payload.import_window(POSITION as u64, &mut imported[1..2]) == Ok(()))?;
    require(imported == [0xcafe, 0x12_34_56_78, 0xcafe])?;
    require(limbs.export_window(start as u64, &mut exported[1..5]) == Ok(()))?;
    require(exported == [0xff, 0x12, 0x34, 0x56, 0x78, 0xff])
}

// check: BIGINT-REPR-BOUNDS-1
#[test]
fn logical_widths_and_empty_offsets_cross_32_bit_boundaries() -> Result<(), &'static str> {
    for count in [(1 << 31) - 1, 1 << 31, (1 << 31) + 1, 1 << 32] {
        require(export_width(count, 1) == Ok(count * 4 - 2))?;
    }
    let payload = view_payload(&[0, 0xab]).map_err(|_| "specgraph assertion")?;
    let limbs = view_limbs(false, &[0xab]).map_err(|_| "specgraph assertion")?;
    for start in [(1 << 32) - 1, 1 << 32, (1 << 32) + 1] {
        require(payload.import_window(start, &mut []) == Err(CodecError::InvalidRange))?;
        require(limbs.export_window(start, &mut []) == Err(CodecError::InvalidRange))?;
    }
    Ok(())
}
