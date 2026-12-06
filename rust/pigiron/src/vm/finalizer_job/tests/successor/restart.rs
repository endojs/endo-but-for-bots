//! CLEANUP69-RECORDS-1, CLEANUP69-CLEAR-1 and CLEANUP69-ROLLBACK-1.
//! Keep one group running while two other writers commit and reopen.
use super::*;
use crate::{
    sqlite::{layout_tests::Fixture, CleanupIndex, SqliteGroup, SqliteStore},
    store::{Checkpoint, Head, OutboundRecord, Output, PointKey},
    vm::{
        finalizer_job::{run_attempt, run_script},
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

    fn sqlite(
        self,
        group: &mut SqliteGroup<'_>,
        index: &mut CleanupIndex,
        budget: u64,
    ) -> DeliveryProgress {
        match self {
            Self::Create(create, edit) => setup(group, create, edit),
            Self::Script(source) => run_script(group, index, COMPARTMENT, source, budget).unwrap(),
            Self::Collect => index.collect(group, CollectionInput, budget).unwrap(),
            Self::Cleanup(callback_limit) => run_attempt(
                group,
                index,
                CleanupDeliveryInput { callback_limit },
                budget,
            )
            .unwrap(),
        }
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
            let mut left = Index::bind(&mut a).unwrap();
            let mut right = CleanupIndex::bind(&mut b).unwrap();
            same_points(&start, &a, &b);
            let mut prior = &start;
            let mut staged: &[Output] = &[];
            for (i, (input, result, points, outputs)) in trace.iter().enumerate() {
                if matches!(input, Input::Cleanup(_) | Input::Collect) {
                    let short = quiescent(*result) - 1;
                    let failed = input.memory(&mut a, &mut left, short);
                    assert_eq!(input.sqlite(&mut b, &mut right, short), failed);
                    assert!(matches!(failed, DeliveryProgress::FuelExhausted { .. }));
                    same_points(prior, &a, &b);
                    assert_eq!(a.staged_outputs(), staged);
                    assert_eq!(CleanupIndex::outputs(&mut b).unwrap(), staged);
                    assert_eq!(a.completed_inputs(), i as u64);
                    assert_eq!(CleanupIndex::completed(&b), i as u64);
                }
                assert_eq!(input.memory(&mut a, &mut left, BUDGET), *result);
                assert_eq!(input.sqlite(&mut b, &mut right, BUDGET), *result);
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
