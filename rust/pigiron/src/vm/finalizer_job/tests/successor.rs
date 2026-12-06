//! FINREACH-COVERAGE-1 and CLEANUP69-TUPLE-1 on fresh disposable writers.
use super::*;
use crate::{
    program_wire::code_key,
    store::{Change, NextHead, Publication, StoreErrorKind, FINALIZATION_CLEANUP_FORMAT},
    vm::provision_cleanup_trial,
};
const PROFILE_69: ScriptProfile = ScriptProfile::FinalizationRegistry69;

const CREATE: &str = r#"
    const token = {};
    const registry = new FinalizationRegistry(held => {
        out(new Uint8Array([held]));
        Promise.resolve().then(() => out(new Uint8Array([held + 10])));
    });
    let wake;
    const waiting = new Promise(resolve => { wake = resolve; });
    async function wait(x) { await waiting; return x; }
    function* park(x) { yield 1; return x; }
    async function* later(x) { await waiting; return x; }
    function tag(parts) { registry.register(parts.raw, 6); }
    tag`a${0}b`;
    class Box { constructor() { this.value = {}; } read() { return () => this.value; } }
    let box = new Box();
    let reader = box.read();
    let first = {}, second = {}, third = {};
    registry.register(first, 1);
    registry.register(second, 2);
    registry.register(third, 3);
    registry.register(box.value, 4);
    registry.register({}, 5, token);
    let parked = park(first);
    parked.next();
    wait(second);
    const active = later(third);
    active.next();
    first = second = third = box = undefined;
    out(new Uint8Array([0]));
"#;
const RELEASE: &str = "parked.next(); reader = undefined; wake(undefined);";

fn bootstrap(writer: &mut impl StoreGroup) -> DeliveryProgress {
    setup(writer, CREATE, RELEASE)
}

fn setup(writer: &mut impl StoreGroup, create: &str, edit: &str) -> DeliveryProgress {
    assert_eq!(writer.checkpoint_format(), FINALIZATION_CLEANUP_FORMAT);
    assert!(!writer.supports_consumer_message_delivery());
    provision_cleanup_trial(
        writer,
        COMPARTMENT,
        &[Endowment {
            name: "out".into(),
            tag: 69,
        }],
    )
    .unwrap();
    for source in [create, edit] {
        let code = compile_artifact_for_profile(source, PROFILE_69).unwrap();
        install_for_profile(writer, COMPARTMENT, &code, PROFILE_69).unwrap();
    }
    let progress = run_delivery(writer, COMPARTMENT, create, BUDGET).unwrap();
    assert!(
        matches!(progress, DeliveryProgress::Quiescent { fuel } if fuel.schedule == PROFILE_69.schedule()),
        "{progress:?}"
    );
    progress
}

fn refuse_publication(writer: impl StoreGroup) {
    let result = writer.commit(
        NextHead {
            revision: "trial".into(),
            format_version: FINALIZATION_CLEANUP_FORMAT.into(),
            consumer: vec![],
        },
        &[],
    );
    assert!(
        matches!(result, Publication::Failed(error) if error.kind == StoreErrorKind::UnsupportedFormat)
    );
}

fn check_outputs(writer: &MemoryGroup<'_>, expected: &[u8]) {
    let outputs = writer.staged_outputs();
    assert_eq!(outputs.len(), expected.len(), "{outputs:?}");
    for (out, byte) in outputs.iter().zip(expected) {
        assert_eq!(out.tag, 69);
        assert_eq!(out.payload, [*byte]);
    }
}

#[test]
fn successor_needs_history_and_refuses_unreferenced_prior_code_before_clearing() {
    let memory = MemoryStore::new();
    let mut writer = memory.begin(None).unwrap();
    assert!(provision_cleanup_trial(&mut writer, COMPARTMENT, &[]).is_err());
    writer.select_cleanup_trial().unwrap();
    bootstrap(&mut writer);
    check_outputs(&writer, &[0]);
    assert!(writer.finalization_inventory().is_err());
    assert!(writer
        .registration_inventory()
        .unwrap()
        .projection()
        .is_err());
    let prior = compile_artifact_for_profile(CREATE, PROFILE).unwrap();
    let key = code_key(&prior.identity());
    writer
        .stage_group(&[Change::Put(key.clone(), prior.bytes().to_vec())])
        .unwrap();
    let mut index = Index::bind(&mut writer).unwrap();
    let error = index
        .collect(&mut writer, CollectionInput, BUDGET)
        .unwrap_err();
    assert_eq!(error.kind, StoreErrorKind::Corrupt, "{error:?}");
    assert_eq!(writer.completed_inputs(), 1);
    check_outputs(&writer, &[0]);
    writer.stage_group(&[Change::Delete(key)]).unwrap();
    quiescent(index.collect(&mut writer, CollectionInput, BUDGET).unwrap());
    quiescent(cleanup(&mut writer, &mut index, 10, BUDGET));
    check_outputs(&writer, &[0, 5, 15]);
    refuse_publication(writer);
    assert!(memory.snapshot().unwrap().is_none());
}

#[cfg(feature = "native-sqlite")]
#[test]
fn saved_code_preserves_targets_until_resume_on_both_successor_writers() {
    use crate::{
        sqlite::{layout_tests::Fixture, CleanupIndex, SqliteStore},
        vm::{finalizer_job::run_attempt, CleanupDeliveryInput},
    };
    let fixture = Fixture::new();
    let memory = MemoryStore::new();
    let sql = SqliteStore::open_cleanup_trial(fixture.database()).unwrap();
    let mut a = memory.begin(None).unwrap();
    let mut b = sql.begin(None).unwrap();
    a.select_cleanup_trial().unwrap();
    b.select_cleanup_trial().unwrap();
    assert_eq!(bootstrap(&mut a), bootstrap(&mut b));
    let mut first = Index::bind(&mut a).unwrap();
    let mut second = CleanupIndex::bind(&mut b).unwrap();
    let input = CleanupDeliveryInput { callback_limit: 10 };
    for round in 0..3 {
        if round == 1 {
            let release = first.script(&mut a, COMPARTMENT, RELEASE, BUDGET).unwrap();
            assert_eq!(
                release,
                super::super::run_script(&mut b, &mut second, COMPARTMENT, RELEASE, BUDGET)
                    .unwrap()
            );
            quiescent(release);
        }
        let prior = a.staged_outputs().to_vec();
        let gc = first.collect(&mut a, CollectionInput, BUDGET).unwrap();
        assert_eq!(gc, second.collect(&mut b, CollectionInput, BUDGET).unwrap());
        quiescent(gc);
        assert_eq!(
            rows(&a.registration_inventory().unwrap()),
            rows(&b.registration_inventory().unwrap())
        );
        assert_eq!(a.staged_outputs(), prior);
        assert_eq!(CleanupIndex::outputs(&mut b).unwrap(), prior);
        let budget = if round == 2 { 2 } else { BUDGET };
        let callbacks = cleanup(&mut a, &mut first, 10, budget);
        assert_eq!(
            callbacks,
            run_attempt(&mut b, &mut second, input, budget).unwrap()
        );
        quiescent(callbacks);
        let expected: &[u8] = if round == 0 {
            &[0, 5, 15]
        } else {
            &[0, 5, 15, 1, 2, 3, 4, 11, 12, 13, 14]
        };
        check_outputs(&a, expected);
        assert_eq!(CleanupIndex::outputs(&mut b).unwrap(), a.staged_outputs());
        assert_eq!(a.completed_inputs(), CleanupIndex::completed(&b));
    }
    refuse_publication(a);
    refuse_publication(b);
    assert!(sql.snapshot().unwrap().is_none());
    assert!(memory.snapshot().unwrap().is_none());
}

const MIXED: &str = r#"
    const token = {}, other = {}, retained = {};
    const registry = new FinalizationRegistry(n => out(new Uint8Array([n])));
    registry.register({}, 1, token);
    registry.register(retained, 2, token);
    registry.register({}, 3, other);
    registry.register({}, 4);
    out(new Uint8Array([0]));
"#;

const REMOVE: &str = r#"
    out(new Uint8Array([registry.unregister(token) ? 7 : 8]));
    Promise.resolve().then(() => {
        out(new Uint8Array([registry.unregister(other) ? 9 : 10]));
    });
"#;

fn script_cost() -> u64 {
    let memory = MemoryStore::new();
    let mut control = memory.begin(None).unwrap();
    control.select_cleanup_trial().unwrap();
    setup(&mut control, MIXED, REMOVE);
    let mut index = clear(&mut control);
    let spent = quiescent(
        index
            .script(&mut control, COMPARTMENT, REMOVE, BUDGET)
            .unwrap(),
    );
    check_outputs(&control, &[0, 7, 9]);
    control.discard().unwrap();
    spent
}

#[test]
fn ordinary_script_and_reaction_unregister_are_one_replayable_input() {
    let exact = script_cost();
    let memory = MemoryStore::new();
    let mut writer = memory.begin(None).unwrap();
    writer.select_cleanup_trial().unwrap();
    setup(&mut writer, MIXED, REMOVE);
    let mut index = clear(&mut writer);
    let short = index
        .script(&mut writer, COMPARTMENT, REMOVE, exact - 1)
        .unwrap();
    assert!(matches!(short, DeliveryProgress::FuelExhausted { .. }));
    check_outputs(&writer, &[0]);
    assert_eq!(writer.completed_inputs(), 2);
    assert_eq!(
        quiescent(
            index
                .script(&mut writer, COMPARTMENT, REMOVE, exact)
                .unwrap()
        ),
        exact
    );
    check_outputs(&writer, &[0, 7, 9]);
    quiescent(index.collect(&mut writer, CollectionInput, BUDGET).unwrap());
    quiescent(cleanup(&mut writer, &mut index, 10, BUDGET));
    check_outputs(&writer, &[0, 7, 9, 4]);
    writer.discard().unwrap();
}

#[cfg(feature = "native-sqlite")]
fn rows(
    source: &impl crate::store::finalization_inventory::InventoryReader,
) -> Vec<(crate::store::PointKey, Vec<u8>)> {
    use crate::store::finalization_inventory::{advancing_budget, InventoryProgress};
    let mut result = Vec::new();
    let grant = advancing_budget(256, 1 << 20).unwrap();
    loop {
        let after = result.last().map(|(key, _)| key);
        match source.read_after(after, grant).outcome.unwrap() {
            InventoryProgress::Point { key, value } => result.push((key, value)),
            InventoryProgress::Exhausted => return result,
            InventoryProgress::Deferred => panic!("successor fixture exceeded its grant"),
        }
    }
}

#[cfg(feature = "native-sqlite")]
#[test]
fn sqlite_ordinary_unregister_rolls_back_the_exact_image_and_preserves_unrelated_cells() {
    use crate::{
        sqlite::{layout_tests::Fixture, CleanupIndex, SqliteStore},
        vm::{
            finalizer_job::{run_attempt, run_script},
            CleanupDeliveryInput,
        },
    };
    let exact = script_cost();
    let fixture = Fixture::new();
    let sql = SqliteStore::open_cleanup_trial(fixture.database()).unwrap();
    let mut writer = sql.begin(None).unwrap();
    writer.select_cleanup_trial().unwrap();
    setup(&mut writer, MIXED, REMOVE);
    let mut index = CleanupIndex::bind(&mut writer).unwrap();
    quiescent(index.collect(&mut writer, CollectionInput, BUDGET).unwrap());
    let before = rows(&writer.registration_inventory().unwrap());
    let prior = CleanupIndex::outputs(&mut writer).unwrap();
    let rejected = run_script(&mut writer, &mut index, COMPARTMENT, REMOVE, exact - 1).unwrap();
    assert!(matches!(rejected, DeliveryProgress::FuelExhausted { .. }));
    assert_eq!(before, rows(&writer.registration_inventory().unwrap()));
    assert_eq!(prior, CleanupIndex::outputs(&mut writer).unwrap());
    assert_eq!(CleanupIndex::completed(&writer), 2);
    assert_eq!(
        quiescent(run_script(&mut writer, &mut index, COMPARTMENT, REMOVE, exact).unwrap()),
        exact
    );
    quiescent(index.collect(&mut writer, CollectionInput, BUDGET).unwrap());
    let input = CleanupDeliveryInput { callback_limit: 10 };
    quiescent(run_attempt(&mut writer, &mut index, input, BUDGET).unwrap());
    let outputs = CleanupIndex::outputs(&mut writer).unwrap();
    assert_eq!(outputs.len(), 4);
    for (output, expected) in outputs.iter().zip([0, 7, 9, 4]) {
        assert_eq!(output.tag, 69);
        assert_eq!(output.payload, [expected]);
    }
    writer.discard().unwrap();
}
