#![forbid(unsafe_code)]

use core::hint::black_box;
use core::num::{NonZeroU128, NonZeroU64};
use pigiron_consumer_pin_codec::*;

fn pull(state: &mut u64) -> u8 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state as u8
}

fn from_be(bytes: &[u8]) -> u128 {
    bytes.iter().fold(0, |value, byte| value * 256 + u128::from(*byte))
}

// check: PIN-CODEC-RECORD-1, PIN-CODEC-KEY-1, PIN-CODEC-META-1
#[test]
fn deterministic_wire_model() -> Result<(), &'static str> {
    let mut state = 0xe3721f514f7f49cf;
    let prefix = b"consumer-invoke-1/pin/";
    if LINEAGE_KEY != b"consumer-invoke-1/lineage" || ISSUED_KEY != b"consumer-invoke-1/issued" {
        return Err("specgraph assertion");
    }
    for i in 0..200_000usize {
        let mut p: [u8; 42] = std::array::from_fn(|_| pull(&mut state));
        p[0] = if i % 5 == 0 { (i / 5) as u8 } else { 1 };
        p[41] = if i % 7 == 0 { (i / 7) as u8 } else { (i % 2) as u8 };
        if i % 17 == 0 { p[25..33].fill(0); }
        if i % 23 == 0 { p[1..9].fill(0); p[9..25].fill(255); p[33..41].fill(0); }
        let mut expected_pin = None;
        if let Some(target) = NonZeroU64::new(from_be(&p[25..33]) as u64) {
            for (wire_kind, kind) in [ResolverKind::Resolve, ResolverKind::Reject].into_iter().enumerate() {
                if p[0] == 1 && p[41] as usize == wire_kind {
                    expected_pin = Some(PinRecord {
                        origin: from_be(&p[1..9]) as u64,
                        secret: std::array::from_fn(|j| p[j + 9]),
                        target,
                        home: from_be(&p[33..41]) as u64,
                        kind,
                    });
                }
            }
        }
        if decode_pin(&p) != expected_pin || expected_pin.is_some_and(|pin| encode_pin(&pin) != p) {
            return Err("specgraph assertion");
        }
        let mut key: [u8; 38] = std::array::from_fn(|_| pull(&mut state));
        key[..22].copy_from_slice(prefix);
        if i % 3 == 0 { key[(i / 3) % 22] ^= ((i / 66) % 255 + 1) as u8; }
        if i % 13 == 0 { key[22..].fill(0); }
        let serial = NonZeroU128::new(from_be(&key[22..]));
        let expected_key = (key[..22] == *prefix).then_some(serial).flatten();
        if decode_pin_key(&key) != expected_key || expected_key.is_some_and(|s| pin_key(s) != key) {
            return Err("specgraph assertion");
        }
        let mut l: [u8; 33] = std::array::from_fn(|_| pull(&mut state));
        l[0] = if i % 2 == 0 { 1 } else { (i / 2) as u8 };
        let lineage = std::array::from_fn(|j| l[j + 1]);
        if decode_lineage(&l) != (l[0] == 1).then_some(lineage)
            || encode_lineage(&lineage)[1..] != l[1..] || encode_lineage(&lineage)[0] != 1 {
            return Err("specgraph assertion");
        }
        let mut h: [u8; 17] = std::array::from_fn(|_| pull(&mut state));
        h[0] = l[0];
        if i % 37 == 0 { h[1..].fill(0); }
        if i % 41 == 0 { h[1..].fill(255); }
        let high_water = from_be(&h[1..]);
        if decode_issued(&h) != (h[0] == 1).then_some(high_water)
            || encode_issued(high_water)[1..] != h[1..] || encode_issued(high_water)[0] != 1 {
            return Err("specgraph assertion");
        }
    }
    Ok(())
}

// check: PIN-CODEC-BOUNDS-1
#[test]
fn rejects_wrong_lengths_and_keeps_valid_results() -> Result<(), &'static str> {
    let mut bytes = vec![1u8; 8 * 1024 * 1024];
    let mut pin = [1u8; 42];
    pin[41] = 0;
    let serial = NonZeroU128::MAX;
    let key = pin_key(serial);
    for offset in 0..8 {
        for len in (0..128).chain([1024 * 1024, bytes.len() - offset]) {
            let input = black_box(&bytes[offset..offset + len]);
            if (len != 42 && decode_pin(input).is_some())
                || (len != 38 && decode_pin_key(input).is_some())
                || (len != 33 && decode_lineage(input).is_some())
                || (len != 17 && decode_issued(input).is_some())
                || decode_pin(&pin).is_none_or(|p| encode_pin(&p) != pin)
                || decode_pin_key(&key) != Some(serial)
                || decode_lineage(&[1; 33]) != Some([1; 32])
                || decode_issued(&encode_issued(u128::MAX)) != Some(u128::MAX) {
                return Err("specgraph assertion");
            }
        }
        bytes[offset] = 255;
    }
    Ok(())
}
