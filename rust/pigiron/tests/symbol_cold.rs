//! Profile 19 native qualification from SQLite wake through publication.
#![forbid(unsafe_code)]
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

#[path = "support/cold.rs"]
mod cold;

use std::path::Path;

use cold::{populate_graph, Fixture, Observed, Trace, GRAPH_MAX, GRAPH_START};
use pigiron::{
    heap::{Heap, Value},
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{Change, NextHead, PointKey, Publication, Space, StoreGroup, GUEST_SYMBOLS_FORMAT},
    vm::{
        compartment_global, create_guest_symbols_compartment, run_delivery, DeliveryProgress,
        Endowment,
    },
};

const BUDGET: u64 = 5_000_000;
const PROFILE: ScriptProfile = ScriptProfile::GuestSymbols;
const SETUP: &str = "
    const reg = Symbol.for, reverse = Symbol.keyFor, anchor = reg('anchor');
    const report = new Uint8Array([1]);
    let blocks = 0;
";
const HIT: &str = "if (reg('anchor') === anchor) emit(report);";
const MISS: &str = "if (typeof reg('absent') === 'symbol') emit(report);";
const KEY_FOR: &str = "if (reverse(anchor) === 'anchor') emit(report);";
const OBJECTS: &str = "
    const selected = {[anchor]: 10};
    const map = new Map();
    map.set(anchor, anchor);
";
const GET_SET: &str = "
    if (selected[anchor] === 10) {
        selected[anchor] = 20;
        if (selected[anchor] === 20) emit(report);
    }
";
const MAP: &str = "
    if (map.has(anchor) && map.get(anchor) === anchor) {
        map.set(anchor, 20);
        if (map.get(anchor) === 20 && map.delete(anchor) && !map.has(anchor)) emit(report);
    }
";
const EDGES: &str = "
    if (typeof unrelated[0] === 'object' && typeof unrelated[unrelated.length - 1] === 'object'
        && unrelated[0] !== null && unrelated[unrelated.length - 1] !== null) emit(report);
";

fn deliver(group: &mut impl StoreGroup, source: &str) -> u64 {
    match run_delivery(group, 1, source, BUDGET).unwrap() {
        DeliveryProgress::Quiescent { fuel } => fuel.consumed,
        progress => panic!("{progress:?}"),
    }
}

fn commit(group: impl StoreGroup, revision: &str) {
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version: GUEST_SYMBOLS_FORMAT.into(),
                consumer: vec![],
            },
            &[]
        ),
        Publication::Committed(_)
    ));
}

fn prepare(group: &mut impl StoreGroup, sources: &[&str]) {
    create_guest_symbols_compartment(
        group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: 19,
        }],
    )
    .unwrap();
    for source in [SETUP].into_iter().chain(sources.iter().copied()) {
        let bytes = compile_artifact_for_profile(source, PROFILE).unwrap();
        install_for_profile(group, 1, &bytes, PROFILE).unwrap();
    }
    deliver(group, SETUP);
}

fn assert_batch(store: &SqliteStore, revision: &str, expected: usize) {
    let head = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&head, revision).unwrap().unwrap_or_default();
    assert_eq!(batch.len(), expected);
    assert!(batch
        .iter()
        .all(|output| output.tag == 19 && output.payload == [1]));
}

#[derive(Debug, PartialEq, Eq)]
struct Cost {
    reads: u64,
    read_bytes: u64,
    writes: u64,
    written_bytes: u64,
    credits: u64,
}

fn measured(path: &Path, before: &str, after: &str, source: &str) -> (Trace, Cost) {
    let store = SqliteStore::open(path).unwrap();
    let mut group = Observed::new(store.begin(Some(before)).unwrap());
    let credits = deliver(&mut group, source);
    let trace = std::mem::take(&mut group.trace);
    commit(group, after);
    let work = store.work();
    assert_eq!(work.fullscan_steps, 0);
    assert_eq!(trace.outputs, [1]);
    assert_batch(&store, after, 1);
    (
        trace,
        Cost {
            reads: work.read_records,
            read_bytes: work.read_bytes,
            writes: work.written_records,
            written_bytes: work.written_bytes,
            credits,
        },
    )
}

// A fixed admitted program emits one acknowledgement after registering 1,000
// injectively named keys. Each bounded delivery advances a committed guest counter.
fn populate_registry(path: &Path, batches: u32, deliveries: u32) {
    let calls = (0..100)
        .map(|index| format!("register(prefix + '/{index:02}');"))
        .collect::<String>();
    let setup = format!("function add(register, prefix) {{ {calls} }}");
    let batch = "for (let n = 0; n < 10; n++) { add(reg, '' + blocks); blocks++; } emit(report);";
    let last = (batches * 10) - 1;
    let verify = format!("if (blocks === {} && reverse(reg('0/00')) === '0/00' && reverse(reg('{last}/99')) === '{last}/99') emit(report);", last+1);
    let store = SqliteStore::open(path).unwrap();
    let mut group = store.begin(None).unwrap();
    prepare(
        &mut group,
        &[&setup, batch, &verify, HIT, MISS, KEY_FOR, "0;"],
    );
    deliver(&mut group, &setup);
    commit(group, "initial");
    let mut previous = String::from("initial");
    for n in 0..batches {
        let revision = format!("populated-{n}");
        let mut group = store.begin(Some(&previous)).unwrap();
        deliver(&mut group, batch);
        commit(group, &revision);
        assert_batch(&store, &revision, 1);
        previous = revision;
    }
    // Verify existence independently: Symbol.for would create a missing spelling.
    let connection = rusqlite::Connection::open(path).unwrap();
    let count: u32 = connection
        .query_row(
            "SELECT count(*) FROM pigiron_record WHERE space=?1 AND key>=?2 AND key<?3",
            rusqlite::params![
                Space::Execution as u8,
                b"script-symbol-registry/".as_slice(),
                b"script-symbol-registry0".as_slice()
            ],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(count, batches * 1000 + 1);
    let mut group = Observed::new(store.begin(Some(&previous)).unwrap());
    // The head stores its input count in decimal. Match that history in the
    // control so a wider counter is not attributed to registry access.
    for _ in batches..deliveries {
        deliver(&mut group, "0;");
    }
    deliver(&mut group, &verify);
    assert!(!group
        .trace
        .writes
        .iter()
        .any(|(key, _)| key.key.starts_with(b"script-symbol-")));
    commit(group, "ready");
    assert_batch(&store, "ready", 1);
}

fn registry_costs(batches: u32, deliveries: u32) -> Vec<Cost> {
    let fixture = Fixture::new();
    let path = fixture.path();
    populate_registry(&path, batches, deliveries);
    let mut costs = vec![];
    for (source, before, after) in [
        (HIT, "ready", "hit"),
        (MISS, "hit", "miss"),
        (KEY_FOR, "miss", "reverse"),
    ] {
        let (trace, cost) = measured(&path, before, after, source);
        let registered = |prefix: &[u8], suffix: &[u8]| PointKey {
            space: Space::Execution,
            key: [prefix, b"/", suffix].concat(),
        };
        let spelling = if source == MISS { "absent" } else { "anchor" };
        let name: Vec<u8> = spelling.encode_utf16().flat_map(u16::to_be_bytes).collect();
        let id = if source == MISS {
            u64::from(batches) * 1000 + 2
        } else {
            1
        };
        let forward = registered(b"script-symbol-registry", &name);
        let meta = registered(b"script-symbol-meta", &id.to_be_bytes());
        let text = registered(b"script-symbol-text", &id.to_be_bytes());
        let counter = PointKey {
            space: Space::Allocation,
            key: b"script-symbol".to_vec(),
        };
        let expected_reads = match source {
            HIT => vec![
                (forward.clone(), Some(8)),
                (meta.clone(), Some(5)),
                (text.clone(), Some(12)),
                (meta.clone(), Some(5)),
            ],
            MISS => vec![
                (forward.clone(), None),
                (counter.clone(), Some(8)),
                (meta.clone(), None),
                (text.clone(), None),
            ],
            KEY_FOR => vec![
                (meta.clone(), Some(5)),
                (text.clone(), Some(12)),
                (forward.clone(), Some(8)),
            ],
            _ => unreachable!(),
        };
        let expected_writes = if source == MISS {
            vec![
                (counter, Some(8)),
                (meta, Some(5)),
                (text, Some(12)),
                (forward, Some(8)),
            ]
        } else {
            vec![]
        };
        for (observed, expected) in [
            (trace.reads, expected_reads),
            (trace.writes, expected_writes),
        ] {
            let selected: Vec<_> = observed
                .into_iter()
                .filter(|(point, _)| point.key.starts_with(b"script-symbol"))
                .collect();
            assert_eq!(selected, expected, "{after}");
        }
        println!(
            "{} registry spellings, {after}: {cost:?}",
            batches * 1000 + 1
        );
        costs.push(cost);
    }
    costs
}

#[test]
fn native_registry_point_paths() {
    registry_costs(1, 1);
}

#[test]
#[ignore = "registers one million distinct spellings through native guest deliveries"]
fn cold_registry_costs_are_independent_of_a_million_guest_registrations() {
    assert_eq!(registry_costs(1, 1000), registry_costs(1000, 1000));
}

fn graph_trace(count: u32) -> Vec<(Trace, Cost)> {
    let fixture = Fixture::new();
    let path = fixture.path();
    {
        let store = SqliteStore::open(&path).unwrap();
        let mut group = store.begin(None).unwrap();
        prepare(&mut group, &[OBJECTS, GET_SET, MAP, EDGES]);
        deliver(&mut group, OBJECTS);
        let global = compartment_global(&mut group, 1).unwrap().unwrap();
        let mut heap = Heap::for_initialization(&mut group);
        let graph = heap.allocate_array(count).unwrap();
        heap.set_property(
            global,
            &"unrelated".encode_utf16().collect::<Vec<_>>(),
            &Value::Object(graph),
        )
        .unwrap();
        group
            .stage_group(&[Change::Put(
                PointKey {
                    space: Space::Allocation,
                    key: b"object".to_vec(),
                },
                (GRAPH_START + u64::from(GRAPH_MAX) - 1)
                    .to_be_bytes()
                    .to_vec(),
            )])
            .unwrap();
        commit(group, "ready");
        populate_graph(&path, graph, count);
    }
    let mut traces = vec![];
    for (source, before, after) in [(GET_SET, "ready", "property"), (MAP, "property", "map")] {
        let (trace, cost) = measured(&path, before, after, source);
        for (key, _) in trace.reads.iter().chain(&trace.writes) {
            assert!(!key.key.starts_with(b"script-symbol-text/"));
            if key.space == Space::Heap {
                let id = u64::from_be_bytes(key.key[1..9].try_into().unwrap());
                assert!(!(GRAPH_START..GRAPH_START + u64::from(GRAPH_MAX)).contains(&id));
            }
        }
        println!("{count} unrelated objects, {after}: {cost:?}");
        traces.push((trace, cost));
    }
    measured(&path, "map", "verified", EDGES);
    traces
}

#[test]
#[ignore = "streams one million reachable objects to native SQLite"]
fn cold_symbol_properties_and_map_skip_a_million_unrelated_objects() {
    assert_eq!(graph_trace(1), graph_trace(GRAPH_MAX));
}

#[test]
fn captured_map_key_and_value_validate_once_per_operation_after_reopen() {
    const CAPTURE: &str = "
        const distinct = Symbol('anchor'), selectedMap = new Map();
        const probe = ((key, map) => () => map.has(key) && map.get(key) === key)(anchor, selectedMap);
    ";
    for (setup, expected, ids) in [
        ("selectedMap.set(anchor, anchor);", true, vec![1, 1, 1]),
        (
            "selectedMap.set(anchor, distinct);",
            false,
            vec![1, 1, 2, 1],
        ),
    ] {
        let source = format!("emit(report); if (probe() === {expected}) emit(report);");
        let fixture = Fixture::new();
        let path = fixture.path();
        let expected_credits = {
            let store = SqliteStore::open(&path).unwrap();
            let mut group = store.begin(None).unwrap();
            prepare(&mut group, &[CAPTURE, setup, &source]);
            deliver(&mut group, CAPTURE);
            deliver(&mut group, setup);
            let mut observed = Observed::new(group);
            let fuel = deliver(&mut observed, &source);
            assert_eq!(symbol_meta_reads(&observed.trace), ids);
            commit(observed, "saved");
            assert_batch(&store, "saved", 2);
            fuel
        };
        let store = SqliteStore::open(&path).unwrap();
        let mut group = Observed::new(store.begin(Some("saved")).unwrap());
        assert!(matches!(
            run_delivery(&mut group, 1, &source, expected_credits - 1).unwrap(),
            DeliveryProgress::FuelExhausted { fuel } if fuel.remaining == 0
        ));
        group.trace = Trace::default();
        assert!(matches!(
            run_delivery(&mut group, 1, &source, expected_credits).unwrap(),
            DeliveryProgress::Quiescent { fuel } if fuel.remaining == 0
        ));
        assert_eq!(symbol_meta_reads(&group.trace), ids);
        commit(group, "retried");
        assert_batch(&store, "retried", 2);
    }
}

fn symbol_meta_reads(trace: &Trace) -> Vec<u64> {
    trace
        .reads
        .iter()
        .filter_map(|(key, width)| {
            let id = key.key.strip_prefix(b"script-symbol-meta/")?;
            assert_eq!(key.space, Space::Execution);
            assert_eq!(*width, Some(5));
            Some(u64::from_be_bytes(id.try_into().unwrap()))
        })
        .collect()
}
