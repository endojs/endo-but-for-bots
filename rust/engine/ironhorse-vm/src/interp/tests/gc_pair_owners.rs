//! The full mark visits a pair-keyed row only for an owner it gathered, so a
//! getter or setter reachable through no other path must still survive.
use crate::value::{Payload, Slot, SlotIndex};
use crate::{parse_symbols, Interp};

fn collected(source: &str) -> Interp {
    let (code, names) = ironhorse_compile::compile_atoms(source).unwrap();
    let mut vm = Interp::new();
    vm.link_intrinsics(&parse_symbols(&names));
    let outcome = vm.run(&code);
    assert!(outcome.completed, "{:?}", outcome.halt);
    vm.collect_garbage().unwrap();
    vm
}

fn own_property_count(vm: &Interp, owner: SlotIndex) -> usize {
    let mut count = 0;
    let mut property = vm.slots.get(owner).next;
    while !property.is_null() {
        count += 1;
        property = vm.slots.get(property).next;
    }
    count
}

fn assert_live_function(vm: &Interp, slot: Option<Slot>) {
    if let Some(Slot {
        value: Payload::Reference(function),
        ..
    }) = slot
    {
        assert!(
            !vm.slots.is_free_index(function),
            "accessor function {function:?} was swept"
        );
        assert!(
            vm.functions.contains_key(&function),
            "{function:?} is no longer a function"
        );
    }
}

const TEN_PROPERTIES: &str = "a0: 0, a1: 1, a2: 2, a3: 3, a4: 4, a5: 5, a6: 6, a7: 7, a8: 8, a9: 9";

#[test]
fn a_getter_held_only_by_the_accessor_table_survives_a_full_collection() {
    let vm = collected(&format!(
        "var o = {{ {TEN_PROPERTIES} }}; \
         Object.defineProperty(o, 'x', {{ get: function () {{ return 7; }}, configurable: true }}); 0;"
    ));
    let guest_rows: Vec<_> = vm
        .accessors
        .iter()
        .filter(|((owner, _), _)| own_property_count(&vm, *owner) > 8)
        .collect();
    assert_eq!(guest_rows.len(), 1, "the guest's accessor row is present");
    for (_, row) in vm.accessors.iter() {
        assert_live_function(&vm, row.get);
        assert_live_function(&vm, row.set);
    }
}

#[test]
fn a_private_getter_held_only_by_its_table_survives_a_full_collection() {
    let vm = collected(&format!(
        "var o = new (class {{ get #p() {{ return 1; }} set #p(v) {{}} \
           constructor() {{ Object.assign(this, {{ {TEN_PROPERTIES} }}); \
           Object.setPrototypeOf(this, null); }} }})(); 0;"
    ));
    assert!(
        !vm.private_accessors.is_empty(),
        "the instance's private accessor row is present"
    );
    for ((owner, cell), row) in vm.private_accessors.iter() {
        assert!(own_property_count(&vm, *owner) > 8);
        assert!(
            !vm.slots.is_free_index(*cell),
            "the private name cell was swept"
        );
        assert_live_function(&vm, row.get);
        assert_live_function(&vm, row.set);
    }
}
