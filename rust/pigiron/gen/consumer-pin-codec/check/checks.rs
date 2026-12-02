#![forbid(unsafe_code)]

use core::num::{NonZeroU128, NonZeroU64};
use pigiron_consumer_pin_codec::{
    decode_issued, decode_lineage, decode_pin, decode_pin_key, encode_issued, encode_lineage,
    encode_pin, pin_key, PinRecord, ResolverKind, ISSUED_KEY, LINEAGE_KEY,
};

fn verdict(ok: bool) -> Result<(), &'static str> {
    if ok {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

fn pin_vector() -> (PinRecord, [u8; 42]) {
    let pin = PinRecord {
        origin: 0x0102_0304_0506_0708,
        secret: [
            0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x1d,
            0x1e, 0x1f,
        ],
        target: NonZeroU64::new(0x2122_2324_2526_2728).expect("nonzero vector target"),
        home: 0xf0e0_d0c0_b0a0_9080,
        kind: ResolverKind::Reject,
    };
    (pin, RECORD_VECTOR)
}

// check: PIN-CODEC-RECORD-1
#[test]
fn pin_vectors() -> Result<(), &'static str> {
    let (mut pin, mut bytes) = pin_vector();
    verdict(encode_pin(&pin) == bytes && decode_pin(&bytes) == Some(pin))?;
    bytes[41] = 0;
    pin.kind = ResolverKind::Resolve;
    verdict(encode_pin(&pin) == bytes && decode_pin(&bytes) == Some(pin))?;
    bytes[41] = 2;
    verdict(decode_pin(&bytes).is_none())?;
    bytes = RECORD_VECTOR;
    bytes[25..33].fill(0);
    verdict(decode_pin(&bytes).is_none())?;

    pin.origin = 0;
    pin.home = 0;
    pin.secret[0] = 0;
    pin.secret[15] = 255;
    pin.target = NonZeroU64::MAX;
    let mut expected = [0; 42];
    expected[0] = 1;
    expected[9..25].copy_from_slice(&pin.secret);
    expected[25..33].fill(255);
    verdict(encode_pin(&pin) == expected && decode_pin(&expected) == Some(pin))
}

// check: PIN-CODEC-KEY-1
#[test]
fn pin_key_vectors() -> Result<(), &'static str> {
    let mut bytes = *b"consumer-invoke-1/pin/\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\x01";
    verdict(
        pin_key(NonZeroU128::MIN) == bytes && decode_pin_key(&bytes) == Some(NonZeroU128::MIN),
    )?;
    let patterned = NonZeroU128::new(0x0102_0304_0506_0708_090a_0b0c_0d0e_0f10)
        .ok_or("invalid vector serial")?;
    bytes[22..].copy_from_slice(&KEY_SUFFIX_VECTOR);
    verdict(pin_key(patterned) == bytes && decode_pin_key(&bytes) == Some(patterned))?;
    for position in 0..22 {
        let mut changed = bytes;
        for replacement in 0..=255 {
            if replacement != bytes[position] {
                changed[position] = replacement;
                verdict(decode_pin_key(&changed).is_none())?;
            }
        }
    }
    let mut extended = [0; 39];
    extended[..38].copy_from_slice(&bytes);
    verdict(decode_pin_key(&extended).is_none() && decode_pin_key(&bytes[..37]).is_none())?;
    bytes[22..].fill(0);
    verdict(decode_pin_key(&bytes).is_none())
}

// check: PIN-CODEC-META-1
#[test]
fn metadata_vectors() -> Result<(), &'static str> {
    verdict(
        LINEAGE_KEY == b"consumer-invoke-1/lineage" && ISSUED_KEY == b"consumer-invoke-1/issued",
    )?;
    let lineage = core::array::from_fn(|index| index as u8);
    let mut bytes = [1; 33];
    bytes[1..].copy_from_slice(&lineage);
    verdict(encode_lineage(&lineage) == bytes && decode_lineage(&bytes) == Some(lineage))?;
    for (value, fill) in [(0, 0), (u128::MAX, 255)] {
        let mut expected = [fill; 17];
        expected[0] = 1;
        verdict(encode_issued(value) == expected && decode_issued(&expected) == Some(value))?;
    }
    let high_water = 0x00ff_11ee_22dd_33cc_4455_6677_8899_aabb;
    let expected = [
        1, 0, 255, 17, 238, 34, 221, 51, 204, 68, 85, 102, 119, 136, 153, 170, 187,
    ];
    verdict(encode_issued(high_water) == expected && decode_issued(&expected) == Some(high_water))
}

fn check_lengths<T: PartialEq>(
    decode: fn(&[u8]) -> Option<T>,
    exact: &[u8],
    expected: T,
) -> Result<(), &'static str> {
    let mut large = vec![0; 1024 * 1024];
    large[..exact.len()].copy_from_slice(exact);
    let invalid_lengths = (0..exact.len()).chain([exact.len() + 1, large.len()]);
    for length in invalid_lengths {
        verdict(decode(exact).as_ref() == Some(&expected))?;
        verdict(decode(&large[..length]).is_none())?;
        verdict(decode(exact).as_ref() == Some(&expected))?;
    }
    Ok(())
}

// check: PIN-CODEC-BOUNDS-1, PIN-CODEC-RECORD-1, PIN-CODEC-KEY-1, PIN-CODEC-META-1
#[test]
fn decoder_lengths_and_repeated_results() -> Result<(), &'static str> {
    let (pin, bytes) = pin_vector();
    check_lengths(decode_pin, &bytes, pin)?;
    check_lengths(
        decode_pin_key,
        b"consumer-invoke-1/pin/\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\x01",
        NonZeroU128::MIN,
    )?;
    let mut lineage = [255; 33];
    lineage[0] = 1;
    check_lengths(decode_lineage, &lineage, [255; 32])?;
    let mut issued = [255; 17];
    issued[0] = 1;
    check_lengths(decode_issued, &issued, u128::MAX)
}

// check: PIN-CODEC-RECORD-1, PIN-CODEC-META-1
#[test]
fn versions_and_resolver_discriminants() -> Result<(), &'static str> {
    let (mut pin, mut bytes) = pin_vector();
    let mut lineage = [0; 33];
    let mut issued = [0; 17];
    for value in 0..=255 {
        bytes[0] = value;
        issued[0] = value;
        lineage[0] = value;
        verdict(decode_pin(&bytes) == (value == 1).then_some(pin))?;
        verdict(decode_issued(&issued) == (value == 1).then_some(0))?;
        verdict(decode_lineage(&lineage) == (value == 1).then_some([0; 32]))?;
    }
    bytes[0] = 1;
    for kind in 0..=255 {
        bytes[41] = kind;
        let expected = match kind {
            0 => {
                pin.kind = ResolverKind::Resolve;
                Some(pin)
            }
            1 => {
                pin.kind = ResolverKind::Reject;
                Some(pin)
            }
            _ => None,
        };
        verdict(decode_pin(&bytes) == expected)?;
    }
    Ok(())
}

struct Random(u64);

impl Random {
    fn bytes<const N: usize>(&mut self) -> [u8; N] {
        core::array::from_fn(|_| {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 56) as u8
        })
    }
}

fn unsigned(bytes: &[u8]) -> u128 {
    bytes
        .iter()
        .fold(0, |value, byte| value * 256 + u128::from(*byte))
}

// check: PIN-CODEC-RECORD-1, PIN-CODEC-KEY-1, PIN-CODEC-META-1, PIN-CODEC-BOUNDS-1
#[test]
fn generated_wire_fields_and_mutated_inputs() -> Result<(), &'static str> {
    let mut random = Random(0x263c_6411_d533_91fc);
    for index in 0..512 {
        let mut record = random.bytes::<42>();
        record[0] = 1;
        record[41] = (index % 2) as u8;
        // A different lone nonzero byte at every target offset catches partial zero tests.
        if index < 8 {
            record[25..33].fill(0);
            record[25 + index] = 1;
        }
        let target =
            NonZeroU64::new(unsigned(&record[25..33]) as u64).ok_or("generated target is zero")?;
        let pin = PinRecord {
            origin: unsigned(&record[1..9]) as u64,
            secret: core::array::from_fn(|offset| record[9 + offset]),
            target,
            home: unsigned(&record[33..41]) as u64,
            kind: if index % 2 == 0 {
                ResolverKind::Resolve
            } else {
                ResolverKind::Reject
            },
        };
        let mut key = [0; 38];
        key[..22].copy_from_slice(b"consumer-invoke-1/pin/");
        key[22..].copy_from_slice(&random.bytes::<16>());
        if index < 16 {
            key[22..].fill(0);
            key[22 + index] = 1;
        }
        let serial = NonZeroU128::new(unsigned(&key[22..])).ok_or("generated serial is zero")?;
        let mut lineage = random.bytes::<33>();
        lineage[0] = 1;
        let identifier = core::array::from_fn(|offset| lineage[1 + offset]);
        let mut issued = random.bytes::<17>();
        issued[0] = 1;
        let high_water = unsigned(&issued[1..]);

        verdict(encode_pin(&pin) == record && decode_pin(&record) == Some(pin))?;
        verdict(pin_key(serial) == key && decode_pin_key(&key) == Some(serial))?;
        verdict(
            encode_lineage(&identifier) == lineage && decode_lineage(&lineage) == Some(identifier),
        )?;
        verdict(encode_issued(high_water) == issued && decode_issued(&issued) == Some(high_water))?;

        let [invalid] = random.bytes();
        record[41] = invalid.max(2);
        key[index % 22] ^= 1;
        lineage[0] = invalid.max(2);
        issued[0] = invalid.max(2);
        verdict(decode_pin(&record).is_none())?;
        verdict(decode_pin_key(&key).is_none())?;
        verdict(decode_lineage(&lineage).is_none())?;
        verdict(decode_issued(&issued).is_none())?;
    }
    Ok(())
}

// Hexadecimal vectors from the node.
const RECORD_VECTOR: [u8; 42] = [
    0x01, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16,
    0x17, 0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x1d, 0x1e, 0x1f, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27,
    0x28, 0xf0, 0xe0, 0xd0, 0xc0, 0xb0, 0xa0, 0x90, 0x80, 0x01,
];
const KEY_SUFFIX_VECTOR: [u8; 16] = [
    0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e, 0x0f, 0x10,
];
