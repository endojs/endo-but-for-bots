#![forbid(unsafe_code)]

use pigiron_number_radix_text::number_radix_text;

// check: RADIX-TEXT-BOUND-1
#[test]
fn rejects_signaling_nan_with_an_isolated_payload_bit() -> Result<(), &'static str> {
    if number_radix_text(0x7ff0_0000_0008_0000, 10).is_none() {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}
