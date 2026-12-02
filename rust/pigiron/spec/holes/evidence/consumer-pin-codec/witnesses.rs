#![forbid(unsafe_code)]

use core::num::{NonZeroU64, NonZeroU128};
use pigiron_consumer_pin_codec::{
    PinRecord, ResolverKind, decode_issued, decode_lineage, decode_pin, decode_pin_key,
    encode_issued, encode_lineage, encode_pin, pin_key,
};

const PREFIX: &[u8; 22] = b"consumer-invoke-1/pin/";

fn verdict(ok: bool) -> Result<(), &'static str> {
    if ok {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

fn basic_record() -> [u8; 42] {
    let mut bytes = [0; 42];
    bytes[0] = 1;
    bytes[32] = 1;
    bytes
}

fn with_zero_trailer<const N: usize>(value: &[u8]) -> [u8; N] {
    let mut bytes = [0; N];
    bytes[..value.len()].copy_from_slice(value);
    bytes
}

// check: PIN-CODEC-RECORD-1, PIN-CODEC-KEY-1, PIN-CODEC-META-1, PIN-CODEC-BOUNDS-1
#[test]
fn reject_two_byte_zero_trailers() -> Result<(), &'static str> {
    let mut key = [0; 38];
    key[..22].copy_from_slice(PREFIX);
    key[37] = 1;
    let mut lineage = [0; 33];
    lineage[0] = 1;
    let mut issued = [0; 17];
    issued[0] = 1;
    verdict(decode_pin(&with_zero_trailer::<44>(&basic_record())).is_none())?;
    verdict(decode_pin_key(&with_zero_trailer::<40>(&key)).is_none())?;
    verdict(decode_lineage(&with_zero_trailer::<35>(&lineage)).is_none())?;
    verdict(decode_issued(&with_zero_trailer::<19>(&issued)).is_none())
}

// check: PIN-CODEC-RECORD-1
#[test]
fn record_sparse_field_boundaries() -> Result<(), &'static str> {
    let sign_bit = NonZeroU64::new(1 << 63).ok_or("nonzero target fixture")?;
    for secret in [[0; 16], [255; 16]] {
        let pin = PinRecord {
            origin: u64::MAX,
            home: u64::MAX,
            target: sign_bit,
            secret,
            kind: ResolverKind::Resolve,
        };
        let mut expected = [255; 42];
        expected[0] = 1;
        expected[9..25].copy_from_slice(&secret);
        expected[25] = 128;
        expected[26..33].fill(0);
        expected[41] = 0;
        verdict(encode_pin(&pin) == expected && decode_pin(&expected) == Some(pin))?;
    }
    Ok(())
}

// check: PIN-CODEC-KEY-1
#[test]
fn exact_prefix_and_maximum_serial() -> Result<(), &'static str> {
    let mut key = [255; 38];
    key[..22].copy_from_slice(PREFIX);
    verdict(pin_key(NonZeroU128::MAX) == key && decode_pin_key(&key) == Some(NonZeroU128::MAX))?;
    key[0] ^= 1;
    key[21] ^= 1;
    verdict(decode_pin_key(&key).is_none())
}

// check: PIN-CODEC-META-1
#[test]
fn metadata_at_zero_and_word_carry_boundaries() -> Result<(), &'static str> {
    let mut lineage = [0; 33];
    lineage[0] = 1;
    verdict(encode_lineage(&[0; 32]) == lineage && decode_lineage(&lineage) == Some([0; 32]))?;

    let mut below_carry = [0; 17];
    below_carry[0] = 1;
    below_carry[9..].fill(255);
    let mut at_carry = [0; 17];
    at_carry[0] = 1;
    at_carry[8] = 1;
    for (high_water, wire) in [(u128::from(u64::MAX), below_carry), (1 << 64, at_carry)] {
        verdict(encode_issued(high_water) == wire && decode_issued(&wire) == Some(high_water))?;
    }
    Ok(())
}

// check: PIN-CODEC-RECORD-1, PIN-CODEC-META-1
#[test]
fn reject_version_and_target_for_other_valid_field_patterns() -> Result<(), &'static str> {
    let mut pin = basic_record();
    pin[0] = 0;
    verdict(decode_pin(&pin).is_none())?;
    pin[0] = 1;
    pin[32] = 0;
    verdict(decode_pin(&pin).is_none())?;

    let mut lineage = [255; 33];
    let mut issued = [255; 17];
    lineage[0] = 0;
    issued[0] = 0;
    verdict(decode_lineage(&lineage).is_none())?;
    verdict(decode_issued(&issued).is_none())
}
