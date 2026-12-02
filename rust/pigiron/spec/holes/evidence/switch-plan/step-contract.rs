#![forbid(unsafe_code)]

use pigiron_switch_plan::Step;

fn accepts_exact_step_contract(step: Step) {
    match step {
        Step::Discriminant
        | Step::EnterScope
        | Step::Test { clause: _, on_match: _ }
        | Step::Jump { to: _ }
        | Step::Body { clause: _ }
        | Step::LeaveScope => {}
    }
}

fn main() {
    accepts_exact_step_contract(Step::Discriminant);
}
