use super::*;
use crate::{
    compiler::VerifiedRegExpLiteral,
    program_wire::WireError,
    vm::{create_regexp_modifiers_compartment, GuestError},
};

const SCOPED: ScriptProfile = ScriptProfile::RegExpModifiers64;

#[test]
fn scoped_verifier_reconstruction_and_matcher_use_the_registry_leaf_balances() {
    let body = key_units("(?i-:)");
    for budget in 0..=28 {
        let mut remaining = budget;
        let result = VerifiedRegExpLiteral::verify(SCOPED, &body, &[], &mut remaining);
        assert_eq!(remaining, 0, "verifier budget {budget}");
        if budget < 28 {
            assert_eq!(result.unwrap_err(), WireError::Bounds, "budget {budget}");
        } else {
            assert_eq!(result.unwrap().body(), body);
        }
    }
    for budget in 0..20 {
        let (program, spent) = compile_pattern(SCOPED, &body, &[], budget);
        assert!(
            matches!(program, Err(CompileError::Fuel)),
            "budget {budget}"
        );
        assert_eq!(spent, budget);
    }
    let (program, spent) = compile_pattern(SCOPED, &body, &[], 20);
    assert_eq!(spent, 20);
    let program = program.unwrap();

    for budget in 0..=4 {
        let (result, spent) = execute_matcher(&[], Mode::Unit, &program, 0, false, budget);
        assert_eq!(spent, budget);
        if budget < 4 {
            assert!(matches!(result, Err(Stop::Fuel)), "matcher budget {budget}");
        } else {
            let matched = result.unwrap().unwrap();
            assert_eq!(
                (matched.full.start, matched.full.end, matched.capture_count),
                (0, 0, 0)
            );
        }
    }

    for budget in [12, 13] {
        let (program, spent) = compile_pattern(SCOPED, &key_units("(?i-i:)"), &[], budget);
        assert_eq!(spent, budget);
        if budget == 12 {
            assert!(matches!(program, Err(CompileError::Fuel)));
        } else {
            assert!(matches!(program, Err(CompileError::Syntax)));
        }
    }
}

#[test]
fn scoped_constructor_maps_the_colon_boundary_and_verified_dispatch_does_not_compile() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_regexp_modifiers_compartment(&mut group, 1, &[]).unwrap();
    let global = compartment_global(&mut group, 1).unwrap().unwrap();

    // Constructor prototype lookup and conversion of the seven-unit source.
    let constructor_prefix = 2;
    for leaf_budget in [12, 13] {
        group.begin_delivery().unwrap();
        let budget = constructor_prefix + leaf_budget;
        let mut vm = exec_vm(&mut group, global, budget, SCOPED);
        let constructor = vm.realm_intrinsic("RegExp");
        let result = vm.construct_regexp(&constructor, None, &[Value::from("(?i-i:)")]);
        assert_eq!(vm.fuel.consumed, budget, "{result:?}");
        if leaf_budget == 12 {
            assert!(matches!(result, Err(Stop::Fuel)), "{result:?}");
        } else {
            assert!(
                matches!(result, Err(Stop::Abrupt(GuestError::SyntaxError))),
                "{result:?}"
            );
        }
        group.discard_delivery().unwrap();
    }

    // Allocation, two staging credits, and ordinary initialization of lastIndex.
    let literal_dispatch_cost = 4;
    let mut trusted_budget = 28;
    let verified =
        VerifiedRegExpLiteral::verify(SCOPED, &key_units("(?i-:)"), &[], &mut trusted_budget)
            .unwrap();
    for budget in [literal_dispatch_cost - 1, literal_dispatch_cost] {
        group.begin_delivery().unwrap();
        let mut vm = exec_vm(&mut group, global, budget, SCOPED);
        let result = vm.regexp_literal(verified.body(), verified.flags());
        assert_eq!(vm.fuel.consumed, budget, "{result:?}");
        if budget < literal_dispatch_cost {
            assert!(matches!(result, Err(Stop::Fuel)), "{result:?}");
        } else {
            let Value::Object(id) = result.unwrap() else {
                panic!("expected RegExp instance");
            };
            assert_eq!(
                vm.heap.get_property(id, LAST_INDEX).unwrap(),
                Value::Number(0.0)
            );
        }
        group.discard_delivery().unwrap();
    }
}

#[test]
fn scoped_native_exec_rolls_back_after_reconstruction_matching_and_last_index_write() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_regexp_modifiers_compartment(&mut group, 1, &[]).unwrap();
    let global = compartment_global(&mut group, 1).unwrap().unwrap();
    group.begin_delivery().unwrap();
    let mut vm = exec_vm(&mut group, global, 100, SCOPED);
    let Value::Object(id) = vm
        .regexp_literal(&key_units("(?i:a)"), &key_units("g"))
        .unwrap()
    else {
        panic!("expected RegExp instance");
    };
    group.finish_delivery().unwrap();

    // One input string credit, one lastIndex Get and two for stored companions.
    // The scope and character take 20 reconstruction credits, plus one flag.
    // Matching pays Decode, Start, two Visits, Read, Compare and Accept.
    // lastIndex then pays one credit, before one result allocation and six
    // projection credits.
    let reconstructed = 4 + 21;
    let matched = reconstructed + 7;
    let updated = matched + 1;
    let complete = updated + 7;
    for budget in 0..=complete {
        group.begin_delivery().unwrap();
        let mut vm = exec_vm(&mut group, global, budget, SCOPED);
        let result = vm.regexp_exec(&Value::Object(id), &[Value::from("A")]);
        assert_eq!(vm.fuel.consumed, budget, "budget {budget}: {result:?}");
        let expected_index = if budget < updated { 0.0 } else { 1.0 };
        assert_eq!(
            vm.heap.get_property(id, LAST_INDEX).unwrap(),
            Value::Number(expected_index),
            "budget {budget}: {result:?}",
        );
        if budget < complete {
            assert!(
                matches!(result, Err(Stop::Fuel)),
                "budget {budget}: {result:?}"
            );
        } else {
            let Value::Object(result) = result.unwrap() else {
                panic!("expected match result");
            };
            assert_eq!(
                vm.heap.get_property(result, &key_units("0")).unwrap(),
                Value::from("A")
            );
        }
        group.discard_delivery().unwrap();
        assert_eq!(
            Heap::new(&mut group).get_property(id, LAST_INDEX).unwrap(),
            Value::Number(0.0),
            "rolled back budget {budget}",
        );
    }
}
