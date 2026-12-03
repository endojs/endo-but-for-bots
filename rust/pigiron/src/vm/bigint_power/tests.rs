//! Independently priced power adapter boundaries.

use super::*;
use crate::{
    compiler::ScriptProfile,
    heap::{Heap, ObjectId},
    store::{MemoryStore, Store},
    vm::{promises::ActiveScript, Frame, FuelAccounting, GuestError},
};

fn power(base: &[u8], exponent: &[u8], budget: u64) -> (VmResult<Value>, FuelAccounting) {
    let base = BigInt::from_payload(base).unwrap();
    let exponent = BigInt::from_payload(exponent).unwrap();
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    let profile = ScriptProfile::BigIntObjects57;
    let mut vm = Vm {
        heap: Heap::new(&mut group),
        frame: Frame::new(
            1,
            ObjectId::from_bytes(1_u64.to_be_bytes()),
            Value::Undefined,
            None,
            Vec::new(),
        ),
        call_depth: 0,
        private_live_owners: Default::default(),
        active_array_iterators: Vec::new(),
        executing_generators: Vec::new(),
        aggregate_error_list: Default::default(),
        reflect_list: Default::default(),
        descriptor_keys: Default::default(),
        json_usage: Default::default(),
        code_cache: Default::default(),
        meter_artifact_loads: false,
        fuel: FuelAccounting {
            schedule: profile.schedule(),
            initial: budget,
            consumed: 0,
            remaining: budget,
        },
        profile,
        script_association: ActiveScript::Bound(None),
        output_records: 0,
        output_bytes: 0,
    };
    let result = vm.bigint_power(&base, &exponent);
    (result, vm.fuel)
}

fn exact(base: &[u8], exponent: &[u8], budget: u64, expected: &[u8]) {
    let (result, fuel) = power(base, exponent, budget);
    let Ok(Value::BigInt(result)) = result else {
        panic!("expected a BigInt, got {result:?}");
    };
    assert_eq!(&*result, expected);
    assert_eq!((fuel.consumed, fuel.remaining), (budget, 0));
}

#[test]
fn power_fast_paths_pay_width_and_handle_canonical_exponent_metadata() {
    let mut huge = vec![0xff; 131_072];
    huge[0] = 0;
    exact(&[0], &[0], 4, &[0, 1]);
    exact(&[0], &huge, 3, &[0]);
    exact(&[0, 1], &huge, 4, &[0, 1]);
    exact(&[1, 1], &huge, 4, &[1, 1]);
    huge[131_071] -= 1;
    exact(&[1, 1], &huge, 4, &[0, 1]);
    exact(&[1, 0x80, 0], &[0, 1], 5, &[1, 0x80, 0]);
    let (result, fuel) = power(&[1, 0x80, 0], &[0, 1], 4);
    assert!(matches!(result, Err(Stop::Fuel)));
    assert_eq!(fuel.consumed, 1);

    for base in [&[0][..], &[0, 1], &[1, 1], &[0, 2]] {
        let (result, fuel) = power(base, &[1, 1], 1);
        assert!(matches!(result, Err(Stop::Abrupt(GuestError::RangeError))));
        assert_eq!(fuel.consumed, 1);
        let (result, fuel) = power(base, &[1, 1], 0);
        assert!(matches!(result, Err(Stop::Fuel)));
        assert_eq!(fuel.consumed, 0);
    }
    let (result, fuel) = power(&[0, 2], &huge, 1);
    assert!(matches!(
        result,
        Err(Stop::Resource("bigint-magnitude-bytes"))
    ));
    assert_eq!(fuel.consumed, 1);
}

#[test]
fn power_charges_each_multiplication_phase_in_most_significant_bit_order() {
    // Independent one-word debit: dispatch 1, bulk 3(1+1)+1=7, import
    // 4(1+1)=8, and result 2+1=3, even for an aliased square.
    let phases = [1, 2, 3, 10, 18, 21, 22, 29, 37, 40];
    let mut prior = 0;
    for exact_phase in phases {
        let (result, fuel) = power(&[1, 2], &[0, 3], exact_phase - 1);
        assert!(matches!(result, Err(Stop::Fuel)), "{exact_phase}");
        assert_eq!(fuel.consumed, prior, "{exact_phase}");
        prior = exact_phase;
    }
    exact(&[1, 2], &[0, 3], 40, &[1, 8]);
    exact(&[1, 2], &[0, 2], 21, &[0, 4]);
    // 2^5 takes two squares, then one multiply. The last product remains
    // a single magnitude byte despite repeated squaring.
    exact(&[0, 2], &[0, 5], 60, &[0, 32]);
}

#[test]
#[ignore = "production-width schoolbook multiply; run explicitly with --release"]
fn production_cap_cubes_distinguish_ambiguous_upper_bounds() {
    // Both inputs are 349,523 bits; their squares are 699,046 bits.
    const P: u64 = 10_923;
    const Q: u64 = 21_846;
    let prefix = |p, q| 1 + 7 * (p + q) + p * q;
    let through_final_multiply = 2 + prefix(P, P) + 2 + 87_381 + prefix(P, Q);
    let magnitude_charge = 2 + 131_071;

    let mut sparse = vec![0; 43_692];
    sparse[1] = 6;
    let (result, fuel) = power(&sparse, &[0, 3], through_final_multiply + magnitude_charge);
    let Ok(Value::BigInt(result)) = result else {
        panic!("fitting ambiguous cube failed: {result:?}");
    };
    assert_eq!(
        (fuel.consumed, fuel.remaining),
        (through_final_multiply + magnitude_charge, 0)
    );
    assert_eq!(result.len(), 131_072);
    assert_eq!(&result[..2], &[0, 216]);
    assert!(result[2..].iter().all(|byte| *byte == 0));
    let (result, fuel) = power(
        &sparse,
        &[0, 3],
        through_final_multiply + magnitude_charge - 1,
    );
    assert!(matches!(result, Err(Stop::Fuel)));
    assert_eq!(
        (fuel.consumed, fuel.remaining),
        (through_final_multiply, magnitude_charge - 1),
    );

    let mut dense = vec![0xff; 43_692];
    dense[0] = 0;
    dense[1] = 7;
    let (result, fuel) = power(&dense, &[0, 3], through_final_multiply);
    assert!(matches!(
        result,
        Err(Stop::Resource("bigint-magnitude-bytes"))
    ));
    assert_eq!((fuel.consumed, fuel.remaining), (through_final_multiply, 0));
}
