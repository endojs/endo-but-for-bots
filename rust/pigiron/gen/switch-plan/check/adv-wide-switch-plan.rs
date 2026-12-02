#![forbid(unsafe_code)]

use pigiron_switch_plan::{plan_switch, Clause, PlanError, Step};

// check: SWITCH-PLAN-INPUT-1, SWITCH-PLAN-WORK-1
#[test]
fn reports_second_default_past_the_small_index_boundary() -> Result<(), &'static str> {
    let mut input = vec![Clause::Case; 70_001];
    input[65_537] = Clause::Default;
    input[65_538] = Clause::Default;
    input[70_000] = Clause::Default;
    if matches!(
        plan_switch(&input),
        Err(PlanError::DuplicateDefault { clause: 65_538 })
    ) {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

// check: SWITCH-PLAN-TEST-1, SWITCH-PLAN-DEFAULT-1, SWITCH-PLAN-BODY-1, SWITCH-PLAN-LAYOUT-1, SWITCH-PLAN-WORK-1
#[test]
fn keeps_full_width_mixed_addresses() -> Result<(), &'static str> {
    let count = 70_001;
    for default in [0, 65_536, count - 1] {
        let mut input = vec![Clause::Case; count];
        input[default] = Clause::Default;
        let plan = plan_switch(&input).map_err(|_| "specgraph assertion")?;
        let tests = count - 1;
        let (head, suffix) = plan
            .steps()
            .split_at_checked(tests + 3)
            .ok_or("specgraph assertion")?;
        if head[..2] != [Step::Discriminant, Step::EnterScope]
            || head.last()
                != Some(&Step::Jump {
                    to: head.len() + default,
                })
            || !head[2..head.len() - 1].iter().copied().eq((0..count)
                .filter(|&clause| clause != default)
                .map(|clause| Step::Test {
                    clause,
                    on_match: head.len() + clause,
                }))
            || !suffix.iter().copied().eq((0..count)
                .map(|clause| Step::Body { clause })
                .chain([Step::LeaveScope]))
        {
            return Err("specgraph assertion");
        }
    }
    Ok(())
}

// check: SWITCH-PLAN-LAYOUT-1
#[test]
fn each_owned_plan_can_be_borrowed_repeatedly_after_its_input_drops() -> Result<(), &'static str> {
    let wide = {
        let input = vec![Clause::Case; 65_536];
        plan_switch(&input).map_err(|_| "specgraph assertion")?
    };
    let expected = wide.steps().to_vec();
    let empty = plan_switch(&[]).map_err(|_| "specgraph assertion")?;
    for _ in 0..3 {
        if wide.steps() != expected
            || empty.steps()
                != [
                    Step::Discriminant,
                    Step::EnterScope,
                    Step::Jump { to: 3 },
                    Step::LeaveScope,
                ]
        {
            return Err("specgraph assertion");
        }
    }
    Ok(())
}
