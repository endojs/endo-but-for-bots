#![forbid(unsafe_code)]

use core::num::{NonZeroU32, NonZeroU64};
use pigiron_closure_record::{ClosureRecord, encode};

// check: CLOSURE-RECORD-BOUNDS-1
#[test]
fn refuses_scope_counts_past_sixteen_bits() -> Result<(), &'static str> {
    let record = ClosureRecord {
        code: [0; 32],
        function: NonZeroU32::MIN,
        compartment: 0,
        global: NonZeroU64::MIN,
        scopes: vec![NonZeroU64::MIN; 65_536],
    };
    if encode(&record).is_none() {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}
