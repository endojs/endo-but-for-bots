use pigiron::{
    heap::Heap,
    program_wire::{compile_artifact, install},
    store::{MemoryStore, NextHead, Publication, Store, StoreGroup},
    vm::{compartment_global, create_compartment, run_delivery, DeliveryProgress, Endowment},
};

const TAG: u32 = 7;

fn next(revision: &str) -> NextHead {
    NextHead {
        revision: revision.into(),
        format_version: "1".into(),
        consumer: Vec::new(),
    }
}

fn output_endowment() -> Endowment {
    Endowment {
        name: "emit".into(),
        tag: TAG,
    }
}

fn grant(group: &mut impl StoreGroup, compartment: u64, source: &str) {
    install(group, compartment, &compile_artifact(source).unwrap()).unwrap();
}

fn execute(group: &mut impl StoreGroup, compartment: u64, source: &str) {
    assert!(matches!(
        run_delivery(group, compartment, source, 1_000).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
}

fn property(name: &str) -> Vec<u16> {
    name.encode_utf16().collect()
}

#[test]
fn saved_closures_share_lexicals_and_keep_their_home_globals() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_compartment(&mut group, 1, &[]).unwrap();
    create_compartment(&mut group, 2, &[output_endowment()]).unwrap();

    let setup = "
        globalThis.n = 70;
        function make(v) {
            let x = v;
            return {
                add: function(step) { x = x + step; return x + globalThis.n; },
                read: function() { return x; }
            };
        }
        globalThis.pair = make(4);
    ";
    let inspect = "
        globalThis.n = 5;
        emit(new Uint8Array([shared.add(2), shared.read(), globalThis.n]));
    ";
    grant(&mut group, 1, setup);
    grant(&mut group, 2, inspect);
    assert_eq!(
        run_delivery(&mut group, 2, setup, 1_000).unwrap(),
        DeliveryProgress::Rejected
    );
    execute(&mut group, 1, setup);

    let source = compartment_global(&mut group, 1).unwrap().unwrap();
    let target = compartment_global(&mut group, 2).unwrap().unwrap();
    let mut heap = Heap::for_initialization(&mut group);
    let pair = heap.get_property(source, &property("pair")).unwrap();
    heap.set_property(target, &property("shared"), &pair)
        .unwrap();
    assert!(matches!(
        group.commit(next("setup"), &[]),
        Publication::Committed(_)
    ));

    let mut group = store.begin(Some("setup")).unwrap();
    execute(&mut group, 2, inspect);
    assert!(matches!(
        group.commit(next("inspect"), &[]),
        Publication::Committed(_)
    ));
    let head = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&head, "inspect").unwrap().unwrap();
    assert_eq!(head.frontier, "2");
    assert_eq!(batch.len(), 1);
    assert_eq!(batch[0].tag, TAG);
    assert_eq!(batch[0].payload, [76, 6, 5]);
}

#[test]
fn computed_property_assignment_orders_coercion_and_rhs() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_compartment(&mut group, 1, &[output_endowment()]).unwrap();

    let source = "
        let trace = 0;
        function rhs() { trace = trace * 10 + 1; return 7; }
        let key = {toString: function() { trace = trace * 10 + 2; return 'a'; }};
        let target = {};
        target[key] = rhs();
        let simple = trace;
        trace = 0;
        target[key] += rhs();
        emit(new Uint8Array([simple, trace, target.a]));
    ";
    grant(&mut group, 1, source);
    execute(&mut group, 1, source);
    assert!(matches!(
        group.commit(next("coercion"), &[]),
        Publication::Committed(_)
    ));
    let head = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&head, "coercion").unwrap().unwrap();
    assert_eq!(batch[0].payload, [12, 212, 14]);
}

#[test]
fn exhausted_delivery_discards_its_writes_and_outbound_intent() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_compartment(&mut group, 1, &[output_endowment()]).unwrap();

    let setup = "
        let map = new Map();
        map.set(-0, 20);
        map.set(NaN, 30);
        let bytes = new Uint8Array([10, map.get(0), map.get(0 / 0)]);
        emit(bytes.subarray(1));
        bytes[1] = 0;
    ";
    let exhaust = "bytes[1] = 50; emit(bytes); while (true) {}";
    let abrupt = "bytes[0] = 18; emit(bytes); missingName;";
    let read = "emit(bytes);";
    for source in [setup, exhaust, abrupt, read] {
        grant(&mut group, 1, source);
    }
    execute(&mut group, 1, setup);
    assert!(matches!(
        run_delivery(&mut group, 1, exhaust, 1_000).unwrap(),
        DeliveryProgress::FuelExhausted { .. }
    ));
    execute(&mut group, 1, read);
    execute(&mut group, 1, abrupt);
    assert!(matches!(
        group.commit(next("effects"), &[]),
        Publication::Committed(_)
    ));
    let head = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&head, "effects").unwrap().unwrap();
    assert_eq!(head.frontier, "3");
    assert_eq!(batch.len(), 3);
    assert_eq!(batch[0].payload, [20, 30]);
    assert_eq!(batch[1].payload, [10, 0, 30]);
    assert_eq!(batch[2].payload, [18, 0, 30]);
}
