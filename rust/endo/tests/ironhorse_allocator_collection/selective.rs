use super::*;
use ironhorse_store_sqlite::trial_map::TrialReadCounts;

const PROOF: &str = "native-publication:ordered-free-inventory:v1";

const SELECTIVE_SCRIPTS: &[(&str, &str)] = &[
    ("clear", "m.clear(); m.set(-1, 41);"),
    ("point", "if (m.get(-1) !== 41) throw 91; emit(marker);"),
    ("arithmetic", "if (6 * 7 !== 42) throw 92; emit(marker);"),
    ("fail", "0;"),
    (
        "reuse",
        r#"
        globalThis.probe = new Map();
        probe.set(1, 7);
        emit(new Uint8Array([probe.get(1), weak.deref() === undefined]));
        "#,
    ),
];

fn program(size: usize) -> Program {
    Program::compile_allocator_collection(SELECTIVE_SCRIPTS, TAG, &allocator_initializer(size))
        .unwrap()
}

#[derive(Clone, Copy, Debug)]
enum Phase {
    Attach,
    Point,
    Arithmetic,
    Allocate,
    Replay,
    Collect,
}

#[derive(Debug, PartialEq, Eq)]
struct WakeResult {
    receipt: Option<DeliveryReceipt>,
    remaining: usize,
    owner: Option<u32>,
}

fn wake(
    path: &Path,
    size: usize,
    phase: Phase,
    before: &PublicationSnapshot,
    ordered: &[u32],
    slot_count: u32,
) -> (WakeResult, TrialReadCounts, bool) {
    let program = program(size);
    let profile = program.profile();
    let store = SqliteHeapStore::open_allocator_collection_publication(path, profile).unwrap();
    let mut machine = DeliveryMachine::resume_indexed(store, program, Limits::default()).unwrap();
    assert_eq!(machine.committed().unwrap(), *before);

    let mut successor = None;
    let receipt = match phase {
        Phase::Attach => None,
        Phase::Point | Phase::Arithmetic => {
            let script = if matches!(phase, Phase::Point) {
                "point"
            } else {
                "arithmetic"
            };
            let receipt = machine.deliver(3, script, FUEL).unwrap();
            successor = Some(settle(&mut machine, 3, 3, &[MARKER]));
            Some(receipt)
        }
        Phase::Allocate | Phase::Replay => {
            let receipt = machine.deliver(3, "reuse", FUEL).unwrap();
            if matches!(phase, Phase::Replay) {
                assert!(matches!(
                    machine.deliver(4, "fail", 0),
                    Err(Error::Fuel { .. })
                ));
                assert_eq!(machine.committed().unwrap(), *before);
                let usage = machine.usage();
                assert_eq!(usage.replay_executions, 1);
                assert_eq!(usage.replay_raw, u128::from(receipt.raw));
            }
            successor = Some(settle(&mut machine, 3, 3, &[PROBE]));
            Some(receipt)
        }
        Phase::Collect => {
            let receipt = machine.collect(3, FUEL).unwrap();
            successor = Some(settle(&mut machine, 3, 3, &[]));
            Some(receipt)
        }
    };

    let store = machine.into_store();
    let counts = store.trial_read_counts();
    store.close().unwrap();

    // Verify on a distinct connection so the audit cannot warm the measurement.
    let store = SqliteHeapStore::open_allocator_collection_publication(path, profile).unwrap();
    let after = successor.as_ref().unwrap_or(before);
    assert_eq!(store.read_publication(profile).unwrap(), *after);
    if successor.is_some() {
        assert_eq!(after.last_proof.as_ref().unwrap().expected, before.head);
    }
    let manifest = store.manifest().unwrap();
    let qualified = store.has_verified_free_inventory(&manifest).unwrap();
    let remaining = manifest.free_len as usize;
    assert_eq!(manifest.slot_count, slot_count);
    let owner = match phase {
        Phase::Allocate | Phase::Replay => {
            assert!(remaining < ordered.len());
            let owner = probe_owner(&store);
            assert_eq!(Some(owner), ordered.last().copied());
            Some(owner)
        }
        _ => {
            assert_eq!(remaining, ordered.len());
            None
        }
    };
    assert_eq!(packed_free(&store), ordered[..remaining]);
    store.close().unwrap();
    (
        WakeResult {
            receipt,
            remaining,
            owner,
        },
        counts,
        qualified,
    )
}

fn seed(path: &Path, size: usize) -> (PublicationSnapshot, Vec<u32>, u32) {
    let program = program(size);
    let profile = program.profile();
    let store = SqliteHeapStore::create_allocator_collection_publication(path, profile).unwrap();
    let mut machine =
        DeliveryMachine::create_indexed(store, program, Limits::default(), b"wake").unwrap();
    machine.deliver(1, "clear", FUEL).unwrap();
    settle(&mut machine, 1, 1, &[]);
    machine.collect(2, FUEL).unwrap();
    let before = settle(&mut machine, 2, 2, &[]);
    let store = machine.into_store();
    let ordered = packed_free(&store);
    let slot_count = store.manifest().unwrap().slot_count;
    store.close().unwrap();
    (before, ordered, slot_count)
}

fn compare(size: usize, cross: bool, phases: &[Phase]) {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("input.db");
    let (before, ordered, slot_count) = seed(&input, size);

    let segments = ordered.len().div_ceil(FREE_SEG_ENTRIES as usize);
    assert!(ordered.len() >= 4 * size);
    for &phase in phases {
        let fast = dir.path().join("selective.db");
        let eager = dir.path().join("eager.db");
        std::fs::copy(&input, &fast).unwrap();
        std::fs::copy(&input, &eager).unwrap();
        let raw = rusqlite::Connection::open(&eager).unwrap();
        let removed = raw
            .execute("DELETE FROM meta WHERE key = ?1", [PROOF])
            .unwrap();
        assert_eq!(removed, 1);
        raw.close().unwrap();

        let (expected, eager_counts, eager_qualified) =
            wake(&eager, size, phase, &before, &ordered, slot_count);
        let (actual, fast_counts, fast_qualified) =
            wake(&fast, size, phase, &before, &ordered, slot_count);
        assert!(!eager_qualified);
        assert!(fast_qualified);
        println!("size={size} phase={phase:?} slot_count={slot_count} inventory={} eager={eager_counts:?} selective={fast_counts:?} result={actual:?}", ordered.len());
        assert_eq!(actual, expected);
        assert!(eager_counts.free_segments_read >= segments as u64);
        assert!(eager_counts.free_segment_bytes_read >= (4 * ordered.len()) as u64);
        if matches!(phase, Phase::Point) {
            assert_eq!(
                (
                    fast_counts.key_reads,
                    fast_counts.rows,
                    fast_counts.full_scan_steps
                ),
                (1, 1, 0)
            );
        }
        if matches!(phase, Phase::Attach | Phase::Point | Phase::Arithmetic) {
            assert_eq!(
                (
                    fast_counts.free_membership_rows_deleted,
                    fast_counts.free_membership_rows_inserted
                ),
                (0, 0)
            );
            assert!(fast_counts.free_membership_probes > 0);
            // The no-allocation fixtures use 5,067 probes in release and
            // up to 7,692 in debug. The bound covers both builds at either scale.
            assert!(fast_counts.free_membership_probes <= 8_192);
            assert_eq!(
                (
                    fast_counts.free_segments_read,
                    fast_counts.free_segment_bytes_read
                ),
                (0, 0)
            );
            assert_eq!(fast_counts.free_segment_memberships_read, 0);
        }
        if matches!(phase, Phase::Allocate | Phase::Replay) {
            let taken = segments - (actual.remaining / FREE_SEG_ENTRIES as usize);
            assert_eq!(taken, if cross { 2 } else { 1 });
            let resumes = if matches!(phase, Phase::Replay) { 2 } else { 1 };
            assert_eq!(fast_counts.free_segments_read, (resumes * taken) as u64);
            let tail = ordered.len() - (segments - taken) * FREE_SEG_ENTRIES as usize;
            assert_eq!(
                fast_counts.free_segment_bytes_read,
                (4 * resumes * tail) as u64
            );
            assert_eq!(
                fast_counts.free_segment_memberships_read,
                (resumes * tail) as u64
            );
        }
        if matches!(phase, Phase::Collect) {
            assert!(fast_counts.free_segments_read >= segments as u64);
        }

        std::fs::remove_file(&fast).unwrap();
        std::fs::remove_file(&eager).unwrap();
    }
}

#[test]
fn selective_free_inventory_small() {
    compare(
        4_097,
        false,
        &[
            Phase::Attach,
            Phase::Point,
            Phase::Arithmetic,
            Phase::Allocate,
        ],
    );
}

#[test]
#[ignore = "million-entry cold allocator inventory, use a release build"]
fn selective_free_inventory_million() {
    // This size leaves three IDs in the final 4,096-ID segment. Reuse takes five.
    compare(
        1_000_445,
        true,
        &[
            Phase::Attach,
            Phase::Point,
            Phase::Arithmetic,
            Phase::Allocate,
            Phase::Replay,
            Phase::Collect,
        ],
    );
}

#[test]
fn selective_free_inventory_rejects_damaged_tail_and_free_owner() {
    use ironhorse_snapshot::{SnapshotError, StoreError};

    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("input.db");
    let damaged = dir.path().join("damaged.db");
    let (before, ordered, slot_count) = seed(&input, SMALL);
    let profile = program(SMALL).profile();

    std::fs::copy(&input, &damaged).unwrap();
    let raw = rusqlite::Connection::open(&damaged).unwrap();
    assert_eq!(
        raw.execute(
            "UPDATE meta SET value = zeroblob(length(value)) WHERE key = ?1",
            [PROOF],
        )
        .unwrap(),
        1
    );
    raw.close().unwrap();
    let (_, counts, qualified) = wake(
        &damaged,
        SMALL,
        Phase::Arithmetic,
        &before,
        &ordered,
        slot_count,
    );
    assert!(!qualified);
    assert_eq!(
        counts.free_segments_read,
        ordered.len().div_ceil(FREE_SEG_ENTRIES as usize) as u64,
    );
    std::fs::remove_file(&damaged).unwrap();

    let tail = (ordered.len() - 1) / FREE_SEG_ENTRIES as usize;
    let mut original: Vec<u8> = ordered[tail * FREE_SEG_ENTRIES as usize..]
        .iter()
        .flat_map(|entry| entry.to_be_bytes())
        .collect();
    let mut invalid_id = original.clone();
    invalid_id[..4].copy_from_slice(&u32::MAX.to_be_bytes());
    let mut duplicate = original.clone();
    duplicate[..4].copy_from_slice(&original[4..8]);
    original.pop().unwrap();

    for (label, bytes) in [
        ("out of range", invalid_id),
        ("duplicate", duplicate),
        ("wrong width", original),
    ] {
        std::fs::copy(&input, &damaged).unwrap();
        let raw = rusqlite::Connection::open(&damaged).unwrap();
        assert_eq!(
            raw.execute(
                "UPDATE free_segs SET bytes = ?1 WHERE seg = ?2",
                rusqlite::params![bytes, tail],
            )
            .unwrap(),
            1
        );
        raw.close().unwrap();
        let store =
            SqliteHeapStore::open_allocator_collection_publication(&damaged, profile).unwrap();
        let mut machine = DeliveryMachine::resume_indexed(store, program(SMALL), Limits::default())
            .expect("attachment does not inspect order");
        let result = machine.deliver(3, "reuse", FUEL);
        assert!(
            matches!(
                result,
                Err(Error::Store(StoreError::RowLength { .. }))
                    | Err(Error::Store(StoreError::Snapshot(SnapshotError::Corrupt(
                        _
                    ))))
            ),
            "{label}: {result:?}"
        );
        assert_eq!(machine.usage().inputs, 0);
        assert_eq!(machine.committed().unwrap(), before);
        machine.into_store().close().unwrap();
        std::fs::remove_file(&damaged).unwrap();
    }

    let store = SqliteHeapStore::open_allocator_collection_publication(&input, profile).unwrap();
    let owner = store.mutable_map_directory().unwrap().0[0].owner;
    store.close().unwrap();
    let raw = rusqlite::Connection::open(&input).unwrap();
    assert_eq!(
        raw.execute(
            "INSERT INTO trial_free_slot (slot, seg) VALUES (?1, 0)",
            [owner]
        )
        .unwrap(),
        1
    );
    raw.close().unwrap();
    let store = SqliteHeapStore::open_allocator_collection_publication(&input, profile).unwrap();
    assert!(matches!(
        DeliveryMachine::resume_indexed(store, program(SMALL), Limits::default()),
        Err(Error::Store(StoreError::Snapshot(SnapshotError::Corrupt(
            _
        ))))
    ));
}

const POINT_CHILD: &str = "selective::selective_free_inventory_point_child";
const POINT_DB: &str = "IRONHORSE_ALLOCATOR_POINT_DB";
const POINT_SIZE: &str = "IRONHORSE_ALLOCATOR_POINT_SIZE";
const POINT_MARKER: &str = "IRONHORSE_ALLOCATOR_POINT_MARKER";

#[test]
#[ignore = "entry point for a fresh allocator point subprocess"]
fn selective_free_inventory_point_child() {
    let Some(path) = std::env::var_os(POINT_DB) else {
        return;
    };
    let size = std::env::var(POINT_SIZE).unwrap().parse().unwrap();
    let expected = [std::env::var(POINT_MARKER).unwrap().parse().unwrap()];
    let program = program(size);
    let profile = program.profile();
    let store =
        SqliteHeapStore::open_allocator_collection_publication(Path::new(&path), profile).unwrap();
    let mut machine = DeliveryMachine::resume_indexed(store, program, Limits::default()).unwrap();
    let predecessor = machine.committed().unwrap();
    assert_eq!(predecessor.frontier, 2);
    let receipt = machine.deliver(3, "point", FUEL).unwrap();
    let committed = settle(&mut machine, 3, 3, &[&expected]);
    assert_eq!(
        committed.last_proof.as_ref().unwrap().expected,
        predecessor.head
    );

    let store = machine.into_store();
    let counts = store.trial_read_counts();
    let authoritative = store.read_publication(profile).unwrap();
    assert_eq!(authoritative, committed);
    store.close().unwrap();
    let output = &authoritative.pending.last().unwrap().effects;
    println!("allocator-point receipt={receipt:?} output={output:?}");
    println!(
        "allocator-point counters={} {} {} {} {} {} {} {}",
        counts.key_reads,
        counts.rows,
        counts.free_segments_read,
        counts.free_segment_bytes_read,
        counts.free_membership_probes,
        counts.free_segment_memberships_read,
        counts.free_membership_rows_deleted,
        counts.free_membership_rows_inserted,
    );
    println!("allocator-point detail={counts:?}");
}

fn point_child(path: &Path, size: usize) -> (String, [u64; 8]) {
    use std::io::ErrorKind;
    use std::process::Command;

    let exe = std::env::current_exe().unwrap();
    let arguments = ["--exact", POINT_CHILD, "--ignored", "--nocapture"];
    let settings = [
        (POINT_DB, path.as_os_str().to_os_string()),
        (POINT_SIZE, size.to_string().into()),
        (POINT_MARKER, MARKER[0].to_string().into()),
    ];

    // posix_spawn and wait4 measure the Rust child alone. Darwin reports bytes
    // and Linux reports KiB. The correctness gate can also run without Python.
    let measured = if cfg!(any(target_os = "macos", target_os = "linux")) {
        Command::new("python3")
            .args([
                "-c",
                "import os, sys, time\n\
                 start = time.perf_counter_ns()\n\
                 pid = os.posix_spawn(sys.argv[1], sys.argv[1:], os.environ)\n\
                 _, status, usage = os.wait4(pid, 0)\n\
                 scale = 1 if sys.platform == 'darwin' else 1024\n\
                 print('peak_rss_bytes=' + str(usage.ru_maxrss * scale), file=sys.stderr)\n\
                 print(f'child_elapsed_ns={time.perf_counter_ns() - start} user_s={usage.ru_utime} system_s={usage.ru_stime} input_blocks={usage.ru_inblock} output_blocks={usage.ru_oublock}', file=sys.stderr)\n\
                 sys.exit(os.waitstatus_to_exitcode(status))",
            ])
            .arg(&exe)
            .args(arguments)
            .envs(settings.clone())
            .output()
    } else {
        Err(ErrorKind::NotFound.into())
    };
    let output = match measured {
        Err(error) if error.kind() == ErrorKind::NotFound => Command::new(exe)
            .args(arguments)
            .envs(settings)
            .output()
            .unwrap(),
        result => result.unwrap(),
    };
    let stdout = String::from_utf8(output.stdout).unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(output.status.success(), "{stdout}\n{stderr}");
    // The enclosing native gate counts the harness run. Retain the child's
    // observations without nesting a second harness transcript in its output.
    for line in stdout
        .lines()
        .filter(|line| line.starts_with("allocator-point "))
    {
        println!("{line}");
    }
    print!("{stderr}");

    let receipt = stdout
        .lines()
        .find_map(|line| line.strip_prefix("allocator-point receipt="))
        .unwrap()
        .to_owned();
    let counters = stdout
        .lines()
        .find_map(|line| line.strip_prefix("allocator-point counters="))
        .unwrap()
        .split_whitespace()
        .map(|value| value.parse::<u64>().unwrap())
        .collect::<Vec<_>>()
        .try_into()
        .unwrap();
    (receipt, counters)
}

fn compare_fresh_process(size: usize) {
    let dir = tempfile::tempdir().unwrap();
    let qualified = dir.path().join("qualified.db");
    let eager = dir.path().join("eager.db");
    let (_, order, _) = seed(&qualified, size);
    let inventory = order.len() as u64;
    drop(order);
    let segments = inventory.div_ceil(u64::from(FREE_SEG_ENTRIES));
    std::fs::copy(&qualified, &eager).unwrap();
    let raw = rusqlite::Connection::open(&eager).unwrap();
    assert_eq!(
        raw.execute("DELETE FROM meta WHERE key = ?1", [PROOF])
            .unwrap(),
        1
    );
    raw.close().unwrap();

    println!("fresh process size={size} inventory={inventory} qualified");
    let (qualified_receipt, qualified_counts) = point_child(&qualified, size);
    println!("fresh process size={size} inventory={inventory} eager");
    let (eager_receipt, eager_counts) = point_child(&eager, size);
    assert_eq!(qualified_receipt, eager_receipt);
    let probes = qualified_counts[4];
    // Same no-allocation point budget as in the in-process witness.
    assert!((1..=8_192).contains(&probes));
    assert_eq!(qualified_counts, [1, 1, 0, 0, probes, 0, 0, 0]);
    assert_eq!(eager_counts, [1, 1, segments, 4 * inventory, 0, 0, 0, 0]);
}

#[test]
fn selective_free_inventory_fresh_process_small() {
    compare_fresh_process(SMALL);
}

#[test]
#[ignore = "million-entry cold allocator inventory, use a release build"]
fn selective_free_inventory_fresh_process_million() {
    compare_fresh_process(MILLION);
}
