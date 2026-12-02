#![forbid(unsafe_code)]

use core::num::{NonZeroU32, NonZeroU64};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClosureRecord {
    // req: CLOSURE-RECORD-HEADER-1
    pub code: [u8; 32],
    pub function: NonZeroU32,
    pub compartment: u64,
    pub global: NonZeroU64,
    // req: CLOSURE-RECORD-SCOPES-1
    pub scopes: Vec<NonZeroU64>,
}

// req: CLOSURE-RECORD-HEADER-1
const HEADER_BYTES: usize = 52;
// req: CLOSURE-RECORD-SCOPES-1
const SCOPE_BYTES: usize = 8;

// req: CLOSURE-RECORD-SCOPES-1, CLOSURE-RECORD-BOUNDS-1
pub const MAX_CAPTURE_SCOPES: usize = 256;
// req: CLOSURE-RECORD-BOUNDS-1
pub const MAX_RECORD_BYTES: usize = HEADER_BYTES + SCOPE_BYTES * MAX_CAPTURE_SCOPES;

pub fn encode(record: &ClosureRecord) -> Option<Vec<u8>> {
    // req: CLOSURE-RECORD-BOUNDS-1
    let scope_count = record.scopes.len();
    if scope_count > MAX_CAPTURE_SCOPES {
        return None;
    }
    // req: CLOSURE-RECORD-BOUNDS-1
    let mut bytes = Vec::with_capacity(HEADER_BYTES + SCOPE_BYTES * scope_count);

    // req: CLOSURE-RECORD-HEADER-1
    bytes.extend_from_slice(&record.code);
    bytes.extend_from_slice(&record.function.get().to_be_bytes());
    bytes.extend_from_slice(&record.compartment.to_be_bytes());
    bytes.extend_from_slice(&record.global.get().to_be_bytes());

    // req: CLOSURE-RECORD-SCOPES-1
    for scope in &record.scopes {
        bytes.extend_from_slice(&scope.get().to_be_bytes());
    }
    Some(bytes)
}

pub fn decode(bytes: &[u8]) -> Option<ClosureRecord> {
    // req: CLOSURE-RECORD-BOUNDS-1
    if !(HEADER_BYTES..=MAX_RECORD_BYTES).contains(&bytes.len()) {
        return None;
    }
    let scope_byte_count = bytes.len() - HEADER_BYTES;
    // req: CLOSURE-RECORD-SCOPES-1, CLOSURE-RECORD-BOUNDS-1
    if scope_byte_count % SCOPE_BYTES != 0 {
        return None;
    }

    // req: CLOSURE-RECORD-HEADER-1
    let code = bytes[..32].try_into().ok()?;
    let function = NonZeroU32::new(u32::from_be_bytes(bytes[32..36].try_into().ok()?))?;
    let compartment = u64::from_be_bytes(bytes[36..44].try_into().ok()?);
    let global = NonZeroU64::new(u64::from_be_bytes(bytes[44..HEADER_BYTES].try_into().ok()?))?;

    // req: CLOSURE-RECORD-BOUNDS-1
    let mut scopes = Vec::with_capacity(scope_byte_count / SCOPE_BYTES);
    // req: CLOSURE-RECORD-SCOPES-1
    for scope_bytes in bytes[HEADER_BYTES..].chunks_exact(SCOPE_BYTES) {
        let scope = NonZeroU64::new(u64::from_be_bytes(scope_bytes.try_into().ok()?))?;
        scopes.push(scope);
    }
    Some(ClosureRecord {
        code,
        function,
        compartment,
        global,
        scopes,
    })
}
