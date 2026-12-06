//! Delivery prices for the two ordinary iterator lookups in TypedArray conversion.
#![cfg(feature = "native-delivery")]
#![forbid(unsafe_code)]

use endo::ironhorse_delivery::{DeliveryMachine, Error, Limits, Program};
use ironhorse_snapshot::store::{HeapStore, MemoryStore};
use ironhorse_store_sqlite::SqliteHeapStore;
use ironhorse_vm::DeliveryReceipt;

const FUEL: u64 = 1_000_000_000;
const LOOKUP_UNIT: u64 = 16_384;
const REOPEN: &str = "emit(new Uint8Array([conversions]));";
const MEASURE: &str = r#"
    conversions += 1;
    try {
        emit(new Uint8Array(source));
    } catch (error) {
        emit(new Uint8Array([error instanceof TypeError ? 99 : 199]));
    }
"#;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Site {
    Source,
    Next,
}

#[derive(Clone, Copy, Debug)]
struct Layout {
    site: Site,
    depth: u64,
    prefix: u64,
    suffix: u64,
    hit: bool,
    array_source: bool,
}

impl Layout {
    fn seed(self) -> String {
        let Layout {
            site,
            depth,
            prefix,
            suffix,
            hit,
            array_source,
        } = self;
        let source_case = site == Site::Source;
        format!(
            r#"
            globalThis.conversions = 0;
            const inner = Object.create(null);
            const sourceCase = {source_case};

            function note(n) {{
                emit(new Uint8Array([n]));
            }}
            function reenter() {{
                // A nested conversion with a null-prototype source and no keys.
                note(80 + new Uint8Array(inner).length);
            }}
            function layout(key, getter, depth, prefix, suffix, hit, useArray) {{
                let shadow = null;
                if (hit) {{
                    shadow = Object.create(null);
                    Object.defineProperty(shadow, key, {{ get() {{ note(200); }} }});
                }}
                const holder = Object.create(shadow);
                // New own properties are prepended to the authoritative chain.
                for (let i = 0; i < suffix; i++) holder["after" + i] = i;
                if (hit) Object.defineProperty(holder, key, {{ get: getter }});
                for (let i = 0; i < prefix; i++) holder["before" + i] = i;
                let proto = holder;
                for (let i = 0; i < depth; i++) {{
                    proto = Object.create(proto);
                    proto.unrelated = i;
                }}
                if (!useArray) return Object.create(proto);
                const array = [7, 8];
                Object.setPrototypeOf(array, proto);
                return array;
            }}

            function iteratorMethod() {{
                note(this === source ? 11 : 211);
                pos = 0;
                return iterator;
            }}
            let pos = 0;
            function nextMethod() {{
                note(this === iterator ? 12 + pos : 212);
                return pos === 2 ? {{ done: true }} : {{ done: false, value: 7 + pos++ }};
            }}
            function getIterator() {{
                note(this === source ? 10 : 210);
                if (sourceCase) reenter();
                return iteratorMethod;
            }}
            function getNext() {{
                note(this === iterator ? 20 : 220);
                if (!sourceCase) reenter();
                return nextMethod;
            }}

            globalThis.source = sourceCase
                ? layout(Symbol.iterator, getIterator, {depth}, {prefix}, {suffix}, {hit}, {array_source})
                : layout(Symbol.iterator, getIterator, 0, 0, 0, true, {array_source});
            const iterator = sourceCase
                ? layout("next", getNext, 0, 0, 0, true)
                : layout("next", getNext, {depth}, {prefix}, {suffix}, {hit});
            "#
        )
    }

    fn lookup_units(self) -> u64 {
        // Empty receiver, 'depth' owners with one unrelated slot apiece, and
        // the holder. The holder stops at the matching slot, or at the end
        // of its own chain if the lookup misses.
        let owners = 2 + self.depth;
        let slots = self.depth + self.prefix + if self.hit { 1 } else { self.suffix };
        // On success the other site visits an empty receiver and a holder
        // with just the hit. Only the tested accessor runs the nested miss,
        // which visits its single empty owner. On a 'next' miss the source
        // lookup still succeeds, but its accessor does not reenter.
        let other_lookup = if self.hit || self.site == Site::Next {
            3
        } else {
            0
        };
        owners + slots + other_lookup + u64::from(self.hit)
    }

    fn effects(self) -> &'static [&'static [u8]] {
        match (self.site, self.hit) {
            (Site::Source, true) => &[&[10], &[80], &[11], &[20], &[12], &[13], &[14], &[7, 8]],
            (Site::Next, true) => &[&[10], &[11], &[20], &[80], &[12], &[13], &[14], &[7, 8]],
            (Site::Source, false) => &[&[]],
            (Site::Next, false) => &[&[10], &[11], &[99]],
        }
    }
}

fn publish_seed<S: HeapStore>(store: S, program: Program) -> DeliveryMachine<S> {
    let mut machine = DeliveryMachine::create(store, program, Limits::default(), b"").unwrap();
    machine.deliver(1, "seed", FUEL).unwrap();
    machine.publish([1; 16], b"seed").unwrap();
    machine
}

fn publish_measure<S: HeapStore>(
    machine: &mut DeliveryMachine<S>,
    frontier: u64,
    expected: &[&[u8]],
) {
    machine.publish([2; 16], b"iterator lookups").unwrap();
    let published = machine.committed().unwrap();
    assert_eq!(published.frontier, frontier);
    let effects = &published.pending.last().unwrap().effects;
    assert_eq!(effects.len(), expected.len());
    for (effect, bytes) in effects.iter().zip(expected) {
        assert_eq!(effect.tag, 7);
        assert_eq!(&effect.bytes, bytes);
    }
}

fn exercise_lookup<S: HeapStore>(
    mut machine: DeliveryMachine<S>,
    reopen: impl Fn(S) -> DeliveryMachine<S>,
    raw: u64,
    layout: Layout,
) -> (u64, u64) {
    let seed = machine.committed().unwrap();
    let whole = raw >> 16;
    let err = machine.deliver(2, "measure", whole - 1).unwrap_err();
    let Error::Fuel {
        attempted_raw: Some(attempted),
        attempted_whole: Some(attempted_whole),
        last_settled_raw: settled,
        remaining: 0,
    } = err
    else {
        panic!("{layout:?}: {err:?}");
    };
    assert_eq!(attempted_whole, whole, "{layout:?}");
    assert!(settled >> 16 < whole && attempted <= raw, "{layout:?}");
    assert_eq!(machine.committed().unwrap(), seed);

    let receipt = machine.deliver(2, "measure", whole).unwrap();
    assert_eq!(
        receipt,
        DeliveryReceipt {
            raw,
            whole,
            remaining: 0,
        },
        "{layout:?}"
    );
    let err = machine.deliver(3, "successor", 0).unwrap_err();
    assert!(matches!(err, Error::Fuel { .. }), "{layout:?}: {err:?}");
    assert_eq!(machine.usage().replay_executions, 1);
    assert_eq!(machine.usage().replay_raw, u128::from(raw));
    assert_eq!(machine.committed().unwrap(), seed);

    machine.deliver(3, "successor", FUEL).unwrap();
    publish_measure(&mut machine, 3, layout.effects());
    let published = machine.committed().unwrap();
    let mut machine = reopen(machine.into_store());
    assert_eq!(machine.committed().unwrap(), published);
    machine.deliver(4, "read", FUEL).unwrap();
    machine.publish([3; 16], b"reopened read").unwrap();
    let reopened = machine.committed().unwrap();
    assert_eq!(reopened.frontier, 4);
    let observed = &reopened.pending.last().unwrap().effects;
    assert_eq!(observed.len(), 1);
    assert_eq!(observed[0].bytes, [1]);
    (settled, attempted)
}

#[test]
fn ordinary_iterator_lookup_prices_and_replay() {
    for site in [Site::Source, Site::Next] {
        for (depth, prefix, suffix, hit, array_source) in [
            (0, 0, 0, true, false),
            (0, 0, 96, true, false),
            (0, 96, 0, true, false),
            (24, 5, 11, true, false),
            (128, 0, 0, true, true),
            (0, 0, 0, false, false),
            (24, 5, 11, false, false),
            (0, 35, 61, false, false),
        ] {
            let layout = Layout {
                site,
                depth,
                prefix,
                suffix,
                hit,
                array_source,
            };
            let seed = layout.seed();
            let scripts = [
                ("seed", seed.as_str()),
                ("measure", MEASURE),
                ("successor", "0;"),
                ("read", REOPEN),
            ];
            let d1 = Program::compile_combined(&scripts, 7).unwrap();
            let d2 = || Program::compile_combined_lookup(&scripts, 7).unwrap();
            let mut baseline = publish_seed(MemoryStore::new(), d1);
            let baseline_receipt = baseline.deliver(2, "measure", FUEL).unwrap();
            publish_measure(&mut baseline, 2, layout.effects());

            let raw = baseline_receipt.raw + LOOKUP_UNIT * layout.lookup_units();
            let memory_resume =
                |store| DeliveryMachine::resume(store, d2(), Limits::default()).unwrap();
            let memory = publish_seed(MemoryStore::new(), d2()).into_store();
            let refusal = exercise_lookup(memory_resume(memory), memory_resume, raw, layout);

            let dir = tempfile::tempdir().unwrap();
            let db = dir.path().join("iterator-lookup.sqlite");
            let profile = d2().profile();
            let open = || SqliteHeapStore::open_publication(&db, profile).unwrap();
            let sqlite_resume = |store| {
                drop(store);
                DeliveryMachine::resume(open(), d2(), Limits::default()).unwrap()
            };
            let sqlite = publish_seed(open(), d2()).into_store();
            assert_eq!(
                exercise_lookup(sqlite_resume(sqlite), sqlite_resume, raw, layout),
                refusal,
                "{layout:?}"
            );
        }
    }
}

#[test]
fn intrinsic_iterator_path_keeps_its_combined_price() {
    let scripts = [
        (
            "seed",
            r#"
                let parent = Array.prototype;
                for (let i = 0; i < 24; i++) parent = Object.create(parent);
                globalThis.source = [7, 8];
                Object.setPrototypeOf(source, parent);
            "#,
        ),
        ("measure", "emit(new Uint8Array(source));"),
    ];
    let d1 = Program::compile_combined(&scripts, 7).unwrap();
    let d2 = Program::compile_combined_lookup(&scripts, 7).unwrap();
    assert_ne!(d1.profile(), d2.profile());
    let run = |program| {
        let mut machine = publish_seed(MemoryStore::new(), program);
        let receipt = machine.deliver(2, "measure", FUEL).unwrap();
        publish_measure(&mut machine, 2, &[&[7, 8]]);
        receipt
    };
    assert_eq!(run(d1), run(d2));
}

const DELEGATED: &str = r#"
    function note(n) {
        emit(new Uint8Array([n]));
    }
    function delegate(key, n, target, original) {
        return Object.create(new Proxy(target, {
            get(target, property, receiver) {
                note(property === key && receiver === original() ? n : n + 100);
                return Reflect.get(target, property, receiver);
            }
        }));
    }
    let pos = 0;
    const iterator = delegate("next", 20, {
        get next() {
            note(this === iterator ? 21 : 121);
            return function () {
                note(this === iterator ? 22 + pos : 122);
                return pos === 2 ? { done: true } : { done: false, value: 7 + pos++ };
            };
        }
    }, () => iterator);
    globalThis.source = delegate(Symbol.iterator, 10, {
        get [Symbol.iterator]() {
            note(this === source ? 11 : 111);
            return function () {
                note(this === source ? 12 : 112);
                return iterator;
            };
        }
    }, () => source);
"#;

fn delegated_receipts(expression: &str) -> (DeliveryReceipt, DeliveryReceipt) {
    let scripts = [("seed", DELEGATED), ("measure", expression)];
    let run = |program| {
        let mut machine = publish_seed(MemoryStore::new(), program);
        let receipt = machine.deliver(2, "measure", FUEL).unwrap();
        let expected: &[&[u8]] = &[
            &[10],
            &[11],
            &[12],
            &[20],
            &[21],
            &[22],
            &[23],
            &[24],
            &[7, 8],
        ];
        publish_measure(&mut machine, 2, expected);
        receipt
    };
    (
        run(Program::compile_combined(&scripts, 7).unwrap()),
        run(Program::compile_combined_lookup(&scripts, 7).unwrap()),
    )
}

#[test]
fn proxy_handoff_preserves_receivers_and_effect_order() {
    let (d1, d2) = delegated_receipts("emit(new Uint8Array(source));");
    // Each get visits one ordinary receiver before reaching its Proxy.
    assert_eq!(d2.raw, d1.raw + 2 * LOOKUP_UNIT);
}

#[test]
fn static_typed_array_from_keeps_its_combined_price() {
    let (d1, d2) = delegated_receipts("emit(Uint8Array.from(source));");
    assert_eq!(d1, d2);
}

#[test]
fn combined_lookup_rejects_cross_profile_resume() {
    let scripts = [("seed", "0;")];
    type Compile = fn(&[(&str, &str)], u32) -> Result<Program, Error>;
    let d1: Compile = Program::compile_combined;
    let d2: Compile = Program::compile_combined_lookup;
    for (historical, incompatible) in [(d1, d2), (d2, d1)] {
        let old = || historical(&scripts, 7).unwrap();
        let other = || incompatible(&scripts, 7).unwrap();
        let profile = old().profile();
        assert_ne!(profile, other().profile());

        let memory = publish_seed(MemoryStore::new(), old()).into_store();
        assert!(DeliveryMachine::resume(memory, other(), Limits::default()).is_err());

        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("history.sqlite");
        let open = || SqliteHeapStore::open_publication(&db, profile).unwrap();
        drop(publish_seed(open(), old()));
        assert!(SqliteHeapStore::open_publication(&db, other().profile()).is_err());
        assert!(DeliveryMachine::resume(open(), other(), Limits::default()).is_err());
    }
}
