#![forbid(unsafe_code)]

use pigiron_number_radix_text::number_radix_text;

// check: RADIX-TEXT-ROUND-1
#[test]
fn selects_the_exact_shortest_radix_fourteen_significand() -> Result<(), &'static str> {
    let expected = format!("21738622a23090b{}", "0".repeat(192));
    if number_radix_text(0x7104_fc36_7dfb_1c97, 14).as_deref() == Some(expected.as_str()) {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}
