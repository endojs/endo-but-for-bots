#![forbid(unsafe_code)]

use pigiron_regexp_modifier_prefix::{ScopedFlags, parse_prefix};

fn check(condition: bool) -> Result<(), &'static str> {
    condition.then_some(()).ok_or("specgraph assertion")
}

// check: REMOD-EARLY-1, REMOD-CHARGE-1, REMOD-SCOPE-1
#[test]
fn nesting_a_parse_does_not_change_either_flag_update() -> Result<(), &'static str> {
    const OUTER: [u32; 5] = [0x69, 0x6d, 0x2d, 0x73, 0x3a]; // im-s:
    const INNER: [u32; 4] = [0x2d, 0x73, 0x69, 0x3a]; // -si:
    let parent = ScopedFlags {
        i: true,
        m: false,
        s: true,
    };
    let expected_inner = ScopedFlags {
        i: false,
        m: false,
        s: false,
    };
    let expected_outer = ScopedFlags {
        i: true,
        m: true,
        s: false,
    };

    for reenter_at in 1..=OUTER.len() {
        let mut outer_calls = 0;
        let mut inner_calls = 0;
        let mut inner_passed = false;
        let outer = parse_prefix(&OUTER, || {
            outer_calls += 1;
            if outer_calls == reenter_at {
                let inner = parse_prefix(&INNER, || {
                    inner_calls += 1;
                    Ok::<(), ()>(())
                });
                inner_passed = matches!(inner, Ok(Some(prefix))
                    if prefix.body_start == INNER.len()
                    && prefix.modifiers.apply(parent) == expected_inner);
            }
            Ok::<(), ()>(())
        });

        check(inner_passed && inner_calls == INNER.len())?;
        check(outer_calls == OUTER.len())?;
        check(matches!(outer, Ok(Some(prefix))
            if prefix.body_start == OUTER.len()
            && prefix.modifiers.apply(parent) == expected_outer))?;
    }
    Ok(())
}
