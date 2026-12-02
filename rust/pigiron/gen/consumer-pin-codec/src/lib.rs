#![forbid(unsafe_code)]

use core::num::{NonZeroU128, NonZeroU64};

const VERSION: u8 = 1;

// req: PIN-CODEC-RECORD-1
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ResolverKind {
    Resolve,
    Reject,
}

// req: PIN-CODEC-RECORD-1
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PinRecord {
    pub origin: u64,
    pub secret: [u8; 16],
    pub target: NonZeroU64,
    pub home: u64,
    pub kind: ResolverKind,
}

// req: PIN-CODEC-META-1
pub const LINEAGE_KEY: &[u8] = b"consumer-invoke-1/lineage";
// req: PIN-CODEC-META-1
pub const ISSUED_KEY: &[u8] = b"consumer-invoke-1/issued";

// req: PIN-CODEC-KEY-1
const PIN_PREFIX: &[u8; 22] = b"consumer-invoke-1/pin/";

// req: PIN-CODEC-RECORD-1, PIN-CODEC-BOUNDS-1
pub fn encode_pin(pin: &PinRecord) -> [u8; 42] {
    let mut bytes = [0; 42];
    bytes[0] = VERSION;
    bytes[1..9].copy_from_slice(&pin.origin.to_be_bytes());
    bytes[9..25].copy_from_slice(&pin.secret);
    bytes[25..33].copy_from_slice(&pin.target.get().to_be_bytes());
    bytes[33..41].copy_from_slice(&pin.home.to_be_bytes());
    bytes[41] = match pin.kind {
        ResolverKind::Resolve => 0,
        ResolverKind::Reject => 1,
    };
    bytes
}

// req: PIN-CODEC-RECORD-1, PIN-CODEC-BOUNDS-1
pub fn decode_pin(bytes: &[u8]) -> Option<PinRecord> {
    let bytes: &[u8; 42] = bytes.try_into().ok()?;
    if bytes[0] != VERSION {
        return None;
    }
    let kind = match bytes[41] {
        0 => ResolverKind::Resolve,
        1 => ResolverKind::Reject,
        _ => return None,
    };
    Some(PinRecord {
        origin: u64::from_be_bytes(bytes[1..9].try_into().ok()?),
        secret: bytes[9..25].try_into().ok()?,
        target: NonZeroU64::new(u64::from_be_bytes(bytes[25..33].try_into().ok()?))?,
        home: u64::from_be_bytes(bytes[33..41].try_into().ok()?),
        kind,
    })
}

// req: PIN-CODEC-KEY-1, PIN-CODEC-BOUNDS-1
pub fn pin_key(serial: NonZeroU128) -> [u8; 38] {
    let mut bytes = [0; 38];
    bytes[..22].copy_from_slice(PIN_PREFIX);
    bytes[22..].copy_from_slice(&serial.get().to_be_bytes());
    bytes
}

// req: PIN-CODEC-KEY-1, PIN-CODEC-BOUNDS-1
pub fn decode_pin_key(bytes: &[u8]) -> Option<NonZeroU128> {
    let bytes: &[u8; 38] = bytes.try_into().ok()?;
    if &bytes[..22] != PIN_PREFIX {
        return None;
    }
    NonZeroU128::new(u128::from_be_bytes(bytes[22..].try_into().ok()?))
}

// req: PIN-CODEC-META-1, PIN-CODEC-BOUNDS-1
pub fn encode_lineage(lineage: &[u8; 32]) -> [u8; 33] {
    let mut bytes = [0; 33];
    bytes[0] = VERSION;
    bytes[1..].copy_from_slice(lineage);
    bytes
}

// req: PIN-CODEC-META-1, PIN-CODEC-BOUNDS-1
pub fn decode_lineage(bytes: &[u8]) -> Option<[u8; 32]> {
    let bytes: &[u8; 33] = bytes.try_into().ok()?;
    if bytes[0] != VERSION {
        return None;
    }
    bytes[1..].try_into().ok()
}

// req: PIN-CODEC-META-1, PIN-CODEC-BOUNDS-1
pub fn encode_issued(high_water: u128) -> [u8; 17] {
    let mut bytes = [0; 17];
    bytes[0] = VERSION;
    bytes[1..].copy_from_slice(&high_water.to_be_bytes());
    bytes
}

// req: PIN-CODEC-META-1, PIN-CODEC-BOUNDS-1
pub fn decode_issued(bytes: &[u8]) -> Option<u128> {
    let bytes: &[u8; 17] = bytes.try_into().ok()?;
    if bytes[0] != VERSION {
        return None;
    }
    Some(u128::from_be_bytes(bytes[1..].try_into().ok()?))
}
