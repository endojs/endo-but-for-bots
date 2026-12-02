#![cfg(feature = "conformance-cli")]

use pigiron::{
    heap::{Heap, Value},
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{
        Change, MemoryStore, NextHead, PointKey, Publication, Space, Store, StoreErrorKind,
        StoreGroup, PROMISE_METHODS_FORMAT, STRING_ITERATORS_FORMAT,
    },
    vm::{
        create_promise_methods_compartment, create_string_iterator_compartment, evaluate,
        run_delivery, DeliveryProgress, Endowment, Evaluation,
    },
};

const BUDGET: u64 = 20_000;
const SETUP: &str = "
    function out(x) { emit(new Uint8Array([x])); }
    function ordinary() { out(2); }
    let arrow = () => out(3);
    let resolve;
    let gate = new Promise(function (r) { resolve = r; });
    async function suspended() { await gate; out(4); }
    let asyncArrow = async () => { await gate; out(5); };
    suspended();
    asyncArrow();
    out(1);
    [ordinary, arrow, suspended, asyncArrow];
";
const CALLS: [&str; 4] = [
    "out(9); ordinary();",
    "out(9); arrow();",
    "out(9); suspended();",
    "out(9); asyncArrow();",
];
const CONSTRUCTS: [&str; 4] = [
    "out(9); new ordinary();",
    "out(9); new arrow();",
    "out(9); new suspended();",
    "out(9); new asyncArrow();",
];
const RESUME: &str = "out(9); resolve();";
const FUNCTION: u8 = 4;
const CONSTRUCTIBLE_CLOSURE: u8 = 14;

fn setup(store: &MemoryStore, profile: ScriptProfile, format: &str) -> [PointKey; 4] {
    let mut group = store.begin(None).unwrap();
    let endowments = [Endowment {
        name: "emit".into(),
        tag: 7,
    }];
    match profile {
        ScriptProfile::PromiseMethods => {
            create_promise_methods_compartment(&mut group, 1, &endowments).unwrap()
        }
        ScriptProfile::StringIterators => {
            create_string_iterator_compartment(&mut group, 1, &endowments).unwrap()
        }
        _ => unreachable!("unexpected test profile"),
    }
    for source in [SETUP, RESUME].into_iter().chain(CALLS).chain(CONSTRUCTS) {
        let artifact = compile_artifact_for_profile(source, profile).unwrap();
        install_for_profile(&mut group, 1, &artifact, profile).unwrap();
    }
    let (_, Some(Evaluation::Completed(Value::Object(result)))) =
        evaluate(&mut group, 1, SETUP, BUDGET).unwrap()
    else {
        panic!("expected setup to return the closures");
    };
    let mut heap = Heap::new(&mut group);
    let keys = [0_u16, 1, 2, 3].map(|index| {
        let Value::Object(id) = heap
            .get_property(result, &[u16::from(b'0') + index])
            .unwrap()
        else {
            panic!("missing closure {index}");
        };
        PointKey {
            space: Space::Heap,
            key: [[1].as_slice(), &id.to_bytes()].concat(),
        }
    });
    publish(group, "pending", format);
    keys
}

fn publish(group: impl StoreGroup, revision: &str, format: &str) {
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version: format.into(),
                consumer: Vec::new(),
            },
            &[],
        ),
        Publication::Committed(_)
    ));
}

fn outputs(store: &MemoryStore, revision: &str) -> Vec<u8> {
    let head = store.snapshot().unwrap().unwrap();
    store
        .batch(&head, revision)
        .unwrap()
        .unwrap()
        .into_iter()
        .map(|output| {
            assert_eq!(output.tag, 7);
            let [byte] = output.payload.as_slice() else {
                panic!("expected one output byte");
            };
            *byte
        })
        .collect()
}

fn continue_from_pending(store: &MemoryStore, format: &str) {
    let mut group = store.begin(Some("pending")).unwrap();
    for source in [CALLS[0], CONSTRUCTS[0], CALLS[1], RESUME] {
        assert!(matches!(
            run_delivery(&mut group, 1, source, BUDGET).unwrap(),
            DeliveryProgress::Quiescent { .. }
        ));
    }
    publish(group, "continued", format);
    assert_eq!(outputs(store, "continued"), [9, 2, 9, 2, 9, 3, 9, 4, 5]);
}

#[test]
fn closure_brand_must_agree_with_verified_function_on_entry_and_resume() {
    let store = MemoryStore::new();
    let keys = setup(
        &store,
        ScriptProfile::PromiseMethods,
        PROMISE_METHODS_FORMAT,
    );
    let head = store.snapshot().unwrap().unwrap();
    assert_eq!(outputs(&store, "pending"), [1]);

    for (index, key) in keys.iter().enumerate() {
        let (original, forged) = if index == 0 {
            (CONSTRUCTIBLE_CLOSURE, FUNCTION)
        } else {
            (FUNCTION, CONSTRUCTIBLE_CLOSURE)
        };
        for source in [CALLS[index], CONSTRUCTS[index]]
            .into_iter()
            .chain((index >= 2).then_some(RESUME))
        {
            for (tag, diagnostic) in [
                (
                    forged,
                    "closure metadata disagrees with verified constructor kind",
                ),
                (0, "invalid object metadata"),
            ] {
                let mut group = store.begin(Some("pending")).unwrap();
                assert_eq!(group.read_bounded(key, 1).unwrap(), Some(vec![original]));
                group
                    .stage_group(&[Change::Put(key.clone(), vec![tag])])
                    .unwrap();
                let error = run_delivery(&mut group, 1, source, BUDGET).unwrap_err();
                assert_eq!(error.kind, StoreErrorKind::Corrupt, "{source}");
                assert!(error.diagnostic.contains(diagnostic), "{source}: {error:?}");
                drop(group);
                assert_eq!(store.snapshot().unwrap().unwrap(), head);
                assert_eq!(outputs(&store, "pending"), [1]);
            }
        }
    }

    continue_from_pending(&store, PROMISE_METHODS_FORMAT);
}

#[test]
fn previous_format_keeps_the_unified_closure_tag() {
    let store = MemoryStore::new();
    let keys = setup(
        &store,
        ScriptProfile::StringIterators,
        STRING_ITERATORS_FORMAT,
    );
    let mut group = store.begin(Some("pending")).unwrap();
    for key in &keys {
        assert_eq!(group.read_bounded(key, 1).unwrap(), Some(vec![FUNCTION]));
    }
    group
        .stage_group(&[Change::Put(keys[0].clone(), vec![CONSTRUCTIBLE_CLOSURE])])
        .unwrap();
    let error = run_delivery(&mut group, 1, CALLS[0], BUDGET).unwrap_err();
    assert_eq!(error.kind, StoreErrorKind::Corrupt);
    assert!(
        error
            .diagnostic
            .contains("function metadata requires checkpoint format 10"),
        "{error:?}"
    );
    drop(group);
    continue_from_pending(&store, STRING_ITERATORS_FORMAT);
}
