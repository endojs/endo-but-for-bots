#![forbid(unsafe_code)]

use pigiron_number_radix_text::number_radix_text;

// check: RADIX-TEXT-ROUND-1
#[test]
fn keeps_the_symmetric_interval_just_above_a_binary_power() -> Result<(), &'static str> {
    if number_radix_text(0x3fe0_0000_0000_0001, 21).as_deref() == Some("0.aaaaaaaaaaab") {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}
