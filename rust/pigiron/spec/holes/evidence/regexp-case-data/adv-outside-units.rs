#![forbid(unsafe_code)]

use pigiron_regexp_case_data::Unicode16;
use pigiron_regexp_matcher::{Canonicalize16, Mode};

// check: RECASE-UNIT-1, RECASE-VARIANTS-1
#[test]
fn outside_units_with_mapped_low_bits_remain_singletons() -> Result<(), &'static str> {
    for prefix in [1, 2, 0x7fff, 0xffff] {
        for suffix in [0x41, 0x61, 0x3ba, 0x3c2, 0x1e9b] {
            let input = (prefix << 16) | suffix;
            let mut out = [0xdead_beef; 4];
            if Unicode16.canonicalize(Mode::Unit, input) != input
                || Unicode16.variants(Mode::Unit, input, &mut out) != 1
                || out[0] != input
            {
                return Err("specgraph assertion");
            }
        }
    }
    Ok(())
}
