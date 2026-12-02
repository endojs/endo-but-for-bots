//! Durable native acceptance for the v7 Math namespace and native aliases.
#![forbid(unsafe_code)]
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{
        Change, MemoryStore, NextHead, Output, PointKey, Publication, Store, StoreError,
        StoreErrorKind, StoreGroup,
    },
    vm::{
        create_exact_math_compartment, create_object_methods_compartment, run_delivery,
        DeliveryProgress, Endowment, FuelAccounting,
    },
};
use rusqlite::{params, Connection, OpenFlags};

const PROFILE: ScriptProfile = ScriptProfile::ExactMath;
const PREDECESSOR: ScriptProfile = ScriptProfile::ObjectMethods;
const BUDGET: u64 = 500_000;
#[cfg(feature = "browser-cli")]
const LINEAGE: &str = "math-checkpoint";

const SETUP: &str = "
    let journal = 0;
    const aliases = {namespace: Math, half: Math.f16round, maximum: Math.max};
    const invoke = (function (namespace, half, maximum) {
        return function (left, right) {
            return [namespace, half, maximum, maximum(left, right), half(1 + 1/2048 + 1/33554432)];
        };
    })(aliases.namespace, aliases.half, aliases.maximum);
    const wrapper = aliases.maximum.bind(aliases.namespace, -0);
    const bits = {
        negativeZero: aliases.half(-1/33554432),
        roundedHalf: aliases.half(1 + 1/2048 + 1/33554432),
        notANumber: aliases.maximum(NaN)
    };
    const unrelated = {};
    function grow(size) {
        for (let i = 0; i < size; i++) {
            unrelated[i] = {index: i, data: 'unrelated payload'};
        }
    }
";
const SMALL: &str = "grow(0);";
const LARGE: &str = "grow(1600);";
const RUN: &str = "
    const m = invoke(
        {valueOf() { journal++; emit(new Uint8Array([journal, 11])); return NaN; }},
        {[Symbol.toPrimitive](hint) {
            journal++;
            emit(new Uint8Array([journal, hint === 'number' ? 12 : 99]));
            return Infinity;
        }}
    );
    const global = Object.getOwnPropertyDescriptor(globalThis, 'Math');
    const max = Object.getOwnPropertyDescriptor(Math, 'max');
    const length = Object.getOwnPropertyDescriptor(Math.max, 'length');
    const halfName = Object.getOwnPropertyDescriptor(Math.f16round, 'name');
    const tag = Object.getOwnPropertyDescriptor(Math, Symbol.toStringTag);
    function frozen(d) { return !d.writable && !d.enumerable && !d.configurable; }
    emit(new Uint8Array([
        aliases.namespace === Math && m[0] === Math,
        aliases.half === Math.f16round && m[1] === Math.f16round,
        aliases.maximum === Math.max && m[2] === Math.max,
        m[3] !== m[3] && bits.notANumber !== bits.notANumber && m[4] === 1 + 1/1024,
        1 / bits.negativeZero === -Infinity && bits.roundedHalf === m[4],
        1 / wrapper() === -Infinity && 1 / wrapper(0) === Infinity && wrapper(7) === 7,
        global.value === Math && frozen(global) && !Object.isExtensible(Math),
        Object.getPrototypeOf(Math) === Object.prototype &&
            Object.getPrototypeOf(Math.max) === Object.getPrototypeOf(Object.getPrototypeOf) &&
            !Object.isExtensible(Math.max),
        max.value === Math.max && frozen(max) &&
            length.value === 2 && frozen(length) &&
            halfName.value === 'f16round' && frozen(halfName),
        tag.value === 'Math' && frozen(tag),
        journal === 2
    ]));
";

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "pigiron-math-{}-{}",
                std::process::id(),
                COUNTER.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => panic!("fixture: {error}"),
            }
        }
    }
    fn path(&self) -> PathBuf {
        self.0.join("math.sqlite")
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn commit(group: impl StoreGroup, revision: &str) {
    let format_version = group.checkpoint_format().into();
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

fn install(group: &mut impl StoreGroup, profile: ScriptProfile, sources: &[&str]) {
    for source in sources {
        let artifact = compile_artifact_for_profile(source, profile)
            .unwrap_or_else(|error| panic!("{error:?}: {source}"));
        install_for_profile(group, 1, &artifact, profile).unwrap();
    }
}

fn deliver(group: &mut impl StoreGroup, source: &str, budget: u64) -> FuelAccounting {
    let progress = run_delivery(group, 1, source, budget).unwrap();
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("{progress:?}");
    };
    fuel
}

fn provision(store: &impl Store, grow: &str) {
    let mut group = store.begin(None).unwrap();
    create_exact_math_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: 17,
        }],
    )
    .unwrap();
    install(&mut group, PROFILE, &[SETUP, SMALL, LARGE, RUN]);
    deliver(&mut group, SETUP, BUDGET);
    deliver(&mut group, grow, BUDGET);
    commit(group, "prepared");
}

fn outputs(store: &impl Store, expected: &[Vec<u8>]) {
    let head = store.snapshot().unwrap().unwrap();
    let outputs = store.batch(&head, "done").unwrap().unwrap();
    let actual: Vec<_> = outputs
        .iter()
        .map(|output| {
            assert_eq!(output.tag, 17);
            output.payload.clone()
        })
        .collect();
    assert_eq!(actual, expected);
}

fn expected() -> Vec<Vec<u8>> {
    vec![vec![1, 11], vec![2, 12], vec![1; 11]]
}

fn object_metadata(path: &Path) -> Vec<(Vec<u8>, Vec<u8>)> {
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let mut query = db.prepare("SELECT key,value FROM pigiron_record WHERE space=1 AND length(key)=9 AND substr(key,1,1)=X'01' ORDER BY key").unwrap();
    query
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

#[test]
fn namespace_and_methods_have_no_heap_allocations_at_bootstrap() {
    let old_fixture = Fixture::new();
    let new_fixture = Fixture::new();
    for (path, profile) in [
        (old_fixture.path(), PREDECESSOR),
        (new_fixture.path(), PROFILE),
    ] {
        let store = SqliteStore::open(path).unwrap();
        let mut group = store.begin(None).unwrap();
        if profile == PROFILE {
            create_exact_math_compartment(&mut group, 1, &[]).unwrap();
        } else {
            create_object_methods_compartment(&mut group, 1, &[]).unwrap();
        }
        commit(group, "fresh");
    }
    let old = object_metadata(&old_fixture.path());
    assert!(!old.is_empty());
    assert_eq!(old, object_metadata(&new_fixture.path()));
}

struct ObserveOutputs<G> {
    inner: G,
    staged: Vec<Vec<u8>>,
}

impl<G: StoreGroup> StoreGroup for ObserveOutputs<G> {
    fn checkpoint_format(&self) -> &str {
        self.inner.checkpoint_format()
    }

    fn fail_group(&mut self) {
        self.inner.fail_group();
    }

    fn stage_group(&mut self, changes: &[Change]) -> Result<(), StoreError> {
        self.inner.stage_group(changes)
    }

    fn begin_delivery(&mut self) -> Result<(), StoreError> {
        self.inner.begin_delivery()
    }

    fn stage(&mut self, changes: &[Change], outputs: &[Output]) -> Result<(), StoreError> {
        self.inner.stage(changes, outputs)?;
        self.staged
            .extend(outputs.iter().map(|record| record.payload.clone()));
        Ok(())
    }

    fn read(&mut self, keys: &[PointKey]) -> Result<Vec<Option<Vec<u8>>>, StoreError> {
        self.inner.read(keys)
    }

    fn read_bounded(
        &mut self,
        key: &PointKey,
        max_bytes: usize,
    ) -> Result<Option<Vec<u8>>, StoreError> {
        self.inner.read_bounded(key, max_bytes)
    }

    fn finish_delivery(&mut self) -> Result<(), StoreError> {
        self.inner.finish_delivery()
    }

    fn discard_delivery(&mut self) -> Result<(), StoreError> {
        self.inner.discard_delivery()
    }

    fn discard(self) -> Result<(), StoreError> {
        self.inner.discard()
    }

    fn commit(self, next: NextHead, retire: &[String]) -> Publication {
        self.inner.commit(next, retire)
    }
}

#[test]
fn cold_math_aliases_and_bound_dispatch_preserve_bits_fuel_and_rollback() {
    let warm = MemoryStore::new();
    provision(&warm, SMALL);
    let mut group = warm.begin(Some("prepared")).unwrap();
    let control = deliver(&mut group, RUN, BUDGET);
    assert_eq!(control.schedule, "pigiron-script-work-17");
    commit(group, "done");
    outputs(&warm, &expected());

    let mut observations = vec![];
    let mut object_counts = vec![];
    for grow in [SMALL, LARGE] {
        let fixture = Fixture::new();
        let path = fixture.path();
        provision(&SqliteStore::open(&path).unwrap(), grow);
        object_counts.push(object_metadata(&path).len());

        if grow == LARGE {
            let cold = SqliteStore::open(&path).unwrap();
            let before = cold.snapshot().unwrap().unwrap();
            let mut group = ObserveOutputs {
                inner: cold.begin(Some("prepared")).unwrap(),
                staged: vec![],
            };
            assert!(matches!(
                run_delivery(&mut group, 1, RUN, control.consumed - 1).unwrap(),
                DeliveryProgress::FuelExhausted { fuel } if fuel.remaining == 0
            ));
            assert_eq!(group.staged, expected());
            group.discard().unwrap();
            assert_eq!(cold.snapshot().unwrap().unwrap(), before);
            assert!(cold.batch(&before, "done").unwrap().is_none());
        }
        let cold = SqliteStore::open(&path).unwrap();
        let before = cold.work();
        let mut group = cold.begin(Some("prepared")).unwrap();
        let exact = deliver(&mut group, RUN, control.consumed);
        assert_eq!(exact.consumed, control.consumed);
        assert_eq!(exact.remaining, 0);
        assert_eq!(exact.schedule, control.schedule);
        let after = cold.work();
        observations.push((
            after.read_records - before.read_records,
            after.read_bytes - before.read_bytes,
            exact.consumed,
        ));
        commit(group, "done");
        outputs(&cold, &expected());
    }
    assert!(object_counts[1] >= object_counts[0] + 1600);
    assert!(observations[0].0 > 0 && observations[0].1 > 0);
    assert_eq!(observations[0], observations[1]);
}

const LEGACY_SETUP: &str = "
    const legacy = {answer: 42};
    const absent = typeof Math === 'undefined';
    globalThis.Math = legacy;
    const predecessorBound = Object.getPrototypeOf.bind(null);
";
const LEGACY_RUN: &str = "
    const global = Object.getOwnPropertyDescriptor(globalThis, 'Math');
    emit(new Uint8Array([
        absent && Math === legacy && global.value === legacy &&
        global.writable && global.enumerable && global.configurable &&
        Math.answer === 42,
        predecessorBound(legacy) === Object.prototype
    ]));
";
const BOUND: &[u8] = b"script-bound-function/";

fn provision_legacy(store: &impl Store) {
    let mut group = store.begin(None).unwrap();
    create_object_methods_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: 17,
        }],
    )
    .unwrap();
    install(&mut group, PREDECESSOR, &[LEGACY_SETUP, LEGACY_RUN]);
    deliver(&mut group, LEGACY_SETUP, BUDGET);
    commit(group, "prepared");
}

fn bound_target_key(key: &[u8]) -> bool {
    key.strip_prefix(BOUND)
        .is_some_and(|suffix| suffix.len() == 9 && suffix[8] == 1)
}

fn run_unavailable_native(store: &impl Store, source: &str) {
    let mut group = store.begin(Some("prepared")).unwrap();
    let error = run_delivery(&mut group, 1, source, BUDGET).unwrap_err();
    assert_eq!(error.kind, StoreErrorKind::Corrupt);
    assert_eq!(error.diagnostic, "unknown intrinsic identity");
    group.discard().unwrap();
    let head = store.snapshot().unwrap().unwrap();
    assert_eq!(head.revision, "prepared");
    assert!(store.batch(&head, "done").unwrap().is_none());
}

#[test]
fn predecessor_keeps_guest_math_and_native_reopen_rejects_unavailable_intrinsic_names() {
    let fixture = Fixture::new();
    let path = fixture.path();
    provision_legacy(&SqliteStore::open(&path).unwrap());
    {
        let store = SqliteStore::open(&path).unwrap();
        let mut group = store.begin(Some("prepared")).unwrap();
        assert_eq!(
            deliver(&mut group, LEGACY_RUN, BUDGET).schedule,
            "pigiron-script-work-16"
        );
        commit(group, "done");
        outputs(&store, &[vec![1, 1]]);
    }

    for (profile, reference) in [
        (PREDECESSOR, &b"\x07\x11Math.max"[..]),
        (PROFILE, &b"\x07\x11Math.random"[..]),
    ] {
        let fixture = Fixture::new();
        let path = fixture.path();
        let source = {
            let store = SqliteStore::open(&path).unwrap();
            if profile == PREDECESSOR {
                provision_legacy(&store);
                LEGACY_RUN
            } else {
                provision(&store, SMALL);
                RUN
            }
        };
        {
            let db = Connection::open(&path).unwrap();
            let targets = {
                let mut query = db
                    .prepare("SELECT key FROM pigiron_record WHERE space=3 AND substr(key,1,?)=?")
                    .unwrap();
                query
                    .query_map(params![BOUND.len(), BOUND], |row| row.get::<_, Vec<u8>>(0))
                    .unwrap()
                    .map(Result::unwrap)
                    .filter(|key| bound_target_key(key))
                    .collect::<Vec<_>>()
            };
            assert_eq!(targets.len(), 1);
            assert_eq!(
                db.execute(
                    "UPDATE pigiron_record SET value=? WHERE space=3 AND key=?",
                    params![reference, targets[0]]
                )
                .unwrap(),
                1
            );
        }
        run_unavailable_native(&SqliteStore::open(&path).unwrap(), source);
    }
}

#[cfg(feature = "browser-cli")]
#[test]
fn explicit_logical_reopen_preserves_math_values_and_rejects_future_references() {
    use pigiron::store::transfer::LogicalCheckpoint;
    use serde_json::json;

    for (profile, unavailable) in [
        (PROFILE, &b"\x07\x11Math.random"[..]),
        (PREDECESSOR, &b"\x07\x11Math.max"[..]),
    ] {
        let store = MemoryStore::new();
        let source = if profile == PROFILE {
            provision(&store, SMALL);
            RUN
        } else {
            provision_legacy(&store);
            LEGACY_RUN
        };
        let original = store.export_checkpoint(LINEAGE).unwrap().to_json();
        let imported = LogicalCheckpoint::from_json(&original, LINEAGE).unwrap();
        assert_eq!(imported.to_json(), original);
        let restored = MemoryStore::from_checkpoint(imported);
        let mut group = restored.begin(Some("prepared")).unwrap();
        let fuel = deliver(&mut group, source, BUDGET);
        let mut warm = store.begin(Some("prepared")).unwrap();
        assert_eq!(deliver(&mut warm, source, BUDGET), fuel);
        warm.discard().unwrap();
        commit(group, "done");
        if profile == PROFILE {
            outputs(&restored, &expected());
        } else {
            outputs(&restored, &[vec![1, 1]]);
        }

        let mut invalid = original.clone();
        let target = invalid["points"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|row| {
                let key = serde_json::from_value::<Vec<u8>>(row[0][1].clone()).unwrap();
                row[0][0] == 3 && bound_target_key(&key)
            })
            .unwrap();
        target[1] = json!(unavailable);
        let rejected = LogicalCheckpoint::from_json(&invalid, LINEAGE)
            .err()
            .expect("logical image accepted an unavailable intrinsic");
        assert_eq!(rejected.kind, StoreErrorKind::Corrupt);
        assert_eq!(rejected.diagnostic, "unknown intrinsic identity");
        if profile == PREDECESSOR {
            let mut invalid = original;
            let math_suffix: Vec<_> = "Math".encode_utf16().flat_map(u16::to_be_bytes).collect();
            let property = invalid["points"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .find(|row| {
                    let key = serde_json::from_value::<Vec<u8>>(row[0][1].clone()).unwrap();
                    row[0][0] == 1
                        && key.first() == Some(&2)
                        && key.get(9..) == Some(math_suffix.as_slice())
                })
                .unwrap();
            property[1] = json!(&b"\x07\x11Math"[..]);
            let rejected = LogicalCheckpoint::from_json(&invalid, LINEAGE)
                .err()
                .expect("predecessor accepted the v17 namespace as a property Value");
            assert_eq!(rejected.kind, StoreErrorKind::Corrupt);
            assert_eq!(rejected.diagnostic, "unknown intrinsic identity");
        }
    }
}
