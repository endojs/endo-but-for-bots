#![forbid(unsafe_code)]

//! Browser smoke entry for BROWSER-EXECUTE-1 and the literal AOT and fuel fixtures.
use pigiron::artifact::{
    compile_literal_with_binding, verify_literal, ExecutionOutcome, LiteralAdmission,
};
use std::hint::black_box;

fn main() {
    let (bytes, binding) = compile_literal_with_binding(black_box("1;")).unwrap();
    let program = verify_literal(&bytes).unwrap();
    let mut grants = LiteralAdmission::default();
    grants.grant(&binding);
    let exact = grants.execute("1;", &program, black_box(2)).unwrap();
    assert_eq!(exact.outcome, ExecutionOutcome::Normal(1.0));
    let short = grants.execute("1;", &program, black_box(1)).unwrap();
    assert_eq!(short.outcome, ExecutionOutcome::FuelExhausted { offset: 5 });
}
