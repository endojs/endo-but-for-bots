//! Native checkpoint and fuel parity for nullish coalescing.
#![forbid(unsafe_code)]
#![cfg(not(target_arch = "wasm32"))]

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{
        Change, MemoryStore, NextHead, Output, PointKey, Publication, Store, StoreError,
        StoreGroup, COALESCING_FORMAT,
    },
    vm::{create_coalescing_compartment, run_delivery, DeliveryProgress, Endowment},
};

#[path = "../browser/coalescing-fixture.rs"]
mod fixture;

const PROFILE: ScriptProfile = ScriptProfile::Coalescing;
const BUDGET: u64 = 1_000_000;
const EARLIER: &str = "out(8);";
const OUT: &str = "function out(x) { emit(new Uint8Array([x])); }";

fn install(group: &mut impl StoreGroup, source: &str) {
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    install_for_profile(group, 1, &artifact, PROFILE).unwrap();
}

fn run(group: &mut impl StoreGroup, source: &str, budget: u64) -> u64 {
    let progress = run_delivery(group, 1, source, budget).unwrap();
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("{progress:?}");
    };
    assert_eq!(fuel.schedule, "pigiron-script-work-20");
    assert_eq!(fuel.remaining, budget - fuel.consumed);
    fuel.consumed
}

fn publish(group: impl StoreGroup, revision: &str) {
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version: COALESCING_FORMAT.into(),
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
    create_coalescing_compartment(
        group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: 20,
        }],
    )
    .unwrap();
}

fn seed(store: &impl Store) -> u64 {
    let mut group = store.begin(None).unwrap();
    provision(&mut group);
    for source in [
        OUT,
        EARLIER,
        fixture::SETUP,
        fixture::SETTLE,
        fixture::VERIFY,
    ] {
        install(&mut group, source);
    }
    run(&mut group, OUT, BUDGET);
    let fuel = run(&mut group, fixture::SETUP, BUDGET);
    publish(group, "pending");
    assert_eq!(
        outputs(store, "pending"),
        [204, 201, 204, 202, 205, 206, 207, 203, 208, 209]
    );
    fuel
}

fn finish(store: &impl Store, exact: Option<u64>) -> (u64, u64, u64) {
    let mut group = store.begin(Some("pending")).unwrap();
    let earlier = run(&mut group, EARLIER, BUDGET);
    if let Some(exact) = exact {
        let head = store.snapshot().unwrap().unwrap();
        let progress = run_delivery(&mut group, 1, fixture::SETTLE, exact - 1).unwrap();
        let DeliveryProgress::FuelExhausted { fuel } = progress else {
            panic!("{progress:?}");
        };
        assert_eq!(fuel.consumed, exact - 1);
        assert_eq!(fuel.remaining, 0);
        assert_eq!(store.snapshot().unwrap().unwrap(), head);
        assert!(store.batch(&head, "settled").unwrap().is_none());
    }
    let consumed = run(&mut group, fixture::SETTLE, exact.unwrap_or(BUDGET));
    publish(group, "settled");
    assert_eq!(
        outputs(store, "settled"),
        [8, 210, 211, 212, 213, 214, 215, 216, 217, 218, 219]
    );

    let mut group = store.begin(Some("settled")).unwrap();
    let verified = run(&mut group, fixture::VERIFY, BUDGET);
    publish(group, "verified");
    assert_eq!(outputs(store, "verified"), [220]);
    (earlier, consumed, verified)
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
                "pigiron-coalescing-{}-{}",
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

#[test]
fn memory_rollback_preserves_prior_delivery_and_replays_awaits() {
    let baseline = MemoryStore::new();
    let prepared = seed(&baseline);
    let uninterrupted = finish(&baseline, None);
    let replay = MemoryStore::new();
    assert_eq!(seed(&replay), prepared);
    assert_eq!(finish(&replay, Some(uninterrupted.1)), uninterrupted);
}

#[cfg(feature = "native-sqlite")]
#[test]
fn sqlite_fresh_open_preserves_fuel_outputs_and_await_roles() {
    use pigiron::sqlite::SqliteStore;

    let baseline = MemoryStore::new();
    let prepared = seed(&baseline);
    let uninterrupted = finish(&baseline, None);
    let directory = DatabaseDirectory::new();
    let path = directory.0.join("coalescing.sqlite");
    assert_eq!(seed(&SqliteStore::open(&path).unwrap()), prepared);
    let cold = SqliteStore::open(&path).unwrap();
    assert_eq!(finish(&cold, Some(uninterrupted.1)), uninterrupted);
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Trace {
    reads: Vec<(PointKey, usize)>,
    staged_outputs: Vec<u8>,
    staged_changes: usize,
}

struct Traced<G> {
    group: G,
    in_delivery: bool,
    trace: Trace,
}

impl<G: StoreGroup> StoreGroup for Traced<G> {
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
        self.group.begin_delivery()?;
        self.in_delivery = true;
        Ok(())
    }

    fn stage(&mut self, changes: &[Change], outputs: &[Output]) -> Result<(), StoreError> {
        self.trace.staged_changes += changes.len();
        self.trace.staged_outputs.extend(
            outputs
                .iter()
                .flat_map(|output| output.payload.iter().copied()),
        );
        self.group.stage(changes, outputs)
    }

    fn read(&mut self, keys: &[PointKey]) -> Result<Vec<Option<Vec<u8>>>, StoreError> {
        if self.in_delivery {
            self.trace
                .reads
                .extend(keys.iter().cloned().map(|key| (key, usize::MAX)));
        }
        self.group.read(keys)
    }

    fn read_bounded(
        &mut self,
        key: &PointKey,
        max_bytes: usize,
    ) -> Result<Option<Vec<u8>>, StoreError> {
        if self.in_delivery {
            self.trace.reads.push((key.clone(), max_bytes));
        }
        self.group.read_bounded(key, max_bytes)
    }

    fn finish_delivery(&mut self) -> Result<(), StoreError> {
        self.in_delivery = false;
        self.group.finish_delivery()
    }

    fn discard_delivery(&mut self) -> Result<(), StoreError> {
        self.in_delivery = false;
        self.group.discard_delivery()
    }

    fn discard(self) -> Result<(), StoreError> {
        self.group.discard()
    }

    fn commit(self, next: NextHead, retire: &[String]) -> Publication {
        self.group.commit(next, retire)
    }
}

fn measure(store: &impl Store, source: &str) -> (u64, Trace) {
    let mut group = Traced {
        group: store.begin(Some("ready")).unwrap(),
        in_delivery: false,
        trace: Trace::default(),
    };
    let fuel = run(&mut group, source, BUDGET);
    (fuel, group.trace)
}

#[test]
fn branch_work_and_heap_trace_are_independent_of_value_kind_and_width() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group);
    // The inherited String limit is 65,536 UTF-16 code units.
    let setup = format!(
        "const stem = '{}', short = 's', wide = stem + stem, symbol = Symbol('dynamic'), obj = {{}};",
        "s".repeat(32_768)
    );
    install(&mut group, &setup);
    let values = ["short", "wide", "symbol", "obj"];
    for value in values {
        for source in [
            format!("{value};"),
            format!("{value} ?? missingOperand;"),
            format!("null ?? {value};"),
        ] {
            install(&mut group, &source);
        }
    }
    run(&mut group, &setup, BUDGET);
    publish(group, "ready");
    for value in values {
        let (base, baseline) = measure(&store, &format!("{value};"));
        let (bypassed, bypass_trace) = measure(&store, &format!("{value} ?? missingOperand;"));
        let (fallback, fallback_trace) = measure(&store, &format!("null ?? {value};"));
        assert_eq!(bypassed - base, 1, "{value}");
        // The literal contributes one credit before the branch and Pop.
        assert_eq!(fallback - base - 1, 2, "{value}");
        assert_eq!(bypass_trace, baseline, "{value}");
        assert_eq!(fallback_trace, baseline, "{value}");
        assert!(!baseline
            .reads
            .iter()
            .any(|(key, _)| key.key.starts_with(b"script-symbol-meta/")
                || key.key.starts_with(b"script-symbol-registry/")));
    }
}

#[test]
fn fuel_before_branch_and_pop_discards_staged_guest_effects() {
    const STATE: &str = "let count = 0;";
    const LEFT_ONLY: &str = "out(221); count++; null;";
    const COALESCE: &str = "out(221); count++; null ?? out(222);";
    const VERIFY: &str = "out(count === 1 ? 223 : 99);";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group);
    for source in [OUT, STATE, EARLIER, LEFT_ONLY, COALESCE, VERIFY] {
        install(&mut group, source);
    }
    run(&mut group, OUT, BUDGET);
    run(&mut group, STATE, BUDGET);
    publish(group, "ready");

    let (left, _) = measure(&store, LEFT_ONLY);
    // Remove just SetCompletion and ReturnScript from the left-only control.
    let before_branch = left - 2;
    let before_pop = before_branch + 1;
    let (exact, _) = measure(&store, COALESCE);
    let mut group = Traced {
        group: store.begin(Some("ready")).unwrap(),
        in_delivery: false,
        trace: Trace::default(),
    };
    run(&mut group, EARLIER, BUDGET);
    let before = store.snapshot().unwrap().unwrap();
    for budget in [before_branch, before_pop, exact - 1] {
        group.trace = Trace::default();
        let progress = run_delivery(&mut group, 1, COALESCE, budget).unwrap();
        let DeliveryProgress::FuelExhausted { fuel } = progress else {
            panic!("{progress:?}");
        };
        assert_eq!(fuel.consumed, budget);
        assert_eq!(fuel.remaining, 0);
        let expected: &[u8] = if budget == exact - 1 {
            &[221, 222]
        } else {
            &[221]
        };
        assert_eq!(group.trace.staged_outputs, expected);
        assert_eq!(store.snapshot().unwrap().unwrap(), before);
        assert!(store.batch(&before, "retried").unwrap().is_none());
    }
    assert_eq!(run(&mut group, COALESCE, exact), exact);
    run(&mut group, VERIFY, BUDGET);
    publish(group, "retried");
    assert_eq!(outputs(&store, "retried"), [8, 221, 222, 223]);
}
