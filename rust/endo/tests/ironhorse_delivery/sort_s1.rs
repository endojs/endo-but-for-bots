use endo::ironhorse_delivery::{DeliveryMachine, Error, Limits, Program};
use ironhorse_snapshot::publication::PublicationSnapshot;
use ironhorse_snapshot::store::{HeapStore, MemoryStore, StoreError};
use ironhorse_store_sqlite::SqliteHeapStore;
use ironhorse_vm::DeliveryReceipt;

#[path = "../../../engine/targets/native/fixtures/native-sort-s1/oracle.rs"]
mod oracle;

const TAG: u32 = 7;
const FUNDED: u64 = 1_000_000_000;
const STEP: u64 = 16_384;
const METHODS: [&str; 2] = ["sort", "toSorted"];
const SEED_CURSOR: &[u8] = b"sort seed";

fn catalog(s1: bool, entries: &[(&str, &str)]) -> Program {
    if s1 {
        Program::compile_sort(entries, TAG)
    } else {
        Program::compile(entries, TAG)
    }
    .unwrap()
}

fn staged(
    machine: &mut DeliveryMachine<impl HeapStore>,
    ordinal: u64,
    entry: &str,
    fuel: u64,
) -> DeliveryReceipt {
    let receipt = machine
        .deliver(ordinal, entry, fuel)
        .unwrap_or_else(|error| panic!("{entry} at {ordinal} with budget {fuel}: {error:?}"));
    assert_eq!(receipt.whole, receipt.raw >> 16, "{entry} whole receipt");
    assert_eq!(receipt.remaining, fuel - receipt.whole, "{entry} remaining");
    receipt
}

fn seeded<S: HeapStore>(store: S, program: Program) -> DeliveryMachine<S> {
    let mut machine = DeliveryMachine::create(store, program, Limits::default(), b"").unwrap();
    staged(&mut machine, 1, "seed", FUNDED);
    machine.publish([1; 16], SEED_CURSOR).unwrap();
    machine
}

fn assert_pending(snapshot: &PublicationSnapshot, expected: &[&[u8]]) {
    let actual: Vec<_> = snapshot
        .pending
        .iter()
        .flat_map(|batch| &batch.effects)
        .map(|effect| {
            assert_eq!(effect.tag, TAG);
            effect.bytes.as_slice()
        })
        .collect();
    assert_eq!(actual, expected);
}

fn refusal(
    machine: &mut DeliveryMachine<impl HeapStore>,
    ordinal: u64,
    entry: &str,
    budget: u64,
) -> (u64, u64) {
    let error = machine.deliver(ordinal, entry, budget).unwrap_err();
    let Error::Fuel {
        attempted_raw: Some(attempt),
        attempted_whole: Some(whole),
        last_settled_raw: prior,
        remaining: 0,
    } = error
    else {
        panic!("{entry} at {ordinal} with budget {budget}: {error:?}");
    };
    assert_eq!(whole, attempt >> 16);
    assert!(prior >> 16 <= budget && budget < whole);
    (attempt, prior)
}

fn reopen<S: HeapStore>(store: S, program: Program) -> DeliveryMachine<S> {
    DeliveryMachine::resume(store, program, Limits::default()).unwrap()
}

const READ_DENSE: &str = r#"
    "use strict";
    {
        const mutating = operation === "sort";
        let ok = (ordered === input) === mutating && ordered.length === input.length;
        for (let i = 0; i < input.length; i += 1) {
            const expected = i < input.length / 2 ? low : high;
            const original = i % 2 === 0 ? high : low;
            ok = ok && ordered[i] === expected && input[i] === (mutating ? expected : original);
        }
        emit(new Uint8Array([ok ? 1 : 0]));
    }
"#;

fn dense_price(method: &str, count: usize, units: usize, first_mismatch: bool) -> (u64, u64) {
    let keys = if first_mismatch {
        "globalThis.low = 'a' + prefix; globalThis.high = 'b' + prefix;"
    } else {
        "globalThis.low = prefix + 'a'; globalThis.high = prefix + 'b';"
    };
    let seed = format!(
        r#""use strict"; {{
            const prefix = "p".repeat({} - 1);
            {keys}
            globalThis.operation = "{method}";
            globalThis.input = [];
            for (let i = 0; i < {count}; i += 1) input[i] = i % 2 === 0 ? high : low;
        }}"#,
        units
    );
    let sort = format!(r#""use strict"; globalThis.ordered = input.{method}();"#);
    let entries = [
        ("seed", seed.as_str()),
        ("sort", sort.as_str()),
        ("read", READ_DENSE),
        ("warm", r#""use strict"; 0;"#),
    ];
    let context = format!("{method} count={count} units={units} first_mismatch={first_mismatch}");
    let run = |s1| {
        let program = || catalog(s1, &entries);
        let mut machine = seeded(MemoryStore::new(), program());
        let initial = machine.committed().unwrap();
        let funded = staged(&mut machine, 2, "sort", FUNDED);
        assert!(funded.whole > 0, "{context}");
        assert_eq!(machine.committed().unwrap(), initial, "{context}");
        machine.abort().unwrap();

        // Advance lifetime work without changing the values being sorted. The
        // refusal replays this entry before the exact-budget warm retry.
        let warmup = staged(&mut machine, 2, "warm", FUNDED);
        assert!(warmup.raw > 0);
        let short = funded.whole - 1;
        let warm = refusal(&mut machine, 3, "sort", short);
        assert_eq!(warm.0 >> 16, funded.whole, "{context}");
        assert!(warm.0 <= funded.raw, "{context}");
        assert_eq!(machine.committed().unwrap(), initial, "{context}");
        let warm_exact = staged(&mut machine, 3, "sort", funded.whole);

        let mut machine = reopen(machine.into_store(), program());
        assert_eq!(machine.committed().unwrap(), initial, "{context}");
        assert_eq!(refusal(&mut machine, 2, "sort", short), warm, "{context}");
        assert_eq!(machine.committed().unwrap(), initial, "{context}");
        let exact = staged(&mut machine, 2, "sort", funded.whole);
        assert_eq!(exact, warm_exact, "{context}");
        assert_eq!(
            (exact.raw, exact.whole, exact.remaining),
            (funded.raw, funded.whole, 0)
        );

        machine.publish([2; 16], b"ordered").unwrap();
        let mut machine = reopen(machine.into_store(), program());
        staged(&mut machine, 3, "read", FUNDED);
        machine.publish([3; 16], b"read").unwrap();
        assert_pending(&machine.committed().unwrap(), &[&[1]]);
        funded.raw
    };
    let legacy = run(false);
    let sort_s1 = run(true);
    assert_eq!(
        sort_s1 - legacy,
        oracle::added_raw(count, units),
        "{context}"
    );
    (legacy, sort_s1)
}

#[test]
fn price_matrix() {
    for method in METHODS {
        for count in [64, 256] {
            let mut legacy_price = None;
            for units in [1, 64, 4_096] {
                let end = dense_price(method, count, units, false);
                assert_eq!(*legacy_price.get_or_insert(end.0), end.0);
                if units == 4_096 {
                    assert_eq!(dense_price(method, count, units, true), end);
                }
            }
        }
    }
}

fn control_raw(s1: bool, script: &str, expected: &[u8]) -> u64 {
    trace_control_raw(s1, script, &[expected])
}

fn trace_control_raw(s1: bool, script: &str, expected: &[&[u8]]) -> u64 {
    let program = catalog(s1, &[("case", script)]);
    let mut machine =
        DeliveryMachine::create(MemoryStore::new(), program, Limits::default(), b"").unwrap();
    let raw = staged(&mut machine, 1, "case", FUNDED).raw;
    machine.publish([1; 16], b"case").unwrap();
    assert_pending(&machine.committed().unwrap(), expected);
    raw
}

#[test]
fn observable_coercions() {
    for method in METHODS {
        for (label, script, expected) in oracle::controls(method) {
            let steps = match label {
                "getters" | "fallback" => 8,
                "repeated" => 12 + 5 * 4,
                "throw-left" | "throw-result" => 3,
                "throw-right" => 4,
                "numeric" => 5,
                "undefined" => 10,
                _ => panic!("unpriced oracle control {label}"),
            };
            let legacy = control_raw(false, &script, &expected);
            let trial = control_raw(true, &script, &expected);
            assert_eq!(trial - legacy, steps * STEP, "{method}/{label}");
        }
        for throws_left in [true, false] {
            let left = if throws_left {
                "throw 17;"
            } else {
                "return 'bbbb';"
            };
            let script = format!(
                r#""use strict"; {{
                    const a = {{ [Symbol.toPrimitive]() {{ emit(new Uint8Array([76])); {left} }} }};
                    const b = {{ [Symbol.toPrimitive]() {{ emit(new Uint8Array([82])); throw 17; }} }};
                    [a, b].{method}();
                    emit(new Uint8Array([33]));
                }}"#
            );
            // An uncaught guest throw is a completed input with its emitted prefix.
            let expected: &[&[u8]] = if throws_left { &[b"L"] } else { &[b"L", b"R"] };
            let legacy = trace_control_raw(false, &script, expected);
            let trial = trace_control_raw(true, &script, expected);
            let steps = if throws_left { 3 } else { 3 + 4 };
            assert_eq!(
                trial - legacy,
                steps * STEP,
                "{method}/uncaught {expected:?}"
            );
        }
        let comparator = format!(
            r#""use strict"; {{
                const a = {{ id: 1, key: 1 }};
                const b = {{ id: 2, key: 0 }};
                const c = {{ id: 3, key: 1 }};
                const result = [a, b, c].{method}(function (left, right) {{
                    emit(new Uint8Array([this === undefined ? left.id : 99, right.id]));
                    return left.key - right.key;
                }});
                emit(new Uint8Array([result[0].id, result[1].id, result[2].id]));
            }}"#
        );
        let comparator_trace: &[&[u8]] = &[&[1, 2], &[2, 3], &[1, 3], &[2, 1, 3]];
        let legacy = trace_control_raw(false, &comparator, comparator_trace);
        let trial = trace_control_raw(true, &comparator, comparator_trace);
        assert_eq!(trial - legacy, (9 + 3) * STEP, "{method}/comparator");

        for (higher, lower, decoded, pairs) in [
            ("bbb", "", 3, 0),
            (r"a\0", "a", 3, 1),
            (r"\uE000", r"\uD800", 2, 1),
            (r"\uE000", r"\uD800\uDC00", 3, 1),
        ] {
            let script = format!(
                r#""use strict"; {{
                    const ordered = ["{higher}", "{lower}"].{method}();
                    emit(new Uint8Array([ordered[0] === "{lower}" && ordered[1] === "{higher}" ? 1 : 0]));
                }}"#
            );
            let legacy = control_raw(false, &script, &[1]);
            let trial = control_raw(true, &script, &[1]);
            assert_eq!(
                trial - legacy,
                (5 + decoded + pairs) * STEP,
                "{method}/{higher}/{lower}"
            );
        }
    }
}

const REPLAY_ENTRIES: &[(&str, &str)] = &[
    (
        "seed",
        r#""use strict"; {
            globalThis.mark = 7;
            globalThis.data = ["b", "a"];
            const prefix = "p".repeat(4095);
            const high = prefix + "b";
            const low = prefix + "a";
            globalThis.longData = [];
            for (let i = 0; i < 64; i += 1) longData[i] = i % 2 === 0 ? high : low;
            emit(new Uint8Array([7]));
        }"#,
    ),
    (
        "a",
        r#""use strict";
            data.sort();
            mark = data[0] === "a" && mark === 7 ? 41 : 201;
            emit(new Uint8Array([mark]));
        "#,
    ),
    (
        "b",
        r#""use strict";
            mark = mark === 41 && data[0] === "a" ? 42 : 202;
            data[0] = "changed";
            emit(new Uint8Array([mark]));
            globalThis.sorted = longData.toSorted();
            emit(new Uint8Array([sorted[0].charCodeAt(4095)]));
        "#,
    ),
    (
        "read",
        r#""use strict";
            emit(new Uint8Array([
                mark, data[0] === "changed" ? 1 : 0, sorted[63].charCodeAt(4095),
                longData[0].charCodeAt(4095),
            ]));
        "#,
    ),
];

#[test]
fn profile_isolation() {
    for s1 in [false, true] {
        let program = || catalog(s1, REPLAY_ENTRIES);
        let other = || catalog(!s1, REPLAY_ENTRIES);
        assert_ne!(program().profile(), other().profile());

        let memory = seeded(MemoryStore::new(), program());
        let before = memory.committed().unwrap();
        let store = memory.into_store();
        // The memory store is passed by value to resume. Check the wrong
        // profile's admission guard while we can still inspect the same store.
        assert!(matches!(
            store.read_publication_metadata(other().profile()),
            Err(StoreError::Unsupported(
                "incompatible native publication profile"
            ))
        ));
        let memory = reopen(store, program());
        assert_eq!(memory.committed().unwrap(), before);
        let wrong_memory = seeded(MemoryStore::new(), program());
        assert!(matches!(
            DeliveryMachine::resume(wrong_memory.into_store(), other(), Limits::default()),
            Err(Error::Store(StoreError::Unsupported(
                "incompatible native publication profile"
            )))
        ));

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sort.db");
        let open = || SqliteHeapStore::open_publication(&path, program().profile()).unwrap();
        let sqlite = seeded(open(), program());
        let before = sqlite.committed().unwrap();
        drop(sqlite);
        assert!(matches!(
            SqliteHeapStore::open_publication(&path, other().profile()),
            Err(StoreError::Unsupported(
                "incompatible native publication profile"
            ))
        ));
        assert!(matches!(
            DeliveryMachine::resume(open(), other(), Limits::default()),
            Err(Error::Store(StoreError::Unsupported(
                "incompatible native publication open mode"
            )))
        ));
        assert_eq!(reopen(open(), program()).committed().unwrap(), before);
    }
}

fn replay_store<S: HeapStore>(mut machine: DeliveryMachine<S>, reopen_store: impl FnOnce(S) -> S) {
    let seed = machine.committed().unwrap();
    assert_eq!(seed.frontier, 1);
    assert_eq!(seed.transaction, SEED_CURSOR);
    assert_pending(&seed, &[&[7]]);

    let a = staged(&mut machine, 2, "a", FUNDED);
    let b = staged(&mut machine, 3, "b", FUNDED);
    assert_eq!(machine.committed().unwrap(), seed);
    machine.abort().unwrap();
    assert_eq!(staged(&mut machine, 2, "a", FUNDED), a);
    let before = machine.usage();
    assert_eq!(before.inputs, 1);
    assert_eq!(before.output_records, 1);

    // The long default comparisons dominate B's total. A half budget
    // enters the merge after its provisional mutations and first emit.
    let (attempt, _) = refusal(&mut machine, 3, "b", b.whole / 2);
    assert!(attempt < b.raw);
    assert_eq!(machine.committed().unwrap(), seed);
    let replay = machine.usage();
    assert_eq!(replay.inputs, before.inputs);
    assert_eq!(replay.journal_bytes, before.journal_bytes);
    assert_eq!(replay.output_records, before.output_records);
    assert_eq!(replay.output_bytes, before.output_bytes);
    assert_eq!(replay.recovery_attempts, 1);
    assert_eq!(replay.recovery_spent, before.recovery_reserve);
    assert_eq!(replay.replay_executions, 1);
    assert_eq!(replay.replay_raw, u128::from(a.raw));
    assert!(replay.replay_gross_raw >= replay.replay_raw);
    assert!(replay.replay_dispatches > 0);

    let retry = staged(&mut machine, 3, "b", b.whole);
    assert_eq!(
        (retry.raw, retry.whole, retry.remaining),
        (b.raw, b.whole, 0)
    );
    assert_eq!(machine.committed().unwrap(), seed);
    machine.publish([2; 16], b"sort replay").unwrap();
    let published = machine.committed().unwrap();
    assert_eq!(published.frontier, 3);
    assert_eq!(published.transaction, b"sort replay");
    assert_eq!(published.pending.len(), 2);
    assert_eq!(published.pending[0], seed.pending[0]);
    let outputs: &[&[u8]] = &[&[7], &[41], &[42], b"a"];
    assert_pending(&published, outputs);

    let store = reopen_store(machine.into_store());
    let mut machine = reopen(store, catalog(true, REPLAY_ENTRIES));
    assert_eq!(machine.committed().unwrap(), published);
    staged(&mut machine, 4, "read", FUNDED);
    machine.publish([3; 16], b"sort replay read").unwrap();
    let observed = machine.committed().unwrap();
    assert_eq!(observed.pending[..2], published.pending);
    assert_pending(&observed, &[&[7], &[41], &[42], b"a", &[42, 1, b'b', b'b']]);
}

fn reopened_decode_checkpoint() {
    const LEFT_UNITS: u64 = 4096;
    const RIGHT_UNITS: u64 = 2048;
    let seed = format!(
        r#""use strict";
            globalThis.left = "{}";
            globalThis.right = "{}";
            globalThis.input = [left, right];"#,
        "b".repeat(LEFT_UNITS as usize),
        "a".repeat(RIGHT_UNITS as usize),
    );
    let entries = [
        ("seed", seed.as_str()),
        ("warm", r#""use strict"; 0;"#),
        ("sort", r#""use strict"; input.sort();"#),
    ];
    let program = || catalog(true, &entries);
    let mut machine = seeded(MemoryStore::new(), program());
    let committed = machine.committed().unwrap();
    let funded = staged(&mut machine, 2, "sort", FUNDED);
    machine.abort().unwrap();
    assert!(staged(&mut machine, 2, "warm", FUNDED).raw > 0);

    // The dispatch and left decode are consecutive checks for primitive
    // Strings. The short probe fits the dispatch but cannot fit 4,096 units.
    let left = refusal(&mut machine, 3, "sort", 128);
    assert_eq!(left.0 - left.1, LEFT_UNITS * STEP);
    let exact = left.0 >> 16;
    assert_eq!(refusal(&mut machine, 3, "sort", exact - 1), left);
    let right = refusal(&mut machine, 3, "sort", exact);
    assert_eq!(right, (left.0 + RIGHT_UNITS * STEP, left.0));
    assert_eq!(machine.committed().unwrap(), committed);

    let mut machine = reopen(machine.into_store(), program());
    assert_eq!(refusal(&mut machine, 2, "sort", exact - 1), left);
    assert_eq!(refusal(&mut machine, 2, "sort", exact), right);
    assert_eq!(machine.committed().unwrap(), committed);
    assert_eq!(staged(&mut machine, 2, "sort", FUNDED), funded);
}

#[test]
fn staged_sort_replay() {
    reopened_decode_checkpoint();
    let program = || catalog(true, REPLAY_ENTRIES);
    replay_store(seeded(MemoryStore::new(), program()), |store| store);

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sort.db");
    let open = || SqliteHeapStore::open_publication(&path, program().profile()).unwrap();
    replay_store(seeded(open(), program()), |store| {
        drop(store);
        open()
    });
}
