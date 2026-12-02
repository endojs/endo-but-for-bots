#![forbid(unsafe_code)]

use core::num::{NonZeroU32, NonZeroU64};
use pigiron_closure_record::{ClosureRecord, decode, encode, take_order_events};

fn assert_verdict(verdict: bool) -> Result<(), &'static str> {
    if verdict {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

// check: CLOSURE-RECORD-BOUNDS-1
#[test]
fn oversized_records_do_not_reach_output_reservation() -> Result<(), &'static str> {
    let mut record = ClosureRecord {
        code: [1; 32],
        function: NonZeroU32::MIN,
        compartment: 0,
        global: NonZeroU64::MIN,
        scopes: vec![NonZeroU64::MIN; 256],
    };
    assert_verdict(encode(&record).is_some() && take_order_events() == (1, 0))?;
    record.scopes.push(NonZeroU64::MIN);
    assert_verdict(encode(&record).is_none() && take_order_events() == (0, 0))
}

// check: CLOSURE-RECORD-BOUNDS-1
#[test]
fn invalid_wire_lengths_do_not_reach_reservation_or_field_loads() -> Result<(), &'static str> {
    let wire = [1; 2108];
    assert_verdict(decode(&wire[..60]).is_some() && take_order_events() == (1, 1))?;
    for invalid_len in [0, 51, 61, 2099, 2101, 2108] {
        assert_verdict(decode(&wire[..invalid_len]).is_none() && take_order_events() == (0, 0))?;
    }
    Ok(())
}
