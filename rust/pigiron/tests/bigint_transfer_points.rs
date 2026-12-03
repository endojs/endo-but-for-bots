//! Native BigInt primitive records through exact-tuple checkpoint handoff.
#![cfg(all(
    feature = "browser-cli",
    feature = "conformance-cli",
    feature = "native-sqlite",
    not(target_arch = "wasm32")
))]

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

use pigiron::{
    compiler::ScriptProfile,
    heap::{BigInt, Heap, ObjectKind, Value},
    program_wire::{compile_artifact_for_profile, install_for_profile},
    sqlite::SqliteStore,
    store::{
        transfer::LogicalCheckpoint, Change, MemoryStore, NextHead, PointKey, Publication, Space,
        Store, StoreErrorKind, StoreGroup,
    },
    vm::{
        create_bigint_primitive_compartment, evaluate, initialize_consumer_for_profile,
        open_consumer, DeliveryProgress, Evaluation, Lineage,
    },
};

const PROFILE: ScriptProfile = ScriptProfile::BigIntPrimitive46;
const LINEAGE: &str = "0101010101010101010101010101010101010101010101010101010101010101";
const SEED: &str = "
  const w = -0x80000001n;
  let got; let resolved;
  let promise = new Promise((r) => { resolved = r; });
  async function awaiter() { got = w === await promise; }
  awaiter();
  let pending;
  (async () => { try { return w; } finally { await promise; } })()
    .then((value) => { pending = value === w; });
  let agFirst, agQueued;
  let ag = (async function* () { const next = yield w === await promise; yield next === w; })();
  ag.next().then((result) => { agFirst = result.value; });
  ag.next(w).then((result) => { agQueued = result.value; });
  const o = { plain: w };
  Object.defineProperty(o, 'descriptor', { value: w });
  const sym = Symbol('big');
  o[sym] = w;
  let local = (() => { let captured = w; return () => captured; })();
  let bound = (function (a) { return this === w && a === w; }).bind(w, w);
  const map = new Map([[w, w], [1, w]]);
  const set = new Set([w, 1]);
  const retiredMap = new Map([[w, w]]);
  retiredMap.clear();
  const retiredSet = new Set([w]);
  retiredSet.clear();
  class C { #f = w; get f() { return this.#f; } }
  let privateHolder = new C();
  let g = (function* () { return w === (yield 1); })();
  g.next();
  let fulfilled = Promise.resolve(w);
";
const POST: &str = "
  let check = false;
  fulfilled.then((value) => { check = value === w; });
  resolved(w);
  let checkGenerator = g.next(w).value;
  true;
";
const CHECK: &str = "
  got === true && check === true && checkGenerator === true &&
  pending === true && agFirst === true && agQueued === true &&
  o.plain === w && o.descriptor === w && o[sym] === w &&
  local() === w && bound() && privateHolder.f === w &&
  map.get(w) === w && map.get(1) === w && set.has(w) &&
  retiredMap.size === 0 && retiredSet.size === 0;
";

#[test]
fn places_bigint_in_typed_records_and_resumes_after_handoff() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    initialize_consumer_for_profile(&mut group, Lineage::new([1; 32]), PROFILE).unwrap();
    create_bigint_primitive_compartment(&mut group, 1, &[]).unwrap();
    for source in [SEED, POST, CHECK] {
        let artifact = compile_artifact_for_profile(source, PROFILE)
            .unwrap_or_else(|e| panic!("{e:?}: {source}"));
        install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    }
    let (progress, completion) = evaluate(&mut group, 1, SEED, 1_000_000).unwrap();
    assert!(
        matches!(progress, DeliveryProgress::Quiescent { .. })
            && matches!(completion, Some(Evaluation::Completed(_))),
        "{progress:?} {completion:?}"
    );
    group.begin_delivery().unwrap();
    Heap::new(&mut group)
        .set_root(
            "bigroot",
            &Value::BigInt(BigInt::from_payload(&[1, 128, 0, 0, 1]).unwrap()),
        )
        .unwrap();
    group.finish_delivery().unwrap();
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "r1".into(),
                format_version: "46+consumer-invoke-1".into(),
                consumer: vec![]
            },
            &[]
        ),
        Publication::Committed(_)
    ));
    let image = store.export_checkpoint(LINEAGE).unwrap().to_json();
    let decoded = LogicalCheckpoint::from_json(&image, LINEAGE).unwrap();
    assert_eq!(decoded.to_json(), image);
    let fixture = cold::Fixture::new();
    let path = fixture.path();
    {
        let sqlite = SqliteStore::open(&path).unwrap();
        sqlite.import_transfer(&decoded, LINEAGE).unwrap();
    }
    {
        let sqlite = SqliteStore::open(&path).unwrap();
        assert_eq!(sqlite.export_transfer(LINEAGE).unwrap().to_json(), image);
        let head = sqlite.snapshot().unwrap().unwrap();
        let mut group = open_consumer(&sqlite, &head, Lineage::new([1; 32])).unwrap();
        assert_eq!(
            Heap::new(&mut group).get_root("bigroot").unwrap(),
            Value::BigInt(BigInt::from_payload(&[1, 128, 0, 0, 1]).unwrap())
        );
        for source in [POST, CHECK] {
            let (progress, completion) = evaluate(&mut group, 1, source, 1_000_000).unwrap();
            assert!(
                matches!(progress, DeliveryProgress::Quiescent { .. })
                    && matches!(completion, Some(Evaluation::Completed(Value::Bool(true)))),
                "{progress:?} {completion:?}: {source}"
            );
        }
    }
    // This mutation bypasses JSON decoding by changing the live image before
    // MemoryStore constructs a typed checkpoint. Export must reject it before
    // any adopter receives the opaque checkpoint object.
    let mut group = open_consumer(
        &store,
        &store.snapshot().unwrap().unwrap(),
        Lineage::new([1; 32]),
    )
    .unwrap();
    let order_key = image["points"]
        .as_array()
        .unwrap()
        .iter()
        .find_map(|entry| {
            let point = &entry[0];
            let address = point[1].as_array()?;
            (point[0].as_u64() == Some(1)
                && address.first()?.as_u64() == Some(0x19)
                && entry[1].as_array()?.first()?.as_u64() == Some(0x0d))
            .then(|| {
                address
                    .iter()
                    .map(|byte| byte.as_u64().unwrap() as u8)
                    .collect()
            })
        })
        .expect("Set order point containing BigInt");
    group
        .stage_group(&[Change::Put(
            PointKey {
                space: Space::Heap,
                key: order_key,
            },
            vec![0x0d, 1],
        )])
        .unwrap();
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "r2".into(),
                format_version: "46+consumer-invoke-1".into(),
                consumer: vec![],
            },
            &[]
        ),
        Publication::Committed(_)
    ));
    assert_eq!(
        store.export_checkpoint(LINEAGE).err().unwrap().kind,
        StoreErrorKind::Corrupt
    );
}

#[test]
fn ordinary_bigint_root_alone_rejects_predecessor_and_noncanonical_payload() {
    use serde_json::json;

    let head = json!({
        "revision": "r1", "formatVersion": "46", "frontier": "0", "consumer": [],
    });
    let mut image = json!({
        "lineage": LINEAGE,
        "head": head,
        "history": [{ "head": head, "parent": null }],
        "points": [[[0, b"heap:bigroot"], [0x0d, 0, 4]]],
        "batches": [],
    });
    let decoded = LogicalCheckpoint::from_json(&image, LINEAGE).unwrap();
    let memory = MemoryStore::from_checkpoint(decoded);
    let mut group = memory.begin(Some("r1")).unwrap();
    assert_eq!(
        Heap::new(&mut group).get_root("bigroot").unwrap(),
        Value::BigInt(BigInt::from_payload(&[0, 4]).unwrap()),
    );
    let mut predecessor = image.clone();
    predecessor["head"]["formatVersion"] = "45".into();
    predecessor["history"][0]["head"]["formatVersion"] = "45".into();
    assert_eq!(
        LogicalCheckpoint::from_json(&predecessor, LINEAGE)
            .err()
            .unwrap()
            .kind,
        StoreErrorKind::Corrupt
    );
    image["points"][0][1] = json!([0x0d, 1]);
    assert_eq!(
        LogicalCheckpoint::from_json(&image, LINEAGE)
            .err()
            .unwrap()
            .kind,
        StoreErrorKind::Corrupt
    );
}

#[test]
fn typed_heap_writes_enforce_canonical_bigints_and_the_selected_profile() {
    for invalid in [&[][..], &[1], &[0, 0], &[2, 1]] {
        assert!(BigInt::from_payload(invalid).is_err());
    }
    assert!(BigInt::from_payload(&vec![1; 131_073]).is_err());
    let big = Value::BigInt(BigInt::from_payload(&[1, 4]).unwrap());
    assert_eq!(pigiron::heap::encode_value(&big), [0x0d, 1, 4]);
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    group.begin_delivery().unwrap();
    let mut heap = Heap::new(&mut group);
    let map = heap.allocate(ObjectKind::Map).unwrap();
    let object = heap.allocate(ObjectKind::Ordinary).unwrap();
    let key = Value::from("key");
    let name: Vec<_> = "key".encode_utf16().collect();
    for error in [
        heap.set_root("key", &big).unwrap_err(),
        heap.set_property(object, &name, &big).unwrap_err(),
        heap.map_set(map, &key, &big).unwrap_err(),
        heap.map_set(map, &big, &key).unwrap_err(),
        heap.map_get(map, &big).unwrap_err(),
        heap.map_has(map, &big).unwrap_err(),
        heap.map_delete(map, &big).unwrap_err(),
    ] {
        assert_eq!(error.kind, StoreErrorKind::UnsupportedFormat);
    }
    assert_eq!(heap.get_root("key").unwrap(), Value::Undefined);
    assert_eq!(heap.get_property(object, &name).unwrap(), Value::Undefined);
    assert!(!heap.map_has(map, &key).unwrap());
}
