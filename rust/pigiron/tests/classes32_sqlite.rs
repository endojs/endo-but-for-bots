#![forbid(unsafe_code)]
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use std::{env, path::Path, process::Command};

use pigiron::{
    heap::{Heap, Value},
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{
        Head, NextHead, Publication, Space, StoreErrorKind, StoreGroup,
        BASE_CLASSES_CONSUMER_MESSAGE_DELIVERY_FORMAT,
    },
    vm::{
        admit_guest_compartment, compartment_global, create_base_classes_compartment,
        initialize_consumer_for_profile, open_consumer, run_delivery, DeliveryProgress, Endowment,
        Lineage,
    },
};

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const PROFILE: ScriptProfile = ScriptProfile::BaseClasses;
const FORMAT: &str = BASE_CLASSES_CONSUMER_MESSAGE_DELIVERY_FORMAT;
const SCHEDULE: &str = "pigiron-script-work-32";
const LIMIT: u64 = 1_000_000;
const LINEAGE: [u8; 32] = [32; 32];
const OUT: u32 = 32;

const CONSTRUCTOR: &[u8] = b"script-class-constructor/";
const BUILDER: &[u8] = b"script-class-builder/";
const OWNER: &[u8] = b"script-class-builder-owner/";

const SETUP: &str = "
    var trace = '', peekAsync, peekOuter, peekInner, settle, rejectGate, generator;
    var asyncClass, outerClass, innerClass, failure;
    function check(ok) { if (!ok) throw 101; }
    function emit(byte) { out(new Uint8Array([byte])); }
    function referenceError(get) {
        try { get(); } catch (error) { return error instanceof ReferenceError; }
        return false;
    }
    var home = new Compartment({check}), peer = new Compartment({check, emit});
    var denied = new Compartment();
    home.globalThis.marker = 16;
    peer.globalThis.marker = 99;
";

const HOME: &str = "
    var defaults = 0;
    class C {
        constructor(value = ++defaults) { this.value = value; return 1; }
        read() { return [this.value, marker, super.marker]; }
        static read() { return [this, marker, super.marker]; }
        static get calls() { return defaults; }
    }
    class Default {}
    class Replacement { constructor() { return {replacement: true}; } }
    var key = Symbol('shared');
    var holder = {[key]: (class {})};
    ({ C, Default, Replacement, key, holder, inferred: holder[key],
       method: C.prototype.read, staticMethod: C.read });
";

const PEER: &str = "
    const { C, Default, Replacement, key, holder, inferred, method, staticMethod } = shared;
    const bound = C.bind(null, 7);
    let classCallErrors = 0;
    for (const invoke of [C, bound, Default]) {
        try { invoke(); } catch (error) {
            if (error instanceof TypeError) classCallErrors += 1;
        }
    }
    check(classCallErrors === 3 && C.calls === 0);
    const p = Object.getOwnPropertyDescriptor(C, 'prototype');
    check(!p.writable && !p.enumerable && !p.configurable);
    check(p.value.constructor === C && Default.length === 0 && C.length === 0);
    check(new Default() instanceof Default && new Replacement().replacement);
    const value = new bound();
    check(value instanceof C && value.value === 7 && C.calls === 0);
    check(new C().value === 1 && C.calls === 1);
    check(holder[key] === inferred && inferred.name === '[shared]');
    const proto = C.prototype;
    delete proto.read;
    delete C.read;
    Object.setPrototypeOf(proto, {marker: 17});
    Object.setPrototypeOf(C, {marker: 18});
    const result = method.call({value: 31});
    check(result[0] === 31 && result[1] === 16 && result[2] === 17);
    const staticResult = staticMethod.call(value);
    check(staticResult[0] === value && staticResult[1] === 16 && staticResult[2] === 18);
    emit(30);
";

fn expose() -> String {
    format!("peer.globalThis.shared = home.evaluate({HOME:?}); emit(20);")
}

fn realm_check() -> String {
    format!(
        "peer.evaluate({PEER:?});
        let errors = 0;
        try {{ denied.evaluate({HOME:?}); }} catch (e) {{ if (e instanceof SyntaxError) errors++; }}
        try {{ peer.evaluate({HOME:?}); }} catch (e) {{ if (e instanceof SyntaxError) errors++; }}
        check(errors === 2);
        emit(31);"
    )
}

const SUSPEND: &str = "
    const gate = new Promise((resolve, reject) => { settle = resolve; rejectGate = reject; });
    (async () => {
        try {
            class Pending {
                [(trace += 'a')]() {}
                [(peekAsync = () => Pending, await gate)]() {}
                [(trace += 'z')]() {}
            }
            asyncClass = Pending;
            check(peekAsync() === Pending && new Pending().a !== undefined);
            emit(40);
        } catch (error) {
            failure = error;
            check(referenceError(peekAsync));
            emit(43);
        }
    })();
    function* generate() {
        try {
            const held = {['class']: class Outer {
                [(trace += 'o')]() {}
                [(peekOuter = () => Outer, (class Inner {
                    [(trace += 'i')]() {}
                    [(peekInner = () => Inner, yield 13)]() {}
                    [yield* [14]]() {}
                }).name)]() {}
                [(trace += 'n')]() {}
            }};
            return held.class;
        } finally {
            emit(52);
        }
    }
    generator = generate();
    const paused = generator.next();
    check(!paused.done && paused.value === 13 && trace === 'aoi');
    check(referenceError(peekAsync) && referenceError(peekOuter) && referenceError(peekInner));
    emit(35);
";

const ADVANCE: &str = "
    const key = Symbol('resumed');
    settle(key);
    const next = generator.next('inside');
    check(!next.done && next.value === 14);
    check(referenceError(peekOuter) && referenceError(peekInner));
    globalThis.resolutionKey = key;
    emit(41);
";

const COMPLETE: &str = "
    const done = generator.next('ignored');
    outerClass = done.value;
    innerClass = peekInner();
    check(done.done && outerClass === peekOuter());
    check(outerClass.name === 'Outer' && innerClass.name === 'Inner');
    check(typeof outerClass.prototype.Inner === 'function');
    check(typeof innerClass.prototype.inside === 'function');
    check(typeof innerClass.prototype.undefined === 'function');
    const resumedKey = globalThis.resolutionKey;
    check(asyncClass === peekAsync() && asyncClass.prototype[resumedKey].name === '[resumed]');
    check(trace === 'aoizn');
    emit(45);
";

const REJECT: &str = "
    rejectGate('rejected');
    const done = generator.return(15);
    check(done.done && done.value === 15);
    check(referenceError(peekOuter) && referenceError(peekInner));
    emit(50);
";

const CONVERSION_THROW: &str = "
    settle({[Symbol.toPrimitive](hint) {
        check(hint === 'string');
        emit(55);
        throw 'converted';
    }});
    let caught = false;
    try { generator.throw(16); } catch (error) { caught = error === 16; }
    check(caught && referenceError(peekOuter) && referenceError(peekInner));
    emit(50);
";

const CHECK_ABANDONED: &str = "
    check(failure === 'rejected' || failure === 'converted');
    check(asyncClass === undefined && trace === 'aoi');
    check(referenceError(peekAsync) && referenceError(peekOuter) && referenceError(peekInner));
    emit(51);
";

#[derive(Clone, Copy, Debug)]
enum Step {
    Expose,
    RealmCheck,
    Suspend,
    Advance,
    Complete,
    Reject,
    ConversionThrow,
    CheckAbandoned,
}

impl Step {
    const ALL: [Self; 8] = [
        Self::Expose,
        Self::RealmCheck,
        Self::Suspend,
        Self::Advance,
        Self::Complete,
        Self::Reject,
        Self::ConversionThrow,
        Self::CheckAbandoned,
    ];

    fn source(self) -> String {
        match self {
            Self::Expose => expose(),
            Self::RealmCheck => realm_check(),
            Self::Suspend => SUSPEND.into(),
            Self::Advance => ADVANCE.into(),
            Self::Complete => COMPLETE.into(),
            Self::Reject => REJECT.into(),
            Self::ConversionThrow => CONVERSION_THROW.into(),
            Self::CheckAbandoned => CHECK_ABANDONED.into(),
        }
    }

    fn outputs(self) -> &'static [u8] {
        match self {
            Self::Expose => &[20],
            Self::RealmCheck => &[30, 31],
            Self::Suspend => &[35],
            Self::Advance => &[41, 40],
            Self::Complete => &[52, 45],
            Self::Reject => &[52, 50, 43],
            Self::ConversionThrow => &[52, 50, 55, 43],
            Self::CheckAbandoned => &[51],
        }
    }

    fn revision(self) -> String {
        format!("{self:?}")
    }
}

fn head(store: &SqliteStore) -> Head {
    store.snapshot().unwrap().unwrap()
}

fn next(revision: &str) -> NextHead {
    NextHead {
        revision: revision.into(),
        format_version: FORMAT.into(),
        consumer: Vec::new(),
    }
}

fn publish(group: impl StoreGroup, revision: &str) {
    let result = group.commit(next(revision), &[]);
    assert!(matches!(result, Publication::Committed(_)), "{result:?}");
}

fn setup(store: &SqliteStore) {
    let mut group = store.begin(None).unwrap();
    initialize_consumer_for_profile(&mut group, Lineage::new(LINEAGE), PROFILE).unwrap();
    create_base_classes_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "out".into(),
            tag: OUT,
        }],
    )
    .unwrap();
    for source in std::iter::once(SETUP.to_owned()).chain(Step::ALL.map(Step::source)) {
        let artifact = compile_artifact_for_profile(&source, PROFILE)
            .unwrap_or_else(|error| panic!("compile {source}: {error:?}"));
        install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    }
    assert!(matches!(
        run_delivery(&mut group, 1, SETUP, LIMIT).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    for (target, source) in [("home", HOME), ("peer", PEER)] {
        let artifact = compile_artifact_for_profile(source, PROFILE)
            .unwrap_or_else(|error| panic!("compile {source}: {error:?}"));
        admit_guest_compartment(&mut group, 1, target, &artifact).unwrap();
    }
    publish(group, "setup");
}

fn open(store: &SqliteStore) -> impl StoreGroup + '_ {
    open_consumer(store, &head(store), Lineage::new(LINEAGE)).unwrap()
}

fn batch(store: &SqliteStore, step: Step) {
    let revision = step.revision();
    let batch = store
        .batch(&head(store), &revision)
        .unwrap()
        .unwrap_or_else(|| panic!("{step:?} published no outputs"));
    let observed: Vec<_> = batch
        .iter()
        .map(|record| {
            assert_eq!(record.revision, revision);
            assert_eq!(record.tag, OUT);
            assert_eq!(record.payload.len(), 1);
            record.payload[0]
        })
        .collect();
    assert_eq!(observed, step.outputs(), "{step:?}");
}

fn run(store: &SqliteStore, step: Step, fuel: Option<u64>) -> u64 {
    let mut group = open(store);
    let DeliveryProgress::Quiescent { fuel: consumed } =
        run_delivery(&mut group, 1, &step.source(), fuel.unwrap_or(LIMIT)).unwrap()
    else {
        panic!("{step:?} failed at {fuel:?}");
    };
    assert_eq!(consumed.schedule, SCHEDULE);
    assert_eq!(consumed.consumed, fuel.unwrap_or(consumed.consumed));
    publish(group, &step.revision());
    batch(store, step);
    consumed.consumed
}

#[test]
#[ignore = "runtime entry in a fresh SQLite process"]
fn classes_sqlite_child() {
    let path = env::var_os("PIGIRON_CLASSES32_SQLITE").unwrap();
    let action = env::var("PIGIRON_CLASSES32_ACTION").unwrap();
    let step = env::var("PIGIRON_CLASSES32_STEP").unwrap();
    let step = Step::ALL
        .into_iter()
        .find(|candidate| candidate.revision() == step)
        .unwrap();
    let fuel: u64 = env::var("PIGIRON_CLASSES32_FUEL").unwrap().parse().unwrap();
    let store = SqliteStore::open(path).unwrap();
    match action.as_str() {
        "commit" => {
            run(&store, step, Some(fuel));
        }
        "short" => {
            let mut group = open(&store);
            assert!(matches!(
                run_delivery(&mut group, 1, &step.source(), fuel - 1).unwrap(),
                DeliveryProgress::FuelExhausted { fuel: charge }
                    if charge.schedule == SCHEDULE && charge.consumed < fuel
            ));
            group.discard().unwrap();
        }
        "corrupt" => {
            let mut group = open(&store);
            let error = run_delivery(&mut group, 1, &step.source(), fuel).unwrap_err();
            assert_eq!(error.kind, StoreErrorKind::Corrupt, "{error}");
        }
        "failed" => {
            let mut group = open(&store);
            let error = match run_delivery(&mut group, 1, &step.source(), fuel) {
                Err(error) => error,
                Ok(DeliveryProgress::Quiescent { .. }) => {
                    match group.commit(next(&step.revision()), &[]) {
                        Publication::Failed(error) => error,
                        result => panic!("{result:?}"),
                    }
                }
                Ok(progress) => panic!("{progress:?}"),
            };
            assert!(
                error.to_string().contains("injected class point failure"),
                "{error}"
            );
        }
        other => panic!("{other}"),
    }
}

fn child(path: &Path, action: &str, step: Step, fuel: u64) {
    let child = Command::new(env::current_exe().unwrap())
        .args([
            "--exact",
            "classes_sqlite_child",
            "--ignored",
            "--nocapture",
        ])
        .env("PIGIRON_CLASSES32_SQLITE", path)
        .env("PIGIRON_CLASSES32_ACTION", action)
        .env("PIGIRON_CLASSES32_STEP", step.revision())
        .env("PIGIRON_CLASSES32_FUEL", fuel.to_string())
        .output()
        .unwrap();
    assert!(
        child.status.success(),
        "{action} {step:?}:\n{}\n{}",
        String::from_utf8_lossy(&child.stdout),
        String::from_utf8_lossy(&child.stderr)
    );
}

type Point = (u8, Vec<u8>, Vec<u8>);

fn points(path: &Path) -> Vec<Point> {
    let db = rusqlite::Connection::open(path).unwrap();
    let mut query = db
        .prepare(
            "SELECT space, key, value FROM pigiron_record
         UNION ALL SELECT 1, key, value FROM pigiron_collection
         UNION ALL SELECT 5, key, value FROM pigiron_set_mask_pack ORDER BY 1, 2",
        )
        .unwrap();
    query
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn execution_point<'a>(points: &'a [Point], prefix: &[u8], suffix: &[u8]) -> &'a [u8] {
    let key = [prefix, suffix].concat();
    let (_, _, value) = points
        .iter()
        .find(|(space, name, _)| *space == Space::Execution as u8 && *name == key)
        .unwrap_or_else(|| panic!("missing execution point {key:?}"));
    value
}

#[derive(Debug)]
struct SavedClass {
    id: [u8; 8],
    formation: Vec<u8>,
    kind: u8,
    slot: u32,
    progress: u32,
}

fn classes(path: &Path) -> Vec<SavedClass> {
    let all = points(path);
    all.iter()
        .filter_map(|(space, key, value)| {
            let suffix = key.strip_prefix(BUILDER)?;
            assert_eq!(*space, Space::Execution as u8);
            assert_eq!(suffix.len(), 13);
            assert_eq!(value.len(), 16);
            let id: [u8; 8] = value[..8].try_into().unwrap();
            let class = execution_point(&all, CONSTRUCTOR, &id);
            assert_eq!(class.len(), 25);
            assert_eq!(class[24], 1);
            assert_eq!(&class[4..8], &value[8..12]);
            assert_eq!(execution_point(&all, OWNER, &id), suffix);
            Some(SavedClass {
                id,
                formation: class[..24].to_vec(),
                kind: suffix[0],
                slot: u32::from_be_bytes(suffix[9..13].try_into().unwrap()),
                progress: u32::from_be_bytes(value[12..16].try_into().unwrap()),
            })
        })
        .collect()
}

fn assert_closed(path: &Path, saved: &[SavedClass], lifecycle: u8) {
    let all = points(path);
    assert!(all
        .iter()
        .all(|(_, key, _)| !key.starts_with(BUILDER) && !key.starts_with(OWNER)));
    for class in saved {
        let companion = execution_point(&all, CONSTRUCTOR, &class.id);
        assert_eq!(companion[..24], class.formation);
        assert_eq!(companion[24], lifecycle);
    }
}

fn global_class(store: &SqliteStore, name: &str) -> [u8; 8] {
    let mut group = open(store);
    let global = compartment_global(&mut group, 1).unwrap().unwrap();
    let Value::Object(id) = Heap::new(&mut group)
        .get_property(global, &name.encode_utf16().collect::<Vec<_>>())
        .unwrap()
    else {
        panic!("missing global class {name}");
    };
    id.to_bytes()
}

fn assert_same(warm: &SqliteStore, warm_path: &Path, cold: &SqliteStore, cold_path: &Path) {
    assert_eq!(head(cold), head(warm));
    assert_eq!(points(cold_path), points(warm_path));
}

fn measured_pair(
    warm: &SqliteStore,
    warm_path: &Path,
    cold: &SqliteStore,
    cold_path: &Path,
    step: Step,
    injected: Option<(&str, &[u8])>,
) {
    let exact = run(warm, step, None);
    let before = head(cold);
    let original = points(cold_path);
    let unchanged = || {
        assert_eq!(head(cold), before);
        assert_eq!(points(cold_path), original);
        assert!(cold.batch(&before, &step.revision()).unwrap().is_none());
    };
    child(cold_path, "short", step, exact);
    unchanged();
    if let Some((operation, prefix)) = injected {
        let db = rusqlite::Connection::open(cold_path).unwrap();
        let row = if operation == "DELETE" { "OLD" } else { "NEW" };
        let hex: String = prefix.iter().map(|byte| format!("{byte:02x}")).collect();
        db.execute_batch(&format!(
            "CREATE TRIGGER reject_class_point BEFORE {operation} ON pigiron_record
             WHEN {row}.space = {} AND substr({row}.key, 1, {}) = X'{hex}'
             BEGIN SELECT RAISE(ABORT, 'injected class point failure'); END",
            Space::Execution as u8,
            prefix.len(),
        ))
        .unwrap();
        child(cold_path, "failed", step, exact);
        unchanged();
        db.execute_batch("DROP TRIGGER reject_class_point").unwrap();
    }
    child(cold_path, "commit", step, exact);
    assert_same(warm, warm_path, cold, cold_path);
}

#[test]
fn cold_resume_preserves_class_identity_progress_home_and_exact_work() {
    let warm_fixture = cold::Fixture::new();
    let warm_path = warm_fixture.path();
    let warm = SqliteStore::open(&warm_path).unwrap();
    let cold_fixture = cold::Fixture::new();
    let cold_path = cold_fixture.path();
    let cold = SqliteStore::open(&cold_path).unwrap();
    setup(&warm);
    setup(&cold);
    measured_pair(
        &warm,
        &warm_path,
        &cold,
        &cold_path,
        Step::Expose,
        Some(("INSERT", CONSTRUCTOR)),
    );
    measured_pair(&warm, &warm_path, &cold, &cold_path, Step::RealmCheck, None);
    measured_pair(
        &warm,
        &warm_path,
        &cold,
        &cold_path,
        Step::Suspend,
        Some(("INSERT", OWNER)),
    );
    let saved = classes(&cold_path);
    assert_eq!(
        saved
            .iter()
            .map(|class| (class.kind, class.slot, class.progress))
            .collect::<Vec<_>>(),
        [(0, 0, 1), (1, 0, 1), (1, 1, 1)]
    );
    measured_pair(
        &warm,
        &warm_path,
        &cold,
        &cold_path,
        Step::Advance,
        Some(("DELETE", OWNER)),
    );
    let continued = classes(&cold_path);
    assert_eq!(
        continued
            .iter()
            .map(|class| (class.id, class.slot, class.progress))
            .collect::<Vec<_>>(),
        [(saved[1].id, 0, 1), (saved[2].id, 1, 2)]
    );
    measured_pair(&warm, &warm_path, &cold, &cold_path, Step::Complete, None);
    assert_closed(&cold_path, &saved, 2);
    for (class, name) in saved.iter().zip(["asyncClass", "outerClass", "innerClass"]) {
        assert_eq!(global_class(&cold, name), class.id);
    }
}

#[test]
fn rejection_and_injected_generator_completions_abandon_both_builders() {
    for step in [Step::Reject, Step::ConversionThrow] {
        let warm_fixture = cold::Fixture::new();
        let warm_path = warm_fixture.path();
        let warm = SqliteStore::open(&warm_path).unwrap();
        let cold_fixture = cold::Fixture::new();
        let cold_path = cold_fixture.path();
        let cold = SqliteStore::open(&cold_path).unwrap();
        setup(&warm);
        setup(&cold);
        let exact = run(&warm, Step::Suspend, None);
        child(&cold_path, "commit", Step::Suspend, exact);
        let saved = classes(&cold_path);
        assert_eq!(saved.len(), 3);
        measured_pair(
            &warm,
            &warm_path,
            &cold,
            &cold_path,
            step,
            Some(("UPDATE", CONSTRUCTOR)),
        );
        assert_closed(&cold_path, &saved, 3);
        measured_pair(
            &warm,
            &warm_path,
            &cold,
            &cold_path,
            Step::CheckAbandoned,
            None,
        );
    }
}

#[test]
fn cold_restore_rejects_missing_builder_authority_before_publication() {
    let fixture = cold::Fixture::new();
    let path = fixture.path();
    let store = SqliteStore::open(&path).unwrap();
    setup(&store);
    run(&store, Step::Suspend, None);
    let saved = classes(&path);
    let before = head(&store);
    let original = points(&path);
    let db = rusqlite::Connection::open(&path).unwrap();
    let generator_owner = [OWNER, &saved[1].id].concat();
    let encoded_owner = execution_point(&original, OWNER, &saved[1].id);
    db.execute(
        "DELETE FROM pigiron_record WHERE space = ?1 AND key = ?2",
        rusqlite::params![Space::Execution as u8, generator_owner],
    )
    .unwrap();
    let corrupt = points(&path);
    child(&path, "corrupt", Step::Advance, LIMIT);
    assert_eq!(head(&store), before);
    assert_eq!(points(&path), corrupt);
    assert!(store
        .batch(&before, &Step::Advance.revision())
        .unwrap()
        .is_none());
    db.execute(
        "INSERT INTO pigiron_record VALUES (?1, ?2, ?3)",
        rusqlite::params![Space::Execution as u8, generator_owner, encoded_owner],
    )
    .unwrap();
    assert_eq!(points(&path), original);
    run(&store, Step::Advance, None);
    run(&store, Step::Complete, None);
    assert_closed(&path, &saved, 2);
}

#[cfg(feature = "browser-cli")]
#[test]
fn suspended_and_abandoned_classes_transfer_between_fresh_sqlite_stores() {
    let lineage = "20".repeat(32);
    for abandoned in [false, true] {
        let fixture = cold::Fixture::new();
        let path = fixture.path();
        let store = SqliteStore::open(&path).unwrap();
        setup(&store);
        run(&store, Step::Expose, None);
        run(&store, Step::Suspend, None);
        let saved = classes(&path);
        if abandoned {
            run(&store, Step::ConversionThrow, None);
        }
        let image = store.export_transfer(&lineage).unwrap();
        let target_fixture = cold::Fixture::new();
        let target_path = target_fixture.path();
        let target = SqliteStore::open(&target_path).unwrap();
        target.import_transfer(&image, &lineage).unwrap();
        assert_eq!(
            target.export_transfer(&lineage).unwrap().to_json(),
            image.to_json()
        );
        assert_same(&store, &path, &target, &target_path);
        let steps: &[Step] = if abandoned {
            &[Step::CheckAbandoned]
        } else {
            &[Step::Advance, Step::Complete]
        };
        for &step in steps {
            let exact = run(&store, step, None);
            child(&target_path, "commit", step, exact);
            assert_same(&store, &path, &target, &target_path);
        }
        assert_closed(&target_path, &saved, if abandoned { 3 } else { 2 });
    }
}
