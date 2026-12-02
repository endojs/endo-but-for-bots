#![forbid(unsafe_code)]

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clause {
    Case,
    Default,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Discriminant,
    EnterScope,
    Test { clause: usize, on_match: usize },
    Jump { to: usize },
    Body { clause: usize },
    LeaveScope,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanError {
    DuplicateDefault { clause: usize },
    Capacity,
}

// req: SWITCH-PLAN-LAYOUT-1
pub struct SwitchPlan {
    steps: Vec<Step>,
}

impl SwitchPlan {
    // req: SWITCH-PLAN-LAYOUT-1
    pub fn steps(&self) -> &[Step] {
        &self.steps
    }
}

pub fn plan_switch(clauses: &[Clause]) -> Result<SwitchPlan, PlanError> {
    let mut default = None;
    // req: SWITCH-PLAN-INPUT-1
    for (clause, tag) in clauses.iter().enumerate() {
        if *tag == Clause::Default {
            if default.is_some() {
                return Err(PlanError::DuplicateDefault { clause });
            }
            default = Some(clause);
        }
    }

    let case_count = clauses.len() - usize::from(default.is_some());
    // req: SWITCH-PLAN-WORK-1, SWITCH-PLAN-LAYOUT-1
    let step_count = clauses
        .len()
        .checked_add(case_count)
        .and_then(|count| count.checked_add(4))
        .ok_or(PlanError::Capacity)?;
    let mut steps = Vec::new();
    // req: SWITCH-PLAN-WORK-1
    steps
        .try_reserve_exact(step_count)
        .map_err(|_| PlanError::Capacity)?;

    // The checked total bounds every step index calculated below.
    let first_body = case_count + 3;
    let leave_scope = step_count - 1;

    // req: SWITCH-PLAN-LAYOUT-1
    steps.push(Step::Discriminant);
    steps.push(Step::EnterScope);
    // req: SWITCH-PLAN-TEST-1
    for (clause, tag) in clauses.iter().enumerate() {
        if *tag == Clause::Case {
            steps.push(Step::Test {
                clause,
                on_match: first_body + clause,
            });
        }
    }
    // req: SWITCH-PLAN-DEFAULT-1
    steps.push(Step::Jump {
        to: default.map_or(leave_scope, |clause| first_body + clause),
    });
    // req: SWITCH-PLAN-BODY-1
    for clause in 0..clauses.len() {
        steps.push(Step::Body { clause });
    }
    // req: SWITCH-PLAN-LAYOUT-1, SWITCH-PLAN-BODY-1
    steps.push(Step::LeaveScope);

    Ok(SwitchPlan { steps })
}
