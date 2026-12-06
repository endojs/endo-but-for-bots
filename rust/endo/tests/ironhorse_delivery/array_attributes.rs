use endo::ironhorse_delivery::{DeliveryMachine, Limits, Program};
use ironhorse_snapshot::publication::Effect;
use ironhorse_snapshot::store::{HeapStore, MemoryStore};
use ironhorse_store_sqlite::SqliteHeapStore;
use ironhorse_vm::DeliveryReceipt;

#[path = "../../../engine/targets/native/fixtures/native-array-item-attributes/oracle.rs"]
mod oracle;

const TAG: u32 = 7;
const FUEL: u64 = 1_000_000_000;

fn assert_effect(effects: &[Effect], expected: &[u8], context: &str) {
    assert_eq!(
        effects.len(),
        1,
        "{context}: expected one effect with bytes {expected:02x?}, got {effects:02x?}"
    );
    let effect = &effects[0];
    assert_eq!(effect.tag, TAG, "{context}: effect tag");
    if effect.bytes != expected {
        let position = effect
            .bytes
            .iter()
            .zip(expected)
            .position(|(actual, expected)| actual != expected)
            .unwrap_or_else(|| effect.bytes.len().min(expected.len()));
        panic!(
            "{context}: effect differs at byte offset {position}: expected {:02x?}, got {:02x?}; expected bytes {expected:02x?}, got {:02x?}",
            expected.get(position),
            effect.bytes.get(position),
            effect.bytes,
        );
    }
}

fn exercise<S: HeapStore>(
    store: S,
    catalog: impl Fn() -> Program,
    mut reopen_store: impl FnMut(S) -> S,
    run: &str,
) -> Vec<DeliveryReceipt> {
    let program = catalog();
    let profile = program.profile();
    let limits = Limits::default();
    let mut machine = DeliveryMachine::create(store, program, limits, b"start").unwrap();
    let mut previous = machine.committed().unwrap();
    assert_eq!(previous.frontier, 0, "{run}: initial frontier");
    assert!(previous.pending.is_empty(), "{run}: initial pending");

    let mut receipts = Vec::with_capacity(oracle::STEPS.len());
    for (index, (entry, _, expected)) in oracle::STEPS.into_iter().enumerate() {
        let ordinal = index as u64 + 1;
        let context = format!("{run}: input {ordinal} ({entry})");
        let receipt = machine
            .deliver(ordinal, entry, FUEL)
            .unwrap_or_else(|error| panic!("{context}: delivery: {error:?}"));
        assert_eq!(machine.committed().unwrap(), previous, "{context}: staged");
        receipts.push(receipt);

        let id = (ordinal as u128).to_be_bytes();
        machine
            .publish(id, entry.as_bytes())
            .unwrap_or_else(|error| panic!("{context}: publication: {error:?}"));
        let published = machine.committed().unwrap();
        assert_eq!(published.frontier, ordinal, "{context}: frontier");
        assert_eq!(published.profile, profile, "{context}: profile");
        assert_eq!(published.transaction, entry.as_bytes(), "{context}: cursor");
        assert_eq!(published.pending.len(), index + 1, "{context}: pending");
        assert_eq!(
            published.pending[..index],
            previous.pending,
            "{context}: earlier pending batches"
        );
        let batch = &published.pending[index];
        assert_effect(&batch.effects, expected, &context);
        assert_eq!(batch.proof.id, id, "{context}: publication ID");
        assert_eq!(batch.proof.expected, previous.head, "{context}: prior head");
        assert_eq!(batch.proof.committed, published.head, "{context}: head");
        assert_eq!(
            published.last_proof,
            Some(batch.proof),
            "{context}: latest proof"
        );
        let occurrence = batch.occurrence_id(0).expect("published effect occurrence");
        assert!(
            previous
                .pending
                .iter()
                .all(|batch| batch.occurrence_id(0) != Some(occurrence)),
            "{context}: duplicate effect occurrence"
        );

        let store = reopen_store(machine.into_store());
        machine = DeliveryMachine::resume(store, catalog(), limits)
            .unwrap_or_else(|error| panic!("{context}: resume: {error:?}"));
        assert_eq!(
            machine.committed().unwrap(),
            published,
            "{context}: resumed"
        );
        previous = published;
    }
    receipts
}

#[test]
fn assignment_survives_publication() {
    let entries = oracle::STEPS.map(|(entry, script, _)| (entry, script));
    for (name, s1) in [("M3", false), ("S1", true)] {
        let catalog = || {
            if s1 {
                Program::compile_sort(&entries, TAG)
            } else {
                Program::compile(&entries, TAG)
            }
            .unwrap_or_else(|error| panic!("{name}: compile fixture: {error:?}"))
        };
        let memory = exercise(
            MemoryStore::new(),
            catalog,
            |store| store,
            &format!("{name}/Memory"),
        );
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("array-attributes.db");
        let profile = catalog().profile();
        let open = || SqliteHeapStore::open_publication(&path, profile).unwrap();
        let sqlite = exercise(
            open(),
            catalog,
            |store| {
                drop(store);
                open()
            },
            &format!("{name}/SQLite"),
        );
        for (index, &(entry, _, _)) in oracle::STEPS.iter().enumerate() {
            assert_eq!(
                memory[index],
                sqlite[index],
                "{name}: input {} ({entry}): Memory and SQLite receipts",
                index + 1
            );
        }
    }
}
