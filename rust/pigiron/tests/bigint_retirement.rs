//! Native selected retirement of BigInt-bearing spread and generator points.
#![cfg(all(
    feature = "native-sqlite",
    feature = "conformance-cli",
    not(target_arch = "wasm32")
))]

use std::{
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{Change, NextHead, Output, PointKey, PrecopyRead, Publication, StoreError, StoreGroup},
    vm::{
        create_bigint_primitive_compartment, create_string_code_units_compartment, evaluate,
        DeliveryProgress, Evaluation,
    },
};

const PROFILE: ScriptProfile = ScriptProfile::BigIntPrimitive46;
const BUDGET: u64 = 1_000_000;
const REVISION: &str = "seed";

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir()
                .join(format!("pigiron-bigint-retire-{}-{id}", std::process::id()));
            match std::fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("{error}"),
            }
        }
    }

    fn open(&self) -> SqliteStore {
        SqliteStore::open(self.0.join("checkpoint.sqlite")).unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}

struct Trace<G> {
    group: G,
    inspected: Vec<(PointKey, bool, bool)>,
    deleted: Vec<PointKey>,
}

impl<G> Trace<G> {
    fn new(group: G) -> Self {
        Self {
            group,
            inspected: Vec::new(),
            deleted: Vec::new(),
        }
    }
}

impl<G: StoreGroup> StoreGroup for Trace<G> {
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
        self.deleted
            .extend(changes.iter().filter_map(|change| match change {
                Change::Delete(point) => Some(point.clone()),
                Change::Put(..) => None,
            }));
        self.group.stage(changes, outputs)
    }
    fn read(&mut self, keys: &[PointKey]) -> Result<Vec<Option<Vec<u8>>>, StoreError> {
        self.group.read(keys)
    }
    fn read_bounded(
        &mut self,
        key: &PointKey,
        limit: usize,
    ) -> Result<Option<Vec<u8>>, StoreError> {
        self.group.read_bounded(key, limit)
    }
    fn read_artifact_len(
        &mut self,
        key: &PointKey,
        limit: usize,
    ) -> Result<Option<usize>, StoreError> {
        self.group.read_artifact_len(key, limit)
    }
    fn read_bounded_with(
        &mut self,
        key: &PointKey,
        limit: usize,
        approve: &mut dyn FnMut(&[u8]) -> bool,
    ) -> Result<PrecopyRead, StoreError> {
        let offset = if key.key.starts_with(b"script-spread-entry/") {
            4
        } else if key.key.starts_with(b"script-async-iterator-close/") {
            10
        } else {
            0
        };
        let mut bigint = false;
        let outcome = self.group.read_bounded_with(key, limit, &mut |body| {
            bigint = body.get(offset) == Some(&13);
            approve(body)
        })?;
        self.inspected.push((
            key.clone(),
            bigint,
            matches!(outcome, PrecopyRead::Present(_)),
        ));
        Ok(outcome)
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

fn seed(fixture: &Fixture, setup: &str, corpus: &[&str]) {
    seed_with_profile(fixture, PROFILE, setup, corpus);
}

fn seed_with_profile(fixture: &Fixture, profile: ScriptProfile, setup: &str, corpus: &[&str]) {
    let store = fixture.open();
    let mut group = store.begin(None).unwrap();
    let format = match profile {
        ScriptProfile::BigIntPrimitive46 => {
            create_bigint_primitive_compartment(&mut group, 1, &[]).unwrap();
            "46"
        }
        ScriptProfile::StringCodeUnits45 => {
            create_string_code_units_compartment(&mut group, 1, &[]).unwrap();
            "45"
        }
        _ => unreachable!("only exact predecessor and successor profiles are used"),
    };
    for source in std::iter::once(setup).chain(corpus.iter().copied()) {
        let code = compile_artifact_for_profile(source, profile).unwrap();
        install_for_profile(&mut group, 1, &code, profile).unwrap();
    }
    consume(&mut group, setup, BUDGET);
    assert!(matches!(
        group.commit(
            NextHead {
                revision: REVISION.into(),
                format_version: format.into(),
                consumer: vec![],
            },
            &[]
        ),
        Publication::Committed(_)
    ));
}

fn consume(group: &mut impl StoreGroup, source: &str, budget: u64) -> u64 {
    match evaluate(group, 1, source, budget).unwrap() {
        (DeliveryProgress::Quiescent { fuel }, Some(Evaluation::Completed(Value::Bool(true)))) => {
            fuel.consumed
        }
        other => panic!("{source}: {other:?}"),
    }
}

#[test]
fn abrupt_spread_retirement_probes_only_owned_records_and_does_not_copy_their_bodies() {
    const EXECUTE: &str = "try { globalThis.saved = [...[], 4n, f()]; } catch (e) { globalThis.seen = e; } seen === 17";
    const NUMBER: &str = "try { globalThis.saved = [...[], 4, f()]; } catch (e) { globalThis.seen = e; } seen === 17";
    const PRISTINE: &str = "typeof seen === 'undefined' && typeof saved === 'undefined'";
    let fixture = Fixture::new();
    seed(
        &fixture,
        "globalThis.f = function () { throw 17; }; true",
        &[EXECUTE, NUMBER, PRISTINE],
    );
    let store = fixture.open();
    let mut first = Trace::new(store.begin(Some(REVISION)).unwrap());
    let exact = consume(&mut first, EXECUTE, BUDGET);
    let spread = first
        .inspected
        .iter()
        .filter(|(key, _, _)| key.key.starts_with(b"script-spread-entry/"))
        .collect::<Vec<_>>();
    assert_eq!(spread.len(), 1);
    let (key, bigint, copied) = spread[0];
    assert!(*bigint && !*copied && first.deleted.contains(key));
    let key = key.clone();
    assert_eq!(first.read_bounded(&key, 20).unwrap(), None);
    first.discard().unwrap();

    let mut control = Trace::new(store.begin(Some(REVISION)).unwrap());
    let inherited = consume(&mut control, NUMBER, BUDGET);
    // Code occurrence (5), literal push (3), entry encoding and body (3 + 4 + 3),
    // and the same selected key once for the write and once for the tombstone.
    assert_eq!(exact - inherited, 18 + 2 * key.key.len() as u64);
    let number = control
        .inspected
        .iter()
        .filter(|(point, _, _)| point.key.starts_with(b"script-spread-entry/"))
        .collect::<Vec<_>>();
    assert_eq!(number.len(), 1);
    assert!(!number[0].1 && !number[0].2);
    control.discard().unwrap();

    let predecessor = Fixture::new();
    seed_with_profile(
        &predecessor,
        ScriptProfile::StringCodeUnits45,
        "globalThis.f = function () { throw 17; }; true",
        &[NUMBER, PRISTINE],
    );
    let prior_store = predecessor.open();
    let mut prior = Trace::new(prior_store.begin(Some(REVISION)).unwrap());
    assert!(matches!(
        evaluate(&mut prior, 1, NUMBER, inherited - 1).unwrap().0,
        DeliveryProgress::FuelExhausted { .. }
    ));
    consume(&mut prior, PRISTINE, BUDGET);
    assert_eq!(consume(&mut prior, NUMBER, inherited), inherited);
    assert!(!prior
        .inspected
        .iter()
        .any(|(point, _, _)| point.key.starts_with(b"script-spread-entry/")));

    let mut replay = store.begin(Some(REVISION)).unwrap();
    assert!(matches!(
        evaluate(&mut replay, 1, EXECUTE, exact - 1).unwrap().0,
        DeliveryProgress::FuelExhausted { .. }
    ));
    consume(&mut replay, PRISTINE, BUDGET);
    assert_eq!(consume(&mut replay, EXECUTE, exact), exact);
}

#[test]
fn generator_old_frame_retires_bigint_slot_and_retry_uses_the_saved_operand() {
    const EXECUTE: &str = "it.next(4n).value === true";
    const END: &str = "const end = it.next(); end.done && end.value === 7";
    let fixture = Fixture::new();
    seed(&fixture, "function* g() { yield 4n === (yield 1); return 7; } globalThis.it = g(); it.next().value === 1", &[EXECUTE, END]);
    let store = fixture.open();
    let mut first = Trace::new(store.begin(Some(REVISION)).unwrap());
    let exact = consume(&mut first, EXECUTE, BUDGET);
    let slots = first
        .inspected
        .iter()
        .filter(|(key, bigint, _)| *bigint && key.key.starts_with(b"script-generator-value/"))
        .collect::<Vec<_>>();
    assert_eq!(slots.len(), 1);
    let (point, _, copied) = slots[0];
    assert!(*copied && first.deleted.contains(point));
    let point = point.clone();
    assert_eq!(first.read_bounded(&point, 20).unwrap(), None);
    first.discard().unwrap();

    let mut replay = store.begin(Some(REVISION)).unwrap();
    assert!(matches!(
        evaluate(&mut replay, 1, EXECUTE, exact - 1).unwrap().0,
        DeliveryProgress::FuelExhausted { .. }
    ));
    assert_eq!(consume(&mut replay, EXECUTE, exact), exact);
    consume(&mut replay, END, BUDGET);
}

#[test]
fn async_generator_request_retires_selected_bigint_frame_and_can_retry() {
    const EXECUTE: &str = "it.next(4n).then(r => { globalThis.answer = r.value; }); true";
    const ANSWER: &str = "answer === true";
    const PRISTINE: &str = "typeof answer === 'undefined'";
    let fixture = Fixture::new();
    seed(
        &fixture,
        "async function* g() { yield 4n === (yield 1); return 7; } globalThis.it = g(); it.next(); true",
        &[EXECUTE, ANSWER, PRISTINE],
    );
    let store = fixture.open();
    let mut first = Trace::new(store.begin(Some(REVISION)).unwrap());
    let exact = consume(&mut first, EXECUTE, BUDGET);
    let slots = first
        .inspected
        .iter()
        .filter(|(key, bigint, _)| *bigint && key.key.starts_with(b"script-async-generator-value/"))
        .collect::<Vec<_>>();
    assert_eq!(slots.len(), 1);
    let (point, _, copied) = slots[0];
    assert!(*copied && first.deleted.contains(point));
    let point = point.clone();
    assert_eq!(first.read_bounded(&point, 20).unwrap(), None);
    consume(&mut first, ANSWER, BUDGET);
    first.discard().unwrap();

    let mut replay = store.begin(Some(REVISION)).unwrap();
    assert!(matches!(
        evaluate(&mut replay, 1, EXECUTE, exact - 1).unwrap().0,
        DeliveryProgress::FuelExhausted { .. }
    ));
    consume(&mut replay, PRISTINE, BUDGET);
    assert_eq!(consume(&mut replay, EXECUTE, exact), exact);
    consume(&mut replay, ANSWER, BUDGET);
}

#[test]
fn async_generator_await_job_retires_old_bigint_frame_once() {
    const EXECUTE: &str = "release(4n); true";
    const ANSWER: &str = "answer === true";
    const PRISTINE: &str = "typeof answer === 'undefined'";
    let fixture = Fixture::new();
    seed(
        &fixture,
        "globalThis.gate = new Promise(resolve => { globalThis.release = resolve; }); async function* g() { yield 4n === (await gate); return 7; } globalThis.it = g(); it.next().then(r => { globalThis.answer = r.value; }); true",
        &[EXECUTE, ANSWER, PRISTINE],
    );
    let store = fixture.open();
    let mut first = Trace::new(store.begin(Some(REVISION)).unwrap());
    let exact = consume(&mut first, EXECUTE, BUDGET);
    let (point, _, copied) = first
        .inspected
        .iter()
        .find(|(key, bigint, _)| *bigint && key.key.starts_with(b"script-async-generator-value/"))
        .unwrap();
    assert!(*copied);
    assert_eq!(
        first
            .deleted
            .iter()
            .filter(|deleted| *deleted == point)
            .count(),
        1
    );
    let point = point.clone();
    assert_eq!(first.read_bounded(&point, 20).unwrap(), None);
    consume(&mut first, ANSWER, BUDGET);
    first.discard().unwrap();

    let mut replay = store.begin(Some(REVISION)).unwrap();
    assert!(matches!(
        evaluate(&mut replay, 1, EXECUTE, exact - 1).unwrap().0,
        DeliveryProgress::FuelExhausted { .. }
    ));
    consume(&mut replay, PRISTINE, BUDGET);
    assert_eq!(consume(&mut replay, EXECUTE, exact), exact);
    consume(&mut replay, ANSWER, BUDGET);
}

#[test]
fn throwing_into_an_unstarted_async_generator_retires_its_bigint_receiver() {
    const EXECUTE: &str = "it.throw(42).catch(e => { globalThis.answer = e; }); true";
    const ANSWER: &str = "answer === 42";
    let fixture = Fixture::new();
    seed(
        &fixture,
        "async function* g() { yield 7; } globalThis.it = g.call(4n); true",
        &[EXECUTE, ANSWER],
    );
    let store = fixture.open();
    let mut group = Trace::new(store.begin(Some(REVISION)).unwrap());
    consume(&mut group, EXECUTE, BUDGET);
    let (point, _, copied) = group
        .inspected
        .iter()
        .find(|(key, bigint, _)| *bigint && key.key.starts_with(b"script-async-generator-value/"))
        .unwrap();
    assert!(*copied && group.deleted.contains(point));
    let point = point.clone();
    assert_eq!(group.read_bounded(&point, 20).unwrap(), None);
    consume(&mut group, ANSWER, BUDGET);
}

#[test]
fn async_iterator_close_retires_its_nested_bigint_completion() {
    const SETUP: &str = r#"
        globalThis.gate = new Promise(resolve => { globalThis.release = resolve; });
        async function run() {
            const iterable = {
                [Symbol.asyncIterator]() {
                    return {
                        next() { return { done: false, value: 1 }; },
                        return() { return gate; },
                    };
                },
            };
            for await (const item of iterable) {
                return 4n;
            }
        }
        run().then(value => { globalThis.answer = value; });
        true
    "#;
    const EXECUTE: &str = "release({done: true}); true";
    const ANSWER: &str = "answer === 4n";
    const PRISTINE: &str = "typeof answer === 'undefined'";
    let fixture = Fixture::new();
    seed(&fixture, SETUP, &[EXECUTE, ANSWER, PRISTINE]);
    let store = fixture.open();
    let mut first = Trace::new(store.begin(Some(REVISION)).unwrap());
    let exact = consume(&mut first, EXECUTE, BUDGET);
    let (point, _, copied) = first
        .inspected
        .iter()
        .find(|(key, bigint, _)| *bigint && key.key.starts_with(b"script-async-iterator-close/"))
        .unwrap();
    assert!(*copied && first.deleted.contains(point));
    consume(&mut first, ANSWER, BUDGET);
    first.discard().unwrap();

    let mut replay = store.begin(Some(REVISION)).unwrap();
    assert!(matches!(
        evaluate(&mut replay, 1, EXECUTE, exact - 1).unwrap().0,
        DeliveryProgress::FuelExhausted { .. }
    ));
    consume(&mut replay, PRISTINE, BUDGET);
    assert_eq!(consume(&mut replay, EXECUTE, exact), exact);
    consume(&mut replay, ANSWER, BUDGET);
}

#[test]
fn successful_spread_retires_an_already_decoded_bigint_without_a_second_probe() {
    const EXECUTE: &str = "const a = [...[], 4n]; a.length === 1 && a[0] === 4n";
    let fixture = Fixture::new();
    seed(&fixture, "true", &[EXECUTE]);
    let store = fixture.open();
    let mut group = Trace::new(store.begin(Some(REVISION)).unwrap());
    consume(&mut group, EXECUTE, BUDGET);
    let reads = group
        .inspected
        .iter()
        .filter(|(key, _, _)| key.key.starts_with(b"script-spread-entry/"))
        .collect::<Vec<_>>();
    assert_eq!(reads.len(), 1);
    let (point, bigint, copied) = reads[0];
    assert!(*bigint && *copied && group.deleted.contains(point));
}
