//! Native fuel comparisons on prepared targets, excluding guest setup costs.
#![forbid(unsafe_code)]
#![cfg(all(feature = "conformance-cli", not(target_arch = "wasm32")))]

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, Store, StoreGroup},
    vm::{create_object_enumeration_compartment, evaluate, DeliveryProgress, Evaluation},
};

fn run(group: &mut impl StoreGroup, source: &str) -> u64 {
    let profile = ScriptProfile::ObjectEnumeration63;
    let artifact = compile_artifact_for_profile(source, profile).unwrap();
    install_for_profile(group, 1, &artifact, profile).unwrap();
    let (progress, result) = evaluate(group, 1, source, 1_000_000).unwrap();
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("unexpected delivery result: {progress:?}");
    };
    assert!(
        matches!(result, Some(Evaluation::Completed(Value::Bool(true)))),
        "{result:?}"
    );
    fuel.consumed
}

fn nested_cost(hidden: &str) -> [u64; 2] {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_object_enumeration_compartment(&mut group, 1, &[]).unwrap();
    let setup = format!(
        r#"
        const inner = {{visible: 3}};
        Object.defineProperty(inner, "hidden", {{value: "{hidden}"}});
        const outer = {{first: "retained", get second() {{ return Object.values(inner)[0]; }} }};
        true;
    "#
    );
    run(&mut group, &setup);
    [
        run(&mut group, "Object.values(outer)[1] === 3;"),
        run(&mut group, "Object.entries(outer)[1][1] === 3;"),
    ]
}

#[test]
fn hidden_payload_width_does_not_change_nested_enumeration_fuel() {
    assert_eq!(nested_cost("x"), nested_cost(&"x".repeat(8192)));
}
