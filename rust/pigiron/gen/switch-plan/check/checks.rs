#![forbid(unsafe_code)]

use pigiron_switch_plan::{plan_switch, Clause, PlanError, Step};

fn verify_steps(input: Vec<Clause>, expected: &[Step]) -> Result<(), &'static str> {
    let plan = plan_switch(&input).map_err(|_| "specgraph assertion")?;
    if plan.steps() != expected {
        return Err("specgraph assertion");
    }
    drop(input);
    if plan.steps() != expected {
        return Err("specgraph assertion");
    }
    Ok(())
}

// check: SWITCH-PLAN-LAYOUT-1, SWITCH-PLAN-DEFAULT-1
#[test]
fn vector_v1() -> Result<(), &'static str> {
    verify_steps(
        vec![],
        &[
            Step::Discriminant,
            Step::EnterScope,
            Step::Jump { to: 3 },
            Step::LeaveScope,
        ],
    )
}

// check: SWITCH-PLAN-LAYOUT-1, SWITCH-PLAN-DEFAULT-1, SWITCH-PLAN-BODY-1
#[test]
fn vector_v2() -> Result<(), &'static str> {
    verify_steps(
        vec![Clause::Default],
        &[
            Step::Discriminant,
            Step::EnterScope,
            Step::Jump { to: 3 },
            Step::Body { clause: 0 },
            Step::LeaveScope,
        ],
    )
}

// check: SWITCH-PLAN-TEST-1, SWITCH-PLAN-DEFAULT-1, SWITCH-PLAN-BODY-1, SWITCH-PLAN-LAYOUT-1
#[test]
fn vector_v3() -> Result<(), &'static str> {
    verify_steps(
        vec![Clause::Case, Clause::Case],
        &[
            Step::Discriminant,
            Step::EnterScope,
            Step::Test {
                clause: 0,
                on_match: 5,
            },
            Step::Test {
                clause: 1,
                on_match: 6,
            },
            Step::Jump { to: 7 },
            Step::Body { clause: 0 },
            Step::Body { clause: 1 },
            Step::LeaveScope,
        ],
    )
}

// check: SWITCH-PLAN-TEST-1, SWITCH-PLAN-DEFAULT-1, SWITCH-PLAN-BODY-1, SWITCH-PLAN-LAYOUT-1
#[test]
fn vector_v4() -> Result<(), &'static str> {
    verify_steps(
        vec![Clause::Case, Clause::Default, Clause::Case],
        &[
            Step::Discriminant,
            Step::EnterScope,
            Step::Test {
                clause: 0,
                on_match: 5,
            },
            Step::Test {
                clause: 2,
                on_match: 7,
            },
            Step::Jump { to: 6 },
            Step::Body { clause: 0 },
            Step::Body { clause: 1 },
            Step::Body { clause: 2 },
            Step::LeaveScope,
        ],
    )
}

// check: SWITCH-PLAN-TEST-1, SWITCH-PLAN-DEFAULT-1, SWITCH-PLAN-LAYOUT-1
#[test]
fn vector_v5() -> Result<(), &'static str> {
    verify_steps(
        vec![Clause::Default, Clause::Case],
        &[
            Step::Discriminant,
            Step::EnterScope,
            Step::Test {
                clause: 1,
                on_match: 5,
            },
            Step::Jump { to: 4 },
            Step::Body { clause: 0 },
            Step::Body { clause: 1 },
            Step::LeaveScope,
        ],
    )
}

// check: SWITCH-PLAN-TEST-1, SWITCH-PLAN-DEFAULT-1, SWITCH-PLAN-LAYOUT-1
#[test]
fn vector_v6() -> Result<(), &'static str> {
    verify_steps(
        vec![Clause::Case, Clause::Default],
        &[
            Step::Discriminant,
            Step::EnterScope,
            Step::Test {
                clause: 0,
                on_match: 4,
            },
            Step::Jump { to: 5 },
            Step::Body { clause: 0 },
            Step::Body { clause: 1 },
            Step::LeaveScope,
        ],
    )
}

// check: SWITCH-PLAN-INPUT-1
#[test]
fn vector_v7() -> Result<(), &'static str> {
    if !matches!(
        plan_switch(&[
            Clause::Case,
            Clause::Default,
            Clause::Case,
            Clause::Default,
            Clause::Default
        ]),
        Err(PlanError::DuplicateDefault { clause: 3 })
    ) {
        return Err("specgraph assertion");
    }
    Ok(())
}

fn reference_plan(input: &[Clause]) -> Result<Vec<Step>, PlanError> {
    let mut defaults = input
        .iter()
        .enumerate()
        .filter_map(|(index, tag)| (*tag == Clause::Default).then_some(index));
    let default = defaults.next();
    if let Some(clause) = defaults.next() {
        return Err(PlanError::DuplicateDefault { clause });
    }

    // Form the executable suffix first. Find each branch destination by
    // looking up its labeled body in that suffix.
    let suffix: Vec<_> = (0..input.len())
        .map(|clause| Step::Body { clause })
        .chain([Step::LeaveScope])
        .collect();
    let mut prefix = vec![Step::Discriminant, Step::EnterScope];
    let suffix_start = prefix.len() + input.iter().filter(|tag| **tag == Clause::Case).count() + 1;
    let address = |destination| {
        suffix
            .iter()
            .position(|step| *step == destination)
            .map(|index| index + suffix_start)
            .ok_or(PlanError::Capacity)
    };
    for (clause, tag) in input.iter().enumerate() {
        if *tag == Clause::Case {
            prefix.push(Step::Test {
                clause,
                on_match: address(Step::Body { clause })?,
            });
        }
    }
    prefix.push(Step::Jump {
        to: address(default.map_or(Step::LeaveScope, |clause| Step::Body { clause }))?,
    });
    prefix.extend(suffix);
    Ok(prefix)
}

fn verify_model(input: Vec<Clause>) -> Result<(), &'static str> {
    match reference_plan(&input) {
        Ok(expected) => verify_steps(input, &expected),
        Err(expected @ PlanError::DuplicateDefault { .. }) => match plan_switch(&input) {
            Err(actual) if actual == expected => Ok(()),
            _ => Err("specgraph assertion"),
        },
        Err(PlanError::Capacity) => Err("reference plan failed to locate a destination"),
    }
}

// check: SWITCH-PLAN-INPUT-1, SWITCH-PLAN-LAYOUT-1, SWITCH-PLAN-TEST-1, SWITCH-PLAN-DEFAULT-1, SWITCH-PLAN-BODY-1
#[test]
fn matches_reference_for_all_short_inputs() -> Result<(), &'static str> {
    for length in 0..=9 {
        for flags in 0..(1 << length) {
            let input = (0..length)
                .map(|index| {
                    if flags & (1 << index) == 0 {
                        Clause::Case
                    } else {
                        Clause::Default
                    }
                })
                .collect();
            verify_model(input)?;
        }
    }
    Ok(())
}

// check: SWITCH-PLAN-INPUT-1, SWITCH-PLAN-LAYOUT-1, SWITCH-PLAN-TEST-1, SWITCH-PLAN-DEFAULT-1, SWITCH-PLAN-BODY-1
#[test]
fn matches_reference_for_seeded_valid_and_invalid_inputs() -> Result<(), &'static str> {
    let mut seed = 0x9e37_79b9_u32;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed
    };
    for _ in 0..128 {
        let len = (next() % 511 + 2) as usize;
        let first = (next() % len as u32) as usize;
        let other = (first + (next() % (len as u32 - 1)) as usize + 1) % len;
        let mut input = vec![Clause::Case; len];
        verify_model(input.clone())?;
        input[first] = Clause::Default;
        verify_model(input.clone())?;
        input[other] = Clause::Default;
        verify_model(input)?;
    }
    Ok(())
}

// check: SWITCH-PLAN-WORK-1, SWITCH-PLAN-LAYOUT-1, SWITCH-PLAN-TEST-1, SWITCH-PLAN-DEFAULT-1, SWITCH-PLAN-BODY-1
#[test]
fn plans_sixty_five_thousand_five_hundred_thirty_six_cases() -> Result<(), &'static str> {
    let input = vec![Clause::Case; 65_536];
    let expected: Vec<_> = [Step::Discriminant, Step::EnterScope]
        .into_iter()
        .chain((0..65_536).map(|clause| Step::Test {
            clause,
            on_match: 65_539 + clause,
        }))
        .chain([Step::Jump { to: 131_075 }])
        .chain((0..65_536).map(|clause| Step::Body { clause }))
        .chain([Step::LeaveScope])
        .collect();
    verify_steps(input, &expected)
}

// check: SWITCH-PLAN-INPUT-1, SWITCH-PLAN-WORK-1
#[test]
fn reports_first_repeated_default_in_large_input() -> Result<(), &'static str> {
    let mut input = vec![Clause::Case; 65_539];
    input[1] = Clause::Default;
    input[65_536] = Clause::Default;
    input[65_538] = Clause::Default;
    verify_model(input)
}
