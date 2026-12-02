//! Native lexical new.target execution and fuel vectors.

#![cfg(feature = "conformance-cli")]

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, Store},
    vm::{create_new_target_compartment, evaluate, DeliveryProgress, Evaluation},
};

const LIMIT: u64 = 1_000_000;

fn run(source: &str) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_new_target_compartment(&mut group, 1, &[]).unwrap();
    let profile = ScriptProfile::NewTarget;
    let artifact = compile_artifact_for_profile(source, profile)
        .unwrap_or_else(|error| panic!("{error:?}: {source}"));
    install_for_profile(&mut group, 1, &artifact, profile).unwrap();
    let (progress, completion) = evaluate(&mut group, 1, source, LIMIT).unwrap();
    assert!(
        matches!(completion, Some(Evaluation::Completed(Value::Bool(true)))),
        "{completion:?}: {source}"
    );
    assert!(matches!(progress, DeliveryProgress::Quiescent { .. }));
}

#[test]
fn construction_defaults_bound_layers_and_lexical_contexts() {
    for source in [
        "function F(x = new.target) { return {x, t: new.target}; }
         F().x === undefined && new F().x === F && new F().t === F;",
        "function F(a, b) { return {a, b, t: new.target}; }
         const B = F.bind(null, 1); const C = B.bind(null, 2);
         const r = new C; r.a === 1 && r.b === 2 && r.t === F && C().t === undefined;",
        "class C {
            constructor() { return () => () => new.target; }
            m() { return new.target; }
         }
         const B = C.bind(null);
         new B()()() === C && C.prototype.m() === undefined;",
        "function F() {
             function G() { return new.target; }
             return {outer: () => new.target, inner: () => G()};
         }
         const r = new F; r.outer() === F && r.inner() === undefined;",
        "function F() { return { [new.target === F]() { return new.target; } }; }
         new F().true() === undefined;",
        "const B = Error.bind(null, 'bound'); const e = new B;
         e instanceof Error && e.message === 'bound';",
        "function F() { return class { [new.target === F]() { return new.target; } }; }
         const C = new F(); C.prototype.true() === undefined;",
        "let recorded = true;
         const o = {
             get value() { return new.target; },
             set value(v) { recorded = new.target; },
             method(value = new.target) { return value; }
         };
         o.value = 1;
         o.value === undefined && recorded === undefined && o.method() === undefined;",
        "function F() { return (value = new.target) => value; }
         new F()() === F && F()() === undefined && (() => 1)() === 1;",
        "function F() { return new /* separator */
               . /* separator */ target; }
         new F() === F;",
        "let counted = 0;
         function F() { return delete (counted++, +(!new.target)); }
         F() && new F() instanceof F && counted === 2;",
    ] {
        run(source);
    }
}

#[test]
fn capture_creation_and_invocation_replay_at_exact_fuel() {
    let profile = ScriptProfile::NewTarget;
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_new_target_compartment(&mut group, 1, &[]).unwrap();
    for source in [
        "var created; function F() { return () => () => new.target; }",
        "created = new F(); created()() === F;",
    ] {
        let artifact = compile_artifact_for_profile(source, profile).unwrap();
        install_for_profile(&mut group, 1, &artifact, profile).unwrap();
    }
    evaluate(
        &mut group,
        1,
        "var created; function F() { return () => () => new.target; }",
        LIMIT,
    )
    .unwrap();
    let source = "created = new F(); created()() === F;";
    let (progress, _) = evaluate(&mut group, 1, source, LIMIT).unwrap();
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("{progress:?}");
    };
    let (short, result) = evaluate(&mut group, 1, source, fuel.consumed - 1).unwrap();
    assert!(matches!(short, DeliveryProgress::FuelExhausted { .. }));
    assert!(result.is_none());
    let (exact, result) = evaluate(&mut group, 1, source, fuel.consumed).unwrap();
    assert!(matches!(exact, DeliveryProgress::Quiescent { fuel } if fuel.remaining == 0));
    assert!(matches!(
        result,
        Some(Evaluation::Completed(Value::Bool(true)))
    ));
}
