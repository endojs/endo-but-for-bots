#![cfg(feature = "conformance-cli")]

use pigiron::{
    heap::{Heap, ObjectId, Value},
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{
        Change, MemoryStore, NextHead, Output, PointKey, Publication, Space, Store, StoreError,
        StoreErrorKind, StoreGroup,
    },
    vm::{create_uint8array_iteration_compartment, evaluate, DeliveryProgress, Evaluation},
};

const BUDGET: u64 = 40_000;
const PROFILE: ScriptProfile = ScriptProfile::Uint8ArrayIteration;
const STEP: &str = "next.call(iterator);";
const CREATE: &str = "make.call(view);";

fn install(group: &mut impl StoreGroup, source: &str) {
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    install_for_profile(group, 1, &artifact, PROFILE).unwrap();
}

fn run(group: &mut impl StoreGroup, source: &str) -> (Value, u64) {
    match evaluate(group, 1, source, BUDGET).unwrap() {
        (DeliveryProgress::Quiescent { fuel }, Some(Evaluation::Completed(value))) => {
            (value, fuel.consumed)
        }
        completion => panic!("unexpected guest completion: {completion:?}"),
    }
}

#[test]
fn providers_require_the_internal_brand_and_use_the_shared_iterator() {
    const SOURCE: &str = r#"
        const p = Object.getPrototypeOf(Uint8Array.prototype);
        let rejected = 0;
        for (const v of [undefined, null, 0, [], {}, p, Uint8Array.prototype,
                         Object.create(Uint8Array.prototype)]) {
            for (const method of [p.keys, p.values, p.entries]) {
                try { method.call(v); }
                catch (e) { if (e instanceof TypeError) rejected++; }
            }
        }
        const backing = new ArrayBuffer(4097);
        const full = new Uint8Array(backing);
        const view = new Uint8Array(backing, 4095, 2);
        const empty = new Uint8Array(backing, 4097, 0);
        Object.defineProperty(view, 'length', { get() { throw 42; } });
        Object.defineProperty(view, 'buffer', { get() { throw 42; } });
        const entries = view.entries({ valueOf() { throw 42; } });
        const values = Array.prototype.values.call(view);
        const keys = view.keys();
        full[4095] = 4;
        const first = entries.next();
        const resultKeys = Reflect.ownKeys(first);
        full[4096] = 7;
        const second = entries.next();
        const a = entries.next(), b = entries.next();
        first.done = true;
        const spread = [...view];
        Object.defineProperty(view, Symbol.iterator, {
            value: function* () { yield 8; }
        });
        const [override] = view;
        let invalidNext = false;
        try { entries.next.call(view); }
        catch (e) { invalidNext = e instanceof TypeError; }
        rejected === 24 && invalidNext && empty.values().next().done
            && p.values === p[Symbol.iterator] && p.values !== Array.prototype.values
            && entries !== view.entries() && entries.next === [].values().next
            && entries[Symbol.iterator]() === entries && entries.return === undefined
            && first.done && first !== first.value && first.value[0] === 0 && first.value[1] === 4
            && second.value[0] === 1 && second.value[1] === 7
            && Object.getPrototypeOf(first) === Object.prototype
            && Object.getPrototypeOf(first.value) === Array.prototype
            && resultKeys[0] === 'value' && resultKeys[1] === 'done'
            && a.done && b.done && a !== b && a.value === undefined
            && keys.next().value === 0 && keys.next().value === 1 && keys.next().done
            && values.next().value === 4 && values.next().value === 7 && values.next().done
            && spread[0] === 4 && spread[1] === 7 && override === 8;
    "#;
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_uint8array_iteration_compartment(&mut group, 1, &[]).unwrap();
    install(&mut group, SOURCE);
    assert_eq!(run(&mut group, SOURCE).0, Value::Bool(true));
}

fn heap_point(prefix: u8, id: ObjectId) -> PointKey {
    PointKey {
        space: Space::Heap,
        key: [&[prefix], id.to_bytes().as_slice()].concat(),
    }
}

fn fixture(provider: &str, length: u32, live: bool) -> (MemoryStore, [PointKey; 4]) {
    let source = format!(
        "var buffer = new ArrayBuffer(8192);
         var view = new Uint8Array(buffer, 4096, {length});
         if ({live}) new Uint8Array(buffer)[4096] = 97;
         var iterator = {provider};
         var next = iterator.next;
         var make = view.values;
         [buffer, view, iterator];"
    );
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_uint8array_iteration_compartment(&mut group, 1, &[]).unwrap();
    install(&mut group, &source);
    install(&mut group, STEP);
    install(&mut group, CREATE);
    let Value::Object(ids) = run(&mut group, &source).0 else {
        panic!("expected fixture identities");
    };
    let mut heap = Heap::new(&mut group);
    let [buffer, view, iterator] = [b'0', b'1', b'2'].map(|key| {
        let Value::Object(id) = heap.get_property(ids, &[u16::from(key)]).unwrap() else {
            panic!("expected object identity");
        };
        id
    });
    let mut page = heap_point(5, buffer);
    page.key.extend(1_u32.to_be_bytes());
    let format_version = group.checkpoint_format().to_owned();
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "ready".into(),
                format_version,
                consumer: vec![],
            },
            &[],
        ),
        Publication::Committed(_)
    ));
    (
        store,
        [
            heap_point(17, iterator),
            heap_point(1, view),
            heap_point(1, buffer),
            page,
        ],
    )
}

#[test]
fn malformed_points_fail_during_creation_or_active_next_and_completed_next_skips_them() {
    let (store, points) = fixture("view.values()", 1, false);
    for (point, bad_record) in [
        (&points[1], vec![8]),
        (&points[2], vec![7]),
        (&points[3], vec![1]),
    ] {
        for source in [STEP, CREATE] {
            let mut group = store.begin(Some("ready")).unwrap();
            group
                .stage_group(&[Change::Put(point.clone(), bad_record.clone())])
                .unwrap();
            if point == &points[3] && source == CREATE {
                assert!(matches!(run(&mut group, source).0, Value::Object(_)));
            } else {
                assert_eq!(
                    evaluate(&mut group, 1, source, BUDGET).unwrap_err().kind,
                    StoreErrorKind::Corrupt
                );
            }
            group.discard().unwrap();
        }
    }

    let mut group = store.begin(Some("ready")).unwrap();
    run(&mut group, STEP);
    run(&mut group, STEP);
    group
        .stage_group(&[Change::Put(points[1].clone(), vec![8])])
        .unwrap();
    let Value::Object(result) = run(&mut group, STEP).0 else {
        panic!("expected iterator result");
    };
    let mut heap = Heap::new(&mut group);
    let done = "done".encode_utf16().collect::<Vec<_>>();
    assert_eq!(heap.get_property(result, &done).unwrap(), Value::Bool(true));
}

#[test]
fn point_reads_and_exact_debits_distinguish_completed_keys_values_and_entries() {
    let cases = [
        ("view.keys()", 0, false, 3, 1),
        ("view.keys()", 1, false, 3, 1),
        ("view.values()", 1, false, 4, 2),
        ("view.values()", 1, true, 4, 2),
        ("Array.prototype.values.call(view)", 1, true, 4, 2),
        ("view.entries()", 1, true, 4, 5),
    ];
    let mut completed_cost = None;
    for (provider, length, live, read_count, extra_cost) in cases {
        let (store, points) = fixture(provider, length, live);
        let mut group = Trace {
            group: store.begin(Some("ready")).unwrap(),
            points: &points,
            reads: vec![],
        };
        let rollback_points = [
            points[0].clone(),
            points[3].clone(),
            PointKey {
                space: Space::Allocation,
                key: b"object".to_vec(),
            },
        ];
        let original = group.group.read(&rollback_points).unwrap();
        let (result, cost) = run(&mut group, STEP);
        assert_eq!(
            group.reads,
            (0..read_count).collect::<Vec<_>>(),
            "{provider}"
        );
        let Value::Object(result) = result else {
            panic!("expected iterator result");
        };
        let mut heap = Heap::new(&mut group);
        let property = |name: &str| name.encode_utf16().collect::<Vec<_>>();
        assert_eq!(
            heap.get_property(result, &property("done")).unwrap(),
            Value::Bool(length == 0)
        );
        let value = heap.get_property(result, &property("value")).unwrap();
        match (length, provider, value) {
            (0, _, Value::Undefined) => {}
            (_, "view.keys()", Value::Number(0.0)) => {}
            (_, "view.entries()", Value::Object(entry)) => {
                assert_eq!(
                    heap.get_property(entry, &property("0")).unwrap(),
                    Value::Number(0.0)
                );
                assert_eq!(
                    heap.get_property(entry, &property("1")).unwrap(),
                    Value::Number(97.0)
                );
            }
            (_, _, Value::Number(byte)) if byte == if live { 97.0 } else { 0.0 } => {}
            (_, _, value) => panic!("unexpected iterator value: {value:?}"),
        }
        if length == 0 {
            group.reads.clear();
            let (_, cost) = run(&mut group, STEP);
            assert_eq!(group.reads, [0]);
            completed_cost = Some(cost);
        }
        assert_eq!(cost, completed_cost.unwrap() + extra_cost);
        group.discard().unwrap();

        let mut retry = Trace {
            group: store.begin(Some("ready")).unwrap(),
            points: &points,
            reads: vec![],
        };
        let mut first_read_at = [None; 4];
        for budget in 0..cost {
            retry.reads.clear();
            assert!(matches!(
                evaluate(&mut retry, 1, STEP, budget).unwrap(),
                (DeliveryProgress::FuelExhausted { .. }, None)
            ));
            assert_eq!(retry.reads, (0..retry.reads.len()).collect::<Vec<_>>());
            for &index in &retry.reads {
                first_read_at[index].get_or_insert(budget);
            }
            assert_eq!(retry.group.read(&rollback_points).unwrap(), original);
        }
        let cursor_budget = first_read_at[0].unwrap();
        assert_eq!(first_read_at[1], Some(cursor_budget + 1));
        assert_eq!(first_read_at[2], Some(cursor_budget + 1));
        assert_eq!(
            first_read_at[3],
            (read_count == 4).then_some(cursor_budget + 2)
        );
        retry.reads.clear();
        assert!(matches!(
            evaluate(&mut retry, 1, STEP, cost).unwrap(),
            (DeliveryProgress::Quiescent { fuel }, Some(Evaluation::Completed(_)))
                if fuel.remaining == 0
        ));
        assert_eq!(retry.reads, (0..read_count).collect::<Vec<_>>());
        assert_ne!(
            retry.group.read_bounded(&points[0], 128).unwrap(),
            original[0]
        );
    }
}

struct Trace<'a, G> {
    group: G,
    points: &'a [PointKey],
    reads: Vec<usize>,
}

impl<G: StoreGroup> StoreGroup for Trace<'_, G> {
    fn checkpoint_format(&self) -> &str {
        self.group.checkpoint_format()
    }
    fn fail_group(&mut self) {
        self.group.fail_group();
    }
    fn stage_group(&mut self, changes: &[Change]) -> Result<(), StoreError> {
        self.group.stage_group(changes)
    }
    fn begin_delivery(&mut self) -> Result<(), StoreError> {
        self.group.begin_delivery()
    }
    fn stage(&mut self, changes: &[Change], outputs: &[Output]) -> Result<(), StoreError> {
        self.group.stage(changes, outputs)
    }
    fn read(&mut self, keys: &[PointKey]) -> Result<Vec<Option<Vec<u8>>>, StoreError> {
        assert!(keys.iter().all(|key| {
            !(self.points.contains(key) || key.space == Space::Heap && key.key.starts_with(&[5]))
        }));
        self.group.read(keys)
    }
    fn read_bounded(
        &mut self,
        key: &PointKey,
        limit: usize,
    ) -> Result<Option<Vec<u8>>, StoreError> {
        if let Some(index) = self.points.iter().position(|point| point == key) {
            self.reads.push(index);
            if index == 3 {
                assert_eq!(limit, 4096);
            }
        } else {
            assert!(!(key.space == Space::Heap && key.key.starts_with(&[5])));
        }
        self.group.read_bounded(key, limit)
    }
    fn finish_delivery(&mut self) -> Result<(), StoreError> {
        self.group.finish_delivery()
    }
    fn discard_delivery(&mut self) -> Result<(), StoreError> {
        self.group.discard_delivery()
    }
    fn discard(self) -> Result<(), StoreError> {
        self.group.discard()
    }
    fn commit(self, next: NextHead, retire: &[String]) -> Publication {
        self.group.commit(next, retire)
    }
}
