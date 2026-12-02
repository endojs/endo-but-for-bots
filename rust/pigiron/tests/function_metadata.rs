use pigiron::{
    heap::{Heap, Value},
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, NextHead, Publication, Store, StoreGroup, ASYNC_FORMAT},
    vm::{compartment_global, create_async_compartment, run_delivery, DeliveryProgress},
};

// A guest throw also finishes the delivery, so verify that the Script reached
// its final statement.
fn assert_script_passed(group: &mut impl StoreGroup, source: &str, marker: &str) {
    let progress = run_delivery(group, 1, source, 10_000).unwrap();
    assert!(matches!(progress, DeliveryProgress::Quiescent { .. }));
    let global = compartment_global(group, 1).unwrap().unwrap();
    let mut heap = Heap::for_initialization(group);
    assert_eq!(
        heap.get_property(global, &marker.encode_utf16().collect::<Vec<_>>())
            .unwrap(),
        Value::Bool(true),
        "{marker}"
    );
}

#[test]
fn function_metadata_observations_survive_cold_reopening_and_deletion() {
    let setup = "
        async function first(one, two) {}
        const inferred = (async function (arg,) {});
        let assigned;
        assigned = async function () {};
        const object = {'a-b': async function (arg) {}};
        object.member = async function () {};
        const sequence = (0, async function () {});
        const ordinary = function (arg) {};
        if (!(
            first.name === 'first' && first.length === 2 &&
            inferred.name === 'inferred' && inferred.length === 1 &&
            assigned.name === 'assigned' && assigned.length === 0 &&
            object['a-b'].name === 'a-b' && object['a-b'].length === 1 &&
            object.member.name === '' && sequence.name === '' &&
            ordinary.name === 'ordinary' && ordinary.length === 1
        )) throw 'initial metadata';
        globalThis.setupPassed = true;
    ";
    let inspect = "
        if (first.name !== 'first' || first.length !== 2) throw 'reopened metadata';
        (async function () { first.name = 'wrong'; })().then(undefined, function (error) {
            globalThis.strictWrite = error.name === 'TypeError' && first.name === 'first';
        });
        globalThis.inspectPassed = true;
    ";
    let delete = "
        if (!globalThis.strictWrite) throw 'non-writable metadata';
        if (!(delete first.name && delete first.length &&
            first.name === '' && first.length === 0)) throw 'configurable metadata';
        (async function () { first.length = 7; })().then(undefined, function (error) {
            globalThis.inheritedReadOnly = error.name === 'TypeError' && first.length === 0;
        });
        globalThis.deletePassed = true;
    ";
    let check = "
        if (!globalThis.inheritedReadOnly) throw 'non-writable inherited metadata';
        globalThis.checkPassed = true;
    ";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_async_compartment(&mut group, 1, &[]).unwrap();
    for source in [setup, inspect, delete, check] {
        let artifact = compile_artifact_for_profile(source, ScriptProfile::Async).unwrap();
        install_for_profile(&mut group, 1, &artifact, ScriptProfile::Async).unwrap();
    }
    assert_script_passed(&mut group, setup, "setupPassed");
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "setup".into(),
                format_version: ASYNC_FORMAT.into(),
                consumer: Vec::new(),
            },
            &[],
        ),
        Publication::Committed(_)
    ));
    let mut group = store.begin(Some("setup")).unwrap();
    for (source, marker) in [
        (inspect, "inspectPassed"),
        (delete, "deletePassed"),
        (check, "checkPassed"),
    ] {
        assert_script_passed(&mut group, source, marker);
    }
}

#[test]
fn resolver_metadata_defaults_and_deletions_survive_cold_reopening() {
    use pigiron::{store::PROMISE_FORMAT, vm::create_promise_compartment};

    let setup = "
        globalThis.p = new Promise(function (yes, no) {
            globalThis.resolve = yes;
            globalThis.reject = no;
        });
        globalThis.overrideLength = function () { return this === reject ? 9 : 99; };
        if (!(resolve.name === '' && resolve.length === 1 &&
            reject.name === '' && reject.length === 1)) throw 'default metadata';
        globalThis.setupPassed = true;
    ";
    let inspect_and_delete = "
        if (!(resolve.name === '' && resolve.length === 1 &&
            reject.length === 9)) throw 'reopened or shadowed metadata';
        new Promise(function () { resolve.length = 7; }).then(undefined, function (error) {
            globalThis.ownLengthReadOnly = error.name === 'TypeError';
        });
        new Promise(function () { reject.name = 'unwanted'; }).then(undefined, function (error) {
            globalThis.ownNameReadOnly = error.name === 'TypeError';
        });
        if (!(delete resolve.name && delete resolve.length && delete reject.length &&
            resolve.name === '' && resolve.length === 0 && reject.length === 0))
            throw 'deleted metadata';
        new Promise(function () { resolve.length = 7; }).then(undefined, function (error) {
            globalThis.inheritedLengthReadOnly = error.name === 'TypeError';
        });
        globalThis.deletePassed = true;
    ";
    let check = "
        if (!(ownLengthReadOnly && ownNameReadOnly && inheritedLengthReadOnly &&
            resolve.name === '' && resolve.length === 0 &&
            reject.name === '' && reject.length === 0)) throw 'reopened deletions';
        p.then(function (value) { globalThis.settled = value; });
        resolve(5);
        reject(99);
        globalThis.reopenPassed = true;
    ";
    let check_settlement = "
        if (settled !== 5) throw 'resolver slots changed';
        globalThis.settlementPassed = true;
    ";

    for profile in [ScriptProfile::Promise, ScriptProfile::Async] {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        let format_version = match profile {
            ScriptProfile::Promise => {
                create_promise_compartment(&mut group, 1, &[]).unwrap();
                PROMISE_FORMAT
            }
            ScriptProfile::Async => {
                create_async_compartment(&mut group, 1, &[]).unwrap();
                ASYNC_FORMAT
            }
            _ => unreachable!(),
        };
        for source in [setup, inspect_and_delete, check, check_settlement] {
            let artifact = compile_artifact_for_profile(source, profile).unwrap();
            install_for_profile(&mut group, 1, &artifact, profile).unwrap();
        }
        assert_script_passed(&mut group, setup, "setupPassed");
        let global = compartment_global(&mut group, 1).unwrap().unwrap();
        let mut heap = Heap::for_initialization(&mut group);
        let get = |heap: &mut Heap<'_, _>, name: &str| {
            heap.get_property(global, &name.encode_utf16().collect::<Vec<_>>())
                .unwrap()
        };
        let Value::Object(reject) = get(&mut heap, "reject") else {
            panic!("expected resolver object");
        };
        let getter = get(&mut heap, "overrideLength");
        heap.define_accessor_fixture(
            reject,
            &"length".encode_utf16().collect::<Vec<_>>(),
            Some(getter),
            None,
            false,
            true,
        )
        .unwrap();

        for (revision, source, marker) in [
            ("setup", inspect_and_delete, "deletePassed"),
            ("deleted", check, "reopenPassed"),
        ] {
            assert!(matches!(
                group.commit(
                    NextHead {
                        revision: revision.into(),
                        format_version: format_version.into(),
                        consumer: Vec::new(),
                    },
                    &[],
                ),
                Publication::Committed(_)
            ));
            group = store.begin(Some(revision)).unwrap();
            assert_script_passed(&mut group, source, marker);
        }
        assert_script_passed(&mut group, check_settlement, "settlementPassed");
    }
}
