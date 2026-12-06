//! CLEANUP69-RECORDS-1, CLEANUP69-CLEAR-1 and CLEANUP69-ROLLBACK-1.
//! Keep one group running while two other writers commit and reopen.
use super::*;
use crate::{
    sqlite::{layout_tests::Fixture, CleanupIndex, SqliteGroup, SqliteStore},
    store::{Checkpoint, Head, OutboundRecord, Output, PointKey},
    vm::{
        finalizer_job::native::{
            run_cleanup_delivery, run_collection, run_script_delivery, NativeWriter,
        },
        CleanupDeliveryInput,
    },
};

#[derive(Clone, Copy, Debug)]
enum Input {
    Create(&'static str, &'static str),
    Script(&'static str),
    Collect,
    Cleanup(u64),
}

impl Input {
    fn memory(
        self,
        group: &mut MemoryGroup<'_>,
        index: &mut Index,
        budget: u64,
    ) -> DeliveryProgress {
        match self {
            Self::Create(create, edit) => setup(group, create, edit),
            Self::Script(source) => index.script(group, COMPARTMENT, source, budget).unwrap(),
            Self::Collect => index.collect(group, CollectionInput, budget).unwrap(),
            Self::Cleanup(limit) => cleanup(group, index, limit, budget),
        }
    }

    fn deliver(self, group: &mut impl NativeWriter, budget: u64) -> DeliveryProgress {
        match self {
            Self::Create(create, edit) => {
                provision(group, create, edit);
                run_script_delivery(group, COMPARTMENT, create, budget)
            }
            Self::Script(source) => run_script_delivery(group, COMPARTMENT, source, budget),
            Self::Collect => run_collection(group, CollectionInput, budget),
            Self::Cleanup(callback_limit) => {
                run_cleanup_delivery(group, CleanupDeliveryInput { callback_limit }, budget)
            }
        }
        .unwrap()
    }
}

type Points = Vec<(PointKey, Vec<u8>)>;

fn same_points(expected: &Points, a: &MemoryGroup<'_>, b: &SqliteGroup<'_>) {
    assert_eq!(&rows(&a.registration_inventory().unwrap()), expected);
    assert_eq!(&rows(&b.registration_inventory().unwrap()), expected);
}

fn issued(store: &impl Store, head: &Head, revision: &str, outputs: &[Output]) {
    let batch = store.batch(head, revision).unwrap();
    let records: Vec<_> = outputs
        .iter()
        .enumerate()
        .map(|(i, output)| OutboundRecord {
            revision: revision.into(),
            ordinal: i as u64,
            tag: output.tag,
            payload: output.payload.clone(),
        })
        .collect();
    assert_eq!(batch, (!records.is_empty()).then_some(records));
}

// Each outer slice is a publication boundary. Exercise rollback of the entire
// staged group before publishing a byte-for-byte replay of multi-input groups.
fn compare(groups: &[&[Input]], expected: &[u8]) {
    let fixture = Fixture::new();
    let control = MemoryStore::new();
    let mut continuous = control.begin(None).unwrap();
    continuous.select_cleanup_trial().unwrap();
    let mut live = Index::bind(&mut continuous).unwrap();
    let memory = MemoryStore::new();
    let mut base: Option<Head> = None;
    let mut published = Vec::new();
    for (number, group) in groups.iter().enumerate() {
        let start = rows(&continuous.registration_inventory().unwrap());
        let mut trace = Vec::new();
        let offset = continuous.staged_outputs().len();
        for &input in *group {
            let progress = input.memory(&mut continuous, &mut live, BUDGET);
            quiescent(progress);
            trace.push((
                input,
                progress,
                rows(&continuous.registration_inventory().unwrap()),
                continuous.staged_outputs()[offset..].to_vec(),
            ));
        }
        let revision = format!("group-{number}");
        let next = NextHead {
            revision: revision.clone(),
            format_version: FINALIZATION_CLEANUP_FORMAT.into(),
            consumer: revision.as_bytes().to_vec(),
        };
        for discard in [true, false] {
            if discard && group.len() == 1 {
                continue;
            }
            let sql = SqliteStore::open_cleanup_trial(fixture.database()).unwrap();
            assert_eq!(memory.snapshot().unwrap(), base);
            assert_eq!(sql.snapshot().unwrap(), base);
            let previous = base.as_ref().map(|head| head.revision.as_str());
            let mut a = memory.begin(previous).unwrap();
            let mut b = sql.begin(previous).unwrap();
            if previous.is_none() {
                a.select_cleanup_trial().unwrap();
                b.select_cleanup_trial().unwrap();
            }
            assert_eq!(a.checkpoint_format(), FINALIZATION_CLEANUP_FORMAT);
            assert_eq!(b.checkpoint_format(), FINALIZATION_CLEANUP_FORMAT);
            same_points(&start, &a, &b);
            let mut prior = &start;
            let mut staged: &[Output] = &[];
            for (i, (input, result, points, outputs)) in trace.iter().enumerate() {
                if matches!(input, Input::Cleanup(_) | Input::Collect) {
                    let short = quiescent(*result) - 1;
                    let failed = input.deliver(&mut a, short);
                    assert_eq!(input.deliver(&mut b, short), failed);
                    assert!(matches!(failed, DeliveryProgress::FuelExhausted { .. }));
                    same_points(prior, &a, &b);
                    assert_eq!(a.staged_outputs(), staged);
                    assert_eq!(CleanupIndex::outputs(&mut b).unwrap(), staged);
                    assert_eq!(a.completed_inputs(), i as u64);
                    assert_eq!(CleanupIndex::completed(&b), i as u64);
                }
                assert_eq!(input.deliver(&mut a, BUDGET), *result);
                assert_eq!(input.deliver(&mut b, BUDGET), *result);
                same_points(points, &a, &b);
                assert_eq!(a.staged_outputs(), outputs);
                assert_eq!(&CleanupIndex::outputs(&mut b).unwrap(), outputs);
                prior = points;
                staged = outputs;
            }
            assert_eq!(memory.snapshot().unwrap(), base);
            assert_eq!(sql.snapshot().unwrap(), base);
            if discard {
                a.discard().unwrap();
                b.discard().unwrap();
                continue;
            }
            let committed = Publication::Committed(Checkpoint {
                revision: revision.clone(),
                format_version: FINALIZATION_CLEANUP_FORMAT.into(),
            });
            assert_eq!(a.commit_cleanup_trial(next.clone(), &[]), committed);
            assert_eq!(b.commit_cleanup_trial(next.clone(), &[]), committed);
        }
        let head = Head {
            revision,
            format_version: next.format_version,
            consumer: next.consumer,
            frontier: continuous.completed_inputs().to_string(),
        };
        let cold = SqliteStore::open_cleanup_trial(fixture.database()).unwrap();
        assert_eq!(cold.snapshot().unwrap(), Some(head.clone()));
        assert_eq!(memory.snapshot().unwrap(), Some(head.clone()));
        published.push((
            head.revision.clone(),
            continuous.staged_outputs()[offset..].to_vec(),
        ));
        for (revision, outputs) in &published {
            issued(&memory, &head, revision, outputs);
            issued(&cold, &head, revision, outputs);
        }
        let a = memory.begin(Some(&head.revision)).unwrap();
        let b = cold.begin(Some(&head.revision)).unwrap();
        same_points(&rows(&continuous.registration_inventory().unwrap()), &a, &b);
        a.discard().unwrap();
        b.discard().unwrap();
        base = Some(head);
    }
    check_outputs(&continuous, expected);
    continuous.discard().unwrap();
    assert!(SqliteStore::open(fixture.database()).is_err());
    assert!(SqliteStore::open_finalization_cells(fixture.database()).is_err());
}

use Input::*;

#[test]
fn saved_code_and_fifo_resume_across_publication_after_each_input() {
    compare(
        &[
            &[Create(CREATE, RELEASE)],
            &[Collect],
            &[Cleanup(1)],
            &[Script(RELEASE)],
            &[Collect],
            &[Cleanup(2)],
            &[Cleanup(u64::MAX)],
            &[Collect],
            &[Cleanup(1)],
        ],
        &[0, 5, 15, 1, 2, 11, 12, 3, 4, 13, 14],
    );
}

#[test]
fn cold_unregister_and_cleanup_can_abort_and_replay_together() {
    compare(
        &[
            &[Create(MIXED, REMOVE), Collect],
            &[Script(REMOVE), Cleanup(1)],
            &[Collect, Cleanup(1)],
        ],
        &[0, 7, 9, 4],
    );
}

#[test]
fn unreachable_registry_survives_until_another_collection() {
    let create = r#"
        const alias = { hits: 0 };
        const pattern = /a/g;
        let registry = new FinalizationRegistry(held => {
            if (held !== alias || !pattern.test("aa")) throw "lost alias or regexp";
            held.hits++;
            out(new Uint8Array([held.hits + pattern.lastIndex]));
        });
        registry.register({}, alias);
    "#;
    let drop_owner = "registry = undefined;";
    let first = [Create(create, drop_owner), Collect];
    compare(
        &[&first, &[Script(drop_owner)], &[Cleanup(1)], &[Collect]],
        &[2],
    );
    compare(
        &[&first, &[Script(drop_owner)], &[Collect], &[Cleanup(1)]],
        &[],
    );
}

#[test]
fn token_loss_preserves_earlier_clearing_order_and_the_shared_held_value() {
    let create = r#"
        let token = {};
        let retained = {};
        const alias = { hits: 0 };
        const registry = new FinalizationRegistry(held => {
            if (held.shared !== alias) throw "lost held alias";
            held.shared.hits++;
            out(new Uint8Array([held.id * 10 + alias.hits]));
        });
        registry.register(retained, { id: 1, shared: alias }, token);
        registry.register({}, { id: 2, shared: alias }, token);
    "#;
    let release = "retained = token = undefined;";
    compare(
        &[
            &[Create(create, release)],
            &[Cleanup(1)],
            &[Collect],
            &[Script(release)],
            &[Collect],
            &[Cleanup(1)],
            &[Cleanup(1)],
            &[Cleanup(1)],
        ],
        // Registration 2 cleared first. Later token loss cannot reorder it.
        &[21, 12],
    );
}

#[test]
fn held_closure_can_reach_a_derived_receiver_through_its_private_scope() {
    let create = r#"
        const values = new WeakMap();
        const registry = new FinalizationRegistry(read => {
            const receiver = read();
            if (values.get(receiver) !== read) throw "lost receiver or closure";
            out(new Uint8Array([receiver.answer]));
        });
        class Base { constructor() { this.answer = 42; } }
        class Derived extends Base {
            constructor() {
                const read = () => this;
                super();
                values.set(this, read);
                registry.register({}, read);
            }
        }
    "#;
    let register = "new Derived();";
    compare(
        &[
            &[Create(create, register)],
            &[Script(register)],
            &[Collect],
            &[Collect],
            &[Cleanup(1)],
            &[Collect, Cleanup(1)],
        ],
        &[42],
    );
}

// FINREACH-MARK-1 and CLEANUP69-CLEAR-1. Only two successive ephemerons
// can reach the inner registry. Its held key then enables a third one.
#[test]
fn conditional_registry_retains_a_weak_key_until_consumption_or_owner_loss() {
    let create = r#"
        const first = new WeakMap();
        const second = new WeakMap();
        const members = new WeakSet();
        const observer = new FinalizationRegistry(id => out(new Uint8Array([id])));
        let root = {};
        // Create this callback outside enroll so that its captured environment
        // cannot retain the target objects through enroll's local bindings.
        function observeKey(key) {
            if (first.get(key).value !== 42) throw "lost conditional value";
            out(new Uint8Array([1]));
        }
        function enroll() {
            const middle = {}, held = {}, child = {}, member = {}, cycle = {}, orphan = {};
            const inner = new FinalizationRegistry(observeKey);
            first.set(root, middle);
            second.set(middle, inner);
            child.value = 42;
            first.set(held, child);
            inner.register({}, held);
            observer.register(held, 2, held);
            observer.register(child, 3);
            members.add(member);
            observer.register(member, 4);
            first.set(cycle, cycle);
            observer.register(cycle, 5);
            const abandoned = new WeakMap();
            abandoned.set(root, orphan);
            observer.register(orphan, 6);
        }
        enroll();
    "#;
    let release = "root = undefined;";
    let initial = [Create(create, release), Collect];
    // The weak member, self-cycle and dead map's value clear at GC 1.
    // No remaining strong path retains the held key or child at GC 2.
    compare(
        &[&initial, &[Cleanup(1)], &[Collect], &[Cleanup(u64::MAX)]],
        &[1, 4, 5, 6, 2, 3],
    );
    // A second GC can retire the pending inner callback before it runs.
    compare(
        &[
            &initial,
            &[Script(release)],
            &[Collect],
            &[Cleanup(u64::MAX)],
        ],
        &[4, 5, 6, 2, 3],
    );
}
