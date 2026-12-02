#![forbid(unsafe_code)]

use core::num::{NonZeroU32, NonZeroU64};
use pigiron_closure_record::{ClosureRecord, decode, encode};

fn verify_wire(record: &ClosureRecord, wire: &[u8]) -> Result<(), &'static str> {
    if encode(record).as_deref() == Some(wire) && decode(wire).as_ref() == Some(record) {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

// check: CLOSURE-RECORD-HEADER-1
#[test]
fn empty_captures_with_low_header_ids_and_repeated_code_bytes() -> Result<(), &'static str> {
    let mut record = ClosureRecord {
        code: [0; 32],
        function: NonZeroU32::new(2).ok_or("invalid function fixture")?,
        compartment: 1,
        global: NonZeroU64::MIN,
        scopes: Vec::new(),
    };
    let mut wire = [0; 52];
    wire[35] = 2;
    wire[43] = 1;
    wire[51] = 1;
    for byte in 0..=255 {
        record.code.fill(byte);
        wire[..32].fill(byte);
        verify_wire(&record, &wire)?;
    }
    Ok(())
}

// check: CLOSURE-RECORD-SCOPES-1
#[test]
fn low_and_high_scope_ids_with_deeper_duplicates() -> Result<(), &'static str> {
    let low = NonZeroU64::new(2).ok_or("invalid scope fixture")?;
    let high = NonZeroU64::new(0x8000_0000_0000_0000).ok_or("invalid scope fixture")?;
    let mut record = ClosureRecord {
        code: [0; 32],
        function: NonZeroU32::MIN,
        compartment: 0,
        global: NonZeroU64::MIN,
        scopes: vec![low, high, high, low],
    };
    let mut wire = [0; 84];
    wire[35] = 1;
    wire[51] = 1;
    wire[59] = 2;
    wire[60] = 0x80;
    wire[68] = 0x80;
    wire[83] = 2;
    verify_wire(&record, &wire)?;

    record.scopes = vec![low, record.global];
    wire[60] = 0;
    wire[67] = 1;
    verify_wire(&record, &wire[..68])
}
