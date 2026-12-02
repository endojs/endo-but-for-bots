#![forbid(unsafe_code)]

use core::num::{NonZeroU32, NonZeroU64};
use pigiron_closure_record::{decode, encode, ClosureRecord, MAX_CAPTURE_SCOPES, MAX_RECORD_BYTES};

const HEADER_LEN: usize = 52;
const SCOPE_LEN: usize = 8;
const OUTER: NonZeroU64 = match NonZeroU64::new(0x0102_0304_0506_0708) {
    Some(value) => value,
    None => panic!("the outer scope in the vector must be nonzero"),
};
const INNER: NonZeroU64 = match NonZeroU64::new(0xf0e0_d0c0_b0a0_9080) {
    Some(value) => value,
    None => panic!("the inner scope in the vector must be nonzero"),
};

// Extracted from the spec's 68-byte known answer.
const VECTOR: [u8; 68] = [
    0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e, 0x0f,
    0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x1d, 0x1e, 0x1f,
    0x01, 0x02, 0x03, 0x04, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x11, 0x22, 0x33, 0x44,
    0x55, 0x66, 0x77, 0x88, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0xf0, 0xe0, 0xd0, 0xc0,
    0xb0, 0xa0, 0x90, 0x80,
];

fn verify(verdict: bool) -> Result<(), &'static str> {
    if verdict {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

fn vector_record(scopes: Vec<NonZeroU64>) -> Result<ClosureRecord, &'static str> {
    Ok(ClosureRecord {
        code: [
            0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d,
            0x0e, 0x0f, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x1b,
            0x1c, 0x1d, 0x1e, 0x1f,
        ],
        function: NonZeroU32::new(0x0102_0304).ok_or("invalid function test fixture")?,
        compartment: 0,
        global: NonZeroU64::new(0x1122_3344_5566_7788).ok_or("invalid global test fixture")?,
        scopes,
    })
}

fn verify_wire(record: &ClosureRecord, wire: &[u8]) -> Result<(), &'static str> {
    verify(encode(record).as_deref() == Some(wire))?;
    verify(decode(wire).as_ref() == Some(record))
}

// check: CLOSURE-RECORD-HEADER-1, CLOSURE-RECORD-SCOPES-1
#[test]
fn known_answer() -> Result<(), &'static str> {
    verify_wire(&vector_record(vec![OUTER, INNER])?, &VECTOR)
}

// check: CLOSURE-RECORD-HEADER-1
#[test]
fn zero_header_ids_are_rejected_separately() -> Result<(), &'static str> {
    for field in [32..36, 44..52] {
        let mut wire = VECTOR;
        wire[field].fill(0);
        verify(decode(&wire).is_none())?;
    }
    Ok(())
}

// check: CLOSURE-RECORD-HEADER-1, CLOSURE-RECORD-SCOPES-1
#[test]
fn extreme_ids_and_opaque_addresses() -> Result<(), &'static str> {
    let mut record = ClosureRecord {
        code: [0xff; 32],
        function: NonZeroU32::MAX,
        compartment: u64::MAX,
        global: NonZeroU64::MAX,
        scopes: vec![NonZeroU64::MAX],
    };
    verify_wire(&record, &[0xff; 60])?;

    record.code.fill(0);
    record.function = NonZeroU32::MIN;
    record.compartment = 0;
    record.global = NonZeroU64::MIN;
    record.scopes[0] = NonZeroU64::MIN;
    let mut wire = [0; 60];
    wire[35] = 1;
    wire[51] = 1;
    wire[59] = 1;
    verify_wire(&record, &wire)
}

// check: CLOSURE-RECORD-SCOPES-1
#[test]
fn scope_order_empty_and_duplicates() -> Result<(), &'static str> {
    let mut wire = VECTOR;
    wire[52..60].copy_from_slice(&VECTOR[60..68]);
    wire[60..68].copy_from_slice(&VECTOR[52..60]);
    verify_wire(&vector_record(vec![INNER, OUTER])?, &wire)?;
    verify_wire(&vector_record(Vec::new())?, &VECTOR[..HEADER_LEN])?;

    wire[52..60].copy_from_slice(&VECTOR[52..60]);
    verify_wire(&vector_record(vec![OUTER, OUTER])?, &wire)
}

// check: CLOSURE-RECORD-SCOPES-1
#[test]
fn zero_scope_is_rejected_in_every_position() -> Result<(), &'static str> {
    for field in [52..60, 60..68] {
        let mut wire = VECTOR;
        wire[field].fill(0);
        verify(decode(&wire).is_none())?;
    }

    let mut wire = vec![0xff; 2100];
    for offset in (HEADER_LEN..wire.len()).step_by(SCOPE_LEN) {
        let scope = &mut wire[offset..offset + SCOPE_LEN];
        scope.fill(0);
        verify(decode(&wire).is_none())?;
        wire[offset..offset + SCOPE_LEN].fill(0xff);
    }
    Ok(())
}

// check: CLOSURE-RECORD-BOUNDS-1, CLOSURE-RECORD-SCOPES-1
#[test]
fn declared_length_boundaries() -> Result<(), &'static str> {
    verify(MAX_CAPTURE_SCOPES == 256)?;
    verify(MAX_RECORD_BYTES == 2100)?;
    let wire = [0xff; 2108];
    for (len, scope_count) in [
        (0, None),
        (51, None),
        (52, Some(0)),
        (53, None),
        (59, None),
        (60, Some(1)),
        (2099, None),
        (2100, Some(256)),
        (2101, None),
        (2108, None),
    ] {
        verify(decode(&wire[..len]).map(|record| record.scopes.len()) == scope_count)?;
    }
    Ok(())
}

// check: CLOSURE-RECORD-BOUNDS-1, CLOSURE-RECORD-SCOPES-1
#[test]
fn exact_length_domain() -> Result<(), &'static str> {
    let wire = [0xff; 4116];
    for len in 0..=wire.len() {
        let expected_count = len.checked_sub(HEADER_LEN).and_then(|suffix| {
            (suffix <= 2048 && suffix % SCOPE_LEN == 0).then_some(suffix / SCOPE_LEN)
        });
        verify(decode(&wire[..len]).map(|record| record.scopes.len()) == expected_count)?;
    }

    for count in [257, 258, 512] {
        let record = vector_record(vec![OUTER; count])?;
        verify(encode(&record).is_none())?;
    }
    Ok(())
}

fn next_word(state: &mut u64) -> u64 {
    // A deterministic xorshift stream for independent, reproducible field values.
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}

// check: CLOSURE-RECORD-HEADER-1, CLOSURE-RECORD-SCOPES-1, CLOSURE-RECORD-BOUNDS-1
#[test]
fn seeded_records_at_every_valid_scope_count() -> Result<(), &'static str> {
    let mut state = 0x331a_488a_915f_e703;
    for count in 0..=256 {
        let mut code = [0; 32];
        for chunk in code.chunks_exact_mut(8) {
            chunk.copy_from_slice(&next_word(&mut state).to_be_bytes());
        }
        let record = ClosureRecord {
            code,
            function: NonZeroU32::new((next_word(&mut state) as u32).max(1))
                .ok_or("zero generated function index")?,
            compartment: next_word(&mut state),
            global: NonZeroU64::new(next_word(&mut state)).ok_or("zero generated global ID")?,
            scopes: (0..count)
                .map(|_| NonZeroU64::new(next_word(&mut state)).ok_or("zero generated scope ID"))
                .collect::<Result<_, _>>()?,
        };
        let wire: Vec<u8> = record
            .code
            .into_iter()
            .chain(record.function.get().to_be_bytes())
            .chain(record.compartment.to_be_bytes())
            .chain(record.global.get().to_be_bytes())
            .chain(
                record
                    .scopes
                    .iter()
                    .flat_map(|scope| scope.get().to_be_bytes()),
            )
            .collect();
        verify_wire(&record, &wire)?;
    }
    Ok(())
}
