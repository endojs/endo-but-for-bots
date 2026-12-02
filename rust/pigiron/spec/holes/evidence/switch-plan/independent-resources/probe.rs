#![forbid(unsafe_code)]
use pigiron_switch_plan::{plan_switch, Clause, PlanError};

#[inline(never)]
pub extern "C" fn resource_probe(count: usize, defaults: usize, padding: usize) -> u32 {
    let mut pad = Vec::<u8>::new();
    if pad.try_reserve_exact(padding).is_err() {
        return 4;
    }
    std::hint::black_box(&pad);
    let mut clauses = Vec::new();
    if clauses.try_reserve_exact(count).is_err() {
        return 3;
    }
    clauses.resize(count, Clause::Case);
    clauses[..defaults].fill(Clause::Default);
    let result = match plan_switch(&clauses) {
        Ok(plan) => {
            assert_eq!(plan.steps().len(), 2 * count - defaults + 4);
            0
        }
        Err(PlanError::Capacity) => 1,
        Err(PlanError::DuplicateDefault { clause: 1 }) => 2,
        _ => 5,
    };
    std::hint::black_box(pad);
    result
}

fn main() {
    std::hint::black_box(resource_probe as extern "C" fn(usize, usize, usize) -> u32);
}
