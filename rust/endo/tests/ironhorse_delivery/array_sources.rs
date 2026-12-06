use endo::ironhorse_delivery::{DeliveryMachine, Error, Limits, Program};
use ironhorse_snapshot::publication::Effect;
use ironhorse_snapshot::store::MemoryStore;

use super::FUEL;

const TAG: u32 = 7;

fn exercise(entry: &str, script: &str, expected: &[&[u8]]) {
    let fresh = || {
        let program = Program::compile(&[(entry, script)], TAG)
            .unwrap_or_else(|error| panic!("{entry}: compile: {error:?}"));
        DeliveryMachine::create(MemoryStore::new(), program, Limits::default(), b"initial")
            .unwrap_or_else(|error| panic!("{entry}: create: {error:?}"))
    };
    let expected: Vec<_> = expected
        .iter()
        .map(|bytes| Effect {
            tag: TAG,
            bytes: bytes.to_vec(),
        })
        .collect();
    let run = |machine: &mut DeliveryMachine<MemoryStore>, fuel| {
        let receipt = machine
            .deliver(1, entry, fuel)
            .unwrap_or_else(|error| panic!("{entry} with budget {fuel}: {error:?}"));
        machine
            .publish([1; 16], entry.as_bytes())
            .unwrap_or_else(|error| panic!("{entry} with budget {fuel}: publish: {error:?}"));
        let committed = machine.committed().unwrap();
        assert_eq!(committed.pending.len(), 1, "{entry} with budget {fuel}");
        assert_eq!(
            committed.pending[0].effects, expected,
            "{entry} with budget {fuel}"
        );
        receipt
    };

    let funded = run(&mut fresh(), FUEL);
    let mut retry = fresh();
    let initial = retry.committed().unwrap();
    let short = funded.whole.checked_sub(1).expect("positive work charge");
    let error = retry.deliver(1, entry, short).unwrap_err();
    assert!(
        matches!(
            error,
            Error::Fuel {
                attempted_whole: Some(whole),
                remaining: 0,
                ..
            } if whole == funded.whole
        ),
        "{entry} with budget {short}: {error:?}"
    );
    assert_eq!(retry.committed().unwrap(), initial, "{entry}: one short");
    let exact = run(&mut retry, funded.whole);
    assert_eq!(exact.raw, funded.raw, "{entry}: exact raw charge");
    assert_eq!(exact.whole, funded.whole, "{entry}: exact whole charge");
    assert_eq!(exact.remaining, 0, "{entry}: exact remaining budget");
}

#[test]
fn push_creates_ordinary_items() {
    exercise(
        "push-const-and-literals",
        r#""use strict";
            const x = 3;
            const a = [];
            const first = a.push(x);
            const second = a.push(2, 3);
            const d0 = Object.getOwnPropertyDescriptor(a, "0");
            const d1 = Object.getOwnPropertyDescriptor(a, "1");
            const d2 = Object.getOwnPropertyDescriptor(a, "2");
            emit(new Uint8Array([first, second, a.length, a[0], a[1], a[2]]));
            emit(new Uint8Array([
                d0.value, +d0.writable, +d0.enumerable, +d0.configurable,
                d1.value, +d1.writable, +d1.enumerable, +d1.configurable,
                d2.value, +d2.writable, +d2.enumerable, +d2.configurable,
            ]));
            a[0] = 9;
            emit(new Uint8Array([a[0], x]));
        "#,
        &[
            &[1, 3, 3, 3, 2, 3],
            &[3, 1, 1, 1, 2, 1, 1, 1, 3, 1, 1, 1],
            &[9, 3],
        ],
    );
}

#[test]
fn constructor_reads_every_index() {
    exercise(
        "named-index-values",
        r#""use strict";
            const a = [1, 2, 3];
            Object.defineProperty(a, "0", { writable: false });
            a.push(4);
            a.push(5);
            const result = new Uint8Array(a);
            emit(result);
            emit(new Uint8Array([
                result.length,
                Object.getOwnPropertyDescriptor(a, "0").writable === false ? 1 : 0,
            ]));
        "#,
        &[&[1, 2, 3, 4, 5], &[5, 1]],
    );
    exercise(
        "own-getter-and-coercion",
        r#""use strict";
            let trace = 0;
            const a = [0, {
                valueOf() {
                    trace = trace * 10 + 2;
                    a[2] = 99;
                    return 7;
                },
            }];
            Object.defineProperty(a, "0", {
                get() {
                    trace = trace * 10 + 1;
                    a.push(8);
                    return 6;
                },
            });
            const result = new Uint8Array(a);
            emit(result);
            emit(new Uint8Array([trace, a.length, a[2]]));
        "#,
        &[&[6, 7, 8], &[12, 3, 99]],
    );
    exercise(
        "inherited-getter-in-hole",
        r#""use strict";
            let calls = 0;
            const a = new Array(3);
            a[0] = 4;
            const prototype = Object.create(Array.prototype);
            Object.defineProperty(prototype, "1", {
                get() {
                    calls += 1;
                    return 5;
                },
            });
            Object.setPrototypeOf(a, prototype);
            emit(new Uint8Array(a));
            emit(new Uint8Array([
                calls,
                Object.getOwnPropertyDescriptor(a, "1") === undefined ? 1 : 0,
            ]));
        "#,
        &[&[4, 5, 0], &[1, 1]],
    );
}

#[test]
fn inherited_data_preserves_sparse_admission() {
    const SETUP: &str = r#""use strict";
        globalThis.source = new Array(1024);
        globalThis.calls = 0;
        const far = [];
        const near = Object.create(far);
        Object.defineProperty(far, "2", { get() { calls++; return 99; } });
        source[2] = 6;
        Object.setPrototypeOf(source, near);
    "#;
    const COPY: &str = r#""use strict";
        const view = new Uint8Array(source);
        emit(new Uint8Array([view[0], view[1], view[2], view[1023], calls]));
    "#;
    let run = |extra: &str, budget, expected: &[u8]| {
        let seed = format!("{SETUP}\n{extra}");
        let program = Program::compile(&[("setup", &seed), ("copy", COPY)], TAG).unwrap();
        let mut machine =
            DeliveryMachine::create(MemoryStore::new(), program, Limits::default(), b"").unwrap();
        machine.deliver(1, "setup", FUEL).unwrap();
        machine.publish([1; 16], b"setup").unwrap();
        let receipt = machine.deliver(2, "copy", budget).unwrap();
        machine.publish([2; 16], b"copy").unwrap();
        let result = machine.committed().unwrap();
        assert_eq!(
            result.pending.last().unwrap().effects,
            [Effect {
                tag: TAG,
                bytes: expected.to_vec(),
            }]
        );
        receipt.whole
    };
    let budget = run("", FUEL, &[0, 0, 6, 0, 0]);
    run(
        "far[0] = 7; far[1] = 8; near[1] = 9; far[1023] = 5;",
        budget,
        &[7, 9, 6, 5, 0],
    );
}

#[test]
fn pending_json_names_preserve_conversion_receipts() {
    use ironhorse_snapshot::store::HeapStore;
    use ironhorse_store_sqlite::SqliteHeapStore;
    use ironhorse_vm::DeliveryReceipt;

    fn seed<S: HeapStore>(store: S, program: Program) -> DeliveryMachine<S> {
        let mut machine = DeliveryMachine::create(store, program, Limits::default(), b"").unwrap();
        machine.deliver(1, "seed", FUEL).unwrap();
        machine.publish([1; 16], b"seed").unwrap();
        machine
    }

    fn check(mut machine: DeliveryMachine<impl HeapStore>, raw: u64, check_refusal: bool) {
        let whole = raw >> 16;
        if check_refusal {
            let seed = machine.committed().unwrap();
            let err = machine.deliver(2, "copy", whole - 1).unwrap_err();
            assert!(matches!(err, Error::Fuel { .. }), "{err:?}");
            assert_eq!(machine.committed().unwrap(), seed);
        }
        let exact = machine.deliver(2, "copy", whole).unwrap();
        assert_eq!(
            exact,
            DeliveryReceipt {
                raw,
                whole,
                remaining: 0
            }
        );
        machine.publish([2; 16], b"copy").unwrap();
        let committed = machine.committed().unwrap();
        assert_eq!(committed.frontier, 2);
        assert_eq!(
            committed.pending.last().unwrap().effects,
            [Effect {
                tag: TAG,
                bytes: vec![7, 0]
            }]
        );
    }

    let compare_stores = |setup: &str, copy: &str, raw, live| {
        let program = || Program::compile(&[("seed", setup), ("copy", copy)], TAG).unwrap();
        if live {
            check(seed(MemoryStore::new(), program()), raw, false);
        }
        let store = seed(MemoryStore::new(), program()).into_store();
        let memory = DeliveryMachine::resume(store, program(), Limits::default()).unwrap();
        check(memory, raw, true);
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("pending.sqlite");
        let profile = program().profile();
        let open = || SqliteHeapStore::open_publication(&db, profile).unwrap();
        drop(seed(open(), program()));
        let sqlite = DeliveryMachine::resume(open(), program(), Limits::default()).unwrap();
        check(sqlite, raw, true);
    };

    // Raw receipts from the ordinary M3 pending-intrinsics experiment at d6eed5c0b.
    for (count, raw) in [
        (0, 3_100_560),
        (1, 3_396_032),
        (32, 13_424_000),
        (128, 45_393_824),
    ] {
        let fields = (0..count)
            .map(|i| format!(r#""m3_fresh_{i}":0"#))
            .collect::<Vec<_>>()
            .join(",");
        let source = format!(
            "const source = new Array(2); source[0] = 7; JSON.parse('{{{fields}}}'); emit(new Uint8Array(source));"
        );
        compare_stores("0;", &source, raw, false);
    }

    // Keep the measured input and its prototype depth identical. The
    // previous delivery retains distinct guest functions on another Array.
    const COPY: &str = r#""use strict";
        JSON.parse('{"closureMatrixPending":0}');
        emit(new Uint8Array(source));
    "#;
    // Baseline at 9ff1e9acf, measured independently at each closure count.
    const RAW: u64 = 2_674_624;
    for count in [0, 32, 512] {
        let setup = format!(
            r#""use strict";
            globalThis.retained = [];
            globalThis.source = new Array(2);
            source[0] = 7;
            const near = Object.create(Array.prototype);
            Object.setPrototypeOf(source, near);
            for (let i = 0; i < {count}; i++) retained[i] = () => i;"#
        );
        compare_stores(&setup, COPY, RAW, true);
    }
}
