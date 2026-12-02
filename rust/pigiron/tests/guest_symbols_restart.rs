//! Small native checkpoint cases shared with the browser Symbol fixture.
#![forbid(unsafe_code)]
#![cfg(not(target_arch = "wasm32"))]

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{
        MemoryStore, NextHead, PointKey, Publication, Space, Store, StoreGroup,
        GUEST_SYMBOLS_FORMAT,
    },
    vm::{create_guest_symbols_compartment, run_delivery, DeliveryProgress, Endowment},
};

#[path = "../browser/guest-symbols-fixture.rs"]
mod fixture;

const PROFILE: ScriptProfile = ScriptProfile::GuestSymbols;
const BUDGET: u64 = 100_000;

fn install(group: &mut impl StoreGroup, source: &str) {
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    install_for_profile(group, 1, &artifact, PROFILE).unwrap();
}

fn run(group: &mut impl StoreGroup, source: &str, budget: u64) -> u64 {
    let progress = run_delivery(group, 1, source, budget).unwrap();
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("{progress:?}");
    };
    fuel.consumed
}

fn publish(group: impl StoreGroup, revision: &str) {
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version: GUEST_SYMBOLS_FORMAT.into(),
                consumer: Vec::new(),
            },
            &[],
        ),
        Publication::Committed(_)
    ));
}

fn outputs(store: &impl Store, revision: &str) -> Vec<u8> {
    let head = store.snapshot().unwrap().unwrap();
    store
        .batch(&head, revision)
        .unwrap()
        .unwrap()
        .iter()
        .flat_map(|output| output.payload.iter().copied())
        .collect()
}

fn provision(group: &mut impl StoreGroup) {
    create_guest_symbols_compartment(
        group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: 19,
        }],
    )
    .unwrap();
}

fn seed(store: &impl Store) {
    let mut group = store.begin(None).unwrap();
    provision(&mut group);
    const OUT: &str = "function out(x) { emit(new Uint8Array([x])); }";
    for source in [OUT, fixture::SETUP, fixture::SETTLE, fixture::VERIFY] {
        install(&mut group, source);
    }
    run(&mut group, OUT, BUDGET);
    run(&mut group, fixture::SETUP, BUDGET);
    publish(group, "pending");
    assert_eq!(outputs(store, "pending"), [190]);
}

fn finish(store: &impl Store, exact: Option<u64>) -> u64 {
    let mut group = store.begin(Some("pending")).unwrap();
    if let Some(exact) = exact {
        let head = store.snapshot().unwrap().unwrap();
        let progress = run_delivery(&mut group, 1, fixture::SETTLE, exact - 1).unwrap();
        assert!(matches!(progress, DeliveryProgress::FuelExhausted { .. }));
        assert_eq!(store.snapshot().unwrap().unwrap(), head);
        assert!(store.batch(&head, "settled").unwrap().is_none());
    }
    let consumed = run(&mut group, fixture::SETTLE, exact.unwrap_or(BUDGET));
    publish(group, "settled");
    assert_eq!(outputs(store, "settled"), [191, 194, 195, 192, 193, 199]);

    let mut group = store.begin(Some("settled")).unwrap();
    run(&mut group, fixture::VERIFY, BUDGET);
    publish(group, "verified");
    assert_eq!(outputs(store, "verified"), [196]);
    consumed
}

fn retry_registration(store: &impl Store) -> Vec<u8> {
    let mut group = store.begin(Some("verified")).unwrap();
    let mut key = b"script-symbol-registry/".to_vec();
    key.extend("retry".encode_utf16().flat_map(u16::to_be_bytes));
    let record = group
        .read_bounded(
            &PointKey {
                space: Space::Execution,
                key,
            },
            8,
        )
        .unwrap()
        .unwrap();
    assert_eq!(record.len(), 8);
    record
}

#[test]
fn memory_rollback_retries_the_complete_guest_delivery() {
    let baseline = MemoryStore::new();
    seed(&baseline);
    let exact = finish(&baseline, None);
    let replay = MemoryStore::new();
    seed(&replay);
    assert_eq!(finish(&replay, Some(exact)), exact);
    assert_eq!(retry_registration(&baseline), retry_registration(&replay));
}

#[cfg(feature = "native-sqlite")]
#[test]
fn sqlite_reopen_matches_memory_fuel_output_and_one_short_retry() {
    use pigiron::sqlite::SqliteStore;

    let baseline = MemoryStore::new();
    seed(&baseline);
    let exact = finish(&baseline, None);
    let directory = DatabaseDirectory::new();
    let path = directory.0.join("symbols.sqlite");
    seed(&SqliteStore::open(&path).unwrap());
    let cold = SqliteStore::open(&path).unwrap();
    assert_eq!(finish(&cold, Some(exact)), exact);
    assert_eq!(retry_registration(&baseline), retry_registration(&cold));
}

#[cfg(feature = "native-sqlite")]
struct DatabaseDirectory(std::path::PathBuf);

#[cfg(feature = "native-sqlite")]
impl DatabaseDirectory {
    fn new() -> Self {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static SERIAL: AtomicUsize = AtomicUsize::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "pigiron-symbols-{}-{}",
                std::process::id(),
                SERIAL.fetch_add(1, Ordering::Relaxed)
            ));
            match std::fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("{error}"),
            }
        }
    }
}

#[cfg(feature = "native-sqlite")]
impl Drop for DatabaseDirectory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(feature = "conformance-cli")]
#[test]
fn authorized_compartments_share_only_their_isolates_registry() {
    use pigiron::vm::admit_guest_compartment;

    const PREPARE: &str = "
        var main = Symbol.for('shared'), fresh = Symbol('shared');
        var child = new Compartment({ main, fresh });
    ";
    const CHILD: &str = "Symbol.for('shared') === main && Symbol('shared') !== fresh ? Symbol.for('from child') : undefined;";
    let check = format!(
        "emit(new Uint8Array([child.evaluate({CHILD:?}) === Symbol.for('from child') ? 197 : 99]));"
    );
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group);
    install(&mut group, PREPARE);
    install(&mut group, &check);
    run(&mut group, PREPARE, BUDGET);
    let artifact = compile_artifact_for_profile(CHILD, PROFILE).unwrap();
    admit_guest_compartment(&mut group, 1, "child", &artifact).unwrap();
    publish(group, "admitted");
    let mut group = store.begin(Some("admitted")).unwrap();
    run(&mut group, &check, BUDGET);
    publish(group, "shared");
    assert_eq!(outputs(&store, "shared"), [197]);

    let separate = MemoryStore::new();
    let mut group = separate.begin(None).unwrap();
    provision(&mut group);
    let source = "
        const first = Symbol.for('unrelated'), second = Symbol.for('from child');
        emit(new Uint8Array([first !== second && Symbol.for('from child') === second
            && Symbol.keyFor(first) === 'unrelated' && Symbol.keyFor(second) === 'from child'
            ? 198 : 99]));
    ";
    install(&mut group, source);
    run(&mut group, source, BUDGET);
    publish(group, "separate");
    assert_eq!(outputs(&separate, "separate"), [198]);
}
