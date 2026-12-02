#![forbid(unsafe_code)]

use pigiron_number_radix_text::number_radix_text;

// check: RADIX-TEXT-ROUND-1
#[test]
fn minimizes_digits_before_distance_across_a_subnormal_radix_power() -> Result<(), &'static str> {
    if number_radix_text(0x14, 10).as_deref() == Some("1e-322") {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}
