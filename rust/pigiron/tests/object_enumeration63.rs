//! Independent guest observations for the native Object enumeration candidate.
#![forbid(unsafe_code)]
#![cfg(all(feature = "conformance-cli", not(target_arch = "wasm32")))]

#[allow(dead_code)]
#[path = "support/script_oracle.rs"]
mod script_oracle;

use pigiron::{
    heap::Value,
    program_wire::ScriptProfile,
    store::{MemoryStore, Store},
    vm::{create_object_enumeration_compartment, create_proxy_compartment},
};

fn check_guest(source: &str) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_object_enumeration_compartment(&mut group, 1, &[]).unwrap();
    script_oracle::check(
        &mut group,
        ScriptProfile::ObjectEnumeration63,
        source,
        script_oracle::Outcome::Value(Value::Bool(true)),
    );
}

#[test]
fn visits_use_the_snapshot_order_and_current_descriptors_and_values() {
    check_guest(include_str!("support/object-enumeration63/visits.js"));
}

#[test]
fn proxies_separate_descriptor_and_get_and_stop_at_the_first_throw() {
    check_guest(include_str!("support/object-enumeration63/proxy.js"));
}

#[test]
fn exotic_inputs_and_empty_primitive_results_observe_intrinsic_array_rules() {
    check_guest(include_str!("support/object-enumeration63/exotics.js"));
}

#[test]
fn the_predecessor_keeps_its_own_object_methods() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_proxy_compartment(&mut group, 1, &[]).unwrap();
    script_oracle::check(
        &mut group,
        ScriptProfile::Proxy62,
        "typeof Object.entries === 'undefined' && typeof Object.values === 'undefined';",
        script_oracle::Outcome::Value(Value::Bool(true)),
    );
}
