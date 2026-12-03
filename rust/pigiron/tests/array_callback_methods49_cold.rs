//! Point-read locality for native profile 49 Array callback methods.
#![forbid(unsafe_code)]
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use std::path::Path;

#[path = "support/cold.rs"]
mod cold;
use cold::{index_name, populate_graph, Fixture, Observed, GRAPH_MAX, GRAPH_START};

use pigiron::{
    heap::{Heap, ObjectId, Value},
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{
        Change, NextHead, PointKey, Publication, Space, StoreGroup, ARRAY_CALLBACK_METHODS_FORMAT,
    },
    vm::{
        compartment_global, create_array_callback_methods_compartment, run_delivery,
        DeliveryProgress, Endowment, FuelAccounting,
    },
};

const PROFILE: ScriptProfile = ScriptProfile::ArrayCallbackMethods49;
const TAG: u32 = 49;
const DORMANT_RESULT_KEYS: u64 = 128;
const SETUP: &str = "
    var early = [11];
    var input = [5, , 7];
    var result = [];
    for (let index = 3; index < 131; index++) {
        early[index] = index;
        result[index] = index;
    }
    Object.defineProperty(input, 'unused', { get() { throw 90; } });
    function Species(length) {
        if (length !== 3) throw 91;
        return result;
    }
    Object.defineProperty(input, 'constructor', { value: { [Symbol.species]: Species } });
    var savedSome = Array.prototype.some.bind(early);
    var savedMap = Array.prototype.map.bind(input);
";
const SOME: &str = "
    const found = savedSome((value, index) => {
        if (value !== 11 || index !== 0) throw 92;
        return true;
    });
    if (!found) throw 93;
    emit(new Uint8Array([1]));
";
const MAP: &str = "
    const mapped = savedMap((value, index) => {
        if (index !== 0 && index !== 2) throw 94;
        return value + 1;
    });
    if (mapped !== result || mapped[0] !== 6 || 1 in mapped || mapped[2] !== 8) throw 95;
    emit(new Uint8Array([2]));
";
const GRAPH_ENDPOINTS: &str = "
    const first = unrelated[0];
    const last = unrelated[unrelated.length - 1];
    if (typeof first !== 'object' || typeof last !== 'object' || first === null || last === null) {
        throw 96;
    }
    if ((first === last) !== (unrelated.length === 1)) throw 97;
    emit(new Uint8Array([3]));
";

fn deliver(group: &mut impl StoreGroup, source: &str) -> FuelAccounting {
    let progress = run_delivery(group, 1, source, 100_000).unwrap();
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("{progress:?}: {source}");
    };
    assert_eq!(fuel.schedule, PROFILE.schedule());
    fuel
}

fn publish(group: impl StoreGroup, revision: &str) {
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version: ARRAY_CALLBACK_METHODS_FORMAT.into(),
                consumer: vec![],
            },
            &[],
        ),
        Publication::Committed(_)
    ));
}

fn assert_reply(store: &SqliteStore, revision: &str, expected: u8) {
    let head = store.snapshot().unwrap().unwrap();
    let outputs = store.batch(&head, revision).unwrap().unwrap();
    assert_eq!(outputs.len(), 1);
    assert_eq!(outputs[0].tag, TAG);
    assert_eq!(outputs[0].payload, [expected]);
}

fn seed(path: &Path, count: u32) -> (ObjectId, [ObjectId; 3]) {
    let (graph, arrays) = {
        let store = SqliteStore::open(path).unwrap();
        let mut group = store.begin(None).unwrap();
        create_array_callback_methods_compartment(
            &mut group,
            1,
            &[Endowment {
                name: "emit".into(),
                tag: TAG,
            }],
        )
        .unwrap();
        for source in [SETUP, SOME, MAP, GRAPH_ENDPOINTS] {
            let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
            install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
        }
        deliver(&mut group, SETUP);
        let global = compartment_global(&mut group, 1).unwrap().unwrap();
        let mut heap = Heap::for_initialization(&mut group);
        let arrays = ["early", "input", "result"].map(|name| {
            let value = heap
                .get_property(global, &name.encode_utf16().collect::<Vec<_>>())
                .unwrap();
            let Value::Object(id) = value else {
                panic!("{name}: {value:?}");
            };
            id
        });
        let graph = heap.allocate_array(count).unwrap();
        heap.set_property(
            global,
            &"unrelated".encode_utf16().collect::<Vec<_>>(),
            &Value::Object(graph),
        )
        .unwrap();
        // Give both fixtures the same allocator cursor so their touched keys are comparable.
        let reserved = (GRAPH_START + u64::from(GRAPH_MAX) - 1).to_be_bytes();
        group
            .stage_group(&[Change::Put(
                PointKey {
                    space: Space::Allocation,
                    key: b"object".to_vec(),
                },
                reserved.to_vec(),
            )])
            .unwrap();
        publish(group, "prepared");
        (graph, arrays)
    };
    populate_graph(path, graph, count);
    (graph, arrays)
}

fn check_point(key: &PointKey, graph: ObjectId, arrays: [ObjectId; 3], revision: &str) {
    if key.space != Space::Heap {
        return;
    }
    let [early, input, result] = arrays;
    let identity = u64::from_be_bytes(key.key[1..9].try_into().unwrap());
    let id = ObjectId::from_bytes(identity.to_be_bytes());
    assert_ne!(id, graph, "{key:?}");
    assert!(
        !(GRAPH_START..GRAPH_START + u64::from(GRAPH_MAX)).contains(&identity),
        "{key:?}"
    );
    if id == early || id == input || id == result {
        let touched = match (revision, id) {
            ("some", id) if id == early => &[0][..],
            ("map", id) if id == input || id == result => &[0, 1, 2][..],
            _ => panic!("unexpected array access: {key:?}"),
        };
        // String value and descriptor points. An eager traversal would touch
        // dormant indices, or the named accessor on input, even if it skipped getters.
        let suffix = &key.key[9..];
        match key.key[0] {
            1 | 7 | 9 | 13 => assert!(suffix.is_empty(), "{key:?}"),
            2 | 22 => assert!(
                touched.iter().any(|index| suffix == index_name(*index))
                    || suffix == string_key("length")
                    || (id == input && suffix == string_key("constructor")),
                "unexpected property: {key:?}",
            ),
            // Definitions on the retained species result append two own-key
            // ordinals. They never load old ordinal entries to find those slots.
            10 => assert!(id == result && suffix.is_empty(), "{key:?}"),
            11 => assert!(
                id == result
                    && [DORMANT_RESULT_KEYS, DORMANT_RESULT_KEYS + 1]
                        .iter()
                        .any(|ordinal| suffix == ordinal.to_be_bytes()),
                "unexpected property ordinal: {key:?}",
            ),
            12 => assert!(
                id == result
                    && suffix.first() == Some(&2)
                    && [0, 2].iter().any(|index| suffix[1..] == index_name(*index)),
                "unexpected reverse property ordinal: {key:?}",
            ),
            _ => panic!("unexpected array point: {key:?}"),
        }
    }
}

fn string_key(name: &str) -> Vec<u8> {
    name.encode_utf16().flat_map(u16::to_be_bytes).collect()
}

#[test]
#[ignore = "streams a million-object native SQLite checkpoint"]
fn cold_array_callback_points_are_constant_with_a_million_reachable_objects() {
    let mut controls = Vec::new();
    for count in [1, GRAPH_MAX] {
        let fixture = Fixture::new();
        let path = fixture.path();
        let (graph, arrays) = seed(&path, count);
        for (position, (source, before, after, reply)) in
            [(SOME, "prepared", "some", 1), (MAP, "some", "map", 2)]
                .into_iter()
                .enumerate()
        {
            let store = SqliteStore::open(&path).unwrap();
            let mut group = Observed::new(store.begin(Some(before)).unwrap());
            let fuel = deliver(&mut group, source);
            assert_eq!(group.trace.outputs, [reply]);
            let work = store.work();
            assert_eq!(work.fullscan_steps, 0);
            for (key, _) in group.trace.reads.iter().chain(&group.trace.writes) {
                check_point(key, graph, arrays, after);
            }
            let trace = std::mem::take(&mut group.trace);
            let bodies = trace.reads.iter().filter_map(|(_, bytes)| *bytes);
            let totals = (
                trace.reads.len() + trace.artifact_lengths.len(),
                bodies.clone().count(),
                bodies.sum::<usize>(),
                work.read_records,
                work.read_bytes,
                work.written_records,
                work.written_bytes,
                fuel.consumed,
            );
            if count == 1 {
                controls.push((trace, totals));
            } else {
                assert_eq!((trace, totals), controls[position]);
            }
            publish(group, after);
            assert_reply(&store, after, reply);
            let (points, bodies, body_bytes, rows, read_bytes, writes, write_bytes, fuel) = totals;
            println!(
                "array callback wake {count} {after}: {points} point requests, {bodies} bodies, \
                 {body_bytes} body bytes, {rows} SQLite read records, {read_bytes} SQLite read bytes, \
                 {writes} writes, {write_bytes} write bytes, {fuel} fuel"
            );
        }
        let store = SqliteStore::open(&path).unwrap();
        let mut group = store.begin(Some("map")).unwrap();
        deliver(&mut group, GRAPH_ENDPOINTS);
        publish(group, "graph-endpoints");
        assert_reply(&store, "graph-endpoints", 3);
    }
}
