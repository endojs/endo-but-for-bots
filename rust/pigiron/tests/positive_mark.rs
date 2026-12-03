//! Frozen native graph marking from actual consumer checkpoints.
#![forbid(unsafe_code)]
#![cfg(all(
    feature = "conformance-cli",
    feature = "native-sqlite",
    not(target_arch = "wasm32")
))]

use std::{num::NonZeroU128, path::Path, process::Command};

use pigiron::{
    heap::{encode_value, Heap, ObjectId, Value},
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::{
        mark::{Budget, NodeId, Progress, Work, ADVANCING_BUDGET},
        positive::{
            node_object, object_node, Binding, Frozen, Meter, Phase, PositiveProjection, StepError,
            Witness,
        },
        InventoryBudget, InventoryPointProgress, InventorySourceId, InventoryWork, SqliteStore,
    },
    store::{
        Head, NextHead, OutboundRecord, PointKey, Publication, Space, StoreErrorKind, StoreGroup,
    },
    vm::{
        compartment_global, create_bigint_comparisons_compartment, evaluate,
        initialize_consumer_for_profile, open_consumer, recover_resolver, release_resolver,
        retain_resolver, run_delivery, run_resolver_delivery, DeliveryProgress, Endowment,
        Evaluation, Lineage, Origin, PinEntropy, Scalar,
    },
};
use rusqlite::Connection;

#[allow(dead_code)]
#[path = "support/checkpoint_points.rs"]
mod checkpoint_points;
#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const PROFILE: ScriptProfile = ScriptProfile::BigIntComparisons58;
const LINEAGE: Lineage = Lineage::new([0x58; 32]);
const ORIGIN: Origin = Origin::new(LINEAGE, 1);
const FULL: InventoryBudget = InventoryBudget {
    record_operations: 128,
    logical_bytes: 4 * 1024 * 1024,
};
const CLEAR: &str = "reply = undefined;";
const GUEST: &str = r#"
    'use strict';
    var reply;
    const pending = new Promise(resolve => { reply = resolve; });
    globalThis.anchor = {};
    globalThis.cycle = {};
    globalThis.wrapper = Object(9007199254740993n);
    globalThis.omitted = { wrapper: Object(9007199254740993n) };
    globalThis.extraRoot = {};
    Object.defineProperty(anchor, 'nonenumerable', { value: wrapper });
    anchor.alias = wrapper;
    anchor.cycle = cycle;
    cycle.back = anchor;
    omitted.self = omitted;
    globalThis.members = new Set([17, 32, 65, 99]);
    async function parked() {
        const result = await pending;
        emit(new Uint8Array([result, Number(wrapper == '9007199254740993')]));
    }
    parked();
    emit(new Uint8Array([119]));
"#;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Objects {
    anchor: ObjectId,
    cycle: ObjectId,
    wrapper: ObjectId,
    omitted: ObjectId,
    omitted_wrapper: ObjectId,
    extra_root: ObjectId,
}

fn meter() -> Meter {
    Meter::new(FULL)
}

fn object(value: Value) -> ObjectId {
    match value {
        Value::Object(id) => id,
        value => panic!("expected object, got {value:?}"),
    }
}

fn install(group: &mut impl StoreGroup, source: &str) {
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    install_for_profile(group, 1, &artifact, PROFILE).unwrap();
}

fn publish(group: impl StoreGroup, revision: &str, consumer: Vec<u8>) {
    let format_version = group.checkpoint_format().into();
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version,
                consumer
            },
            &[],
        ),
        Publication::Committed(_)
    ));
}

fn seed(path: &Path, fanout: u32) -> (Head, Objects) {
    let store = SqliteStore::open(path).unwrap();
    let mut group = store.begin(None).unwrap();
    initialize_consumer_for_profile(&mut group, LINEAGE, PROFILE).unwrap();
    create_bigint_comparisons_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: 35,
        }],
    )
    .unwrap();
    let source = format!(
        "{GUEST}\nfor (let i = 0; i < {fanout}; i++) {{\n\
             anchor['member' + i] = {{}}; omitted['member' + i] = {{}};\n\
         }}\nanchor;"
    );
    for source in [&source, CLEAR] {
        install(&mut group, source);
    }
    let (DeliveryProgress::Quiescent { .. }, Some(Evaluation::Completed(Value::Object(anchor)))) =
        evaluate(&mut group, 1, &source, 1_000_000).unwrap()
    else {
        panic!("consumer fixture must park and return the root object");
    };
    let token = retain_resolver(
        &mut group,
        ORIGIN,
        &"reply".encode_utf16().collect::<Vec<_>>(),
        PinEntropy::new([0x5b; 16]),
        "pending",
    )
    .unwrap()
    .unwrap();
    assert!(matches!(
        run_delivery(&mut group, 1, CLEAR, 10_000).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    let global = compartment_global(&mut group, 1).unwrap().unwrap();
    let mut heap = Heap::for_initialization(&mut group);
    let mut find = |name: &str| {
        object(
            heap.get_property(global, &name.encode_utf16().collect::<Vec<_>>())
                .unwrap(),
        )
    };
    let cycle = find("cycle");
    let wrapper = find("wrapper");
    let omitted = find("omitted");
    let extra_root = find("extraRoot");
    let omitted_wrapper = object(
        heap.get_property(omitted, &"wrapper".encode_utf16().collect::<Vec<_>>())
            .unwrap(),
    );
    heap.set_root("positive-anchor", &Value::Object(anchor))
        .unwrap();
    heap.set_root("positive-same-anchor", &Value::Object(anchor))
        .unwrap();
    heap.set_root("positive-extra", &Value::Object(extra_root))
        .unwrap();
    publish(
        group,
        "pending",
        token.serial().get().to_be_bytes().to_vec(),
    );
    let head = store.snapshot().unwrap().unwrap();
    assert_eq!(head.format_version, "58+consumer-invoke-1");
    (
        head,
        Objects {
            anchor,
            cycle,
            wrapper,
            omitted,
            omitted_wrapper,
            extra_root,
        },
    )
}

fn binding(path: &Path, head: Head, token: u8) -> Binding {
    Binding {
        generation: [token; 32],
        path: path.to_path_buf(),
        source: InventorySourceId([token; 32]),
        head,
    }
}

fn freeze(path: &Path, source: &SqliteStore, binding: &Binding) -> PositiveProjection {
    let mut graph = PositiveProjection::initialize(path, binding, source, &mut meter()).unwrap();
    assert!(matches!(
        graph.frozen(binding, &mut meter()),
        Err(StepError::Store(error)) if error.kind == StoreErrorKind::Stale
    ));
    for attempts in 0..100_000 {
        let mut allowance = meter();
        let position = graph.step(source, binding, &mut allowance).unwrap();
        assert!(allowance.work().record_operations <= FULL.record_operations);
        assert_eq!(allowance.work().fullscan_steps, 0);
        if position.phase == Phase::Frozen {
            assert!(position.blockers > 0);
            return graph;
        }
        if attempts == 2 {
            drop(graph);
            graph = PositiveProjection::open(path, binding, &mut meter()).unwrap();
            assert_eq!(graph.position(binding, &mut meter()).unwrap(), position);
        }
    }
    panic!("projection did not freeze");
}

fn companion(owner: ObjectId) -> PointKey {
    PointKey {
        space: Space::Execution,
        key: [b"script-bigint-wrapper/".as_slice(), &owner.to_bytes()].concat(),
    }
}

fn exact_bytes(store: &SqliteStore, head: &Head, key: PointKey) -> Vec<u8> {
    let step = store.read_committed_point(head, &key, FULL);
    let InventoryPointProgress::Point(value) = step.progress.unwrap() else {
        panic!("expected exact committed value");
    };
    value
}

fn mark_image(path: &Path) -> (Option<Vec<u8>>, u64, u64) {
    let db = Connection::open(path).unwrap();
    db.query_row(
        "SELECT cursor,(SELECT count(*) FROM marked),(SELECT count(*) FROM pending) FROM mark_state WHERE id=1",
        [], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    ).unwrap()
}

fn batch(store: &SqliteStore, head: &Head, revision: &str) -> Vec<OutboundRecord> {
    store.batch(head, revision).unwrap().unwrap()
}

fn deliver(store: &SqliteStore, head: &Head) -> (Head, u64, Vec<OutboundRecord>) {
    let serial = NonZeroU128::new(u128::from_be_bytes(
        head.consumer.as_slice().try_into().unwrap(),
    ))
    .unwrap();
    let token = recover_resolver(store, head, ORIGIN, serial)
        .unwrap()
        .unwrap();
    let mut group = open_consumer(store, head, LINEAGE).unwrap();
    let DeliveryProgress::Quiescent { fuel } = run_resolver_delivery(
        &mut group,
        ORIGIN,
        &token,
        Scalar::NumberBits(42.0f64.to_bits()),
        100_000,
    )
    .unwrap() else {
        panic!("parked consumer did not resume");
    };
    assert!(release_resolver(&mut group, ORIGIN, &token).unwrap());
    publish(group, "resumed", head.consumer.clone());
    let head = store.snapshot().unwrap().unwrap();
    let batch = batch(store, &head, "resumed");
    (head, fuel.consumed, batch)
}

#[test]
#[ignore = "child entry point for frozen positive marker restart"]
fn positive_mark_child() {
    let path = std::env::var_os("PIGIRON_POSITIVE_SOURCE").unwrap();
    let path = Path::new(&path);
    let store = SqliteStore::open(path).unwrap();
    let binding = binding(path, store.snapshot().unwrap().unwrap(), 1);
    let graph_path = std::env::var_os("PIGIRON_POSITIVE_GRAPH").unwrap();
    let mark_path = std::env::var_os("PIGIRON_POSITIVE_MARK").unwrap();
    let graph = PositiveProjection::open(Path::new(&graph_path), &binding, &mut meter()).unwrap();
    let graph = graph.frozen(&binding, &mut meter()).unwrap();
    let mut marker = graph
        .open_mark(Path::new(&mark_path), &mut meter())
        .unwrap();
    for _ in 0..2_000 {
        let step = graph.mark_step(&mut marker, ADVANCING_BUDGET, &mut meter());
        let work = step.work.unwrap();
        assert!(work.record_operations <= ADVANCING_BUDGET.record_operations);
        assert!(work.logical_bytes <= ADVANCING_BUDGET.logical_bytes);
        match step.progress.unwrap() {
            Progress::More => {}
            Progress::Complete => return,
            Progress::Deferred => panic!("mark deferred with full budgets"),
        }
    }
    panic!("mark did not complete");
}

fn check_indexed(work: InventoryWork) {
    assert!(work.record_operations < 24, "{work:?}");
    assert!(work.vm_steps > 0 && work.vm_steps < 1_024, "{work:?}");
    assert_eq!(work.fullscan_steps, 0, "{work:?}");
    assert_eq!(work.sorts, 0, "{work:?}");
    assert_eq!(work.autoindex_rows, 0, "{work:?}");
}

fn root_nodes(graph: &Frozen<'_>) -> Vec<NodeId> {
    let mut nodes = Vec::new();
    loop {
        let mut queried = meter();
        let next = graph
            .next_root(nodes.last().copied(), &mut queried)
            .unwrap();
        check_indexed(queried.work());
        let Some(node) = next else {
            return nodes;
        };
        assert!(nodes.last().is_none_or(|previous| *previous < node));
        nodes.push(node);
    }
}

fn edges(graph: &Frozen<'_>, owner: NodeId) -> (Vec<NodeId>, InventoryWork) {
    let mut nodes = Vec::new();
    let mut largest = InventoryWork::default();
    loop {
        let mut queried = meter();
        let next = graph
            .next_edge(owner, nodes.last().copied(), &mut queried)
            .unwrap();
        let work = queried.work();
        check_indexed(work);
        largest.record_operations = largest.record_operations.max(work.record_operations);
        largest.logical_bytes = largest.logical_bytes.max(work.logical_bytes);
        largest.vm_steps = largest.vm_steps.max(work.vm_steps);
        let Some(node) = next else {
            return (nodes, largest);
        };
        assert!(nodes.last().is_none_or(|previous| *previous < node));
        nodes.push(node);
    }
}

#[test]
fn frozen_mark_restarts_and_preserves_the_live_consumer_checkpoint() {
    let source = cold::Fixture::new();
    let control = cold::Fixture::new();
    let (head, objects) = seed(&source.path(), 0);
    assert_eq!(seed(&control.path(), 0), (head.clone(), objects));
    let store = SqliteStore::open(source.path()).unwrap();
    let baseline = checkpoint_points::points(&source.path());
    assert_eq!(baseline, checkpoint_points::points(&control.path()));
    let pending_batch = batch(&store, &head, "pending");
    assert_eq!(pending_batch[0].payload, [119]);
    let binding = binding(&source.path(), head.clone(), 1);
    let projection_path = source.path().with_file_name("projection.sqlite");
    let mark_path = source.path().with_file_name("mark.sqlite");
    let scratch = freeze(&projection_path, &store, &binding);
    let blocker_count = scratch.position(&binding, &mut meter()).unwrap().blockers;
    let graph = scratch.frozen(&binding, &mut meter()).unwrap();

    let anchor = object_node(objects.anchor).unwrap();
    let extra = object_node(objects.extra_root).unwrap();
    let cycle = object_node(objects.cycle).unwrap();
    let wrapped = object_node(objects.wrapper).unwrap();
    assert_eq!(node_object(anchor).unwrap(), objects.anchor);
    assert!(node_object(NodeId([0; 32])).is_err());
    let mut expected_roots = vec![anchor, extra];
    expected_roots.sort_unstable();
    assert_eq!(root_nodes(&graph), expected_roots);
    let mut expected_edges = vec![cycle, wrapped];
    expected_edges.sort_unstable();
    assert_eq!(edges(&graph, anchor).0, expected_edges);
    assert_eq!(edges(&graph, cycle).0, [anchor]);
    let anchor_key = PointKey {
        space: Space::Root,
        key: b"heap:positive-anchor".to_vec(),
    };
    assert_eq!(
        exact_bytes(&store, &head, anchor_key),
        encode_value(&Value::Object(objects.anchor))
    );
    for owner in [objects.wrapper, objects.omitted_wrapper] {
        assert_eq!(
            exact_bytes(&store, &head, companion(owner)),
            [0x0d, 0, 0x20, 0, 0, 0, 0, 0, 1]
        );
    }

    let mut zero = Meter::new(InventoryBudget {
        record_operations: 0,
        ..FULL
    });
    assert!(matches!(
        graph.initialize_mark(&mark_path, &mut zero),
        Err(StepError::Deferred)
    ));
    assert!(!mark_path.exists());
    assert_eq!(zero.work(), InventoryWork::default());
    // Equal path widths make the setup grant reusable at the other path.
    let calibration_path = source.path().with_file_name("peek.sqlite");
    let mut setup = meter();
    let mut calibration = graph
        .initialize_mark(&calibration_path, &mut setup)
        .unwrap();
    let setup = InventoryBudget {
        record_operations: setup.work().record_operations,
        logical_bytes: setup.work().logical_bytes,
    };
    for short in [
        InventoryBudget {
            record_operations: setup.record_operations - 1,
            ..setup
        },
        InventoryBudget {
            logical_bytes: setup.logical_bytes - 1,
            ..setup
        },
    ] {
        assert!(matches!(
            graph.initialize_mark(&mark_path, &mut Meter::new(short)),
            Err(StepError::Deferred)
        ));
        assert!(!mark_path.exists());
    }
    let mut measured = meter();
    let first = graph.mark_step(&mut calibration, ADVANCING_BUDGET, &mut measured);
    assert_eq!(first.progress, Ok(Progress::More));
    assert_eq!(
        first.work,
        Some(Work {
            record_operations: 8,
            logical_bytes: 421,
        })
    );
    println!(
        "marked first root: graph={:?} marker={:?}",
        measured.work(),
        first.work
    );
    let exact = InventoryBudget {
        record_operations: measured.work().record_operations,
        logical_bytes: measured.work().logical_bytes,
    };
    let mut marker = graph
        .initialize_mark(&mark_path, &mut Meter::new(setup))
        .unwrap();
    let prior = mark_image(&mark_path);
    for short in [
        InventoryBudget {
            record_operations: exact.record_operations - 1,
            ..exact
        },
        InventoryBudget {
            logical_bytes: exact.logical_bytes - 1,
            ..exact
        },
    ] {
        let rejected = graph.mark_step(&mut marker, ADVANCING_BUDGET, &mut Meter::new(short));
        assert_eq!(rejected.progress, Err(StepError::Deferred));
        assert!(rejected.work.unwrap().record_operations >= 3);
        assert_eq!(mark_image(&mark_path), prior);
    }
    let mut unused = meter();
    let short = Budget {
        record_operations: ADVANCING_BUDGET.record_operations - 1,
        ..ADVANCING_BUDGET
    };
    let deferred = graph.mark_step(&mut marker, short, &mut unused);
    assert_eq!(deferred.progress, Ok(Progress::Deferred));
    assert_eq!(deferred.work, Some(Work::default()));
    assert_eq!(unused.work(), InventoryWork::default());
    assert_eq!(mark_image(&mark_path), prior);
    assert_eq!(
        graph.mark_step(&mut marker, ADVANCING_BUDGET, &mut Meter::new(exact)),
        first
    );

    drop(marker);
    drop(scratch);
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact", "positive_mark_child"])
        .env("PIGIRON_POSITIVE_SOURCE", source.path())
        .env("PIGIRON_POSITIVE_GRAPH", &projection_path)
        .env("PIGIRON_POSITIVE_MARK", &mark_path)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let scratch = PositiveProjection::open(&projection_path, &binding, &mut meter()).unwrap();
    let graph = scratch.frozen(&binding, &mut meter()).unwrap();
    let mut marker = graph.open_mark(&mark_path, &mut meter()).unwrap();
    assert_eq!(
        graph
            .mark_step(&mut marker, ADVANCING_BUDGET, &mut meter())
            .progress,
        Ok(Progress::Complete)
    );
    for root in [
        objects.anchor,
        objects.cycle,
        objects.wrapper,
        objects.extra_root,
    ] {
        assert_eq!(
            graph.object_witness(&marker, root, &mut meter()).unwrap(),
            Witness::Witnessed
        );
    }
    assert_eq!(
        graph
            .object_witness(&marker, objects.omitted, &mut meter())
            .unwrap(),
        Witness::NoWitness
    );
    assert_eq!(
        graph
            .wrapper_witness(&marker, &companion(objects.wrapper), &mut meter())
            .unwrap(),
        Witness::Witnessed
    );
    assert_eq!(
        graph
            .wrapper_witness(&marker, &companion(objects.omitted_wrapper), &mut meter())
            .unwrap(),
        Witness::NoWitness
    );
    let mut issue = None;
    for _ in 0..blocker_count {
        let mut allowance = meter();
        let next = graph
            .next_issue(issue.as_ref(), &mut allowance)
            .unwrap()
            .unwrap();
        check_indexed(allowance.work());
        assert!(issue.as_ref().is_none_or(|previous| *previous < next));
        issue = Some(next);
    }
    assert!(graph
        .next_issue(issue.as_ref(), &mut meter())
        .unwrap()
        .is_none());
    assert_eq!(
        scratch.position(&binding, &mut meter()).unwrap().blockers,
        blocker_count
    );
    println!("frozen generation retained {blocker_count} indexed coverage issues");

    let mut wrong = binding.clone();
    wrong.source = InventorySourceId([2; 32]);
    assert!(matches!(
        PositiveProjection::open(&projection_path, &wrong, &mut meter()),
        Err(StepError::Store(error)) if error.kind == StoreErrorKind::Stale
    ));
    assert_eq!(store.snapshot().unwrap(), Some(head.clone()));
    assert_eq!(checkpoint_points::points(&source.path()), baseline);
    assert_eq!(batch(&store, &head, "pending"), pending_batch);
    assert_eq!(store.work().written_records, 0);

    let expected = deliver(&SqliteStore::open(control.path()).unwrap(), &head);
    let actual = deliver(&store, &head);
    assert_eq!(actual, expected);
    assert_eq!(actual.2[0].payload, [42, 1]);
    assert_eq!(
        checkpoint_points::points(&source.path()),
        checkpoint_points::points(&control.path())
    );
    assert!(matches!(
        scratch.frozen(&wrong, &mut meter()),
        Err(StepError::Store(error)) if error.kind == StoreErrorKind::Stale
    ));
    assert_eq!(
        graph
            .object_witness(&marker, objects.anchor, &mut meter())
            .unwrap(),
        Witness::Witnessed
    );
    let mut scratch = scratch;
    assert!(matches!(
        scratch.step(&store, &binding, &mut meter()),
        Err(StepError::Store(error)) if error.kind == StoreErrorKind::Stale
    ));
}

#[test]
fn frozen_indexed_successors_bound_work_as_guest_fanout_grows() {
    let mut observations = Vec::new();
    for (token, fanout) in [(2, 0), (3, 128)] {
        let source = cold::Fixture::new();
        let (head, objects) = seed(&source.path(), fanout);
        let store = SqliteStore::open(source.path()).unwrap();
        let binding = binding(&source.path(), head, token);
        let path = source.path().with_file_name("projection.sqlite");
        let projection = freeze(&path, &store, &binding);
        let graph = projection.frozen(&binding, &mut meter()).unwrap();
        let owner = object_node(objects.anchor).unwrap();
        let (nodes, largest) = edges(&graph, owner);
        assert_eq!(nodes.len(), fanout as usize + 2);
        println!(
            "{} distinct edges: max indexed seek {largest:?}",
            nodes.len()
        );
        observations.push(largest);
    }
    assert_eq!(observations[0], observations[1]);
}

#[test]
fn malformed_frozen_successor_reports_corruption_without_a_marker_install() {
    let source = cold::Fixture::new();
    let (head, _) = seed(&source.path(), 0);
    let store = SqliteStore::open(source.path()).unwrap();
    let binding = binding(&source.path(), head, 4);
    let projection_path = source.path().with_file_name("projection.sqlite");
    let scratch = freeze(&projection_path, &store, &binding);
    let graph = scratch.frozen(&binding, &mut meter()).unwrap();
    let mark_path = source.path().with_file_name("mark.sqlite");
    let mut marker = graph.initialize_mark(&mark_path, &mut meter()).unwrap();
    let prior = mark_image(&mark_path);
    Connection::open(projection_path)
        .unwrap()
        .execute("INSERT INTO roots VALUES (zeroblob(32))", [])
        .unwrap();
    let failed = graph.mark_step(&mut marker, ADVANCING_BUDGET, &mut meter());
    assert!(matches!(
        failed.progress,
        Err(StepError::Store(error)) if error.kind == StoreErrorKind::Corrupt
    ));
    assert_eq!(
        failed.work,
        Some(Work {
            record_operations: 3,
            logical_bytes: 195,
        })
    );
    assert_eq!(mark_image(&mark_path), prior);
}

#[test]
#[ignore = "child entry point for cold pin projection and marker verification"]
fn positive_pin_mark_child() {
    use pigiron::sqlite::positive::PinBinding;
    use pigiron_consumer_pin_codec::{decode_pin, pin_key};

    let source = std::env::var_os("PIGIRON_PIN_MARK_SOURCE").unwrap();
    let source = Path::new(&source);
    let generation: u8 = std::env::var("PIGIRON_PIN_MARK_GENERATION")
        .unwrap()
        .parse()
        .unwrap();
    let serial: NonZeroU128 = std::env::var("PIGIRON_PIN_MARK_SERIAL")
        .unwrap()
        .parse()
        .unwrap();
    let resolver: u64 = std::env::var("PIGIRON_PIN_MARK_RESOLVER")
        .unwrap()
        .parse()
        .unwrap();
    let blockers: u64 = std::env::var("PIGIRON_PIN_MARK_BLOCKERS")
        .unwrap()
        .parse()
        .unwrap();
    let resolver = ObjectId::from_bytes(resolver.to_be_bytes());
    let (revision, live) = match generation {
        1 => ("pinned", true),
        2 => ("retired", false),
        _ => panic!("unexpected pin projection generation"),
    };
    let store = SqliteStore::open(source).unwrap();
    let head = store.snapshot().unwrap().unwrap();
    assert_eq!(head.revision, revision);
    let mut selected = binding(source, head.clone(), generation);
    selected.source = InventorySourceId([0xcd; 32]);
    let enrolled = PinBinding {
        projection: selected,
        lineage: [0x58; 32],
    };
    let graph_path = source.with_extension(format!("projection-{generation}"));
    let mark_path = source.with_extension(format!("mark-{generation}"));
    let projection = PositiveProjection::open_pins(&graph_path, &enrolled, &mut meter()).unwrap();
    let position = projection
        .position(&enrolled.projection, &mut meter())
        .unwrap();
    assert_eq!(position.phase, Phase::Frozen);
    assert_eq!(position.blockers, blockers);
    assert!(blockers > 0);
    let graph = projection
        .frozen(&enrolled.projection, &mut meter())
        .unwrap();
    let marker = graph.open_mark(&mark_path, &mut meter()).unwrap();
    let (cursor, _, pending) = mark_image(&mark_path);
    assert_eq!((cursor, pending), (Some(vec![3]), 0));

    // Derive the target IDs from exact committed resolver slots, independently
    // of the projection proof or the scratch provenance row.
    let slots = exact_bytes(
        &store,
        &head,
        PointKey {
            space: Space::Execution,
            key: [b"script-resolver/".as_slice(), &resolver.to_bytes()].concat(),
        },
    );
    assert_eq!(slots.len(), 25);
    let promise = ObjectId::from_bytes(slots[..8].try_into().unwrap());
    let gate = u64::from_be_bytes(slots[8..16].try_into().unwrap());
    let home = u64::from_be_bytes(slots[17..].try_into().unwrap());
    let global_key = |compartment: u64| PointKey {
        space: Space::Root,
        key: [b"script-global/".as_slice(), &compartment.to_be_bytes()].concat(),
    };
    let selected_pin = store
        .read_committed_point(
            &head,
            &PointKey {
                space: Space::Root,
                key: pin_key(serial).to_vec(),
            },
            FULL,
        )
        .progress
        .unwrap();
    let provenance = graph.pin_witness(serial, &mut meter()).unwrap();
    if live {
        let InventoryPointProgress::Point(pin) = selected_pin else {
            panic!("live pin is missing from source");
        };
        let pin = decode_pin(&pin).unwrap();
        let provenance = provenance.expect("live pin is missing from frozen projection");
        assert_eq!(pin.target.get().to_be_bytes(), resolver.to_bytes());
        assert_eq!(pin.home, home);
        assert_eq!(provenance.resolver, resolver);
        assert_eq!(provenance.promise.0.to_be_bytes(), promise.to_bytes());
        assert_eq!(provenance.gate.0, gate);
        assert_eq!(
            provenance.origin.to_bytes().as_slice(),
            exact_bytes(&store, &head, global_key(pin.origin))
        );
        assert_eq!(
            provenance.home.to_bytes().as_slice(),
            exact_bytes(&store, &head, global_key(home))
        );
        assert_eq!(root_nodes(&graph), [object_node(resolver).unwrap()]);
        assert_eq!(
            edges(&graph, object_node(resolver).unwrap()).0,
            [object_node(promise).unwrap()]
        );
    } else {
        assert_eq!(selected_pin, InventoryPointProgress::Missing);
        assert!(provenance.is_none());
        assert!(root_nodes(&graph).is_empty());
        assert!(edges(&graph, object_node(resolver).unwrap()).0.is_empty());
    }
    let expected = if live {
        Witness::Witnessed
    } else {
        Witness::NoWitness
    };
    for id in [resolver, promise] {
        assert_eq!(
            graph.object_witness(&marker, id, &mut meter()).unwrap(),
            expected
        );
    }

    let mut after = None;
    let mut saw_realm_gap = false;
    for _ in 0..blockers {
        let issue = graph
            .next_issue(after.as_ref(), &mut meter())
            .unwrap()
            .unwrap();
        saw_realm_gap |= issue == global_key(home);
        assert!(after.as_ref().is_none_or(|prior| prior < &issue));
        after = Some(issue);
    }
    assert!(
        saw_realm_gap,
        "pin validation must leave the realm graph incomplete"
    );
    assert!(graph
        .next_issue(after.as_ref(), &mut meter())
        .unwrap()
        .is_none());
}

#[test]
fn a_pin_alone_marks_the_resolver_and_its_promise_until_retirement() {
    use pigiron::sqlite::positive::PinBinding;
    use pigiron_consumer_pin_codec::{decode_issued, ISSUED_KEY};

    let source = cold::Fixture::new();
    let store = SqliteStore::open(source.path()).unwrap();
    let mut group = store.begin(None).unwrap();
    initialize_consumer_for_profile(&mut group, LINEAGE, PROFILE).unwrap();
    create_bigint_comparisons_compartment(&mut group, 1, &[]).unwrap();
    let setup = "new Promise(resolve => { globalThis.reply = resolve; }); reply;";
    install(&mut group, setup);
    install(&mut group, CLEAR);
    let (DeliveryProgress::Quiescent { .. }, Some(Evaluation::Completed(Value::Object(resolver)))) =
        evaluate(&mut group, 1, setup, 100_000).unwrap()
    else {
        panic!("expected the freshly allocated resolving function");
    };
    let entropy = [0x9d; 16];
    let pending_pin = retain_resolver(
        &mut group,
        ORIGIN,
        &"reply".encode_utf16().collect::<Vec<_>>(),
        PinEntropy::new(entropy),
        "pinned",
    )
    .unwrap()
    .unwrap();
    let serial = pending_pin.serial();
    assert!(matches!(
        run_delivery(&mut group, 1, CLEAR, 100_000).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    publish(group, "pinned", serial.get().to_be_bytes().to_vec());
    let pinned = store.snapshot().unwrap().unwrap();
    let pin = pending_pin
        .recover(&store, &pinned, ORIGIN)
        .unwrap()
        .unwrap();
    let scan = |head: &Head, generation: u8, expected_live: bool| {
        let mut selected = binding(&source.path(), head.clone(), generation);
        selected.source = InventorySourceId([0xcd; 32]);
        let enrolled = PinBinding {
            projection: selected,
            lineage: [0x58; 32],
        };
        let path = source
            .path()
            .with_extension(format!("projection-{generation}"));
        let mark_path = source.path().with_extension(format!("mark-{generation}"));
        let meter = || {
            Meter::new(InventoryBudget {
                record_operations: 256,
                logical_bytes: 4 * 1024 * 1024,
            })
        };
        let mut graph =
            PositiveProjection::initialize_pins(&path, &enrolled, &store, &mut meter()).unwrap();
        assert!(PositiveProjection::open(&path, &enrolled.projection, &mut meter()).is_err());
        let wrong = PinBinding {
            projection: enrolled.projection.clone(),
            lineage: [0xac; 32],
        };
        assert!(PositiveProjection::open_pins(&path, &wrong, &mut meter()).is_err());
        let mut blockers = None;
        for n in 0..10_000 {
            let next = graph
                .step(&store, &enrolled.projection, &mut meter())
                .unwrap();
            if next.phase == Phase::Frozen {
                assert!(next.blockers > 0);
                blockers = Some(next.blockers);
                break;
            }
            if n == 8 {
                drop(graph);
                graph = PositiveProjection::open_pins(&path, &enrolled, &mut meter()).unwrap();
            }
        }
        let blockers = blockers.expect("pin projection did not finish");
        let view = graph.frozen(&enrolled.projection, &mut meter()).unwrap();
        let witness = view.pin_witness(serial, &mut meter()).unwrap();
        assert_eq!(witness.is_some(), expected_live);
        let mut marker = view.initialize_mark(&mark_path, &mut meter()).unwrap();
        let mut complete = false;
        for _ in 0..10_000 {
            if matches!(
                view.mark_step(&mut marker, ADVANCING_BUDGET, &mut meter())
                    .progress
                    .unwrap(),
                Progress::Complete
            ) {
                complete = true;
                break;
            }
        }
        assert!(complete);
        let marked = view
            .object_witness(&marker, resolver, &mut meter())
            .unwrap();
        if let Some(witness) = witness {
            assert_eq!(witness.resolver, resolver);
            assert_eq!(marked, Witness::Witnessed);
            let target = ObjectId::from_bytes(witness.promise.0.to_be_bytes());
            assert_eq!(
                view.object_witness(&marker, target, &mut meter()).unwrap(),
                Witness::Witnessed
            );
            assert_ne!(witness.gate.0, 0);
        } else {
            assert_eq!(marked, Witness::NoWitness);
        }
        drop(marker);
        drop(graph);
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "positive_pin_mark_child"])
            .env("PIGIRON_PIN_MARK_SOURCE", source.path())
            .env("PIGIRON_PIN_MARK_GENERATION", generation.to_string())
            .env("PIGIRON_PIN_MARK_SERIAL", serial.to_string())
            .env(
                "PIGIRON_PIN_MARK_RESOLVER",
                u64::from_be_bytes(resolver.to_bytes()).to_string(),
            )
            .env("PIGIRON_PIN_MARK_BLOCKERS", blockers.to_string())
            .output()
            .unwrap();
        assert!(
            child.status.success(),
            "generation {generation} cold pin check failed:\n{}\n{}",
            String::from_utf8_lossy(&child.stdout),
            String::from_utf8_lossy(&child.stderr),
        );
        assert_eq!(store.snapshot().unwrap().as_ref(), Some(head));
        for scratch in [&path, &mark_path] {
            assert!(!std::fs::read(scratch)
                .unwrap()
                .windows(entropy.len())
                .any(|bytes| bytes == entropy));
        }
    };
    let points = checkpoint_points::points(&source.path());
    scan(&pinned, 1, true);
    assert_eq!(checkpoint_points::points(&source.path()), points);
    let mut group = open_consumer(&store, &pinned, LINEAGE).unwrap();
    assert!(release_resolver(&mut group, ORIGIN, &pin).unwrap());
    let issued = group
        .read_bounded(
            &PointKey {
                space: Space::Root,
                key: ISSUED_KEY.to_vec(),
            },
            17,
        )
        .unwrap()
        .unwrap();
    assert_eq!(decode_issued(&issued), Some(serial.get()));
    publish(group, "retired", Vec::new());
    let retired = store.snapshot().unwrap().unwrap();
    scan(&retired, 2, false);
}
