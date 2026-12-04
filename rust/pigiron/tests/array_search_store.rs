//! Verify canonical ordinary and hidden property references across native checkpoints.
// check: ARRSEARCH65-PROFILE-1, ARRSEARCH65-STATE-1
#![cfg(all(feature = "conformance-cli", not(target_arch = "wasm32")))]

use pigiron::{
    heap::{ObjectId, Value},
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{
        Change, MemoryStore, NextHead, PointKey, Publication, Space, Store, StoreErrorKind,
        StoreGroup,
    },
    vm::{
        create_array_search_compartment, create_numeric_globals_compartment,
        create_regexp_modifiers_compartment, evaluate, Evaluation,
    },
};

fn evaluate_completed(group: &mut impl StoreGroup, profile: ScriptProfile, source: &str) {
    let artifact = compile_artifact_for_profile(source, profile).unwrap();
    install_for_profile(group, 1, &artifact, profile).unwrap();
    let (_, result) = evaluate(group, 1, source, 100_000).unwrap();
    assert!(
        matches!(result, Some(Evaluation::Completed(Value::Bool(true)))),
        "{result:?}"
    );
}

fn check_slots(store: &impl Store, profile: ScriptProfile) {
    let successor = profile == ScriptProfile::ArraySearch65;
    let mut group = store.begin(None).unwrap();
    let (methods, format, foreign) = if successor {
        create_array_search_compartment(&mut group, 1, &[]).unwrap();
        ("['includes','indexOf','lastIndexOf']", "65", "64")
    } else {
        create_regexp_modifiers_compartment(&mut group, 1, &[]).unwrap();
        ("['every','map','some']", "64", "65")
    };
    evaluate_completed(&mut group, profile, &format!(
        "const names = {methods}; const saved = {{}}; const hidden = {{}}; for (const n of names) {{ saved[n] = Array.prototype[n]; Object.defineProperty(hidden, n, {{value: saved[n]}}); }} true;"
    ));
    let head = |revision: &str, version: &str| NextHead {
        revision: revision.into(),
        format_version: version.into(),
        consumer: vec![],
    };
    assert!(matches!(
        group.commit(head("good", format), &[]),
        Publication::Committed(_)
    ));
    let original = store.snapshot().unwrap().unwrap();
    let crossed = store.begin(Some("good")).unwrap();
    assert!(matches!(
        crossed.commit(head("crossed", foreign), &[]),
        Publication::Failed(_)
    ));
    assert_eq!(store.snapshot().unwrap().unwrap(), original);
    let mut reopened = store.begin(Some("good")).unwrap();
    evaluate_completed(&mut reopened, profile,
        "names.every(n => saved[n] === Array.prototype[n] && hidden[n] === saved[n] && !Object.getOwnPropertyDescriptor(hidden, n).enumerable);");
    reopened.discard().unwrap();
}

#[test]
fn memory_canonical_slots_and_exact_head() {
    for profile in [
        ScriptProfile::RegExpModifiers64,
        ScriptProfile::ArraySearch65,
    ] {
        check_slots(&MemoryStore::new(), profile);
    }
}

#[cfg(feature = "native-sqlite")]
#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

#[cfg(feature = "native-sqlite")]
#[test]
fn sqlite_canonical_slots_and_exact_head() {
    for profile in [
        ScriptProfile::RegExpModifiers64,
        ScriptProfile::ArraySearch65,
    ] {
        let fixture = cold::Fixture::new();
        check_slots(
            &pigiron::sqlite::SqliteStore::open(&fixture.path()).unwrap(),
            profile,
        );
    }
}

fn object_result(group: &mut impl StoreGroup, profile: ScriptProfile, source: &str) -> ObjectId {
    let artifact = compile_artifact_for_profile(source, profile).unwrap();
    install_for_profile(group, 1, &artifact, profile).unwrap();
    let (_, result) = evaluate(group, 1, source, 100_000).unwrap();
    match result {
        Some(Evaluation::Completed(Value::Object(id))) => id,
        other => panic!("expected an object, got {other:?}"),
    }
}

fn check_reference_publication(store: &impl Store) {
    let profile = ScriptProfile::ArraySearch65;
    let mut group = store.begin(None).unwrap();
    create_array_search_compartment(&mut group, 1, &[]).unwrap();
    let holder = object_result(
        &mut group,
        profile,
        "const holder = { method: Array.prototype.indexOf }; holder;",
    );
    let bound = object_result(
        &mut group,
        profile,
        "const bound = holder.method.bind([1]); bound;",
    );
    let next = |revision: &str| NextHead {
        revision: revision.into(),
        format_version: "65".into(),
        consumer: vec![],
    };
    assert!(matches!(
        group.commit(next("seed"), &[]),
        Publication::Committed(_)
    ));
    let original = store.snapshot().unwrap().unwrap();

    let source = "const bound = holder.method.bind([1]); bound;";
    let installed = compile_artifact_for_profile(source, profile).unwrap();
    let code = PointKey {
        space: Space::Code,
        key: installed.identity().to_vec(),
    };
    let mut removed = store.begin(Some("seed")).unwrap();
    removed
        .stage_group(&[Change::Delete(code.clone())])
        .unwrap();
    assert!(
        matches!(removed.commit(next("dangling"), &[]), Publication::Failed(ref e) if e.kind == StoreErrorKind::Corrupt)
    );
    assert_eq!(store.snapshot().unwrap().unwrap(), original);
    assert_eq!(
        store.read(&original, std::slice::from_ref(&code)).unwrap()[0].as_deref(),
        Some(installed.bytes())
    );

    let foreign = compile_artifact_for_profile(source, ScriptProfile::RegExpModifiers64).unwrap();
    let mut crossed = store.begin(Some("seed")).unwrap();
    crossed
        .stage_group(&[Change::Put(
            PointKey {
                space: Space::Code,
                key: foreign.identity().to_vec(),
            },
            foreign.bytes().to_vec(),
        )])
        .unwrap();
    assert!(
        matches!(crossed.commit(next("foreign-code"), &[]), Publication::Failed(ref e) if e.kind == StoreErrorKind::Corrupt)
    );
    assert_eq!(store.snapshot().unwrap().unwrap(), original);

    let grant_key = PointKey {
        space: Space::Execution,
        key: [
            b"admit:".as_slice(),
            &1u64.to_be_bytes(),
            &installed.bytes()[24..56],
        ]
        .concat(),
    };
    assert_eq!(
        store
            .read(&original, std::slice::from_ref(&grant_key))
            .unwrap()[0]
            .as_deref(),
        Some(installed.identity().as_slice())
    );
    let other = compile_artifact_for_profile("true;", profile).unwrap();
    let mut mismatched = store.begin(Some("seed")).unwrap();
    install_for_profile(&mut mismatched, 1, &other, profile).unwrap();
    mismatched
        .stage_group(&[Change::Put(grant_key.clone(), other.identity().to_vec())])
        .unwrap();
    assert!(
        matches!(mismatched.commit(next("bad-grant"), &[]), Publication::Failed(ref e) if e.kind == StoreErrorKind::Corrupt)
    );
    assert_eq!(store.snapshot().unwrap().unwrap(), original);

    let mut ordinary = vec![2];
    ordinary.extend(holder.to_bytes());
    ordinary.extend("method".encode_utf16().flat_map(u16::to_be_bytes));
    let mut hidden = b"script-bound-function/".to_vec();
    hidden.extend(bound.to_bytes());
    hidden.push(1); // bound target
    let keys = [
        PointKey {
            space: Space::Heap,
            key: ordinary,
        },
        PointKey {
            space: Space::Execution,
            key: hidden,
        },
    ];
    let records = store.read(&original, &keys).unwrap();
    let mut edits = Vec::new();
    for (key, row) in keys.iter().zip(records) {
        let valid = row.unwrap();
        let mut invalid = valid.clone();
        let name = b"Array.prototype.indexOf";
        let pos = invalid
            .windows(name.len())
            .position(|v| v == name)
            .expect("actual native reference");
        invalid[pos + name.len() - 1] = b'X';
        let bad = Change::Put(key.clone(), invalid);
        let good = Change::Put(key.clone(), valid);
        let mut group = store.begin(Some("seed")).unwrap();
        group.stage_group(std::slice::from_ref(&bad)).unwrap();
        // Discarding a private correction must restore the pending rejection.
        group.begin_delivery().unwrap();
        group.stage(std::slice::from_ref(&good), &[]).unwrap();
        group.discard_delivery().unwrap();
        let result = group.commit(next("bad"), &[]);
        assert!(
            matches!(result, Publication::Failed(ref e) if e.kind == StoreErrorKind::Corrupt),
            "{result:?}"
        );
        assert_eq!(store.snapshot().unwrap().unwrap(), original);
        edits.push((bad, good));
    }

    let mut group = store.begin(Some("seed")).unwrap();
    for (bad, good) in edits {
        group.stage_group(&[bad]).unwrap();
        group.begin_delivery().unwrap();
        group.stage(&[good], &[]).unwrap();
        group.finish_delivery().unwrap();
    }
    assert!(matches!(
        group.commit(next("repaired"), &[]),
        Publication::Committed(_)
    ));
    let mut reopened = store.begin(Some("repaired")).unwrap();
    evaluate_completed(
        &mut reopened,
        profile,
        "holder.method === Array.prototype.indexOf && bound(1) === 0;",
    );
}

#[test]
fn memory_checks_changed_native_references_on_publication() {
    check_reference_publication(&MemoryStore::new());
}

#[cfg(feature = "native-sqlite")]
#[test]
fn sqlite_checks_changed_native_references_on_publication() {
    let fixture = cold::Fixture::new();
    check_reference_publication(&pigiron::sqlite::SqliteStore::open(&fixture.path()).unwrap());
}

// check: NUMGLOBAL66-STATE-1
fn check_numeric_publication(store: &impl Store, profile: ScriptProfile) {
    let mut group = store.begin(None).unwrap();
    let format = match profile {
        ScriptProfile::RegExpModifiers64 => {
            create_regexp_modifiers_compartment(&mut group, 1, &[]).unwrap();
            "64"
        }
        ScriptProfile::ArraySearch65 => {
            create_array_search_compartment(&mut group, 1, &[]).unwrap();
            "65"
        }
        ScriptProfile::NumericGlobals66 => {
            create_numeric_globals_compartment(&mut group, 1, &[]).unwrap();
            "66"
        }
        _ => unreachable!(),
    };
    let next = |revision: &str| NextHead {
        revision: revision.into(),
        format_version: format.into(),
        consumer: vec![],
    };
    let holder = object_result(
        &mut group,
        profile,
        "const holder = { f: Number.isFinite }; holder;",
    );
    let bound = object_result(
        &mut group,
        profile,
        "const saved = holder.f.bind(null); saved;",
    );
    assert!(matches!(
        group.commit(next("seed"), &[]),
        Publication::Committed(_)
    ));
    let seed = store.snapshot().unwrap().unwrap();
    let mut property = vec![2];
    property.extend(holder.to_bytes());
    property.extend("f".encode_utf16().flat_map(u16::to_be_bytes));
    let mut target = b"script-bound-function/".to_vec();
    target.extend(bound.to_bytes());
    target.push(1);
    let keys = [
        PointKey {
            space: Space::Heap,
            key: property,
        },
        PointKey {
            space: Space::Execution,
            key: target,
        },
    ];
    let records = store.read(&seed, &keys).unwrap();
    let tag_and_name = [b"\x07\x11".as_slice(), b"Number.isFinite"].concat();
    for (key, original) in keys.into_iter().zip(records) {
        let row = original.unwrap();
        let prefix = row
            .strip_suffix(tag_and_name.as_slice())
            .expect("actual canonical reference");
        for name in [
            "isNaN",
            "isFinite",
            "parseInt",
            "parseFloat",
            "Number.parseFloat",
            "Number.parseInt",
            "parseInt ",
        ] {
            if profile == ScriptProfile::NumericGlobals66
                && ["isNaN", "isFinite", "parseInt", "parseFloat"].contains(&name)
            {
                continue;
            }
            let mut group = store.begin(Some("seed")).unwrap();
            let bytes = [prefix, b"\x07\x11", name.as_bytes()].concat();
            group
                .stage_group(&[Change::Put(key.clone(), bytes)])
                .unwrap();
            let published = group.commit(next("bad"), &[]);
            assert!(
                matches!(published, Publication::Failed(ref e) if e.kind == StoreErrorKind::Corrupt),
                "profile {format}, intrinsic {name}, space {:?}: {published:?}",
                key.space
            );
            assert_eq!(store.snapshot().unwrap().unwrap(), seed);
        }
    }
    let mut group = store.begin(Some("seed")).unwrap();
    evaluate_completed(
        &mut group,
        profile,
        "holder.f === Number.isFinite && saved(1);",
    );
    group.discard().unwrap();
}

#[test]
fn numeric_names_match_the_originating_memory_profile() {
    for profile in [
        ScriptProfile::RegExpModifiers64,
        ScriptProfile::ArraySearch65,
        ScriptProfile::NumericGlobals66,
    ] {
        check_numeric_publication(&MemoryStore::new(), profile);
    }
}

#[cfg(feature = "native-sqlite")]
#[test]
fn numeric_names_match_the_originating_sqlite_profile() {
    for profile in [
        ScriptProfile::RegExpModifiers64,
        ScriptProfile::ArraySearch65,
        ScriptProfile::NumericGlobals66,
    ] {
        let fixture = cold::Fixture::new();
        check_numeric_publication(
            &pigiron::sqlite::SqliteStore::open(&fixture.path()).unwrap(),
            profile,
        );
    }
}
