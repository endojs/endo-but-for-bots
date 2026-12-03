#![cfg(feature = "conformance-cli")]

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, Store, StoreGroup},
    vm::{
        create_iterator_compartment, create_large_byte_views_compartment, evaluate,
        DeliveryProgress, Evaluation, GuestError,
    },
};

const BUDGET: u64 = 10_000;

fn install(group: &mut impl StoreGroup, source: &str) {
    let profile = ScriptProfile::Iterators;
    let artifact = compile_artifact_for_profile(source, profile)
        .unwrap_or_else(|error| panic!("compile {source}: {error:?}"));
    install_for_profile(group, 1, &artifact, profile).unwrap();
}

fn completed(group: &mut impl StoreGroup, source: &str, expected: &Value) -> u64 {
    completed_with_budget(group, source, expected, BUDGET)
}

fn completed_with_budget(
    group: &mut impl StoreGroup,
    source: &str,
    expected: &Value,
    budget: u64,
) -> u64 {
    let (progress, completion) = evaluate(group, 1, source, budget).unwrap();
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("unexpected progress: {progress:?}");
    };
    match completion {
        Some(Evaluation::Completed(value)) => assert_eq!(&value, expected),
        _ => panic!("unexpected guest completion: {completion:?}"),
    }
    fuel.consumed
}

#[test]
fn fixed_buffer_constructor_converts_in_ecmascript_order() {
    const SOURCE: &str = r#"
        let trace = 0;
        let length = {valueOf: function () { trace = trace * 10 + 1; return '4.75'; }};
        let options = {};
        Object.defineProperty(options, 'maxByteLength', {
            get: function () { trace = trace * 10 + 2; }
        });
        let b = new ArrayBuffer(length, options);
        let offset = {valueOf: function () { trace = trace * 10 + 3; return -0.8; }};
        let remaining = new Uint8Array(b, offset);
        let late = {valueOf: function () { trace = trace * 10 + 4; throw 42; }};
        try { new Uint8Array(b, 70000, late); } catch (e) {
            if (e !== 42) throw e;
        }
        let range = 0;
        try { new Uint8Array(b, -1, late); } catch (e) {
            if (e instanceof RangeError) range++;
        }
        try { new Uint8Array(b, 4, 1); } catch (e) {
            if (e instanceof RangeError) range++;
        }
        try { new ArrayBuffer(-1, options); } catch (e) {
            if (e instanceof RangeError) range++;
        }
        try { new ArrayBuffer(4, {maxByteLength: 3}); } catch (e) {
            if (e instanceof RangeError) range++;
        }
        let type = 0;
        try { ArrayBuffer(late); } catch (e) { if (e instanceof TypeError) type++; }
        try { new Uint8Array(b, Symbol.iterator); } catch (e) {
            if (e instanceof TypeError) type++;
        }
        let copy = new Uint8Array(remaining, late, late);
        trace === 1234 && range === 4 && type === 2 &&
            remaining.length === 4 && remaining.byteOffset === 0 &&
            new Uint8Array(b, 1, undefined).length === 3 &&
            new Uint8Array(b, 1, null).length === 0 &&
            new Uint8Array(b, 4).length === 0 &&
            Object.getPrototypeOf(b) === ArrayBuffer.prototype &&
            copy.buffer !== b && copy.length === 4 &&
            new ArrayBuffer().byteLength === 0;
    "#;
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_iterator_compartment(&mut group, 1, &[]).unwrap();
    install(&mut group, SOURCE);
    completed(&mut group, SOURCE, &Value::Bool(true));
}

#[test]
fn binary_allocation_caps_and_charges_bytes_while_aliases_do_constant_work() {
    const SETUP: &str = "let buffer = new ArrayBuffer(65536); void 0;";
    const LIMIT: &str = "new ArrayBuffer(65537);";
    const RESIZABLE: &str = "new ArrayBuffer(1, {maxByteLength: 2});";
    const BASE: &str = "new ArrayBuffer(64).byteLength;";
    const PLUS_ONE: &str = "new ArrayBuffer(65).byteLength;";
    const SHORT_VIEW: &str = "new Uint8Array(buffer, 0, 1).byteLength;";
    const FULL_VIEW: &str = "new Uint8Array(buffer, 0, 65536).byteLength;";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_iterator_compartment(&mut group, 1, &[]).unwrap();
    for source in [
        SETUP, LIMIT, RESIZABLE, BASE, PLUS_ONE, SHORT_VIEW, FULL_VIEW,
    ] {
        install(&mut group, source);
    }
    completed(&mut group, SETUP, &Value::Undefined);
    assert_eq!(
        completed(&mut group, PLUS_ONE, &Value::Number(65.0)),
        completed(&mut group, BASE, &Value::Number(64.0)) + 1
    );
    assert_eq!(
        completed(&mut group, FULL_VIEW, &Value::Number(65_536.0)),
        completed(&mut group, SHORT_VIEW, &Value::Number(1.0))
    );
    assert!(matches!(
        evaluate(&mut group, 1, LIMIT, BUDGET).unwrap(),
        (
            DeliveryProgress::ResourceExhausted {
                resource: "view-bytes",
                ..
            },
            None
        )
    ));
    assert!(matches!(
        evaluate(&mut group, 1, RESIZABLE, BUDGET).unwrap().1,
        Some(Evaluation::Abrupt(GuestError::Unsupported))
    ));
}

#[test]
fn large_sparse_byte_view_aliases_stay_writable_after_harden() {
    const SETUP: &str = r#"
        const view = new Uint8Array(104857600);
        const alias = new Uint8Array(view.buffer, 4095, 2);
        const tail = new Uint8Array(view.buffer, 104857599);
        if (view.length !== 104857600 || alias[0] !== 0 || alias[1] !== 0 ||
            tail[0] !== 0 || view[65536] !== 0) throw 1;
        alias[0] = 13;
        view[4096] = 24;
        tail[0] = 35;
        view.child = { nested: {} };
        view[4095] === 13 && alias[1] === 24 && view[104857599] === 35 &&
            view[104857600] === undefined && alias.buffer === view.buffer;
    "#;
    const HARDEN: &str = r#"
        if (harden(view) !== view || Object.isExtensible(view) ||
            !Object.isFrozen(view.child) || !Object.isFrozen(view.child.nested)) throw 2;
        const descriptor = Object.getOwnPropertyDescriptor(view, "child");
        if (descriptor.writable || descriptor.configurable || descriptor.value !== view.child ||
            Object.isFrozen(view)) throw 3;
        view[104857599] = 46;
        alias[1] = 57;
        view[4095] === 13 && view[4096] === 57 && tail[0] === 46 && view[65536] === 0;
    "#;
    let profile = ScriptProfile::LargeByteViews50;
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_large_byte_views_compartment(&mut group, 1, &[]).unwrap();
    for source in [SETUP, HARDEN] {
        let artifact = compile_artifact_for_profile(source, profile).unwrap();
        install_for_profile(&mut group, 1, &artifact, profile).unwrap();
    }
    assert_eq!(
        completed_with_budget(&mut group, SETUP, &Value::Bool(true), 5_000_000),
        1_638_555
    );
    assert_eq!(
        completed_with_budget(&mut group, HARDEN, &Value::Bool(true), 2_000),
        178
    );
}

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
mod sqlite {
    use super::{install, BUDGET};
    use pigiron::{
        sqlite::SqliteStore,
        store::{NextHead, Publication, StoreGroup, ITERATORS_FORMAT},
        vm::{create_iterator_compartment, run_delivery, DeliveryProgress, Endowment},
    };
    use std::{fs, path::PathBuf};

    mod fixture {
        include!("../browser/binary-fixture.rs");
    }

    fn run(group: &mut impl StoreGroup, source: &str) -> u64 {
        let progress = run_delivery(group, 1, source, BUDGET).unwrap();
        let DeliveryProgress::Quiescent { fuel } = progress else {
            panic!("unexpected progress: {progress:?}");
        };
        fuel.consumed
    }

    fn publish(group: impl StoreGroup, revision: &str) {
        let published = group.commit(
            NextHead {
                revision: revision.into(),
                format_version: ITERATORS_FORMAT.into(),
                consumer: Vec::new(),
            },
            &[],
        );
        assert!(matches!(published, Publication::Committed(_)));
    }

    #[test]
    fn cold_sqlite_reopens_buffer_and_view_aliases() {
        struct Directory(PathBuf);
        impl Drop for Directory {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let directory = std::env::temp_dir().join(format!("pigiron-binary-{}", std::process::id()));
        fs::create_dir(&directory).unwrap();
        let directory = Directory(directory);
        let path = directory.0.join("guest.sqlite");
        let cost = {
            let store = SqliteStore::open(&path).unwrap();
            let mut group = store.begin(None).unwrap();
            create_iterator_compartment(
                &mut group,
                1,
                &[Endowment {
                    name: "emit".into(),
                    tag: 7,
                }],
            )
            .unwrap();
            let out = "function out(x) { emit(new Uint8Array([x])); }";
            for source in [out, fixture::SETUP, fixture::SETTLE, fixture::VERIFY] {
                install(&mut group, source);
            }
            run(&mut group, out);
            run(&mut group, fixture::SETUP);
            publish(group, "seed");
            let mut group = store.begin(Some("seed")).unwrap();
            run(&mut group, fixture::SETTLE)
        };
        let store = SqliteStore::open(&path).unwrap();
        let mut group = store.begin(Some("seed")).unwrap();
        assert!(matches!(
            run_delivery(&mut group, 1, fixture::SETTLE, cost - 1).unwrap(),
            DeliveryProgress::FuelExhausted { .. }
        ));
        assert_eq!(run(&mut group, fixture::SETTLE), cost);
        publish(group, "settled");
        drop(store);
        let store = SqliteStore::open(&path).unwrap();
        let mut group = store.begin(Some("settled")).unwrap();
        run(&mut group, fixture::VERIFY);
        publish(group, "verified");
        let head = store.snapshot().unwrap().unwrap();
        for (revision, byte) in [("seed", 41), ("settled", 42), ("verified", 43)] {
            let outputs = store.batch(&head, revision).unwrap().unwrap();
            assert_eq!(outputs.len(), 1);
            assert_eq!(outputs[0].tag, 7);
            assert_eq!(outputs[0].payload, [byte]);
        }
    }
}
