#![forbid(unsafe_code)]

use pigiron_regexp_modifier_prefix::{PrefixError, parse_prefix};

// check: REMOD-DISPATCH-1
#[test]
fn only_modifier_starters_dispatch_across_the_decoded_domain() -> Result<(), &'static str> {
    // Include surrogate code units and values beyond the Unicode range. An
    // otherwise valid opener follows each element to detect skipped starters.
    let wide = [
        0x11_0000,
        0x11_002d,
        0x11_0069,
        0x7fff_ffff,
        0x8000_0069,
        0xffff_006d,
        0xffff_0073,
        u32::MAX,
    ];
    for element in (0..=0x10_ffff).chain(wide) {
        if matches!(element, 0x69 | 0x6d | 0x73 | 0x2d) {
            continue;
        }
        let mut calls = 0;
        let result = parse_prefix(&[element, u32::from(b'i'), u32::from(b':')], || {
            calls += 1;
            Err("unexpected charge")
        });
        if result != Ok(None) || calls != 0 {
            return Err("specgraph assertion");
        }
    }
    Ok(())
}

// check: REMOD-SYNTAX-1, REMOD-EARLY-1, REMOD-CHARGE-1, REMOD-WORK-1
#[test]
fn long_lists_charge_all_constituents_before_pattern_error() -> Result<(), &'static str> {
    let minus = u32::from(b'-');
    let colon = u32::from(b':');
    let other = u32::from(b'x');

    for (flag, disjoint) in [(b'i', b'm'), (b'm', b's'), (b's', b'i')] {
        let flag = u32::from(flag);
        let disjoint = u32::from(disjoint);
        for (before, after) in [
            (&[][..], &[][..]),
            (&[][..], &[minus, disjoint][..]),
            (&[minus][..], &[][..]),
            (&[disjoint, minus][..], &[][..]),
        ] {
            for length in [255, 256, 257, 65_535, 65_536, 65_537] {
                let mut input = before.to_vec();
                input.extend(std::iter::repeat_n(flag, length));
                input.extend_from_slice(after);

                for ending in [None, Some(other), Some(colon)] {
                    let total = input.len() + usize::from(ending == Some(colon));
                    input.extend(ending);
                    for budget in [
                        0,
                        1,
                        before.len(),
                        before.len() + 1,
                        before.len() + 254,
                        before.len() + 255,
                        before.len() + 256,
                        before.len() + 257,
                        before.len() + 65_534,
                        before.len() + 65_535,
                        before.len() + 65_536,
                        before.len() + 65_537,
                        total - 1,
                        total,
                    ]
                    .into_iter()
                    .filter(|budget| *budget <= total)
                    {
                        let mut calls = 0;
                        let result = parse_prefix(&input, || {
                            calls += 1;
                            (calls <= budget).then_some(()).ok_or(calls)
                        });
                        let (expected, expected_calls) = if budget < total {
                            (Err(PrefixError::Charge(budget + 1)), budget + 1)
                        } else {
                            (Err(PrefixError::Pattern), total)
                        };
                        if result != expected || calls != expected_calls {
                            return Err("specgraph assertion");
                        }
                    }
                    if ending.is_some() {
                        input.pop();
                    }
                }
            }
        }
    }
    Ok(())
}
