#![forbid(unsafe_code)]

use pigiron_promise_codec::{DecodeError, decode_job_queue, decode_resolver_gate};

// check: PROMISE-CODEC-DECODE-1
#[test]
fn invalid_gate_tag_precedes_extra_bytes() -> Result<(), &'static str> {
    if decode_resolver_gate(&[0x02, 0x00, 0x00]) != Err(DecodeError::InvalidTag) {
        return Err("specgraph assertion");
    }
    Ok(())
}

// check: PROMISE-CODEC-DECODE-1, PROMISE-CODEC-QUEUE-1
#[test]
fn queue_suffix_does_not_contain_a_tag() -> Result<(), &'static str> {
    // The first 16 zero bytes are valid queue metadata.
    if decode_job_queue(&[0; 18]) != Err(DecodeError::TrailingBytes) {
        return Err("specgraph assertion");
    }
    Ok(())
}
