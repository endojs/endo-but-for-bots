#![forbid(unsafe_code)]

use pigiron_regexp_modifier_prefix::{parse_prefix, Modifiers, PrefixError, ScopedFlags};

type Verdict = Result<(), &'static str>;

fn check(condition: bool) -> Verdict {
    condition.then_some(()).ok_or("specgraph assertion")
}

fn units(text: &str) -> Vec<u32> {
    text.bytes().map(u32::from).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Outcome {
    Declined,
    Pattern,
    Body(usize),
    Charge(u8),
}

use Outcome::{Body, Declined, Pattern};

fn run_case(
    input: &[u32],
    calls: usize,
    outcome: Outcome,
    budgets: impl IntoIterator<Item = usize>,
) -> Verdict {
    for budget in budgets {
        let mut actual_calls = 0;
        let parsed = parse_prefix(input, || {
            actual_calls += 1;
            if actual_calls <= budget {
                Ok(())
            } else {
                Err(17)
            }
        });
        let actual = match parsed {
            Ok(None) => Declined,
            Ok(Some(prefix)) => Body(prefix.body_start),
            Err(PrefixError::Pattern) => Pattern,
            Err(PrefixError::Charge(error)) => Outcome::Charge(error),
        };
        let expected = if budget < calls {
            (budget + 1, Outcome::Charge(17))
        } else {
            (calls, outcome)
        };
        check((actual_calls, actual) == expected)?;
    }
    Ok(())
}

// V1–V20 from the node's prefix table. The long rows are constructed separately.
const ASCII_VECTORS: &[(&str, usize, Outcome)] = &[
    ("", 0, Declined),       // V1
    (":i)", 0, Declined),    // V2
    ("<=m", 0, Declined),    // V3
    ("m-s:i)", 4, Body(4)),  // V4
    ("-si:", 4, Body(4)),    // V5
    ("s-:)", 3, Body(3)),    // V6
    ("-:", 2, Pattern),      // V7
    ("is-mms:", 7, Pattern), // V8
    ("imi:", 4, Pattern),    // V9
    ("s-ms:", 5, Pattern),   // V10
    ("ii-x:", 3, Pattern),   // V11
    ("i--m:", 2, Pattern),   // V12
    ("ms-", 3, Pattern),     // V13
    ("iu:", 1, Pattern),     // V14
    ("iM:", 1, Pattern),     // V16
];

const RAW_VECTORS: &[(&[u32], usize, Outcome)] = &[
    (
        &[
            0x0069, 0x005c, 0x0075, 0x0030, 0x0030, 0x0036, 0x0064, 0x003a,
        ],
        1,
        Pattern,
    ), // V15
    (&[0x0069, 0x017f, 0x003a], 1, Pattern),     // V17
    (&[0x0069, 0x003a, 0xffffffff], 2, Body(2)), // V18
];

// check: REMOD-DISPATCH-1, REMOD-SYNTAX-1, REMOD-EARLY-1, REMOD-CHARGE-1, REMOD-WORK-1
#[test]
fn short_prefix_vectors_at_every_budget() -> Result<(), &'static str> {
    for &(input, calls, outcome) in ASCII_VECTORS {
        run_case(&units(input), calls, outcome, 0..=calls)?;
    }
    for &(input, calls, outcome) in RAW_VECTORS {
        run_case(input, calls, outcome, 0..=calls)?;
    }
    Ok(())
}

// check: REMOD-EARLY-1, REMOD-CHARGE-1, REMOD-WORK-1
#[test]
fn long_repeated_list_and_unread_body() -> Result<(), &'static str> {
    // V19
    let mut repeated = vec![u32::from(b'm'); 65_536];
    repeated.push(u32::from(b':'));
    run_case(&repeated, 65_537, Pattern, [0, 1, 65_535, 65_536, 65_537])?;

    // V20
    let mut body = units("i:");
    body.extend_from_slice(&repeated[..65_536]);
    run_case(&body, 2, Body(2), 0..=2)
}

fn modifiers(input: &[u32]) -> Result<Modifiers, &'static str> {
    match parse_prefix(input, || Ok::<(), u8>(())) {
        Ok(Some(prefix)) => Ok(prefix.modifiers),
        _ => Err("specgraph assertion"),
    }
}

fn flags(i: bool, m: bool, s: bool) -> ScopedFlags {
    ScopedFlags { i, m, s }
}

// check: REMOD-SCOPE-1
#[test]
fn lexical_scope_vectors() -> Result<(), &'static str> {
    // V21
    let root = flags(true, false, true);
    let outer = modifiers(&units("m-s:i)"))?.apply(root);
    let inner = modifiers(&units("-si:"))?.apply(outer);
    check(
        [root, outer, inner, outer, root]
            == [
                flags(true, false, true),
                flags(true, true, false),
                flags(false, true, false),
                flags(true, true, false),
                flags(true, false, true),
            ],
    )?;

    // V22
    let all = flags(true, true, true);
    let none = flags(false, false, false);
    let mis = modifiers(&units("mis:"))?;
    let ism_minus = modifiers(&units("ism-:"))?;
    check(mis == ism_minus)?;
    for update in [mis, ism_minus] {
        for inherited in [none, all] {
            check(update.apply(inherited) == all)?;
        }
    }

    // V23 and V24
    let removals = [
        ("-m:", all, flags(true, false, true)),
        ("-m:", none, none),
        ("-s:", all, flags(true, true, false)),
        ("-s:", flags(false, false, true), none),
    ];
    for (text, inherited, expected) in removals {
        check(modifiers(&units(text))?.apply(inherited) == expected)?;
    }
    Ok(())
}

const LETTERS: [u32; 3] = [b'i' as u32, b'm' as u32, b's' as u32];

fn flag_list_end(input: &[u32]) -> usize {
    input
        .iter()
        .position(|element| !LETTERS.contains(element))
        .unwrap_or(input.len())
}

// Split the candidate grammar into slices, then count occurrences of each
// letter. The model keeps exact multiplicities for its short inputs.
fn reference(input: &[u32]) -> (usize, Outcome, Option<[Option<bool>; 3]>) {
    if !input
        .first()
        .is_some_and(|element| LETTERS.contains(element) || *element == u32::from(b'-'))
    {
        return (0, Declined, None);
    }
    let (add, rest) = input.split_at(flag_list_end(input));
    let (remove, ending) = if let Some(rest) = rest.strip_prefix(&[u32::from(b'-')]) {
        rest.split_at(flag_list_end(rest))
    } else {
        (&[][..], rest)
    };
    let consumed = input.len() - ending.len();
    if ending.first() != Some(&u32::from(b':')) {
        return (consumed, Pattern, None);
    }
    let consumed = consumed + 1;
    if add.is_empty() && remove.is_empty() {
        return (consumed, Pattern, None);
    }
    let mut update = [None; 3];
    for (index, letter) in LETTERS.into_iter().enumerate() {
        let additions = add.iter().filter(|element| **element == letter).count();
        let removals = remove.iter().filter(|element| **element == letter).count();
        update[index] = match (additions, removals) {
            (0, 0) => None,
            (1, 0) => Some(true),
            (0, 1) => Some(false),
            _ => return (consumed, Pattern, None),
        };
    }
    (consumed, Body(consumed), Some(update))
}

fn compare_with_reference(input: &[u32]) -> Verdict {
    let (calls, outcome, update) = reference(input);
    run_case(input, calls, outcome, 0..=calls)?;
    if let Some([i_update, m_update, s_update]) = update {
        let actual = modifiers(input)?;
        for i in [false, true] {
            for m in [false, true] {
                for s in [false, true] {
                    let expected = flags(
                        i_update.unwrap_or(i),
                        m_update.unwrap_or(m),
                        s_update.unwrap_or(s),
                    );
                    check(actual.apply(flags(i, m, s)) == expected)?;
                }
            }
        }
    }
    Ok(())
}

// check: REMOD-DISPATCH-1, REMOD-SYNTAX-1, REMOD-EARLY-1, REMOD-CHARGE-1, REMOD-SCOPE-1
#[test]
fn short_grammar_and_flag_truth_tables() -> Result<(), &'static str> {
    // Includes every ordering of the three distinct flags split between the two
    // lists, plus all short repetitions, overlap, absent delimiters and suffixes.
    let alphabet = units("ims-:x");
    for length in 0..=6 {
        for mut code in 0..alphabet.len().pow(length) {
            let mut input = [0; 6];
            for element in &mut input[..length as usize] {
                *element = alphabet[code % alphabet.len()];
                code /= alphabet.len();
            }
            compare_with_reference(&input[..length as usize])?;
        }
    }
    Ok(())
}

fn next(seed: &mut u32) -> u32 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 17;
    *seed ^= *seed << 5;
    *seed
}

// check: REMOD-DISPATCH-1, REMOD-SYNTAX-1, REMOD-EARLY-1, REMOD-CHARGE-1
#[test]
fn sampled_prefixes_with_arbitrary_elements() -> Result<(), &'static str> {
    let mut seed = 0x175b_a439;
    let mut input = [0; 32];
    for _ in 0..4096 {
        let length = (next(&mut seed) % 33) as usize;
        for element in &mut input[..length] {
            *element = match next(&mut seed) % 8 {
                0 => u32::from(b'i'),
                1 => u32::from(b'm'),
                2 => u32::from(b's'),
                3 => u32::from(b'-'),
                4 => u32::from(b':'),
                5 => next(&mut seed) & 0xff | 0x100,
                _ => next(&mut seed),
            };
        }
        compare_with_reference(&input[..length])?;
    }
    // A narrowing conversion must not recognize any of these as terminals.
    for terminal in b"ims-:" {
        for high_bits in [0x100, 0x1_0000, 0xff00_0000] {
            let impostor = high_bits | u32::from(*terminal);
            compare_with_reference(&[impostor, u32::from(b':')])?;
            compare_with_reference(&[u32::from(b'i'), impostor, u32::from(b':')])?;
        }
    }
    Ok(())
}
