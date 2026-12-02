//! Cold SQLite point work for nonterminal native combinator callbacks.
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
#![forbid(unsafe_code)]

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::{SqliteStore, SqliteWork},
    store::{NextHead, Publication, Space, StoreGroup},
    vm::{create_promise_combinators_compartment, run_delivery, DeliveryProgress},
};

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;
use cold::{Fixture, Observed};

const PROFILE: ScriptProfile = ScriptProfile::PromiseCombinators;
const BUDGET: u64 = 10_000_000;
const PROBES: [&str; 4] = [
    "firstSettled(42);",
    "againSettled(42);",
    "firstAny(42);",
    "firstAny(42);",
];
const AGGREGATE: &[u8] = b"script-promise-combinator/";
const ELEMENT: &[u8] = b"script-promise-combinator-element/";
const SLOT: &[u8] = b"script-promise-combinator-slot/";
const VALUE: &[u8] = b"script-promise-value/";

const SETUP: &str = r#"
    var firstSettled, againSettled, firstAny;
    var noop = Object.getPrototypeOf(function () {});
    function C(executor) { executor(noop, noop); }
    var firstSettledValue = { then: function (yes, no) {
        firstSettled = yes; againSettled = no;
    }};
    var firstAnyValue = { then: function (yes, no) { firstAny = no; }};
    var pending = { then: noop };
    var first = firstSettledValue;
    C.resolve = function (i) { return i === 0 ? first : pending; };
    var iteratorSource = { [Symbol.iterator]: function () {
        var index = 0;
        var value = { value: 0 };
        var done = { done: true };
        return { next: function () {
            if (index === limit) return done;
            value.value = index;
            index += 1;
            return value;
        }};
    }};
    Promise.allSettled.call(C, iteratorSource);
    first = firstAnyValue;
    Promise.any.call(C, iteratorSource);
"#;

fn publish(group: impl StoreGroup, revision: &str) {
    let format_version = group.checkpoint_format().to_owned();
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version,
                consumer: vec![],
            },
            &[]
        ),
        Publication::Committed(_)
    ));
}

fn build(fixture: &Fixture, count: u32) {
    let store = SqliteStore::open(fixture.path()).unwrap();
    let mut group = store.begin(None).unwrap();
    create_promise_combinators_compartment(&mut group, 1, &[]).unwrap();
    let seed = format!("var limit = {count}; {SETUP}");
    for source in std::iter::once(seed.as_str()).chain(PROBES) {
        let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
        install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    }
    assert!(matches!(
        run_delivery(&mut group, 1, &seed, BUDGET).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    publish(group, "ready");
}

fn work_delta(after: SqliteWork, before: SqliteWork) -> SqliteWork {
    SqliteWork {
        read_records: after.read_records - before.read_records,
        read_bytes: after.read_bytes - before.read_bytes,
        written_records: after.written_records - before.written_records,
        written_bytes: after.written_bytes - before.written_bytes,
        vm_steps: after.vm_steps - before.vm_steps,
        fullscan_steps: after.fullscan_steps - before.fullscan_steps,
    }
}

fn probe(fixture: &Fixture, index: usize, previous: &str) -> (u64, SqliteWork) {
    // Reopen a fresh native adapter for each separate guest delivery.
    let store = SqliteStore::open(fixture.path()).unwrap();
    let mut group = Observed::new(store.begin(Some(previous)).unwrap());
    let before = store.work();
    let result = run_delivery(&mut group, 1, PROBES[index], BUDGET).unwrap();
    let work = work_delta(store.work(), before);
    let DeliveryProgress::Quiescent { fuel } = result else {
        panic!("{result:?}");
    };
    let reads = |prefix: &[u8]| {
        group
            .trace
            .reads
            .iter()
            .filter(|(key, _)| key.space == Space::Execution && key.key.starts_with(prefix))
            .map(|(key, width)| (key.key.as_slice(), *width))
            .collect::<Vec<_>>()
    };
    let header = reads(AGGREGATE);
    let element = reads(ELEMENT);
    let slot = reads(SLOT);
    assert_eq!(header.len(), 1);
    assert_eq!(element.len(), 1);
    assert_eq!(slot.len(), 1);
    assert_eq!(header[0].1, Some(46));
    assert_eq!(element[0].1, Some(21));
    assert_eq!(slot[0].1, Some(24));
    assert!(slot[0].0.ends_with(&[0; 4]));
    assert_eq!(reads(VALUE).len(), 3);
    assert_eq!(
        group
            .trace
            .reads
            .iter()
            .filter(|(key, _)| key.space == Space::Code)
            .count(),
        1
    );
    let writes = &group.trace.writes;
    let duplicate = !index.is_multiple_of(2);
    for prefix in [AGGREGATE, SLOT, VALUE] {
        assert_eq!(
            writes
                .iter()
                .filter(|(key, _)| key.space == Space::Execution && key.key.starts_with(prefix))
                .count(),
            usize::from(!duplicate)
        );
    }
    assert_eq!(work.fullscan_steps, 0);
    if duplicate {
        assert!(writes.is_empty());
    } else {
        for (read_key, width, prefix) in [(header[0].0, 46, AGGREGATE), (slot[0].0, 24, SLOT)] {
            let written = writes
                .iter()
                .find(|(key, _)| key.key.starts_with(prefix))
                .unwrap();
            assert_eq!(
                (written.0.key.as_slice(), written.1),
                (read_key, Some(width))
            );
        }
    }
    publish(group, &index.to_string());
    (fuel.consumed, work)
}

#[test]
fn nonterminal_callbacks_do_fixed_point_work_on_cold_sqlite() {
    // Fuel, read records/bytes, written records/bytes, and SQLite VM steps.
    let expected = [
        (13, 34, 1274, 16, 523, 1427),
        (9, 27, 1050, 0, 0, 483),
        (10, 27, 1034, 4, 207, 619),
        (9, 26, 1011, 0, 0, 466),
    ];
    for count in [1024, 8192] {
        let fixture = Fixture::new();
        build(&fixture, count);
        let actual = [
            probe(&fixture, 0, "ready"),
            probe(&fixture, 1, "0"),
            probe(&fixture, 2, "1"),
            probe(&fixture, 3, "2"),
        ];
        assert_eq!(
            actual.map(|(fuel, work)| (
                fuel,
                work.read_records,
                work.read_bytes,
                work.written_records,
                work.written_bytes,
                work.vm_steps,
            )),
            expected,
            "{count} inputs per aggregate"
        );
    }
}
