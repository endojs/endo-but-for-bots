//! Cold SQLite work qualification for the base-class profile.
#![forbid(unsafe_code)]
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

use cold::{Fixture, Observed};
use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::{SqliteStore, SqliteWork},
    store::{NextHead, PointKey, Publication, Space, StoreGroup, BASE_CLASSES_FORMAT},
    vm::{create_base_classes_compartment, run_delivery, DeliveryProgress, Endowment},
};

const PROFILE: ScriptProfile = ScriptProfile::BaseClasses;
const SCHEDULE: &str = "pigiron-script-work-32";
const LIMIT: u64 = 10_000_000;
const LARGE: u32 = 1024;
const CONSTRUCTOR: &[u8] = b"script-class-constructor/";
const MEMBER: &[u8] = b"script-class-member/";

const SETUP: &str = "
    var Base = class {
        constructor(value) { this.value = value; }
        read() { return super.marker + this.value; }
    };
    Object.setPrototypeOf(Base.prototype, {marker: 11});
    var detached = Base.prototype.read;
    delete Base.prototype.read;
    var plain = function () { return this.value; };
    var Default = class {};
    var retained = [];
";
const DETACHED: &str = "emit(new Uint8Array([detached.call({value: 7})]));";
const ORDINARY: &str = "emit(new Uint8Array([plain.call({value: 7})]));";
const EXPLICIT: &str = "emit(new Uint8Array([new Base(8).value]));";
const DEFAULT: &str = "emit(new Uint8Array([new Default() instanceof Default]));";
const CALL_REJECTION: &str = "
    try { Base(8); }
    catch (error) {
        if (error instanceof TypeError) emit(new Uint8Array([1]));
    }
";
const FAILED_PROPERTY: &str = "
    var trace = 0;
    try {
        (class { static [(trace = 1, 'prototype')]() {} [(trace = 2, 'later')]() {} });
    } catch (error) {
        if (error instanceof TypeError) emit(new Uint8Array([trace]));
    }
";
struct Case {
    source: &'static str,
    output: u8,
    reads: &'static [(&'static [u8], usize)],
    writes: &'static [(&'static [u8], usize)],
}

const CONSTRUCTOR_POINT: (&[u8], usize) = (CONSTRUCTOR, 25);
const MEMBER_POINT: (&[u8], usize) = (MEMBER, 12);

const CASES: [Case; 6] = [
    Case {
        source: DETACHED,
        output: 18,
        reads: &[MEMBER_POINT, CONSTRUCTOR_POINT],
        writes: &[],
    },
    Case {
        source: ORDINARY,
        output: 7,
        reads: &[],
        writes: &[],
    },
    Case {
        source: EXPLICIT,
        output: 8,
        reads: &[CONSTRUCTOR_POINT],
        writes: &[],
    },
    Case {
        source: DEFAULT,
        output: 1,
        reads: &[CONSTRUCTOR_POINT],
        writes: &[],
    },
    Case {
        source: CALL_REJECTION,
        output: 1,
        reads: &[CONSTRUCTOR_POINT],
        writes: &[],
    },
    Case {
        source: FAILED_PROPERTY,
        output: 1,
        reads: &[],
        writes: &[CONSTRUCTOR_POINT, MEMBER_POINT, CONSTRUCTOR_POINT],
    },
];

fn deliver(group: &mut impl StoreGroup, source: &str, limit: u64) -> u64 {
    let result = run_delivery(group, 1, source, limit).unwrap();
    let DeliveryProgress::Quiescent { fuel } = result else {
        panic!("{result:?}: {source}");
    };
    assert_eq!(fuel.schedule, SCHEDULE);
    fuel.consumed
}

fn publish(group: impl StoreGroup, revision: &str) {
    let result = group.commit(
        NextHead {
            revision: revision.into(),
            format_version: BASE_CLASSES_FORMAT.into(),
            consumer: Vec::new(),
        },
        &[],
    );
    assert!(matches!(result, Publication::Committed(_)), "{result:?}");
}

fn seed(fixture: &Fixture, count: u32) {
    let store = SqliteStore::open(fixture.path()).unwrap();
    let mut group = store.begin(None).unwrap();
    create_base_classes_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: 32,
        }],
    )
    .unwrap();
    let graph = format!(
        "for (let i = 0; i < {count}; i++) {{
            retained[i] = class {{ instance() {{}} static method() {{}} }};
        }}
        if (retained.length !== {count} ||
            retained[0].prototype === retained[{count} - 1].prototype && {count} > 1)
            throw 1;"
    );
    for source in [SETUP, &graph]
        .into_iter()
        .chain(CASES.map(|case| case.source))
    {
        let artifact = compile_artifact_for_profile(source, PROFILE)
            .unwrap_or_else(|error| panic!("compile {source}: {error:?}"));
        install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    }
    deliver(&mut group, SETUP, LIMIT);
    deliver(&mut group, &graph, LIMIT);
    publish(group, "prepared");

    let db = rusqlite::Connection::open(fixture.path()).unwrap();
    for (prefix, expected) in [(CONSTRUCTOR, count + 2), (MEMBER, 2 * count + 1)] {
        let actual: u32 = db
            .query_row(
                "SELECT count(*) FROM pigiron_record WHERE space = ?1 AND substr(key, 1, ?2) = ?3",
                rusqlite::params![Space::Execution as u8, prefix.len(), prefix],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(actual, expected);
    }
    let prototypes: u32 = db
        .query_row(
            "SELECT count(DISTINCT substr(value, 9, 8)) FROM pigiron_record
             WHERE space = ?1 AND substr(key, 1, ?2) = ?3",
            rusqlite::params![Space::Execution as u8, CONSTRUCTOR.len(), CONSTRUCTOR],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(prototypes, count + 2);
}

fn assert_class_points(
    points: &[(PointKey, Option<usize>)],
    expected: &[(&[u8], usize)],
    source: &str,
) {
    let points: Vec<_> = points
        .iter()
        .filter(|(key, _)| key.space == Space::Execution && key.key.starts_with(b"script-class-"))
        .collect();
    assert_eq!(points.len(), expected.len(), "{source}");
    for ((key, width), (prefix, expected_width)) in points.into_iter().zip(expected) {
        assert!(key.key.starts_with(prefix), "{key:?}: {source}");
        assert_eq!(key.key.len(), prefix.len() + 8, "{key:?}: {source}");
        assert_eq!(*width, Some(*expected_width), "{key:?}: {source}");
    }
}

fn measure(
    fixture: &Fixture,
    source: &str,
    output: u8,
    exact: Option<u64>,
) -> (u64, SqliteWork, cold::Trace) {
    let store = SqliteStore::open(fixture.path()).unwrap();
    let before = store.snapshot().unwrap();
    if let Some(exact) = exact {
        let mut group = store.begin(Some("prepared")).unwrap();
        assert!(matches!(
            run_delivery(&mut group, 1, source, exact - 1).unwrap(),
            DeliveryProgress::FuelExhausted { fuel }
                if fuel.schedule == SCHEDULE && fuel.consumed < exact
        ));
        group.discard().unwrap();
        assert_eq!(store.snapshot().unwrap(), before);
    }
    let store = SqliteStore::open(fixture.path()).unwrap();
    let mut group = Observed::new(store.begin(Some("prepared")).unwrap());
    let fuel = deliver(&mut group, source, exact.unwrap_or(LIMIT));
    assert_eq!(group.trace.outputs, [output], "{source}");
    let work = store.work();
    assert_eq!(work.fullscan_steps, 0, "{source}");
    let trace = std::mem::take(&mut group.trace);
    if exact.is_some() && source == FAILED_PROPERTY {
        publish(group, "failed-property-caught");
        let head = store.snapshot().unwrap().unwrap();
        let batch = store.batch(&head, &head.revision).unwrap().unwrap();
        assert_eq!(batch.len(), 1);
        assert_eq!(batch[0].payload, [output]);

        let constructors: Vec<_> = trace
            .writes
            .iter()
            .filter(|(key, _)| key.space == Space::Execution && key.key.starts_with(CONSTRUCTOR))
            .map(|(key, _)| &key.key)
            .collect();
        assert_eq!(constructors.len(), 2);
        assert_eq!(constructors[0], constructors[1]);
        let db = rusqlite::Connection::open(fixture.path()).unwrap();
        let companion: Vec<u8> = db
            .query_row(
                "SELECT value FROM pigiron_record WHERE space = ?1 AND key = ?2",
                rusqlite::params![Space::Execution as u8, constructors[0]],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(companion.last(), Some(&3), "abandoned lifecycle");
    } else {
        group.discard().unwrap();
        assert_eq!(store.snapshot().unwrap(), before);
    }
    (fuel, work, trace)
}

#[test]
fn cold_class_dispatch_has_bounded_work_in_a_live_class_graph() {
    let small = Fixture::new();
    let large = Fixture::new();
    seed(&small, 1);
    seed(&large, LARGE);
    for Case {
        source,
        output,
        reads,
        writes,
    } in CASES
    {
        let (fuel, work, trace) = measure(&small, source, output, None);
        let (large_fuel, large_work, large_trace) = measure(&large, source, output, Some(fuel));
        assert_eq!(large_fuel, fuel, "{source}");
        assert_eq!(large_work, work, "{source}");
        for trace in [trace, large_trace] {
            assert_class_points(&trace.reads, reads, source);
            assert_class_points(&trace.writes, writes, source);
        }
        eprintln!("{source}: fuel={fuel}, work={work:?}");
    }
}
