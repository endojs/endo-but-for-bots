use endo::ironhorse_delivery::{DeliveryMachine, Error, Limits, Program};
use ironhorse_snapshot::publication::PublicationSnapshot;
use ironhorse_snapshot::store::{HeapStore, MemoryStore, StoreError};
use ironhorse_store_sqlite::SqliteHeapStore;
use ironhorse_vm::DeliveryReceipt;

#[path = "../../../engine/targets/native/fixtures/native-typed-sort-t1/oracle.rs"]
mod oracle;

use oracle::{Comparator, Method};

const TAG: u32 = 7;
const FUNDED: u64 = 1_000_000_000;

fn method_name(method: Method) -> &'static str {
    match method {
        Method::Sort => "sort",
        Method::ToSorted => "toSorted",
    }
}

fn call(method: Method, comparator: Comparator) -> String {
    let argument = match comparator {
        Comparator::Omitted => "",
        Comparator::Undefined => "undefined",
    };
    format!("input.{}({argument})", method_name(method))
}

fn deliver(
    machine: &mut DeliveryMachine<impl HeapStore>,
    ordinal: u64,
    entry: &str,
    fuel: u64,
) -> DeliveryReceipt {
    let receipt = machine
        .deliver(ordinal, entry, fuel)
        .unwrap_or_else(|error| panic!("{entry} at {ordinal}, fuel {fuel}: {error:?}"));
    assert_eq!(receipt.whole, receipt.raw >> 16);
    assert_eq!(receipt.remaining, fuel - receipt.whole);
    receipt
}

fn refused(
    machine: &mut DeliveryMachine<impl HeapStore>,
    ordinal: u64,
    entry: &str,
    budget: u64,
) -> (u64, u64) {
    let error = machine.deliver(ordinal, entry, budget).unwrap_err();
    let Error::Fuel {
        attempted_raw: Some(attempted),
        attempted_whole: Some(whole),
        last_settled_raw: settled,
        remaining: 0,
    } = error
    else {
        panic!("{entry} with budget {budget}: {error:?}");
    };
    assert_eq!(whole, attempted >> 16);
    assert!(settled >> 16 <= budget && budget < whole);
    (attempted, settled)
}

fn assert_exact(exact: DeliveryReceipt, funded: DeliveryReceipt) {
    assert_eq!(exact.raw, funded.raw);
    assert_eq!(exact.whole, funded.whole);
    assert_eq!(exact.remaining, 0);
}

fn effects(snapshot: &PublicationSnapshot) -> Vec<&[u8]> {
    snapshot
        .pending
        .iter()
        .flat_map(|batch| &batch.effects)
        .map(|effect| {
            assert_eq!(effect.tag, TAG);
            effect.bytes.as_slice()
        })
        .collect()
}

const READ: &str = r#""use strict";
    emit(new Uint8Array([
        result === input ? 1 : 0,
        result.buffer === input.buffer ? 1 : 0,
        Object.getPrototypeOf(result) === Object.getPrototypeOf(input) ? 1 : 0,
        result.length,
    ]));
    emit(new Uint8Array(result.buffer, result.byteOffset, result.byteLength));
    emit(new Uint8Array(input.buffer));
"#;

fn seed_u32(n: usize, descending: bool, backward_writes: bool) -> String {
    let index = if backward_writes {
        "input.length - 1 - i"
    } else {
        "i"
    };
    let value = if descending {
        "input.length - 1 - index"
    } else {
        "index"
    };
    format!(
        r#""use strict";
        globalThis.input = new Uint32Array({n});
        for (let i = 0; i < input.length; i += 1) {{
            const index = {index};
            input[index] = {value};
        }}
    "#
    )
}

fn priced_sort(
    store: impl HeapStore,
    program: Program,
    seed: &str,
    method: Method,
    original: &[u32],
    exercise_budget: bool,
) -> u64 {
    let mut machine = DeliveryMachine::create(store, program, Limits::default(), b"").unwrap();
    deliver(&mut machine, 1, seed, FUNDED);
    machine.publish([1; 16], b"typed seed").unwrap();
    let before = machine.committed().unwrap();
    let funded = deliver(&mut machine, 2, "sort", FUNDED);
    if exercise_budget {
        machine.abort().unwrap();
        assert_eq!(
            refused(&mut machine, 2, "sort", funded.whole - 1).0 >> 16,
            funded.whole
        );
        assert_eq!(machine.usage().inputs, 0);
        assert_eq!(machine.committed().unwrap(), before);
        assert_exact(deliver(&mut machine, 2, "sort", funded.whole), funded);
    }
    deliver(&mut machine, 3, "read", FUNDED);
    machine.publish([2; 16], b"typed sorted").unwrap();
    let expected = oracle::expected(
        method,
        oracle::le_u32(original),
        oracle::le_u32(&oracle::ascending(original.len())),
    );
    let same = u8::from(expected.same_object);
    let identity = [same, same, 1, original.len() as u8];
    assert_eq!(
        effects(&machine.committed().unwrap()),
        [
            &identity[..],
            &expected.result_bytes[..],
            &expected.source_bytes[..]
        ]
    );
    funded.raw
}

#[test]
fn price_and_fuel_matrix() {
    for (method, comparator) in oracle::ARMS {
        for (expected_length, (n, ascending_raw, descending_raw)) in oracle::DIFFERENTIAL_LENGTHS
            .into_iter()
            .zip(oracle::U32_RECEIPT_CASES)
        {
            assert_eq!(n, expected_length);
            let ascending = seed_u32(n, false, false);
            let descending = seed_u32(n, true, false);
            let ascending_back = seed_u32(n, false, true);
            let descending_back = seed_u32(n, true, true);
            let sort = format!(
                r#""use strict"; globalThis.result = {};"#,
                call(method, comparator)
            );
            let entries = [
                ("ascending", ascending.as_str()),
                ("descending", descending.as_str()),
                ("ascendingBack", ascending_back.as_str()),
                ("descendingBack", descending_back.as_str()),
                ("sort", sort.as_str()),
                ("read", READ),
            ];
            let trial = || Program::compile_typed_sort(&entries, TAG).unwrap();
            let baseline = || Program::compile(&entries, TAG).unwrap();
            let dir = tempfile::tempdir().unwrap();
            let mut receipts = Vec::new();
            for (seed, back_seed, input, price) in [
                (
                    "ascending",
                    "ascendingBack",
                    oracle::ascending(n),
                    ascending_raw,
                ),
                (
                    "descending",
                    "descendingBack",
                    oracle::descending(n),
                    descending_raw,
                ),
            ] {
                assert_eq!(
                    oracle::paid_actions(&input, |left, right| left > right).raw(),
                    price
                );
                let memory = priced_sort(MemoryStore::new(), trial(), seed, method, &input, true);
                let sqlite = SqliteHeapStore::open_publication(
                    &dir.path().join(format!("{seed}.db")),
                    trial().profile(),
                )
                .unwrap();
                assert_eq!(
                    priced_sort(sqlite, trial(), back_seed, method, &input, true),
                    memory
                );
                let legacy =
                    priced_sort(MemoryStore::new(), baseline(), seed, method, &input, false);
                // The baseline prepays its single collection pass.
                // Remove that debit to compare the full T1 helper price.
                let invocation = legacy - (n as u64) * oracle::RAW_PER_ACTION;
                assert_eq!(
                    memory - invocation,
                    price,
                    "{method:?}/{comparator:?}/{seed}/{n}"
                );
                receipts.push(memory);
            }
            assert_eq!(
                receipts[1] - receipts[0],
                oracle::descending_minus_ascending_raw(n)
            );
        }
    }
}

fn one_shot(program: Program) -> (u64, PublicationSnapshot) {
    let mut machine =
        DeliveryMachine::create(MemoryStore::new(), program, Limits::default(), b"").unwrap();
    let receipt = deliver(&mut machine, 1, "case", FUNDED);
    machine.publish([1; 16], b"typed case").unwrap();
    (receipt.raw, machine.committed().unwrap())
}

fn little_endian(bits: &[u64], width: usize) -> Vec<u8> {
    bits.iter()
        .flat_map(|value| value.to_le_bytes()[..width].to_vec())
        .collect()
}

struct ByteCase {
    constructor: &'static str,
    width: usize,
    input: Vec<u8>,
    sorted: Vec<u8>,
}

fn byte_case(constructor: &'static str, width: usize, input: &[u64], sorted: &[u64]) -> ByteCase {
    ByteCase {
        constructor,
        width,
        input: little_endian(input, width),
        sorted: little_endian(sorted, width),
    }
}

fn element_cases() -> Vec<ByteCase> {
    vec![
        byte_case("Uint8Array", 1, &[10, 255, 2, 0, 2], &[0, 2, 2, 10, 255]),
        byte_case("Uint8ClampedArray", 1, &[255, 10, 1, 2], &[1, 2, 10, 255]),
        byte_case(
            "Int8Array",
            1,
            &[1, 0xff, 0x80, 0x7f],
            &[0x80, 0xff, 1, 0x7f],
        ),
        byte_case(
            "Uint16Array",
            2,
            &[0xffff, 256, 10, 2],
            &[2, 10, 256, 0xffff],
        ),
        byte_case(
            "Int16Array",
            2,
            &[0x7fff, 0xffff, 0x8000, 0],
            &[0x8000, 0xffff, 0, 0x7fff],
        ),
        byte_case(
            "Int32Array",
            4,
            &[0x7fff_ffff, 0xffff_ffff, 0x8000_0000, 0],
            &[0x8000_0000, 0xffff_ffff, 0, 0x7fff_ffff],
        ),
        ByteCase {
            constructor: "Uint32Array",
            width: 4,
            input: oracle::le_u32(&oracle::U32_INPUT),
            sorted: oracle::le_u32(&oracle::U32_SORTED),
        },
        byte_case(
            "Float16Array",
            2,
            &[0xfe12, 0, 0x7e34, 0x8000, 0x7c00, 0xfc00, 1, 0x8001],
            &[0xfc00, 0x8001, 0x8000, 0, 1, 0x7c00, 0x7e00, 0x7e00],
        ),
        byte_case(
            "Float32Array",
            4,
            &[
                0xffc0_1234,
                0,
                0x7fc0_5678,
                0x8000_0000,
                0x7f80_0000,
                0xff80_0000,
                1,
                0x8000_0001,
            ],
            &[
                0xff80_0000,
                0x8000_0001,
                0x8000_0000,
                0,
                1,
                0x7f80_0000,
                0x7fc0_0000,
                0x7fc0_0000,
            ],
        ),
        ByteCase {
            constructor: "Float64Array",
            width: 8,
            input: oracle::le_u64(&oracle::F64_INPUT),
            sorted: oracle::le_u64(&oracle::F64_SORTED),
        },
        ByteCase {
            constructor: "BigInt64Array",
            width: 8,
            input: oracle::le_i64(&oracle::I64_INPUT),
            sorted: oracle::le_i64(&oracle::I64_SORTED),
        },
        ByteCase {
            constructor: "BigUint64Array",
            width: 8,
            input: oracle::le_u64(&oracle::U64_INPUT),
            sorted: oracle::le_u64(&oracle::U64_SORTED),
        },
        byte_case("Float16Array", 2, &[0xfe01], &[0x7e00]),
        byte_case("Float32Array", 4, &[0xffc0_0001], &[0x7fc0_0000]),
        byte_case(
            "Float64Array",
            8,
            &[0xfff8_0000_0000_0001],
            &[0x7ff8_0000_0000_0000],
        ),
    ]
}

#[test]
fn element_bytes_views_and_aliases() {
    let cases = element_cases();
    for (method, comparator) in oracle::ARMS {
        for (mode, case) in cases.iter().map(|case| ("fixed", case)).chain(
            [
                "resizable-fixed",
                "resizable-tracking",
                "shared-fixed",
                "shared-tracking",
            ]
            .map(|mode| (mode, &cases[6])),
        ) {
            let ByteCase {
                constructor,
                width,
                input,
                sorted,
            } = case;
            let tracking = mode.ends_with("tracking");
            let buffer_kind = if mode.starts_with("shared") {
                "SharedArrayBuffer"
            } else {
                "ArrayBuffer"
            };
            let suffix = if tracking { vec![] } else { vec![0x3c; *width] };
            let mut source = vec![0xa5; *width];
            source.extend(input);
            source.extend(&suffix);
            let total = source.len();
            let length = input.len() / width;
            let size_argument = if tracking {
                String::new()
            } else {
                format!(", {length}")
            };
            let options = if mode == "fixed" {
                String::new()
            } else {
                format!(", {{maxByteLength: {}}}", total + width)
            };
            let script = format!(
                r#""use strict"; {{
                const buffer = new {buffer_kind}({total}{options});
                const original = new Uint8Array(buffer);
                const bytes = {source:?};
                for (let i = 0; i < bytes.length; i += 1) original[i] = bytes[i];
                const input = new {constructor}(buffer, {width}{size_argument});
                const result = {};
                emit(new Uint8Array([
                    result === input ? 1 : 0,
                    result.buffer === buffer ? 1 : 0,
                    Object.getPrototypeOf(result) === {constructor}.prototype ? 1 : 0,
                    result.length,
                ]));
                emit(new Uint8Array(new Uint8Array(result.buffer, result.byteOffset, result.byteLength)));
                emit(new Uint8Array(original));
            }}"#,
                call(method, comparator)
            );
            let trial = Program::compile_typed_sort(&[("case", &script)], TAG).unwrap();
            let (raw, snapshot) = one_shot(trial);
            if *constructor == "Float64Array" && length == oracle::F64_INPUT.len() {
                let baseline = Program::compile(&[("case", &script)], TAG).unwrap();
                let (legacy, _) = one_shot(baseline);
                let actions = oracle::paid_actions(&oracle::F64_INPUT, oracle::greater_f64_bits);
                assert_eq!(
                    raw - legacy,
                    actions.raw() - actions.collected * oracle::RAW_PER_ACTION
                );
            }
            let expected = oracle::expected(method, input.clone(), sorted.clone());
            let mut source_after = vec![0xa5; *width];
            source_after.extend(expected.source_bytes);
            source_after.extend(suffix);
            let same = u8::from(expected.same_object);
            let identity = [same, same, 1, length as u8];
            assert_eq!(
                effects(&snapshot),
                [&identity[..], &expected.result_bytes[..], &source_after[..]],
                "{constructor}/{mode}/{method:?}/{comparator:?}"
            );
        }
    }
}

#[test]
fn callable_comparator_control() {
    for method in [Method::Sort, Method::ToSorted] {
        let method = method_name(method);
        let script = format!(
            r#""use strict"; {{
            const buffer = new ArrayBuffer(3, {{maxByteLength: 3}});
            const input = new Uint8Array(buffer);
            input[0] = 3;
            input[1] = 1;
            input[2] = 2;
            const result = input.{method}(function (value, previous) {{
                emit(new Uint8Array([this === undefined ? value : 99, previous]));
                buffer.resize(2);
                return {{ valueOf() {{ emit(new Uint8Array([value])); return value - previous; }} }};
            }});
            emit(new Uint8Array([result === input ? 1 : 0, result.length, result[0], result[1], input[0], input[1]]));
            try {{
                result.{method}(function () {{ throw 41; }});
            }} catch (error) {{
                emit(new Uint8Array([error]));
            }}
            const operation = Uint8Array.prototype.{method};
            function rejectedAs(receiver, comparator) {{
                try {{ operation.call(receiver, comparator); }}
                catch (error) {{ if (error instanceof TypeError) return error.message; }}
                return null;
            }}
            const receiverError = rejectedAs({{}}, undefined);
            const comparatorError = rejectedAs(input, 0);
            const both = rejectedAs({{}}, 0);
            emit(new Uint8Array([receiverError !== null && comparatorError !== null &&
                receiverError !== comparatorError && both ===
                    ("{method}" === "sort" ? receiverError : comparatorError) ? 1 : 0]));
        }}"#
        );
        let entries = [("case", script.as_str())];
        let (baseline_raw, baseline) = one_shot(Program::compile(&entries, TAG).unwrap());
        let (trial_raw, trial) = one_shot(Program::compile_typed_sort(&entries, TAG).unwrap());
        assert_eq!(trial_raw, baseline_raw, "{method}");
        assert_eq!(effects(&trial), effects(&baseline), "{method}");
        let final_bytes: &[u8] = if method == "sort" {
            &[1, 2, 1, 2, 1, 2]
        } else {
            &[0, 3, 1, 2, 3, 1]
        };
        assert_eq!(
            effects(&trial),
            [
                &[1, 3][..],
                &[1],
                &[2, 3],
                &[2],
                &[2, 1],
                &[2],
                final_bytes,
                &[41],
                &[1]
            ],
            "{method}"
        );
    }
}

const REPLAY: &[(&str, &str)] = &[
    (
        "seed",
        r#""use strict";
        globalThis.first = new Uint8Array([4, 1, 3, 2]);
        globalThis.second = new Uint8Array(64);
        for (let i = 0; i < second.length; i += 1) second[i] = second.length - i;
        emit(first);
    "#,
    ),
    (
        "a",
        r#""use strict";
        const ordered = first.sort(undefined);
        second[0] -= ordered[0];
        emit(ordered);
    "#,
    ),
    (
        "b",
        r#""use strict";
        emit(new Uint8Array([second[0]]));
        globalThis.copy = second.toSorted();
        emit(copy);
    "#,
    ),
    (
        "read",
        r#""use strict"; emit(new Uint8Array([first[0], first[3], second[0], copy[63]]));"#,
    ),
];

#[test]
fn profile_isolation() {
    let trial = Program::compile_typed_sort;
    for baseline in [Program::compile, Program::compile_sort] {
        for (compile, compile_other) in [(trial as fn(_, _) -> _, baseline), (baseline, trial)] {
            let program = || compile(REPLAY, TAG).unwrap();
            let other = || compile_other(REPLAY, TAG).unwrap();
            let profile = program().profile();
            assert_ne!(profile, other().profile());
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("profile.db");
            let open = || SqliteHeapStore::open_publication(&path, profile).unwrap();
            let mut sqlite =
                DeliveryMachine::create(open(), program(), Limits::default(), b"").unwrap();
            deliver(&mut sqlite, 1, "seed", FUNDED);
            sqlite.publish([1; 16], b"profile seed").unwrap();
            let saved = sqlite.committed().unwrap();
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
            assert_eq!(
                DeliveryMachine::resume(open(), program(), Limits::default())
                    .unwrap()
                    .committed()
                    .unwrap(),
                saved
            );

            let mut memory =
                DeliveryMachine::create(MemoryStore::new(), program(), Limits::default(), b"")
                    .unwrap();
            deliver(&mut memory, 1, "seed", FUNDED);
            memory.publish([1; 16], b"profile seed").unwrap();
            let store = memory.into_store();
            assert!(matches!(
                store.read_publication_metadata(other().profile()),
                Err(StoreError::Unsupported(
                    "incompatible native publication profile"
                ))
            ));
            assert!(matches!(
                DeliveryMachine::resume(store, other(), Limits::default()),
                Err(Error::Store(StoreError::Unsupported(
                    "incompatible native publication profile"
                )))
            ));
        }
    }
}

fn replay<S: HeapStore>(
    store: S,
    reopen: impl FnOnce(S) -> S,
) -> (PublicationSnapshot, DeliveryReceipt) {
    let program = || Program::compile_typed_sort(REPLAY, TAG).unwrap();
    let mut machine = DeliveryMachine::create(store, program(), Limits::default(), b"").unwrap();
    deliver(&mut machine, 1, "seed", FUNDED);
    machine.publish([1; 16], b"typed seed").unwrap();
    let seed = machine.committed().unwrap();

    let a = deliver(&mut machine, 2, "a", FUNDED);
    let b = deliver(&mut machine, 3, "b", FUNDED);
    machine.abort().unwrap();
    assert_eq!(machine.committed().unwrap(), seed);
    assert_eq!(machine.usage().inputs, 0);

    assert_eq!(deliver(&mut machine, 2, "a", FUNDED), a);
    let before = machine.usage();
    // Insertion comparisons and shifts dominate B. The failure takes place
    // after its provisional emit and must replay A exactly once.
    let (attempted, previous) = refused(&mut machine, 3, "b", b.whole / 2);
    assert!(attempted < b.raw);
    assert_eq!(attempted - previous, oracle::RAW_PER_ACTION);
    let replayed = machine.usage();
    assert_eq!(replayed.inputs, before.inputs);
    assert_eq!(replayed.journal_bytes, before.journal_bytes);
    assert_eq!(replayed.output_records, before.output_records);
    assert_eq!(replayed.output_bytes, before.output_bytes);
    assert_eq!(replayed.recovery_attempts, 1);
    assert_eq!(replayed.replay_executions, 1);
    assert_eq!(replayed.replay_raw, u128::from(a.raw));
    assert_eq!(machine.committed().unwrap(), seed);

    assert_exact(deliver(&mut machine, 3, "b", b.whole), b);
    machine.publish([2; 16], b"typed replay").unwrap();
    let saved = machine.committed().unwrap();
    assert_eq!(saved.frontier, 3);
    assert_eq!(saved.pending[0], seed.pending[0]);
    let sorted: Vec<_> = (1..=63).chain([63]).collect();
    assert_eq!(
        effects(&saved),
        [&[4, 1, 3, 2][..], &[1, 2, 3, 4], &[63], &sorted]
    );

    let store = reopen(machine.into_store());
    let mut machine = DeliveryMachine::resume(store, program(), Limits::default()).unwrap();
    assert_eq!(machine.committed().unwrap(), saved);
    deliver(&mut machine, 4, "read", FUNDED);
    machine.publish([3; 16], b"typed replay read").unwrap();
    let after = machine.committed().unwrap();
    assert_eq!(after.pending[..2], saved.pending);
    assert_eq!(effects(&after).last(), Some(&&[1, 4, 63, 63][..]));
    (after, b)
}

#[test]
fn staged_replay_commit_and_abort() {
    let memory = replay(MemoryStore::new(), |store| store);
    let dir = tempfile::tempdir().unwrap();
    let program = Program::compile_typed_sort(REPLAY, TAG).unwrap();
    let path = dir.path().join("typed-replay.db");
    let open = || SqliteHeapStore::open_publication(&path, program.profile()).unwrap();
    let sqlite = replay(open(), |store| {
        drop(store);
        open()
    });
    assert_eq!(memory.1, sqlite.1);
    assert_eq!(memory.0.frontier, sqlite.0.frontier);
    assert_eq!(memory.0.transaction, sqlite.0.transaction);
    assert_eq!(effects(&memory.0), effects(&sqlite.0));
}
