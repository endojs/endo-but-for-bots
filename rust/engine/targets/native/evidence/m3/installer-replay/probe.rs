#![cfg(feature = "native-delivery")]

use endo::ironhorse_delivery::{DeliveryMachine, Error, Limits, Program};
use ironhorse_snapshot::store::{HeapStore, MemoryStore};
use ironhorse_store_sqlite::SqliteHeapStore;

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
    format!(
        "const bytes = new Uint8Array(1);
        {transfer}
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
