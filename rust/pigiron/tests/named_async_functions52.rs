//! Native guest qualification of ordinary named async closures and their saved self scope.
#![cfg(all(
    feature = "native-sqlite",
    feature = "checkpoint-transfer",
    not(target_arch = "wasm32")
))]
#![forbid(unsafe_code)]

use std::path::Path;

use pigiron::{
    heap::{encode_value, Value},
    program_wire::{
        compile_artifact_for_profile, install_for_profile, ProgramError, ScriptProfile,
    },
    sqlite::SqliteStore,
    store::{Change, NextHead, PointKey, Publication, Space, StoreErrorKind, StoreGroup},
    vm::{
        create_named_async_functions_compartment, create_typed_array_set_compartment, run_delivery,
        DeliveryProgress, Endowment, FuelAccounting,
    },
};

#[path = "support/cold.rs"]
#[allow(dead_code)]
mod cold;

const PROFILE: ScriptProfile = ScriptProfile::NamedAsyncFunctions52;
const PREDECESSOR: ScriptProfile = ScriptProfile::TypedArraySet51;
const ALLOWANCE: u64 = 1_000_000;
const TAG: u32 = 52;
const LINEAGE: &str = "named-async-functions";
const SELF_NAME: &str = "privateResumeSelf";

const PARK: &str = r#"
    let release, visits = 0, settlements = 0;
    const gate = new Promise(resolve => { release = resolve; });
    let formerAlias = async function privateResumeSelf(depth) {
        visits++;
        if (depth === 2) {
            const token = await gate;
            out(new Uint8Array([token, privateResumeSelf === original ? 1 : 0]));
        }
        if (depth === 0) return privateResumeSelf;
        return await privateResumeSelf(depth - 1);
    };
    const original = formerAlias;
    formerAlias(2).then(
        value => { settlements++; out(new Uint8Array([value === original ? 1 : 0, visits])); },
        () => { settlements++; out(new Uint8Array([99])); }
    );
    formerAlias = undefined;
    out(new Uint8Array([visits, settlements]));
"#;
const RESUME: &str = "release(23);";
const OBSERVE: &str = "release(99); out(new Uint8Array([visits, settlements]));";

const SEMANTICS: &str = r#"
    let hidden = 6;
    let alias = async function hidden(first, second) { return await hidden; };
    let holder = { inferred: async function explicit() {} };
    let name = Object.getOwnPropertyDescriptor(alias, 'name');
    out(new Uint8Array([
        alias.name === 'hidden' && alias.length === 2 && holder.inferred.name === 'explicit' ? 1 : 0,
        name.value === 'hidden' && !name.writable && !name.enumerable && name.configurable ? 1 : 0,
        Object.getOwnPropertyDescriptor(alias, 'prototype') === undefined && hidden === 6 && typeof explicit === 'undefined' ? 1 : 0
    ]));
    try { new alias(); out(new Uint8Array([0])); }
    catch (error) { out(new Uint8Array([error instanceof TypeError ? 2 : 0])); }
    const parameter = async function same(same) { return same; };
    const body = async function same() { let same = 4; return same; };
    const immutable = async function self() { self = 9; };
    async function observe() {
        const bound = await alias();
        const formal = await parameter(3);
        const local = await body();
        let rejected;
        try { await immutable(); } catch (error) { rejected = error instanceof TypeError; }
        out(new Uint8Array([bound === alias ? 1 : 0, formal, local, rejected ? 1 : 0]));
    }
    observe();
"#;

const LEGACY_EXPRESSIONS: &str = r#"
    let ordinary = function self(n) { return n === 0 ? self : self(n - 1); };
    let generator = async function* self() { yield self; };
    out(new Uint8Array([ordinary(2) === ordinary && ordinary.name === 'self' ? 1 : 0]));
    generator().next().then(step => {
        out(new Uint8Array([step.value === generator && generator.name === 'self' ? 2 : 0]));
    });
"#;

fn provision(group: &mut impl StoreGroup, profile: ScriptProfile, scripts: &[&str]) {
    let endowments = [Endowment {
        name: "out".into(),
        tag: TAG,
    }];
    if profile == PREDECESSOR {
        create_typed_array_set_compartment(group, 1, &endowments).unwrap();
    } else {
        create_named_async_functions_compartment(group, 1, &endowments).unwrap();
    }
    for source in scripts {
        let artifact = compile_artifact_for_profile(source, profile)
            .unwrap_or_else(|error| panic!("compile {source}: {error:?}"));
        install_for_profile(group, 1, &artifact, profile).unwrap();
    }
}

fn run(group: &mut impl StoreGroup, source: &str, budget: u64) -> FuelAccounting {
    let progress = run_delivery(group, 1, source, budget).unwrap();
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("run {source}: {progress:?}");
    };
    assert_eq!(fuel.initial, budget);
    assert_eq!(fuel.consumed + fuel.remaining, budget);
    fuel
}

fn publish(group: impl StoreGroup, revision: &str) {
    let format_version = group.checkpoint_format().to_owned();
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version,
                consumer: vec![],
            },
            &[],
        ),
        Publication::Committed(_)
    ));
}

fn assert_batch(store: &SqliteStore, revision: &str, expected: &[&[u8]]) {
    let head = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&head, revision).unwrap();
    let batch = batch.unwrap_or_default();
    assert_eq!(batch.len(), expected.len(), "{batch:?}");
    for (ordinal, (record, payload)) in batch.iter().zip(expected).enumerate() {
        assert_eq!(record.revision, revision);
        assert_eq!(record.ordinal, ordinal as u64);
        assert_eq!(record.tag, TAG);
        assert_eq!(&record.payload, payload);
    }
}

#[test]
fn lexical_self_is_private_immutable_and_shadowable() {
    let fixture = cold::Fixture::new();
    let store = SqliteStore::open(fixture.path()).unwrap();
    let mut group = store.begin(None).unwrap();
    provision(&mut group, PROFILE, &[SEMANTICS]);
    let fuel = run(&mut group, SEMANTICS, ALLOWANCE);
    assert_eq!(fuel.schedule, "pigiron-script-work-52");
    publish(group, "semantics");
    assert_batch(&store, "semantics", &[&[1, 1, 1], &[2], &[1, 3, 4, 1]]);
}

#[test]
fn predecessor_rejects_the_new_form_and_both_profiles_keep_other_named_forms() {
    assert!(matches!(
        compile_artifact_for_profile(PARK, PREDECESSOR),
        Err(ProgramError::Compile(
            pigiron::compiler::CompileError::Unsupported
        ))
    ));
    let mut costs = Vec::new();
    for profile in [PREDECESSOR, PROFILE] {
        let fixture = cold::Fixture::new();
        let store = SqliteStore::open(fixture.path()).unwrap();
        let mut group = store.begin(None).unwrap();
        provision(&mut group, profile, &[LEGACY_EXPRESSIONS]);
        costs.push(run(&mut group, LEGACY_EXPRESSIONS, ALLOWANCE).consumed);
        publish(group, "legacy");
        assert_batch(&store, "legacy", &[&[1], &[2]]);
    }
    assert_eq!(costs[0], costs[1]);
}

fn park(store: &SqliteStore) {
    let mut group = store.begin(None).unwrap();
    provision(&mut group, PROFILE, &[PARK, RESUME, OBSERVE]);
    run(&mut group, PARK, ALLOWANCE);
    publish(group, "parked");
    assert_eq!(store.snapshot().unwrap().unwrap().format_version, "52");
    assert_batch(store, "parked", &[&[1, 0]]);
}

fn resume(store: &SqliteStore, budget: u64) -> FuelAccounting {
    let mut group = store.begin(Some("parked")).unwrap();
    let fuel = run(&mut group, RESUME, budget);
    publish(group, "done");
    assert_batch(store, "parked", &[&[1, 0]]);
    assert_batch(store, "done", &[&[23, 1], &[1, 3]]);
    let mut group = store.begin(Some("done")).unwrap();
    run(&mut group, OBSERVE, ALLOWANCE);
    publish(group, "observed");
    assert_batch(store, "observed", &[&[3, 1]]);
    fuel
}

#[test]
fn pending_await_recurses_identically_after_reopen_and_typed_transfer() {
    let control = cold::Fixture::new();
    let warm = SqliteStore::open(control.path()).unwrap();
    let mut group = warm.begin(None).unwrap();
    provision(&mut group, PROFILE, &[PARK, RESUME, OBSERVE]);
    run(&mut group, PARK, ALLOWANCE);
    let warm_fuel = run(&mut group, RESUME, ALLOWANCE);
    run(&mut group, OBSERVE, ALLOWANCE);
    publish(group, "uninterrupted");
    assert_batch(
        &warm,
        "uninterrupted",
        &[&[1, 0], &[23, 1], &[1, 3], &[3, 1]],
    );

    let source = cold::Fixture::new();
    let source_path = source.path();
    {
        let store = SqliteStore::open(&source_path).unwrap();
        park(&store);
    }
    let reopened = SqliteStore::open(&source_path).unwrap();
    let before = reopened.snapshot().unwrap().unwrap();
    let transfer = reopened.export_transfer(LINEAGE).unwrap();

    let mut short = reopened.begin(Some("parked")).unwrap();
    assert!(matches!(
        run_delivery(&mut short, 1, RESUME, warm_fuel.consumed - 1).unwrap(),
        DeliveryProgress::FuelExhausted { .. }
    ));
    short.discard().unwrap();
    assert_eq!(reopened.snapshot().unwrap().unwrap(), before);
    assert_batch(&reopened, "done", &[]);
    assert_eq!(resume(&reopened, ALLOWANCE), warm_fuel);

    let destination = cold::Fixture::new();
    let imported = SqliteStore::open(destination.path()).unwrap();
    imported.import_transfer(&transfer, LINEAGE).unwrap();
    let exact = resume(&imported, warm_fuel.consumed);
    assert_eq!(exact.consumed, warm_fuel.consumed);
    assert_eq!(exact.schedule, warm_fuel.schedule);
    assert_eq!(exact.remaining, 0);
}

// Use the registry's point-key layout to find fixture records without sharing
// the continuation or binding codec under test.
fn execution_points(path: &Path) -> Vec<(Vec<u8>, Vec<u8>)> {
    let connection = rusqlite::Connection::open(path).unwrap();
    let mut query = connection
        .prepare("SELECT key, value FROM pigiron_record WHERE space = 3 ORDER BY key")
        .unwrap();
    query
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

fn publish_damage(store: &SqliteStore, key: &[u8], replacement: Vec<u8>) {
    let mut group = store.begin(Some("parked")).unwrap();
    group
        .stage_group(&[Change::Put(
            PointKey {
                space: Space::Execution,
                key: key.to_vec(),
            },
            replacement,
        )])
        .unwrap();
    publish(group, "corrupt");
}

fn replace_self_cell(store: &SqliteStore, path: &Path) {
    let points = execution_points(path);
    let candidates: Vec<_> = points
        .iter()
        .filter(|(key, _)| {
            key.strip_prefix(b"script-scope/")
                .and_then(|suffix| suffix.get(8..))
                == Some(SELF_NAME.as_bytes())
        })
        .collect();
    let [(key, _)] = candidates.as_slice() else {
        panic!("expected one private self-binding point, found {candidates:?}");
    };
    // Keep a properly encoded initialized, immutable cell.
    let mut replacement = vec![2];
    replacement.extend(encode_value(&Value::Undefined));
    publish_damage(store, key, replacement);
}

#[test]
fn pending_frame_requires_its_captured_scope_prefix_and_reverse_owner() {
    for prefix in [b"script-async-scope/".as_slice(), b"script-async-frame/"] {
        let fixture = cold::Fixture::new();
        let path = fixture.path();
        {
            let store = SqliteStore::open(&path).unwrap();
            park(&store);
            let points = execution_points(&path);
            let records: Vec<_> = points
                .iter()
                .filter(|(key, _)| key.starts_with(prefix))
                .collect();
            let (key, replacement) = if prefix == b"script-async-scope/" {
                let [(self_slot, _), (_, parameter_scope), ..] = records.as_slice() else {
                    panic!("expected captured self and parameter scope slots");
                };
                assert!(self_slot.ends_with(&0u32.to_be_bytes()));
                // Substitute a different valid scope identity without touching
                // the original captured scope or its self-binding cell.
                (self_slot, parameter_scope.clone())
            } else {
                let [(key, header)] = records.as_slice() else {
                    panic!("expected one pending async frame");
                };
                let mut header = header.clone();
                assert_eq!(header[80], 0); // Pending reaction.
                let owner_index = u64::from_be_bytes(header[81..89].try_into().unwrap());
                header[81..89].copy_from_slice(&(owner_index + 1).to_be_bytes());
                (key, header)
            };
            publish_damage(&store, key, replacement);
        }
        let reopened = SqliteStore::open(&path).unwrap();
        let before = reopened.snapshot().unwrap().unwrap();
        assert!(matches!(
            reopened.export_transfer(LINEAGE),
            Err(error) if error.kind == StoreErrorKind::Corrupt
        ));
        let mut group = reopened.begin(Some("corrupt")).unwrap();
        assert_eq!(
            run_delivery(&mut group, 1, RESUME, ALLOWANCE)
                .unwrap_err()
                .kind,
            StoreErrorKind::Corrupt
        );
        group.discard().unwrap();
        assert_eq!(reopened.snapshot().unwrap().unwrap(), before);
        assert_batch(&reopened, "done", &[]);
    }
}

#[test]
fn forged_initialized_self_cell_is_rejected_by_resume_and_typed_handoff() {
    let fixture = cold::Fixture::new();
    let path = fixture.path();
    {
        let store = SqliteStore::open(&path).unwrap();
        park(&store);
        replace_self_cell(&store, &path);
    }

    let store = SqliteStore::open(&path).unwrap();
    let before = store.snapshot().unwrap().unwrap();
    assert!(matches!(
        store.export_transfer(LINEAGE),
        Err(error) if error.kind == StoreErrorKind::Corrupt
    ));
    let reaches_self_proof = |budget| {
        let mut group = store.begin(Some("corrupt")).unwrap();
        let result = match run_delivery(&mut group, 1, RESUME, budget) {
            Ok(DeliveryProgress::FuelExhausted { .. }) => false,
            Err(error) => {
                assert_eq!(error.kind, StoreErrorKind::Corrupt);
                assert_eq!(error.diagnostic, "invalid closure self cell");
                true
            }
            unexpected => panic!("forged self cell: {unexpected:?}"),
        };
        group.discard().unwrap();
        result
    };
    assert!(reaches_self_proof(ALLOWANCE));
    let (mut short, mut reaches) = (0, ALLOWANCE);
    while reaches - short > 1 {
        let budget = short + (reaches - short) / 2;
        if reaches_self_proof(budget) {
            reaches = budget;
        } else {
            short = budget;
        }
    }
    assert_eq!(store.snapshot().unwrap().unwrap(), before);
    assert_batch(&store, "done", &[]);

    // The damaged cell identifies the fuel boundary in frame restoration,
    // before the body can settle or emit. Retry a valid reopened frame there.
    let valid = cold::Fixture::new();
    park(&SqliteStore::open(valid.path()).unwrap());
    let reopened = SqliteStore::open(valid.path()).unwrap();
    let before = reopened.snapshot().unwrap().unwrap();
    let mut group = reopened.begin(Some("parked")).unwrap();
    assert!(matches!(
        run_delivery(&mut group, 1, RESUME, short).unwrap(),
        DeliveryProgress::FuelExhausted { .. }
    ));
    group.discard().unwrap();
    assert_eq!(reopened.snapshot().unwrap().unwrap(), before);
    assert_batch(&reopened, "done", &[]);
    resume(&reopened, ALLOWANCE);
}
