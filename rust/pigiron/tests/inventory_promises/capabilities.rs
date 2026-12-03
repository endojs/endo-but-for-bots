use super::*;
use pigiron::store::StoreErrorKind;

#[test]
fn generic_capability_keeps_valid_cells_when_a_peer_has_the_wrong_type() {
    let scratch = Scratch::new();
    let (reader, [pending, target, resolve, reject]) = checkpoint(
        &scratch,
        r#"
        'use strict';
        (function (resolve, reject) {
            const pending = new Promise(function () {});
            const target = {};
            const options = {};
            options[Symbol.species] = function (executor) {
                executor(resolve, reject);
                return target;
            };
            Object.defineProperty(pending, 'constructor', {
                value: options, configurable: true
            });
            pending.then();
            delete pending.constructor;
            return [pending, target, resolve, reject];
        })(function () {}, function () {});
        "#,
        &[0],
    );
    let points = inventory(&reader);
    let cap = reaction_capability(&points[&reaction(pending, 0)]);
    let body = &points[&cap];
    let [target_cell, resolve_cell, reject_cell] = core::array::from_fn(|index| {
        let start = 1 + index * 8;
        named_execution(b"script-promise-value/", &body[start..start + 8])
    });

    let mut wrong_type = points.clone();
    wrong_type.insert(resolve_cell.clone(), encode_value(&Value::Object(target)));
    let result = reach(&wrong_type);
    assert!(result.reached.contains(&&cap));
    assert!(result.unresolved.contains(&&cap));
    for point in [target_cell, reject_cell, key(1, target), key(1, reject)] {
        reached(&result, point);
    }
    assert!(!result.reached.contains(&&resolve_cell));
    unreached(&wrong_type, &result, key(1, resolve));

    let mut malformed = points;
    malformed.get_mut(&resolve_cell).unwrap().clear();
    let error = classify_reachability(
        OBJECT_METHODS_FORMAT,
        malformed.iter().map(|(key, body)| (key, body.as_slice())),
    )
    .unwrap_err();
    assert_eq!(error.kind, StoreErrorKind::Corrupt);
}

#[test]
fn rooted_resolver_keeps_its_slots_promise_and_gate() {
    let scratch = Scratch::new();
    let (reader, [promise, resolve, reject]) = checkpoint(
        &scratch,
        r#"
        'use strict';
        (function () {
            let resolve, reject;
            const promise = new Promise(function (yes, no) { resolve = yes; reject = no; });
            return [promise, resolve, reject];
        })();
        "#,
        &[1],
    );
    let points = inventory(&reader);
    let slots = named_execution(b"script-resolver/", &resolve.to_bytes());
    let gate = execution(resolver_gate_key(ResolverGateId(u64::from_be_bytes(
        points[&slots][8..16].try_into().unwrap(),
    ))));
    assert_eq!(points[&gate], [0]);
    let result = reach(&points);
    for point in [
        key(1, resolve),
        slots.clone(),
        key(1, promise),
        state(promise),
        gate.clone(),
    ] {
        reached(&result, point);
    }
    unreached(&points, &result, key(1, reject));

    let mut resumed = reader.begin(Some(REVISION)).unwrap();
    bind(&mut resumed, "useResolver", resolve);
    assert_eq!(
        guest(
            &mut resumed,
            "'use strict'; useResolver(7); delete globalThis.useResolver;"
        ),
        Value::Bool(true)
    );
    assert!(matches!(
        resumed.commit(
            NextHead {
                revision: "used-promise-resolver".into(),
                format_version: OBJECT_METHODS_FORMAT.into(),
                consumer: Vec::new(),
            },
            &[]
        ),
        Publication::Committed(_)
    ));
    drop(reader);
    let reopened = SqliteStore::open(scratch.0.join("store.sqlite")).unwrap();
    let used = inventory(&reopened);
    assert_eq!(used[&gate], [1]);
    assert_eq!(used[&state(promise)][0], 1);
    let result = reach(&used);
    reached(&result, gate.clone());
    reached(&result, slots.clone());
    reached(&result, state(promise));

    let mut missing_gate = points;
    missing_gate.remove(&gate).unwrap();
    let result = reach(&missing_gate);
    assert!(result.reached.contains(&&slots));
    assert!(result.unresolved.contains(&&slots));
    reached(&result, state(promise));
}
