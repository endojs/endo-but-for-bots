#![cfg(feature = "native-delivery")]

use endo::ironhorse_delivery::{DeliveryMachine, Error, Limits, Program};
use ironhorse_snapshot::store::{HeapStore, MemoryStore, SmallState};
use ironhorse_store_sqlite::SqliteHeapStore;

const FUEL: u64 = 1_000_000_000;
const KNOWN: &str = "emit(new Uint8Array([relinkStable.oldMarker]));";
const NOVEL: &str = "relinkStable.zzRelinkNovel = 29; emit(new Uint8Array([relinkStable.oldMarker, relinkStable.zzRelinkNovel]));";
const REPEATED: &str = r#"
    // RELINK_DUPLICATE_ATOM
    relinkStable.zzRelinkNovel = 29;
    relinkStable.zzSurrogateMarker = 31;
    (() => emit(new Uint8Array([relinkStable.oldMarker, relinkStable.zzRelinkNovel, relinkStable.zzSurrogateMarker])))();
"#;

fn seed(count: usize, width: usize) -> String {
    format!(
        r#"
        globalThis.relinkStable = {{oldMarker: 7}};
        const pad = 'z'.repeat({width});
        for (let i=0; i<{count}; i++) JSON.parse('{{"historyWitness' + pad + i + '":0}}');
        "#
    )
}

fn run<S: HeapStore>(
    store: S,
    open: impl FnOnce(S) -> S,
    backend: &str,
    count: usize,
    width: usize,
    case: &str,
    work: &str,
    bytes: &[u8],
) {
    let seed = seed(count, width);
    let second = work.replace("zzRelinkNovel", "zzRelinkSecond");
    let warm_work = if case == "threshold" {
        second.as_str()
    } else {
        work
    };
    let catalog = || {
        Program::compile_combined_lookup(
            &[
                ("seed", &seed),
                ("work", work),
                ("warm", warm_work),
                ("fail", "0;"),
            ],
            7,
        )
        .unwrap()
    };
    let limits = Limits::default();
    println!("fixture store={backend} count={count} width={width} artifact={case}");
    let mut machine = DeliveryMachine::create(store, catalog(), limits, b"").unwrap();
    machine.deliver(1, "seed", FUEL).unwrap();
    machine.publish([1; 16], b"seed").unwrap();
    let seed_state = machine.committed().unwrap();
    println!("phase restore");
    let store = open(machine.into_store());
    let mut machine = DeliveryMachine::resume(store, catalog(), limits).unwrap();
    assert_eq!(machine.committed().unwrap(), seed_state);
    println!("phase funded");
    let funded = machine.deliver(2, "work", FUEL).unwrap();

    machine.abort().unwrap();
    println!("phase one-short");
    let err = machine.deliver(2, "work", funded.whole - 1).unwrap_err();
    assert!(matches!(err, Error::Fuel { .. }));
    println!("refusal {err:?}");
    println!("phase exact");
    let exact = machine.deliver(2, "work", funded.whole).unwrap();
    assert_eq!(
        (exact.raw, exact.whole, exact.remaining),
        (funded.raw, funded.whole, 0)
    );
    println!("phase repeated-warm");
    let warm = machine.deliver(3, "warm", FUEL).unwrap();
    println!("phase replay");
    assert!(matches!(
        machine.deliver(4, "fail", 0),
        Err(Error::Fuel { .. })
    ));
    let usage = machine.usage();
    assert_eq!(usage.replay_executions, 2);
    assert_eq!(
        usage.replay_raw,
        u128::from(exact.raw) + u128::from(warm.raw)
    );
    assert_eq!(machine.committed().unwrap(), seed_state);
    machine.publish([2; 16], b"replayed").unwrap();
    let state = machine.committed().unwrap();
    assert_eq!(state.frontier, 3);
    let effects = &state.pending.last().unwrap().effects;
    assert_eq!(effects.len(), 2);
    assert!(effects
        .iter()
        .all(|effect| effect.bytes == bytes && effect.tag == 7));
    println!("result frontier={} first={} whole={} warm={} replay={} gross={} dispatches={} output={bytes:?}",
        state.frontier, exact.raw, exact.whole, warm.raw, usage.replay_raw, usage.replay_gross_raw,
        usage.replay_dispatches);
    let store = machine.into_store();
    let persisted = SmallState::decode(&store.read_small_state().unwrap()).unwrap();
    let floor = persisted
        .name_floor
        .map_or(persisted.names.len(), |floor| floor as usize);
    assert_eq!(
        floor,
        persisted.names.len(),
        "published name floor must cover the relink backlog"
    );
    println!("persisted floor={floor} table={}", persisted.names.len());
}

#[test]
fn native_relink_fixed_artifact_historical_scaling() {
    if std::env::var_os("IH_RELINK_SKIP_INSTALL").is_some() {
        run(
            MemoryStore::new(),
            |store| store,
            "memory",
            512,
            0,
            "known",
            KNOWN,
            &[7],
        );
        return;
    }
    let cases: &[(&str, &str, &[u8])] = &[
        ("known", KNOWN, &[7]),
        ("novel", NOVEL, &[7, 29]),
        ("repeated", REPEATED, &[7, 29, 31]),
    ];
    for (count, width) in [(0, 0), (512, 0), (4096, 0), (512, 256), (4096, 256)] {
        for &(case, work, output) in cases {
            run(
                MemoryStore::new(),
                |store| store,
                "memory",
                count,
                width,
                case,
                work,
                output,
            );
        }
    }
    run(
        MemoryStore::new(),
        |store| store,
        "memory",
        424,
        0,
        "threshold",
        NOVEL,
        &[7, 29],
    );
    for &(case, work, output) in cases {
        let count = 4096;
        let width = 256;
        let seed = seed(count, width);
        let program = Program::compile_combined_lookup(
            &[
                ("seed", &seed),
                ("work", work),
                ("warm", work),
                ("fail", "0;"),
            ],
            7,
        )
        .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("relink.sqlite");
        let profile = program.profile();
        let open = || SqliteHeapStore::open_publication(&path, profile).unwrap();
        run(
            open(),
            |store| {
                store.close().unwrap();
                open()
            },
            "sqlite",
            count,
            width,
            case,
            work,
            output,
        );
    }
}
