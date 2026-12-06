use core::num::NonZeroU64;

use crate::{
    heap::{Heap, Value},
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{
        finalization_inventory::{directory_budget, trace::projected_edits},
        memory::MemoryGroup,
        MemoryStore, Store, StoreGroup,
    },
    vm::{
        compartment_global, create_finalization_cells_compartment, run_delivery, DeliveryProgress,
        Endowment,
    },
};

use super::{fixture::Index, run};

const COMPARTMENT: u64 = 1;
const BUDGET: u64 = 1_000_000;
const PROFILE: ScriptProfile = ScriptProfile::FinalizationRegistry68;
const CREATE: &str = r#"
    globalThis.events = "start;";
    globalThis.alias = { id: 1, hits: 0 };
    globalThis.a = new FinalizationRegistry(function (held) {
        "use strict";
        if (this !== undefined || (held.id === 1 && held !== alias)) {
            throw "wrong receiver or held identity";
        }
        events += "A" + held.id + ";";
        held.hits++;
        Promise.resolve().then(() => {
            events += "pA" + held.id + ";";
            held.hits++;
        });
        if (held.id === 2) throw "stop after consuming A2";
    });
    globalThis.b = new FinalizationRegistry(function (held) {
        "use strict";
        if (this !== undefined) throw "wrong receiver";
        events += "B" + held.id + ";";
        Promise.resolve().then(() => { events += "pB" + held.id + ";"; });
    });
    a.register({}, alias);
    b.register({}, { id: 1 });
    a.register({}, { id: 2, hits: 0 });
    a.register({}, { id: 3, hits: 0 });
"#;

fn seed(group: &mut MemoryGroup<'_>) -> Index {
    prepare(group, CREATE);
    clear(group)
}

fn install(group: &mut impl StoreGroup, source: &str) {
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    install_for_profile(group, COMPARTMENT, &artifact, PROFILE).unwrap();
}

fn prepare(group: &mut impl StoreGroup, source: &str) {
    create_finalization_cells_compartment(
        group,
        COMPARTMENT,
        &[Endowment {
            name: "out".into(),
            tag: 69,
        }],
    )
    .unwrap();
    install(group, source);
    quiescent(run_delivery(group, COMPARTMENT, source, BUDGET).unwrap());
}

fn clear(group: &mut MemoryGroup<'_>) -> Index {
    let edits = projected_edits(
        &group.finalization_inventory().unwrap(),
        directory_budget(256, 1 << 20).unwrap(),
    )
    .unwrap();
    group.stage_group(&edits).unwrap();
    Index::new(&edits)
}

mod unregister;

fn cleanup(
    group: &mut MemoryGroup<'_>,
    index: &mut Index,
    limit: u64,
    budget: u64,
) -> DeliveryProgress {
    run(group, index, NonZeroU64::new(limit).unwrap(), budget).unwrap()
}

fn guest_state(group: &mut impl StoreGroup, expected_events: &str, expected_hits: u32) {
    let global = compartment_global(group, COMPARTMENT).unwrap().unwrap();
    let key = |text: &str| text.encode_utf16().collect::<Vec<_>>();
    let mut heap = Heap::new(group);
    assert_eq!(
        heap.get_property(global, &key("events")).unwrap(),
        Value::String(key(expected_events))
    );
    let Value::Object(alias) = heap.get_property(global, &key("alias")).unwrap() else {
        panic!("missing held alias");
    };
    assert_eq!(
        heap.get_property(alias, &key("hits")).unwrap(),
        Value::Number(f64::from(expected_hits))
    );
}

fn quiescent(outcome: DeliveryProgress) -> u64 {
    let DeliveryProgress::Quiescent { fuel } = outcome else {
        panic!("expected cleanup to end quiescently: {outcome:?}");
    };
    fuel.consumed
}

#[test]
fn throw_stops_one_owner_but_fifo_drains_before_the_next_delivery() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    let mut index = seed(&mut group);
    quiescent(cleanup(&mut group, &mut index, 100, BUDGET));
    guest_state(&mut group, "start;A1;A2;pA1;pA2;", 2);
    quiescent(cleanup(&mut group, &mut index, 100, BUDGET));
    guest_state(&mut group, "start;A1;A2;pA1;pA2;B1;pB1;", 2);
    quiescent(cleanup(&mut group, &mut index, 100, BUDGET));
    guest_state(&mut group, "start;A1;A2;pA1;pA2;B1;pB1;A3;pA3;", 2);
    quiescent(cleanup(&mut group, &mut index, 100, BUDGET));
    guest_state(&mut group, "start;A1;A2;pA1;pA2;B1;pB1;A3;pA3;", 2);
    group.discard().unwrap();
}

#[test]
fn callback_limit_stops_selection_and_the_next_call_admits_the_earliest_remaining_owner() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    let mut index = seed(&mut group);
    quiescent(cleanup(&mut group, &mut index, 1, BUDGET));
    assert_eq!(index.owner_seeks, 1);
    guest_state(&mut group, "start;A1;pA1;", 2);
    quiescent(cleanup(&mut group, &mut index, 100, BUDGET));
    guest_state(&mut group, "start;A1;pA1;B1;pB1;", 2);
    quiescent(cleanup(&mut group, &mut index, 100, BUDGET));
    guest_state(&mut group, "start;A1;pA1;B1;pB1;A2;pA2;", 2);
    group.discard().unwrap();
}

#[test]
fn one_credit_short_rolls_back_consumption_callback_effects_and_fifo() {
    let store = MemoryStore::new();
    let mut calibrated = store.begin(None).unwrap();
    let mut index = seed(&mut calibrated);
    let required = quiescent(cleanup(&mut calibrated, &mut index, 100, BUDGET));
    guest_state(&mut calibrated, "start;A1;A2;pA1;pA2;", 2);
    calibrated.discard().unwrap();

    let mut group = store.begin(None).unwrap();
    let mut index = seed(&mut group);
    let short = required.checked_sub(1).unwrap();
    let result = cleanup(&mut group, &mut index, 100, short);
    assert!(
        matches!(result, DeliveryProgress::FuelExhausted { fuel } if fuel.initial == short),
        "{result:?}"
    );
    guest_state(&mut group, "start;", 0);
    let retry = quiescent(cleanup(&mut group, &mut index, 100, required));
    assert_eq!(retry, required);
    guest_state(&mut group, "start;A1;A2;pA1;pA2;", 2);
    quiescent(cleanup(&mut group, &mut index, 100, BUDGET));
    guest_state(&mut group, "start;A1;A2;pA1;pA2;B1;pB1;", 2);
    group.discard().unwrap();
}

#[test]
fn before_first_gc_only_the_input_and_empty_vat_seek_are_charged() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_finalization_cells_compartment(&mut group, COMPARTMENT, &[]).unwrap();
    let mut index = Index::default();
    for budget in 0..=1 {
        let outcome = cleanup(&mut group, &mut index, u64::MAX, budget);
        assert!(matches!(outcome, DeliveryProgress::FuelExhausted { fuel }
            if fuel.consumed == budget && fuel.remaining == 0));
    }
    assert_eq!(quiescent(cleanup(&mut group, &mut index, u64::MAX, 2)), 2);
    assert_eq!(index.owner_seeks, 0);
    assert!(group
        .read_bounded(&super::collection_key(), 8)
        .unwrap()
        .is_none());
    group.discard().unwrap();
}

#[test]
fn callback_width_refusal_preserves_the_saved_registry_and_all_cells() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    let mut index = seed(&mut group);
    // Input, vat seek and callback framing fit. One remaining credit
    // cannot pay for the complete serialized closure reference.
    let result = cleanup(&mut group, &mut index, 1, 4);
    assert!(matches!(result, DeliveryProgress::FuelExhausted { fuel }
        if fuel.consumed == 3 && fuel.remaining == 1));
    assert_eq!(index.owner_seeks, 0);
    guest_state(&mut group, "start;", 0);
    quiescent(cleanup(&mut group, &mut index, 1, BUDGET));
    guest_state(&mut group, "start;A1;pA1;", 2);
    group.discard().unwrap();
}
