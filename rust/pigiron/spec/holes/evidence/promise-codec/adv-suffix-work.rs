#![forbid(unsafe_code)]

use pigiron_promise_codec::{DecodeError, decode_resolver_gate};
use std::hint::black_box;
use std::time::{Duration, Instant};

// check: PROMISE-CODEC-DECODE-1, PROMISE-CODEC-WORK-1
#[test]
fn gate_rejects_long_suffix_without_scanning() -> Result<(), &'static str> {
    let bytes = vec![0; 8 * 1024 * 1024];
    let start = Instant::now();
    for _ in 0..64 {
        if decode_resolver_gate(black_box(&bytes)) != Err(DecodeError::TrailingBytes) {
            return Err("specgraph assertion");
        }
    }
    if start.elapsed() > Duration::from_secs(1) {
        return Err("specgraph assertion");
    }
    Ok(())
}
