#![forbid(unsafe_code)]

use pigiron_regexp_modifier_prefix::{Prefix, ScopedFlags, parse_prefix};

fn check(condition: bool) -> Result<(), &'static str> {
    condition.then_some(()).ok_or("specgraph assertion")
}

fn parsed_prefix(input: &str, body_start: usize) -> Result<Prefix, &'static str> {
    let units: Vec<_> = input.bytes().map(u32::from).collect();
    let prefix = match parse_prefix(&units, || Ok::<(), ()>(())) {
        Ok(Some(prefix)) => prefix,
        _ => return Err("expected a valid modifier prefix"),
    };
    check(prefix.body_start == body_start)?;
    Ok(prefix)
}

// check: REMOD-SCOPE-1, REMOD-EARLY-1
#[test]
fn logical_updates_and_prefix_offsets_determine_equality() -> Result<(), &'static str> {
    // Every order of every subset of the three scoped flags.
    let lists = [
        "", "i", "m", "s", "im", "is", "mi", "ms", "si", "sm", "ims", "ism", "mis", "msi", "sim",
        "smi",
    ];
    let mut cases = Vec::new();
    for additions in lists {
        for removals in lists {
            if additions
                .bytes()
                .any(|flag| removals.bytes().any(|other| flag == other))
            {
                continue;
            }
            if additions.is_empty() && removals.is_empty() {
                continue;
            }
            for minus in ["", "-"] {
                if minus.is_empty() && !removals.is_empty() {
                    continue;
                }
                let opener = format!("{additions}{minus}{removals}:");
                let prefix = parsed_prefix(&opener, opener.len())?;
                let with_body = parsed_prefix(&format!("{opener}m)"), opener.len())?;
                check(prefix == with_body)?;
                let truth_table = (0..8)
                    .map(|bits| {
                        prefix.modifiers.apply(ScopedFlags {
                            i: bits & 1 != 0,
                            m: bits & 2 != 0,
                            s: bits & 4 != 0,
                        })
                    })
                    .collect::<Vec<_>>();
                cases.push((prefix, truth_table));
            }
        }
    }
    for (prefix, updates) in &cases {
        for (other, other_updates) in &cases {
            let equivalent = updates == other_updates;
            check((prefix.modifiers == other.modifiers) == equivalent)?;
            check((prefix == other) == (equivalent && prefix.body_start == other.body_start))?;
        }
    }
    let add = parsed_prefix("i:", 2)?;
    let remove = parsed_prefix("-i:", 3)?;
    check(add.modifiers != remove.modifiers)
}

fn declines(input: &[u32]) -> Result<(), &'static str> {
    let mut calls = 0;
    let result = parse_prefix(input, || {
        calls += 1;
        Err("unexpected charge")
    });
    check(result == Ok(None) && calls == 0)
}

// check: REMOD-DISPATCH-1
#[test]
fn only_exact_ascii_modifier_starters_dispatch() -> Result<(), &'static str> {
    for ascii in 0..=0x7f {
        if !matches!(ascii, 0x69 | 0x6d | 0x73 | 0x2d) {
            declines(&[ascii, 0x3a])?;
        }
    }
    for &starter in b"ims-:=!<" {
        for high_bits in [0x100, 0x1_0000, 0x8000_0000, 0xffff_0000] {
            declines(&[u32::from(starter) | high_bits, 0x3a])?;
        }
    }
    for opener in [":i)", "=i)", "!i)", "<=i)", "<!i)", "<name>i)"] {
        let units: Vec<_> = opener.bytes().map(u32::from).collect();
        declines(&units)?;
    }
    Ok(())
}
