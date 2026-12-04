use super::*;
use crate::{
    heap::{object_key, Heap, Value, OBJECT_ALLOCATION_KEY},
    program_wire::{compile_artifact_for_profile, install_for_profile},
    store::{
        finalization_inventory::{directory_budget, DirectoryProgress, LookupProgress},
        MemoryStore, Store, StoreErrorKind,
    },
    vm::{
        compartment_global, create_finalization_cells_compartment, run_delivery, DeliveryProgress,
    },
};

use super::super::PROFILE;

fn corrupt_result<T>(result: Result<T, StoreError>) {
    assert_eq!(result.err().unwrap().kind, StoreErrorKind::Corrupt);
}

#[test]
fn guest_symbol_and_scalar_wrappers_verify_with_exact_directory_rereads() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_finalization_cells_compartment(&mut group, 1, &[]).unwrap();
    let script = r#"
        globalThis.fresh = Symbol("\ud800");
        globalThis.absent = Symbol();
        globalThis.empty = Symbol("");
        globalThis.shared = Symbol.for("\ud800");
        globalThis.again = Symbol.for("\ud800");
        globalThis.sharedEmpty = Symbol.for("");
        globalThis.freshBox = Object(fresh);
        globalThis.manifestBox = Object(Symbol.iterator);
        globalThis.bigBox = Object(8195n);
        globalThis.otherBigBox = Object(8195n);
    "#;
    let artifact = compile_artifact_for_profile(script, PROFILE).unwrap();
    install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    assert!(matches!(
        run_delivery(&mut group, 1, script, 300_000).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    let global = compartment_global(&mut group, 1).unwrap().unwrap();
    let mut property = |name: &str| {
        Heap::new(&mut group)
            .get_property(global, &name.encode_utf16().collect::<Vec<_>>())
            .unwrap()
    };
    let Value::DynamicSymbol(fresh) = property("fresh") else {
        panic!("missing fresh Symbol");
    };
    let Value::DynamicSymbol(shared) = property("shared") else {
        panic!("missing registered Symbol");
    };
    let Value::DynamicSymbol(shared_empty) = property("sharedEmpty") else {
        panic!("missing registered empty Symbol");
    };
    assert_ne!(fresh, shared);
    assert_eq!(property("again"), Value::DynamicSymbol(shared));
    let mut object = |name| {
        let Value::Object(id) = property(name) else {
            panic!("missing wrapper");
        };
        id
    };
    let fresh_box = object("freshBox");
    let manifest_box = object("manifestBox");
    let big_box = object("bigBox");
    let other_big_box = object("otherBigBox");
    assert_ne!(big_box, other_big_box);

    let mut image = Image::default();
    let source = group.finalization_inventory().unwrap();
    let mut directory = source.directory().unwrap();
    let budget = directory_budget(4096, 262_144).unwrap();
    loop {
        match directory.advance(budget).outcome.unwrap() {
            DirectoryProgress::Point { key, value } => {
                image.observe(&key, &value).unwrap();
            }
            DirectoryProgress::Exhausted => break,
            DirectoryProgress::Deferred => panic!("fixture exceeds directory grant"),
        }
    }
    let mut roots = Vec::new();
    let mut after = None;
    while let Some(key) = image.next_key(after) {
        if let Joined::RegisteredSymbol {
            id,
            text_key,
            text_bytes,
        } = image.verify(key).unwrap()
        {
            let LookupProgress::Point(text) = directory
                .lookup(&text_key, text_bytes, budget)
                .outcome
                .unwrap()
            else {
                panic!("missing registered text");
            };
            assert_eq!(text, if id == shared { &[0xd8, 0][..] } else { &[] });
            let probe = image.registry_probe(id, &text).unwrap();
            let LookupProgress::Point(record) =
                directory.lookup(probe.key(), 8, budget).outcome.unwrap()
            else {
                panic!("missing exact registry key");
            };
            roots.push(image.verify_registry(probe, &record).unwrap());
        }
        after = Some(key);
    }
    image.require_weak_symbol(fresh).unwrap();
    image.require_symbol(shared).unwrap();
    corrupt_result(image.require_weak_symbol(shared));
    corrupt_result(image.require_weak_symbol(shared_empty));
    assert_eq!(
        roots,
        vec![
            LocalNode::DynamicSymbol(shared),
            LocalNode::DynamicSymbol(shared_empty),
        ]
    );
    assert_eq!(
        image.verify(Key::Wrapper(fresh_box)).unwrap(),
        Joined::SymbolWrapper {
            owner: fresh_box,
            symbol: LocalNode::DynamicSymbol(fresh),
        }
    );
    assert!(matches!(
        image.verify(Key::Wrapper(manifest_box)).unwrap(),
        Joined::SymbolWrapper {
            symbol: LocalNode::WellKnownSymbol(_),
            ..
        }
    ));
    assert_eq!(
        image.verify(Key::Wrapper(big_box)).unwrap(),
        Joined::NoEdges
    );
    assert_eq!(
        image.verify(Key::Wrapper(other_big_box)).unwrap(),
        Joined::NoEdges
    );
}

fn symbol_id(number: u64) -> DynamicSymbolId {
    DynamicSymbolId::new(number).unwrap()
}

fn registry(spelling: &[u8]) -> PointKey {
    PointKey {
        space: Space::Execution,
        key: [symbol::REGISTRY, spelling].concat(),
    }
}

#[test]
fn symbol_validation_rejects_orphans_wrong_kinds_widths_and_swapped_spellings() {
    let id = symbol_id(1);
    let other = symbol_id(2);
    let metadata = symbol::symbol_metadata_key(id);
    let text = symbol::symbol_text_key(id);
    let registered = [2, 0, 0, 0, 1];
    let mut image = Image::default();
    image
        .observe(&symbol::counter_key(), &id.to_bytes())
        .unwrap();
    image.observe(&text, &[0, b'a']).unwrap();
    corrupt_result(image.verify(Key::Symbol(id)));
    image.observe(&metadata, &registered).unwrap();
    corrupt_result(image.verify(Key::Symbol(id)));
    image
        .observe(&registry(&[0, b'b']), &id.to_bytes())
        .unwrap();
    let probe = image.registry_probe(id, &[0, b'a']).unwrap();
    assert_eq!(probe.key(), &registry(&[0, b'a']));
    corrupt_result(image.verify_registry(probe, &other.to_bytes()));
    corrupt_result(image.observe(&registry(&[0, b'c']), &id.to_bytes()));

    let mut image = Image::default();
    image
        .observe(&symbol::counter_key(), &id.to_bytes())
        .unwrap();
    image
        .observe(&symbol::symbol_metadata_key(other), &[0; 5])
        .unwrap();
    corrupt_result(image.require_symbol(other));
    image.observe(&metadata, &[0; 5]).unwrap();
    image.observe(&text, &[]).unwrap();
    corrupt_result(image.require_symbol(id));

    let mut image = Image::default();
    image
        .observe(&symbol::counter_key(), &id.to_bytes())
        .unwrap();
    image.observe(&metadata, &[1, 0, 0, 0, 1]).unwrap();
    image.observe(&text, &[0, b'a', 0, b'b']).unwrap();
    corrupt_result(image.require_symbol(id));
    corrupt_result(image.observe(&registry(&[0]), &id.to_bytes()));
}

#[test]
fn wrapper_validation_requires_matching_issued_owner_and_canonical_data() {
    let owner = ObjectId::read(&1u64.to_be_bytes()).unwrap();
    let header = object_key(owner, 1);
    let slot = bigint_wrapper::wrapper_key(owner);
    let object_counter = PointKey {
        space: Space::Allocation,
        key: OBJECT_ALLOCATION_KEY.to_vec(),
    };
    let mut image = Image::default();
    image.observe(&object_counter, &owner.to_bytes()).unwrap();
    image.observe(&header, &[symbol::WRAPPER_TAG]).unwrap();
    corrupt_result(image.verify(Key::Wrapper(owner)));

    let mut image = Image::default();
    image.observe(&object_counter, &owner.to_bytes()).unwrap();
    corrupt_result(image.observe(&slot, &[0x0d, 0x00, 0x00]));
    // Positive sign followed by the minimal unsigned magnitude.
    let bigint = [0x0d, 0x01, 0x04];
    image.observe(&slot, &bigint).unwrap();
    corrupt_result(image.verify(Key::Wrapper(owner)));
    image.observe(&header, &[symbol::WRAPPER_TAG]).unwrap();
    corrupt_result(image.verify(Key::Wrapper(owner)));
    corrupt_result(image.observe(
        &PointKey {
            space: Space::Root,
            ..slot
        },
        &bigint,
    ));
}
