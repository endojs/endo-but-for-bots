#![forbid(unsafe_code)]
#![cfg(all(
    feature = "native-sqlite",
    feature = "conformance-cli",
    not(target_arch = "wasm32")
))]

use std::{
    collections::BTreeMap,
    fs,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

use pigiron::{
    heap::{encode_value, Heap, ObjectId, Value},
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::{
        classify_reachability, InventoryBudget, InventoryProgress, Reachability, SqliteStore,
    },
    store::{NextHead, PointKey, Publication, Space, StoreGroup, OBJECT_METHODS_FORMAT},
    vm::{compartment_global, create_object_methods_compartment, evaluate, Evaluation},
};

use pigiron_promise_codec::{
    decode_reaction, promise_state_key, reaction_key, resolver_gate_key, ResolverGateId,
};
use pigiron_promise_jobs::{PromiseId, ReactionAction};

#[path = "inventory_promises/allocation.rs"]
mod allocation;
#[path = "inventory_promises/capabilities.rs"]
mod capabilities;
#[path = "inventory_promises/finally.rs"]
mod finally;
#[path = "inventory_promises/frame_slot_candidates.rs"]
mod frame_slot_candidates;
#[path = "inventory_promises/frame_values.rs"]
mod frame_values;
#[path = "inventory_promises/frames.rs"]
mod frames;
#[path = "inventory_promises/script_associations.rs"]
mod script_associations;

const PROFILE: ScriptProfile = ScriptProfile::ObjectMethods;
const REVISION: &str = "promise-inventory";
type Points = BTreeMap<PointKey, Vec<u8>>;

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "pigiron-inventory-promises-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed),
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => panic!("create fixture: {error}"),
            }
        }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn inventory(store: &SqliteStore) -> Points {
    let head = store.snapshot().unwrap().unwrap();
    assert_eq!(head.format_version, OBJECT_METHODS_FORMAT);
    let mut points = BTreeMap::new();
    let mut cursor = None;
    loop {
        let step = store.inventory_next(
            &head,
            cursor.as_ref(),
            InventoryBudget {
                record_operations: 4,
                logical_bytes: 16 * 1024,
            },
        );
        match step.progress.unwrap() {
            InventoryProgress::Point {
                cursor: next,
                value,
            } => {
                assert!(points.insert(next.key().unwrap().clone(), value).is_none());
                cursor = Some(next);
            }
            InventoryProgress::RangeBoundary(next) => cursor = Some(next),
            InventoryProgress::Exhausted => break,
            InventoryProgress::Deferred => panic!("unexpected Promise inventory deferral"),
        }
    }
    assert_eq!(store.snapshot().unwrap().unwrap(), head);
    points
}

fn guest(group: &mut impl StoreGroup, source: &str) -> Value {
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    install_for_profile(group, 1, &artifact, PROFILE).unwrap();
    match evaluate(group, 1, source, 500_000).unwrap().1 {
        Some(Evaluation::Completed(value)) => value,
        result => panic!("unexpected guest completion {result:?}"),
    }
}

fn checkpoint<const N: usize>(
    scratch: &Scratch,
    source: &str,
    roots: &[usize],
) -> (SqliteStore, [ObjectId; N]) {
    let path = scratch.0.join("store.sqlite");
    let writer = SqliteStore::open(&path).unwrap();
    let mut group = writer.begin(None).unwrap();
    create_object_methods_compartment(&mut group, 1, &[]).unwrap();
    let Value::Object(result) = guest(&mut group, source) else {
        panic!("expected guest result array");
    };
    let mut heap = Heap::for_initialization(&mut group);
    let ids = core::array::from_fn(|index| {
        let name: Vec<u16> = index.to_string().encode_utf16().collect();
        let Value::Object(id) = heap.get_property(result, &name).unwrap() else {
            panic!("missing object at result index {index}");
        };
        id
    });
    for &index in roots {
        heap.set_root(&format!("witness-{index}"), &Value::Object(ids[index]))
            .unwrap();
    }
    assert!(matches!(
        group.commit(
            NextHead {
                revision: REVISION.into(),
                format_version: OBJECT_METHODS_FORMAT.into(),
                consumer: Vec::new(),
            },
            &[]
        ),
        Publication::Committed(_)
    ));
    drop(writer);
    (SqliteStore::open(path).unwrap(), ids)
}

fn key(tag: u8, owner: ObjectId) -> PointKey {
    PointKey {
        space: Space::Heap,
        key: [&[tag][..], &owner.to_bytes()].concat(),
    }
}

fn reach(points: &Points) -> Reachability<'_> {
    classify_reachability(
        OBJECT_METHODS_FORMAT,
        points.iter().map(|(key, body)| (key, body.as_slice())),
    )
    .unwrap()
}

fn reached(result: &Reachability<'_>, key: PointKey) {
    assert!(result.reached.contains(&&key), "{key:?}");
    assert!(!result.unresolved.contains(&&key), "{key:?}");
}

fn unreached(points: &Points, result: &Reachability<'_>, key: PointKey) {
    assert!(points.contains_key(&key), "{key:?}");
    assert!(!result.reached.contains(&&key), "{key:?}");
    assert!(!result.unresolved.contains(&&key), "{key:?}");
}

#[test]
fn reopened_promise_fifo_retains_empty_cursor_and_rejects_runnable_work() {
    use pigiron::{
        sqlite::{classify_point, PointRole},
        store::StoreErrorKind,
    };
    use pigiron_promise_codec::{
        decode_job_queue, encode_job, encode_job_queue, job_key, job_queue_key,
    };
    use pigiron_promise_jobs::{CompartmentId, Job, JobKind, JobQueue, ValueId};

    let scratch = Scratch::new();
    let (reader, []) = checkpoint::<0>(&scratch, "[];", &[]);
    let mut group = reader.begin(Some(REVISION)).unwrap();
    guest(
        &mut group,
        r#"
        'use strict';
        Promise.resolve(17).then(value => { globalThis.delivered = value; });
        Promise.resolve(19).then(value => { globalThis.delivered += value; });
        "#,
    );
    assert_eq!(
        guest(&mut group, "'use strict'; delivered === 36;"),
        Value::Bool(true),
    );
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "drained".into(),
                format_version: OBJECT_METHODS_FORMAT.into(),
                consumer: Vec::new(),
            },
            &[]
        ),
        Publication::Committed(_)
    ));
    drop(reader);
    let reopened = SqliteStore::open(scratch.0.join("store.sqlite")).unwrap();
    let mut points = inventory(&reopened);
    let queue_key = execution(job_queue_key());
    let queue = decode_job_queue(&points[&queue_key]).unwrap();
    assert_eq!(queue, JobQueue { head: 2, count: 0 });
    assert!(!points
        .keys()
        .any(|key| { key.space == Space::Execution && key.key.starts_with(&job_key(0)[..9]) }));
    assert_eq!(
        classify_point(OBJECT_METHODS_FORMAT, &queue_key, &points[&queue_key]).unwrap(),
        PointRole::PromiseQueue { head: 2 },
    );
    reached(&reach(&points), queue_key.clone());
    let queue_body = points.remove(&queue_key).unwrap();
    assert!(!reach(&points).reached.contains(&&queue_key));

    for head in [0, u64::MAX] {
        let body = encode_job_queue(JobQueue { head, count: 0 });
        assert_eq!(
            classify_point(OBJECT_METHODS_FORMAT, &queue_key, body.as_slice()).unwrap(),
            PointRole::PromiseQueue { head },
        );
        points.insert(queue_key.clone(), body.as_slice().to_vec());
        reached(&reach(&points), queue_key.clone());
    }
    points.insert(queue_key.clone(), queue_body.clone());

    let nonempty = encode_job_queue(JobQueue { head: 2, count: 1 });
    let mut malformed_queue_key = queue_key.clone();
    malformed_queue_key.key.push(0);
    let mut oversized_queue_body = queue_body.clone();
    oversized_queue_body.push(0);
    let job = encode_job(Job {
        compartment: CompartmentId(1),
        active_script: None,
        kind: JobKind::Thenable {
            promise: PromiseId(1),
            receiver: ValueId(2),
            method: pigiron_promise_jobs::CallableId(3),
        },
    });
    for (point, body) in [
        (queue_key.clone(), &queue_body[..15]),
        (queue_key.clone(), oversized_queue_body.as_slice()),
        (queue_key, nonempty.as_slice()),
        (malformed_queue_key, queue_body.as_slice()),
        (execution(job_key(2)[..16].to_vec()), job.as_slice()),
        (execution(job_key(2)), job.as_slice()),
    ] {
        assert!(matches!(
            classify_point(OBJECT_METHODS_FORMAT, &point, body),
            Err(error) if error.kind == StoreErrorKind::Corrupt
        ));
        let mut invalid_points = points.clone();
        invalid_points.insert(point, body.to_vec());
        assert!(matches!(
            classify_reachability(
                OBJECT_METHODS_FORMAT,
                invalid_points.iter().map(|(key, body)| (key, body.as_slice())),
            ),
            Err(error) if error.kind == StoreErrorKind::Corrupt
        ));
    }
}

fn execution(key: impl Into<Vec<u8>>) -> PointKey {
    PointKey {
        space: Space::Execution,
        key: key.into(),
    }
}

fn state(owner: ObjectId) -> PointKey {
    execution(promise_state_key(PromiseId(u64::from_be_bytes(
        owner.to_bytes(),
    ))))
}

fn value_for(object: ObjectId, points: &Points) -> PointKey {
    let encoding = encode_value(&Value::Object(object));
    let mut matches = points
        .iter()
        .filter(|(point, body)| {
            point.space == Space::Execution
                && point.key.starts_with(b"script-promise-value/")
                && **body == encoding
        })
        .map(|(point, _)| point.clone());
    let point = matches
        .next()
        .expect("guest object has a Promise value record");
    assert!(matches.next().is_none(), "ambiguous Promise value record");
    point
}

#[test]
fn reopened_settled_promises_keep_their_result() {
    let scratch = Scratch::new();
    let (reader, [fulfilled, accepted, rejected, reason, unrooted, unused]) = checkpoint(
        &scratch,
        r#"
        'use strict';
        (function () {
            const accepted = {code: 17};
            const reason = {code: 19};
            const unused = {code: 23};
            return [Promise.resolve(accepted), accepted, Promise.reject(reason), reason,
                Promise.resolve(unused), unused];
        })();
        "#,
        &[0, 2],
    );
    let mut resumed = reader.begin(Some(REVISION)).unwrap();
    bind(&mut resumed, "fulfilled", fulfilled);
    bind(&mut resumed, "rejected", rejected);
    guest(
        &mut resumed,
        r#"
        'use strict';
        fulfilled.then(value => { globalThis.accepted = value.code; });
        rejected.then(undefined, reason => { globalThis.denied = reason.code; });
        "#,
    );
    assert_eq!(
        guest(
            &mut resumed,
            "'use strict'; accepted === 17 && denied === 19;"
        ),
        Value::Bool(true),
    );
    resumed.discard().unwrap();

    let points = inventory(&reader);
    let result = reach(&points);
    for (promise, payload, tag) in [(fulfilled, accepted, 1), (rejected, reason, 2)] {
        let state = state(promise);
        let value = value_for(payload, &points);
        assert_eq!(
            points[&state],
            [&[tag][..], &value.key[value.key.len() - 8..]].concat()
        );
        reached(&result, key(1, promise));
        reached(&result, state);
        reached(&result, value);
        reached(&result, key(1, payload));
    }
    unreached(&points, &result, key(1, unrooted));
    unreached(&points, &result, state(unrooted));
    unreached(&points, &result, value_for(unused, &points));
    unreached(&points, &result, key(1, unused));

    let mut missing = points.clone();
    missing.remove(&state(fulfilled)).unwrap();
    let result = reach(&missing);
    assert!(result.unresolved.contains(&&key(1, fulfilled)));
    unreached(&missing, &result, key(1, accepted));

    let mut dangling = points.clone();
    dangling.get_mut(&state(rejected)).unwrap()[1..].copy_from_slice(&u64::MAX.to_be_bytes());
    let result = reach(&dangling);
    assert!(result.unresolved.contains(&&state(rejected)));
    unreached(&dangling, &result, key(1, reason));
}

fn bind(group: &mut impl StoreGroup, name: &str, object: ObjectId) {
    let global = compartment_global(group, 1).unwrap().unwrap();
    let name: Vec<u16> = name.encode_utf16().collect();
    Heap::for_initialization(group)
        .set_property(global, &name, &Value::Object(object))
        .unwrap();
}

fn reaction(owner: ObjectId, index: u64) -> PointKey {
    execution(reaction_key(
        PromiseId(u64::from_be_bytes(owner.to_bytes())),
        index,
    ))
}

fn named_execution(prefix: &[u8], id: &[u8]) -> PointKey {
    execution([prefix, id].concat())
}

fn reaction_capability(bytes: &[u8]) -> PointKey {
    let record = decode_reaction(bytes).unwrap();
    let ReactionAction::Then { result, .. } = record.on_fulfilled.action else {
        panic!("expected call reaction");
    };
    named_execution(b"script-promise-capability/", &result.0.to_be_bytes())
}

const PENDING: &str = r#"
    'use strict';
    (function (handler) {
        let settle;
        const pending = new Promise(resolve => { settle = resolve; });
        const one = {digit: 1}, two = {digit: 2}, rejectWitness = {digit: 3};
        const deadWitness = {digit: 9};
        const firstHandler = handler(one), secondHandler = handler(two);
        const first = pending.then(firstHandler);
        const rejectHandler = handler(rejectWitness);
        const second = pending.then(secondHandler, rejectHandler);
        const unrooted = new Promise(function () {});
        const deadHandler = handler(deadWitness);
        const deadResult = unrooted.then(deadHandler);
        return [pending, settle, first, second, firstHandler, secondHandler,
            one, two, unrooted, deadHandler, deadWitness, deadResult, rejectHandler, rejectWitness];
    })(function (witness) {
        return function (value) {
            globalThis.order = globalThis.order * 10 + witness.digit;
            return value + witness.digit;
        };
    });
"#;

#[test]
fn reopened_pending_promises_keep_ordered_handler_and_capability_paths() {
    let scratch = Scratch::new();
    let (
        reader,
        [pending, settle, first, second, first_handler, second_handler, one, two, unrooted, dead_handler, dead_witness, dead_result, reject_handler, reject_witness],
    ) = checkpoint(&scratch, PENDING, &[0]);
    let points = inventory(&reader);
    let result = reach(&points);

    let mut resumed = reader.begin(Some(REVISION)).unwrap();
    bind(&mut resumed, "settle", settle);
    bind(&mut resumed, "first", first);
    bind(&mut resumed, "second", second);
    assert_eq!(
        guest(
            &mut resumed,
            r#"
            'use strict';
            globalThis.order = 0;
            settle(40);
            first.then(value => { globalThis.firstValue = value; });
            second.then(value => { globalThis.secondValue = value; });
            true;
        "#
        ),
        Value::Bool(true),
    );
    assert_eq!(
        guest(
            &mut resumed,
            "'use strict'; order === 12 && firstValue === 41 && secondValue === 42;"
        ),
        Value::Bool(true),
    );
    resumed.discard().unwrap();

    reached(&result, state(pending));
    reached(&result, value_for(reject_handler, &points));
    reached(&result, key(1, reject_handler));
    reached(&result, key(1, reject_witness));
    assert_eq!(points[&state(pending)], [0, 0, 0, 0, 0, 0, 0, 0, 2]);
    for (index, handler, witness, target) in [
        (0, first_handler, one, first),
        (1, second_handler, two, second),
    ] {
        let reaction = reaction(pending, index);
        reached(&result, reaction.clone());
        reached(&result, value_for(handler, &points));
        reached(&result, key(1, handler));
        reached(&result, key(1, witness));
        let cap = reaction_capability(&points[&reaction]);
        reached(&result, cap.clone());
        let body = &points[&cap];
        assert_eq!(&body[..8], &target.to_bytes());
        reached(&result, key(1, target));
        reached(&result, state(target));
        let resolve = named_execution(b"script-resolver/", &body[8..16]);
        let reject = named_execution(b"script-resolver/", &body[16..24]);
        for resolver in [&resolve, &reject] {
            let object = ObjectId::from_bytes(
                resolver.key[b"script-resolver/".len()..]
                    .try_into()
                    .unwrap(),
            );
            reached(&result, key(1, object));
            reached(&result, resolver.clone());
        }
        let gate_id = ResolverGateId(u64::from_be_bytes(
            points[&resolve][8..16].try_into().unwrap(),
        ));
        let gate = execution(resolver_gate_key(gate_id));
        assert_eq!(points[&gate], [0]);
        reached(&result, gate);
    }
    let dead_reaction = reaction(unrooted, 0);
    for point in [
        key(1, unrooted),
        state(unrooted),
        reaction_capability(&points[&dead_reaction]),
        dead_reaction,
        value_for(dead_handler, &points),
        key(1, dead_handler),
        key(1, dead_witness),
        key(1, dead_result),
        state(dead_result),
    ] {
        unreached(&points, &result, point);
    }
}

#[test]
fn reopened_pending_promises_keep_generic_capability_cells_and_callbacks() {
    let scratch = Scratch::new();
    let (reader, [pending, settle, target, resolve, reject]) = checkpoint(
        &scratch,
        r#"
        'use strict';
        (function (resolve, reject) {
            let settle;
            const pending = new Promise(yes => { settle = yes; });
            const target = {};
            function Species(executor) {
                executor(resolve, reject);
                return target;
            }
            const options = {};
            options[Symbol.species] = Species;
            Object.defineProperty(pending, 'constructor', {value: options, configurable: true});
            if (pending.then(value => value + 1) !== target) throw 'wrong species result';
            delete pending.constructor;
            return [pending, settle, target, resolve, reject];
        })(function (value) { globalThis.genericValue = value; },
            function () { throw 'unexpected rejection'; });
        "#,
        &[0],
    );
    let mut resumed = reader.begin(Some(REVISION)).unwrap();
    bind(&mut resumed, "settle", settle);
    assert_eq!(
        guest(&mut resumed, "'use strict'; settle(41);"),
        Value::Undefined
    );
    assert_eq!(
        guest(&mut resumed, "'use strict'; genericValue;"),
        Value::Number(42.0)
    );
    resumed.discard().unwrap();

    let points = inventory(&reader);
    let reaction = reaction(pending, 0);
    let cap = reaction_capability(&points[&reaction]);
    let body = &points[&cap];
    assert_eq!(body[0], 1);
    assert_eq!(body.len(), 25);
    let result = reach(&points);
    reached(&result, reaction);
    reached(&result, cap.clone());
    for (field, object) in body[1..].chunks_exact(8).zip([target, resolve, reject]) {
        let cell = named_execution(b"script-promise-value/", field);
        assert_eq!(points[&cell], encode_value(&Value::Object(object)));
        reached(&result, cell);
        reached(&result, key(1, object));
    }

    let mut damaged = points.clone();
    let invalid_callback = &body[1..9];
    damaged.get_mut(&cap).unwrap()[9..17].copy_from_slice(invalid_callback);
    let result = reach(&damaged);
    assert!(result.unresolved.contains(&&cap));
}

#[test]
fn reopened_pending_promises_report_corrupt_reaction_associations() {
    let scratch = Scratch::new();
    let (reader, [pending, _, _, _, first_handler, second_handler, one, _, _, _, _, _, _, _]) =
        checkpoint(&scratch, PENDING, &[0]);
    let points = inventory(&reader);
    let first = reaction(pending, 0);
    let second = reaction(pending, 1);
    let cap = reaction_capability(&points[&first]);
    let body = &points[&cap];
    let resolve = named_execution(b"script-resolver/", &body[8..16]);
    let reject = named_execution(b"script-resolver/", &body[16..24]);

    let mut missing = points.clone();
    missing.remove(&first).unwrap();
    let result = reach(&missing);
    assert!(result.unresolved.contains(&&state(pending)));
    reached(&result, second.clone());
    unreached(&missing, &result, key(1, one));

    let mut excess = points.clone();
    let surplus = reaction(pending, 2);
    assert!(excess
        .insert(surplus.clone(), points[&first].clone())
        .is_none());
    let result = reach(&excess);
    assert!(result.unresolved.contains(&&surplus));
    assert!(!result.reached.contains(&&surplus));

    for companion in [&cap, &value_for(first_handler, &points)] {
        let mut missing = points.clone();
        missing.remove(companion).unwrap();
        let result = reach(&missing);
        assert!(result.unresolved.contains(&&first), "{companion:?}");
        reached(&result, key(1, second_handler));
    }

    let valid = decode_reaction(&points[&first]).unwrap();
    let peer = decode_reaction(&points[&second]).unwrap();
    for other_action in [
        peer.on_rejected.action,
        ReactionAction::Resume(pigiron_promise_jobs::ContinuationId(u64::MAX)),
    ] {
        let mut mismatched = valid;
        mismatched.on_rejected.action = other_action;
        let mut damaged = points.clone();
        damaged.insert(
            first.clone(),
            pigiron_promise_codec::encode_reaction(mismatched)
                .as_slice()
                .to_vec(),
        );
        let result = reach(&damaged);
        assert!(result.unresolved.contains(&&first));
        unreached(&damaged, &result, cap.clone());
        reached(&result, key(1, first_handler));
        reached(&result, key(1, second_handler));
    }

    let mut bad_polarity = points.clone();
    bad_polarity.get_mut(&reject).unwrap()[16] ^= 1;
    let result = reach(&bad_polarity);
    assert!(result.unresolved.contains(&&cap));

    let mut split_gate = points.clone();
    let different_gate = ResolverGateId(u64::MAX);
    split_gate.get_mut(&reject).unwrap()[8..16].copy_from_slice(&different_gate.0.to_be_bytes());
    split_gate.insert(execution(resolver_gate_key(different_gate)), vec![0]);
    let result = reach(&split_gate);
    assert!(result.unresolved.contains(&&cap));

    let gate = ResolverGateId(u64::from_be_bytes(
        points[&resolve][8..16].try_into().unwrap(),
    ));
    let mut used = points.clone();
    let gate = execution(resolver_gate_key(gate));
    used.insert(gate.clone(), vec![1]);
    let result = reach(&used);
    reached(&result, cap);
    reached(&result, gate);
}

#[test]
fn reopened_await_frames_pair_both_resume_branches_and_keep_the_result_capability() {
    let scratch = Scratch::new();
    let (reader, [awaited, settle, reply, held, other, reject, other_reply, other_held]) =
        checkpoint(
            &scratch,
            r#"
            'use strict';
            (function (park) {
                let settle, reject;
                const awaited = new Promise(resolve => { settle = resolve; });
                const other = new Promise((resolve, deny) => { reject = deny; });
                const held = {code: 10}, otherHeld = {code: 20};
                return [awaited, settle, park(awaited, held), held,
                    other, reject, park(other, otherHeld), otherHeld];
            })(async function (awaited, held) {
                try {
                    return held.code + (await awaited);
                } catch (reason) {
                    return held.code - reason;
                }
            });
            "#,
            &[],
        );

    let points = inventory(&reader);
    let awaited_reaction = reaction(awaited, 0);
    let other_reaction = reaction(other, 0);
    let decode_resume = |point: &PointKey| {
        let branch = decode_reaction(&points[point]).unwrap();
        assert_eq!(branch.on_fulfilled, branch.on_rejected);
        assert_eq!(branch.on_fulfilled.compartment.0, 1);
        let ReactionAction::Resume(id) = branch.on_fulfilled.action else {
            panic!("expected a Resume reaction");
        };
        (branch, id)
    };
    let (resume, frame_id) = decode_resume(&awaited_reaction);
    let (_, other_frame_id) = decode_resume(&other_reaction);
    assert_ne!(frame_id, other_frame_id);

    let frame = named_execution(b"script-async-frame/", &frame_id.0.to_be_bytes());
    let other_frame = named_execution(b"script-async-frame/", &other_frame_id.0.to_be_bytes());
    let other_root = PointKey {
        space: Space::Root,
        key: [b"script-async/".as_slice(), &other_frame_id.0.to_be_bytes()].concat(),
    };
    // The format 16 header stores the reply capability after artifact, bytecode
    // coordinates, callee, home and global and before the awaited Promise.
    let capability =
        |frame: &PointKey| named_execution(b"script-promise-capability/", &points[frame][64..72]);
    let cap = capability(&frame);
    let other_cap = capability(&other_frame);
    let cap_body = &points[&cap];
    assert_eq!(&cap_body[..8], &reply.to_bytes());
    let mut resumed = reader.begin(Some(REVISION)).unwrap();
    for (name, object) in [
        ("settle", settle),
        ("reject", reject),
        ("reply", reply),
        ("otherReply", other_reply),
    ] {
        bind(&mut resumed, name, object);
    }
    guest(
        &mut resumed,
        r#"
        'use strict';
        reply.then(value => { globalThis.firstReplyValue = value; });
        otherReply.then(value => { globalThis.secondReplyValue = value; });
        settle(7);
        reject(4);
        "#,
    );
    assert_eq!(
        guest(
            &mut resumed,
            "'use strict'; firstReplyValue === 17 && secondReplyValue === 16;",
        ),
        Value::Bool(true),
    );
    resumed.discard().unwrap();

    let result = reach(&points);
    for point in [
        awaited_reaction.clone(),
        other_reaction.clone(),
        cap.clone(),
        other_cap.clone(),
        state(reply),
        state(other_reply),
        key(1, held),
        key(1, other_held),
    ] {
        reached(&result, point);
    }
    for offset in [8..16, 16..24] {
        let slots = named_execution(b"script-resolver/", &cap_body[offset]);
        reached(&result, slots);
    }
    for header in [&frame, &other_frame] {
        reached(&result, header.clone());
    }

    let mut shared_capability = points.clone();
    shared_capability.get_mut(&other_frame).unwrap()[64..72]
        .copy_from_slice(&points[&frame][64..72]);

    let mut aliased_capability = points.clone();
    aliased_capability.insert(other_cap.clone(), cap_body.clone());

    let mut shared_gate = points.clone();
    let first_resolve = named_execution(b"script-resolver/", &cap_body[8..16]);
    let gate_bytes = &points[&first_resolve][8..16];
    for offset in [8..16, 16..24] {
        let resolver = named_execution(b"script-resolver/", &points[&other_cap][offset]);
        shared_gate.get_mut(&resolver).unwrap()[8..16].copy_from_slice(gate_bytes);
    }

    for conflicting in [shared_capability, aliased_capability, shared_gate] {
        let result = reach(&conflicting);
        for header in [&frame, &other_frame] {
            assert!(result.reached.contains(&header));
            assert!(result.unresolved.contains(&header));
        }
        unreached(&conflicting, &result, cap.clone());
        unreached(&conflicting, &result, other_cap.clone());
        reached(&result, awaited_reaction.clone());
        reached(&result, other_reaction.clone());
        reached(&result, key(1, held));
        reached(&result, key(1, other_held));
    }

    let mut wrong_id = points.clone();
    wrong_id.remove(&other_root).unwrap();
    let mut mismatched = resume;
    mismatched.on_rejected.action = ReactionAction::Resume(other_frame_id);
    wrong_id.insert(
        awaited_reaction.clone(),
        pigiron_promise_codec::encode_reaction(mismatched)
            .as_slice()
            .to_vec(),
    );
    let result = reach(&wrong_id);
    assert!(result.unresolved.contains(&&awaited_reaction));
    assert!(!result.reached.contains(&&other_frame));
    unreached(&wrong_id, &result, other_cap.clone());
    unreached(&wrong_id, &result, key(1, other_held));
    reached(&result, key(1, held));

    let mut wrong_home = points.clone();
    let mut mismatched = resume;
    mismatched.on_fulfilled.compartment.0 = 2;
    mismatched.on_rejected.compartment.0 = 2;
    wrong_home.insert(
        awaited_reaction.clone(),
        pigiron_promise_codec::encode_reaction(mismatched)
            .as_slice()
            .to_vec(),
    );
    let result = reach(&wrong_home);
    assert!(result.unresolved.contains(&&awaited_reaction));
    reached(&result, key(1, held));
    reached(&result, other_cap.clone());

    let mut wrong_index = points.clone();
    // The owner tag directly follows the awaited identity and precedes the index.
    let header = wrong_index.get_mut(&frame).unwrap();
    assert_eq!(header[80], 0);
    header[81..89].copy_from_slice(&1_u64.to_be_bytes());
    let result = reach(&wrong_index);
    assert!(result.unresolved.contains(&&awaited_reaction));
    reached(&result, key(1, held));
    reached(&result, other_cap.clone());

    let mut used_gate = points.clone();
    let resolve = named_execution(b"script-resolver/", &cap_body[8..16]);
    let gate_id = ResolverGateId(u64::from_be_bytes(
        points[&resolve][8..16].try_into().unwrap(),
    ));
    let gate = execution(resolver_gate_key(gate_id));
    assert_eq!(used_gate.insert(gate.clone(), vec![1]), Some(vec![0]));
    let result = reach(&used_gate);
    unreached(&used_gate, &result, cap);
    unreached(&used_gate, &result, gate);
    unreached(&used_gate, &result, state(reply));
    reached(&result, awaited_reaction);
    reached(&result, other_cap);
    reached(&result, key(1, held));
}
