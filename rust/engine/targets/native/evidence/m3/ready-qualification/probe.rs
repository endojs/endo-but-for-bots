#![cfg(feature = "native-delivery")]

use endo::ironhorse_delivery::{DeliveryMachine, Error, Limits, Program};
use ironhorse_snapshot::store::{HeapStore, MemoryStore, StoreError};
use ironhorse_store_sqlite::SqliteHeapStore;
use ironhorse_vm::DeliveryControl;
use std::sync::{atomic::AtomicBool, Arc};

#[path = "ready_qualification_unlocked.rs"]
mod unlocked;

const FUEL: u64 = 10_000_000;
const SEED: &str = r#"
    globalThis.retained = null;
    JSON.parse('{"earlierInstallerReplay":0}');
"#;
const READ: &str = r#"
    const bytes = new Uint8Array(2);
    const keys = Object.keys(retained);
    bytes[0] = keys.length;
    bytes[1] = keys.length ? retained[keys[keys.length - 1]] : 0;
    emit(bytes);
"#;

fn fixture(count: usize, site: &str) -> String {
    let names = (0..count)
        .map(|i| format!(r#""installerReplayProperty{i}":{i}"#))
        .collect::<Vec<_>>()
        .join(",");
    let parse = format!("retained = JSON.parse('{{{names}}}');");
    let transfer = match site {
        "source-miss" => format!("{parse} const out = new Uint8Array({{ 0: 7, length: 1 }});"),
        "acquired-next" => format!(
            "const out = new Uint8Array({{ [Symbol.iterator]() {{
                {parse} return [7][Symbol.iterator]();
            }} }});"
        ),
        "intrinsic-array" => format!("{parse} const out = new Uint8Array([7]);"),
        _ => unreachable!(),
    };
    // A read of an existing computed name goes through the general installer.
    // Acquiring the iterator must leave the catch-up cache ready for this read.
    let follow = if count == 0 || site == "source-miss" {
        String::new()
    } else {
        format!(
            "if (retained['installerReplayProperty' + {}] !== {}) throw 1;",
            count - 1,
            count - 1
        )
    };
    format!(
        "const bytes = new Uint8Array(1);
        {transfer}
        {follow}
        bytes[0] = out[0];
        emit(bytes);"
    )
}

fn seed<S: HeapStore>(store: S, program: Program) -> S {
    let mut machine = DeliveryMachine::create(store, program, Limits::default(), b"").unwrap();
    machine.deliver(1, "seed", FUEL).unwrap();
    machine.publish([1; 16], b"seed").unwrap();
    machine.into_store()
}

fn check<S: HeapStore>(
    mut machine: DeliveryMachine<S>,
    resume: impl Fn(S) -> DeliveryMachine<S>,
    count: u8,
) -> (u64, u128, u128) {
    let seed = machine.committed().unwrap();
    println!("phase funded");
    let funded = machine.deliver(2, "measure", FUEL).unwrap();
    assert_eq!(machine.committed().unwrap(), seed);

    println!("phase one-short");
    machine = resume(machine.into_store());
    let refused = machine.deliver(2, "measure", funded.whole - 1).unwrap_err();
    let Error::Fuel {
        attempted_raw,
        attempted_whole,
        last_settled_raw,
        remaining: 0,
    } = refused
    else {
        panic!("expected first fuel crossing, got {refused:?}");
    };
    assert_eq!(attempted_whole, Some(funded.whole));
    assert!(last_settled_raw >> 16 < funded.whole);
    println!("refusal attempted={attempted_raw:?} settled={last_settled_raw}");
    assert_eq!(machine.committed().unwrap(), seed);

    println!("phase dispatch-bound");
    assert!(matches!(
        machine.deliver_controlled(
            2,
            "measure",
            FUEL,
            DeliveryControl {
                max_dispatches: Some(2),
                ..DeliveryControl::default()
            },
        ),
        Err(Error::Engine("dispatch bound exceeded"))
    ));
    assert_eq!(machine.committed().unwrap(), seed);

    println!("phase cold-exact");
    machine = resume(machine.into_store());
    assert_eq!(machine.committed().unwrap(), seed);
    let exact = machine.deliver(2, "measure", funded.whole).unwrap();
    assert_eq!(exact.raw, funded.raw);
    assert_eq!(exact.whole, funded.whole);
    assert_eq!(exact.remaining, 0);

    println!("phase private-recovery");
    assert!(matches!(
        machine.deliver(3, "trigger", 0),
        Err(Error::Fuel { .. })
    ));
    let usage = machine.usage();
    assert_eq!(usage.replay_executions, 1);
    assert_eq!(usage.replay_raw, u128::from(exact.raw));
    assert_eq!(machine.committed().unwrap(), seed);
    machine.publish([2; 16], b"replayed prefix").unwrap();
    let published = machine.committed().unwrap();
    assert_eq!(published.frontier, 2);
    let output = &published.pending.last().unwrap().effects;
    assert_eq!(output.len(), 1);
    assert_eq!(output[0].tag, 7);
    assert_eq!(output[0].bytes, [7]);

    println!("phase cold-post-publication");
    let mut machine = resume(machine.into_store());
    assert_eq!(machine.committed().unwrap(), published);
    machine.deliver(3, "read", FUEL).unwrap();
    machine.publish([3; 16], b"reopened read").unwrap();
    let observed = machine.committed().unwrap();
    assert_eq!(observed.frontier, 3);
    let output = &observed.pending.last().unwrap().effects;
    assert_eq!(output.len(), 1);
    assert_eq!(output[0].tag, 7);
    assert_eq!(output[0].bytes, [count, count.saturating_sub(1)]);
    println!(
        "result raw={} whole={} replay_gross={} replay_dispatches={} conversion=[7] reopened=[{count},{}]",
        exact.raw, exact.whole, usage.replay_gross_raw, usage.replay_dispatches,
        count.saturating_sub(1),
    );
    (exact.raw, usage.replay_gross_raw, usage.replay_dispatches)
}

#[test]
fn cold_installer_prefix_replay() {
    for count in [0, 1, 32, 128] {
        for site in ["source-miss", "acquired-next", "intrinsic-array"] {
            let measure = fixture(count, site);
            let (_, names) = ironhorse_compile::compile_atoms(&measure).unwrap();
            assert!(!ironhorse_vm::parse_symbols(&names)
                .iter()
                .any(|name| name.as_str() == Some("next")));
            let entries = [
                ("seed", SEED),
                ("measure", measure.as_str()),
                ("trigger", "0;"),
                ("read", READ),
            ];
            let program = || Program::compile_combined_lookup(&entries, 7).unwrap();
            println!("case store=memory site={site} names={count}");
            let memory_resume =
                |store| DeliveryMachine::resume(store, program(), Limits::default()).unwrap();
            let memory = seed(MemoryStore::new(), program());
            let receipt = check(memory_resume(memory), memory_resume, count as u8);

            println!("case store=sqlite site={site} names={count}");
            let dir = tempfile::tempdir().unwrap();
            let db = dir.path().join("installer.sqlite");
            let profile = program().profile();
            let open = || SqliteHeapStore::open_publication(&db, profile).unwrap();
            let sqlite_resume = |store| {
                drop(store);
                DeliveryMachine::resume(open(), program(), Limits::default()).unwrap()
            };
            let sqlite = seed(open(), program());
            assert_eq!(
                check(sqlite_resume(sqlite), sqlite_resume, count as u8),
                receipt
            );
        }
    }
}

#[test]
fn cancellation_after_acquiring_iterator() {
    let measure = fixture(32, "acquired-next");
    let entries = [("seed", SEED), ("measure", measure.as_str())];
    let program = || Program::compile_combined_lookup(&entries, 7).unwrap();
    let store = seed(MemoryStore::new(), program());
    let mut machine = DeliveryMachine::resume(store, program(), Limits::default()).unwrap();
    let committed = machine.committed().unwrap();
    let cancellation = Arc::new(AtomicBool::new(false));
    let control = DeliveryControl {
        cancellation: Some(Arc::clone(&cancellation)),
        ..DeliveryControl::default()
    };
    assert!(matches!(
        machine.deliver_controlled(2, "measure", FUEL, control),
        Err(Error::Cancelled)
    ));
    assert!(cancellation.load(std::sync::atomic::Ordering::Relaxed));
    assert_eq!(machine.committed().unwrap(), committed);
    let raw = machine.deliver(2, "measure", FUEL).unwrap().raw;
    machine.publish([2; 16], b"retry").unwrap();
    let published = machine.committed().unwrap();
    assert_eq!(published.frontier, 2);
    assert_eq!(published.pending.last().unwrap().effects[0].bytes, [7]);
    println!("cancellation retry_raw={raw} frontier=2");
}

#[test]
fn refuse_sqlite_profile_from_the_other_build() {
    let Some(path) = std::env::var_os("IH_READY_PROFILE_DB") else {
        return;
    };
    let program = || Program::compile_combined_lookup(&[("seed", SEED)], 7).unwrap();
    let open = || SqliteHeapStore::open_publication(&path, program().profile());
    match std::env::var("IH_READY_PROFILE_MODE").as_deref() {
        Ok("write") => {
            let store = seed(open().unwrap(), program());
            let reader = DeliveryMachine::resume(store, program(), Limits::default()).unwrap();
            assert_eq!(reader.committed().unwrap().frontier, 1);
            println!("profile retained_reader_frontier=1");
        }
        Ok("refuse") => {
            let refusal = match open() {
                Err(error) => error,
                Ok(_) => panic!("the candidate reader opened the retained profile"),
            };
            assert_eq!(
                refusal,
                StoreError::Unsupported("incompatible native publication profile"),
            );
            println!("profile foreign_reader_refused=true boundary=sqlite-open");
        }
        option => panic!("unknown profile control: {option:?}"),
    }
}

#[test]
fn nested_iteration_after_guest_edits_on_cold_memories() {
    const NESTED: &str = r#"
        let observed = 0;
        let nested = 0;
        let nextCalls = 0;
        const iterator = { next() { throw 1; } };
        const source = { [Symbol.iterator]() {
            delete iterator.next;
            Object.defineProperty(iterator, "next", {
                get() {
                    if (this !== iterator) throw 2;
                    observed += 1;
                    nested = new Uint8Array([3])[0];
                    return function () {
                        if (this !== iterator) throw 3;
                        return nextCalls++ ? { done: true } : { done: false, value: 7 };
                    };
                }
            });
            JSON.parse('{"readyNestedPending":0}');
            return iterator;
        }};
        const conversion = new Uint8Array(source);
        const bytes = new Uint8Array(3);
        bytes[0] = conversion[0];
        bytes[1] = observed;
        bytes[2] = nested;
        emit(bytes);
    "#;
    for (kind, prefix) in [
        ("none", ""),
        (
            "closures",
            r#"
            globalThis.readyHistory = [];
            for (let i = 0; i < 96; ++i) readyHistory.push(() => i);
        "#,
        ),
        (
            "objects",
            r#"
            globalThis.readyHistory = [];
            for (let i = 0; i < 384; ++i) readyHistory.push({ item: i });
        "#,
        ),
    ] {
        let source = format!("{prefix}{SEED}");
        let entries = [("seed", source.as_str()), ("nested", NESTED)];
        let program = || Program::compile_combined_lookup(&entries, 7).unwrap();
        let store = seed(MemoryStore::new(), program());
        println!("history case={kind} phase=cold");
        let mut machine = DeliveryMachine::resume(store, program(), Limits::default()).unwrap();
        let raw = machine.deliver(2, "nested", FUEL).unwrap().raw;
        machine.publish([2; 16], b"nested").unwrap();
        let published = machine.committed().unwrap();
        assert_eq!(
            published.pending.last().unwrap().effects[0].bytes,
            [7, 1, 3]
        );
        println!("history result={kind} raw={raw} emitted=[7,1,3]");
    }
}
