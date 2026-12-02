#![cfg(all(feature = "native-sqlite", feature = "conformance-cli"))]

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use pigiron::heap::{decode_value, encode_value, ErrorKind, Heap, ObjectId, ObjectKind, Value};
use pigiron::program_wire::{
    compile_artifact_for_profile, install_for_profile, load_artifact, ScriptProfile,
};
use pigiron::sqlite::SqliteStore;
use pigiron::store::{Change, NextHead, PointKey, Publication, Space, StoreErrorKind, StoreGroup};
use pigiron::vm::{
    compartment_global, create_native_errors_compartment, create_set_composition_compartment,
    evaluate, thrown_native_error_type, DeliveryProgress, Evaluation,
};

const PROFILE: ScriptProfile = ScriptProfile::NativeErrors;

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static SERIAL: AtomicUsize = AtomicUsize::new(0);
        loop {
            let dir = std::env::temp_dir().join(format!(
                "pigiron-error-adversarial-{}-{}",
                std::process::id(),
                SERIAL.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&dir) {
                Ok(()) => return Self(dir),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("{error}"),
            }
        }
    }

    fn open(&self) -> SqliteStore {
        SqliteStore::open(self.0.join("vat.sqlite")).unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn install(group: &mut impl StoreGroup, profile: ScriptProfile, script: &str) {
    let artifact = compile_artifact_for_profile(script, profile).unwrap();
    install_for_profile(group, 1, &artifact, profile).unwrap();
}

fn commit(group: impl StoreGroup, revision: &str) {
    let format_version = group.checkpoint_format().to_owned();
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version,
                consumer: vec![]
            },
            &[]
        ),
        Publication::Committed(_)
    ));
}

fn object_type(id: ObjectId) -> PointKey {
    PointKey {
        space: Space::Heap,
        key: [&[1][..], &id.to_bytes()].concat(),
    }
}

fn units(name: &str) -> Vec<u16> {
    name.encode_utf16().collect()
}

#[test]
fn exact_fuel_cold_replay_of_nested_bound_cause_and_constructor_reentry() {
    const CODE: &str = r#"
        globalThis.trace = '';
        const Alias = URIError;
        let count = 0;
        const sentinel = new EvalError('sentinel');
        const Wrapped = (Alias.bind(null)).bind(null);
        Object.defineProperty(Wrapped, 'prototype', { get() { throw 'wrapper read'; } });
        const options = function () {};
        Object.defineProperty(options, 'cause', { get() {
            if (this !== options) throw 'misbound cause';
            trace += 'c';
            throw sentinel;
        } });
        try {
            new Wrapped({ [Symbol.toPrimitive](hint) {
                if (hint !== 'string') throw 'wrong hint';
                trace += 'm';
                if (Alias(17).message !== '17') throw 'wrong reentry';
                return '\ud800';
            }}, options);
        } catch (e) {
            if (e === sentinel) count++;
        }
        try {
            Alias({ [Symbol.toPrimitive]() { trace += 'x'; return {}; },
                toString() { throw 'fallback after exotic primitive'; } }, options);
        } catch (e) {
            if (e instanceof TypeError) count++;
        }
        globalThis.held = new Wrapped(undefined, { cause: sentinel });
        trace === 'mcx' && count === 2 && held.cause === sentinel
            && Object.getPrototypeOf(held) === URIError.prototype
            && Object.getOwnPropertyDescriptor(held, 'message') === undefined;
    "#;
    const READBACK: &str =
        "trace === 'mcx' && held.cause instanceof EvalError && held instanceof URIError;";
    let fixture = Fixture::new();
    let store = fixture.open();
    let mut group = store.begin(None).unwrap();
    create_native_errors_compartment(&mut group, 1, &[]).unwrap();
    install(&mut group, PROFILE, CODE);
    install(&mut group, PROFILE, READBACK);
    commit(group, "seed");
    drop(store);

    let store = fixture.open();
    let mut calibration = store.begin(Some("seed")).unwrap();
    let (DeliveryProgress::Quiescent { fuel }, Some(Evaluation::Completed(Value::Bool(true)))) =
        evaluate(&mut calibration, 1, CODE, 100_000).unwrap()
    else {
        panic!("wrong full-budget result");
    };
    assert_eq!(fuel.schedule, "pigiron-script-work-26");
    assert_eq!(fuel.consumed, 448);
    println!(
        "native Error callback reentry script costs {} fuel",
        fuel.consumed
    );
    calibration.discard().unwrap();

    let mut retry = store.begin(Some("seed")).unwrap();
    assert!(matches!(
        evaluate(&mut retry, 1, CODE, fuel.consumed - 1).unwrap(),
        (DeliveryProgress::FuelExhausted { .. }, None)
    ));
    let global = compartment_global(&mut retry, 1).unwrap().unwrap();
    let mut heap = Heap::new(&mut retry);
    for name in ["trace", "held"] {
        assert_eq!(
            heap.get_property(global, &units(name)).unwrap(),
            Value::Undefined
        );
    }
    let (
        DeliveryProgress::Quiescent { fuel: exact },
        Some(Evaluation::Completed(Value::Bool(true))),
    ) = evaluate(&mut retry, 1, CODE, fuel.consumed).unwrap()
    else {
        panic!("exact replay failed");
    };
    assert_eq!(exact.consumed, fuel.consumed);
    assert_eq!(exact.remaining, 0);
    commit(retry, "retry");
    drop(store);

    let store = fixture.open();
    let mut again = store.begin(Some("retry")).unwrap();
    assert!(matches!(
        evaluate(&mut again, 1, READBACK, 10_000).unwrap(),
        (
            DeliveryProgress::Quiescent { .. },
            Some(Evaluation::Completed(Value::Bool(true)))
        )
    ));
}

#[test]
fn cold_classifier_uses_no_own_or_inherited_accessor_even_with_guest_alias() {
    const CODE: &str = r#"
        globalThis.accesses = 0;
        globalThis.sentinel = new ReferenceError('id');
        globalThis.err = new EvalError('throw');
        const parent = { get constructor() { accesses++; throw sentinel; } };
        Object.setPrototypeOf(err, parent);
        throw err;
    "#;
    const FOLLOWUP: &str = "accesses === 0 && err !== sentinel && Object.prototype.toString.call(err) === '[object Error]';";
    let fixture = Fixture::new();
    let store = fixture.open();
    let mut group = store.begin(None).unwrap();
    create_native_errors_compartment(&mut group, 1, &[]).unwrap();
    install(&mut group, PROFILE, CODE);
    install(&mut group, PROFILE, FOLLOWUP);
    let (_, Some(Evaluation::Thrown(Value::Object(id)))) =
        evaluate(&mut group, 1, CODE, 100_000).unwrap()
    else {
        panic!("wrong thrown value");
    };
    commit(group, "thrown");
    drop(store);

    let store = fixture.open();
    let mut group = store.begin(Some("thrown")).unwrap();
    for _ in 0..3 {
        assert_eq!(
            thrown_native_error_type(&mut group, 1, &Value::Object(id)).unwrap(),
            None
        );
    }
    assert!(matches!(
        evaluate(&mut group, 1, FOLLOWUP, 100_000).unwrap().1,
        Some(Evaluation::Completed(Value::Bool(true)))
    ));
}

#[test]
fn invalid_header_selectors_fail_on_native_and_predecessor_store_reopen() {
    for raw in [[8, 0], [8, 5], [8, 255], [0x16, 0], [0x17, 0], [0x18, 0]] {
        for profile in [PROFILE, ScriptProfile::SetComposition] {
            let fixture = Fixture::new();
            let store = fixture.open();
            let mut group = store.begin(None).unwrap();
            match profile {
                PROFILE => create_native_errors_compartment(&mut group, 1, &[]).unwrap(),
                _ => create_set_composition_compartment(&mut group, 1, &[]).unwrap(),
            }
            let id = Heap::for_initialization(&mut group)
                .allocate(ObjectKind::Ordinary)
                .unwrap();
            group
                .stage_group(&[Change::Put(object_type(id), raw.to_vec())])
                .unwrap();
            commit(group, "invalid");
            drop(store);
            let store = fixture.open();
            let mut group = store.begin(Some("invalid")).unwrap();
            assert_eq!(
                Heap::new(&mut group).kind(id).unwrap_err().kind,
                StoreErrorKind::Corrupt
            );
        }
    }
    for selector in [0, 5, 0xff] {
        for role in [0x0f, 0x10] {
            assert_eq!(
                decode_value(&[7, role, selector]).unwrap_err().kind,
                StoreErrorKind::Corrupt
            );
        }
    }
    for (name, selector) in [("TypeError", 1), ("RangeError", 3), ("SyntaxError", 4)] {
        for (name, role) in [(name.to_owned(), 0x0f), (format!("{name}.prototype"), 0x10)] {
            let named = [&[7, 0x11][..], name.as_bytes()].concat();
            let value = decode_value(&named).unwrap();
            assert_eq!(encode_value(&value), [7, role, selector]);
        }
    }
}

#[test]
fn native_error_artifact_and_extended_object_tag_are_bound_to_profile() {
    let old = ScriptProfile::SetComposition;
    let source = "void 0;";
    let old_artifact = compile_artifact_for_profile(source, old).unwrap();
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    assert_ne!(old_artifact.identity(), artifact.identity());
    assert_eq!(
        &artifact.bytes()[8..20],
        &[1, 0, 26, 0, 1, 0, 0, 0, 255, 255, 255, 3]
    );
    for (offset, byte) in [
        (8, 2),
        (10, 25),
        (11, 1),
        (12, 2),
        (16, 254),
        (19, 0),
        (19, 7),
    ] {
        let mut damaged = artifact.bytes().to_vec();
        damaged[offset] = byte;
        assert!(load_artifact(&damaged).is_err(), "offset {offset}");
    }

    for profile in [old, PROFILE] {
        let fixture = Fixture::new();
        let store = fixture.open();
        let mut group = store.begin(None).unwrap();
        if profile == old {
            create_set_composition_compartment(&mut group, 1, &[]).unwrap();
            assert!(install_for_profile(&mut group, 1, &artifact, old).is_err());
        } else {
            create_native_errors_compartment(&mut group, 1, &[]).unwrap();
            assert!(install_for_profile(&mut group, 1, &old_artifact, PROFILE).is_err());
        }
        let variants = [
            (0x16, ErrorKind::Error),
            (0x17, ErrorKind::EvalError),
            (0x18, ErrorKind::URIError),
        ];
        let ids = variants.map(|(raw, _)| {
            let id = Heap::for_initialization(&mut group)
                .allocate(ObjectKind::Ordinary)
                .unwrap();
            group
                .stage_group(&[Change::Put(object_type(id), vec![raw])])
                .unwrap();
            id
        });
        commit(group, "images");
        drop(store);

        let store = fixture.open();
        for ((_, kind), id) in variants.into_iter().zip(ids) {
            let mut group = store.begin(Some("images")).unwrap();
            let decoded = Heap::new(&mut group).kind(id);
            if profile == old {
                assert_eq!(decoded.unwrap_err().kind, StoreErrorKind::Corrupt);
            } else {
                assert_eq!(decoded.unwrap(), ObjectKind::Error(kind));
            }
        }
    }
}
