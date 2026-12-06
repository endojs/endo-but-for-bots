use super::checks::{Harness, ResultOfInput, Scripts, State};

const FUNDED: u64 = 1_000_000;

pub fn scripts() -> Scripts {
    vec![
        (
            "identity_write",
            r#"{
                const fresh = { id: 1 };
                const shared = globalThis.m.get(globalThis.k);
                emit(new Uint8Array([
                    globalThis.k !== globalThis.twin ? 1 : 0,
                    shared === globalThis.v ? 1 : 0,
                    globalThis.m.has(globalThis.twin) ? 1 : 0,
                    globalThis.m.get(globalThis.twin) === undefined ? 1 : 0,
                    globalThis.m.has(fresh) ? 1 : 0,
                    globalThis.m.get(fresh) === undefined ? 1 : 0,
                    globalThis.m.get(1) === shared ? 1 : 0,
                    shared.marker
                ]));
                shared.marker = 73;
            }"#,
        ),
        (
            "identity_read",
            r#"{
                const shared = globalThis.m.get(1);
                emit(new Uint8Array([
                    globalThis.m.size,
                    shared === globalThis.m.get(globalThis.k) ? 1 : 0,
                    shared === globalThis.v ? 1 : 0,
                    shared.marker,
                    globalThis.m.has(globalThis.twin) ? 1 : 0,
                    globalThis.m.get(globalThis.twin) === undefined ? 1 : 0
                ]));
            }"#,
        ),
        (
            "cycle_write",
            r#"{
                globalThis.cycleKey = { id: 2 };
                const value = { owner: globalThis.m, key: globalThis.cycleKey, marker: 52 };
                globalThis.m.set(globalThis.cycleKey, value);
                globalThis.m.set(globalThis.m, globalThis.m);
                emit(new Uint8Array([
                    globalThis.m.get(globalThis.cycleKey) === value ? 1 : 0,
                    globalThis.m.get(globalThis.m) === globalThis.m ? 1 : 0
                ]));
            }"#,
        ),
        (
            "cycle_read",
            r#"{
                const value = globalThis.m.get(globalThis.cycleKey);
                emit(new Uint8Array([
                    globalThis.m.size,
                    value.marker,
                    value.owner === globalThis.m ? 1 : 0,
                    value.key === globalThis.cycleKey ? 1 : 0,
                    value.owner.get(value.key) === value ? 1 : 0,
                    value.owner.get(value.owner) === value.owner ? 1 : 0
                ]));
            }"#,
        ),
        (
            "order_start",
            r#"{
                globalThis.orderCursor = globalThis.m.entries();
                globalThis.orderPair = globalThis.orderCursor.next().value;
                emit(new Uint8Array([
                    globalThis.orderPair[0] === globalThis.k ? 1 : 0,
                    globalThis.orderPair[1] === globalThis.v ? 1 : 0,
                    globalThis.orderPair[1].marker
                ]));
            }"#,
        ),
        (
            "order_edit",
            r#"{
                const removed = globalThis.m.delete(globalThis.k);
                const skipped = globalThis.m.delete(1);
                globalThis.m.set(globalThis.twin, { marker: 63 });
                globalThis.m.set(globalThis.k, { marker: 64 });
                const replaced = globalThis.orderCursor.next().value;
                const reinserted = globalThis.orderCursor.next().value;
                globalThis.m.clear();
                globalThis.m.set(globalThis.twin, globalThis.v);
                globalThis.m.set(globalThis.k, replaced[1]);
                emit(new Uint8Array([
                    removed ? 1 : 0,
                    skipped ? 1 : 0,
                    replaced[0] === globalThis.twin ? 1 : 0,
                    replaced[1].marker,
                    reinserted[0] === globalThis.k ? 1 : 0,
                    reinserted[1].marker,
                    globalThis.orderPair[1].marker
                ]));
            }"#,
        ),
        (
            "order_read",
            r#"{
                const first = globalThis.orderCursor.next();
                const second = globalThis.orderCursor.next();
                const end = globalThis.orderCursor.next();
                emit(new Uint8Array([
                    globalThis.m.size,
                    globalThis.orderPair[0] === globalThis.k ? 1 : 0,
                    globalThis.orderPair[1] === globalThis.v ? 1 : 0,
                    globalThis.orderPair[1].marker,
                    globalThis.m.get(globalThis.orderPair[0]) === globalThis.orderPair[1] ? 1 : 0,
                    first.value[0] === globalThis.twin ? 1 : 0,
                    first.value[1] === globalThis.orderPair[1] ? 1 : 0,
                    second.value[0] === globalThis.k ? 1 : 0,
                    second.value[1] === globalThis.m.get(globalThis.k) ? 1 : 0,
                    second.value[1].marker,
                    end.done ? 1 : 0
                ]));
            }"#,
        ),
        (
            "coercion_write",
            r#"{
                globalThis.hookCalls = 0;
                const hook = () => {
                    globalThis.hookCalls += 1;
                    throw 1;
                };
                globalThis.hookKey = { id: 9, valueOf: hook, toString: hook, [Symbol.toPrimitive]: hook };
                globalThis.hookTwin = { id: 9, valueOf: hook, toString: hook, [Symbol.toPrimitive]: hook };
                globalThis.m.set(globalThis.hookKey, globalThis.v);
                const miss = globalThis.m.has(globalThis.hookTwin);
                globalThis.m.set(globalThis.hookTwin, globalThis.k);
                const removed = globalThis.m.delete(globalThis.hookTwin);
                emit(new Uint8Array([
                    miss ? 1 : 0,
                    removed ? 1 : 0,
                    globalThis.m.get(globalThis.hookKey) === globalThis.v ? 1 : 0,
                    globalThis.hookCalls
                ]));
            }"#,
        ),
        (
            "coercion_read",
            r#"{
                emit(new Uint8Array([
                    globalThis.m.size,
                    globalThis.m.get(globalThis.hookKey) === globalThis.v ? 1 : 0,
                    globalThis.m.has(globalThis.hookTwin) ? 1 : 0,
                    globalThis.hookCalls
                ]));
            }"#,
        ),
        (
            "retry_a",
            r#"{
                globalThis.retryKey = { id: 3 };
                globalThis.retryValue = { marker: 81 };
                globalThis.m.set(globalThis.retryKey, globalThis.retryValue);
                globalThis.retryCursor = globalThis.m.entries();
                globalThis.retryPair = globalThis.retryCursor.next().value;
                emit(new Uint8Array([globalThis.m.get(globalThis.retryKey).marker]));
            }"#,
        ),
        (
            "retry_b",
            r#"{
                globalThis.retrySecond = globalThis.retryCursor.next().value;
                globalThis.m.set(1, globalThis.retryValue);
                emit(new Uint8Array([
                    globalThis.retrySecond[0] === 1 ? 1 : 0,
                    globalThis.retrySecond[1].marker,
                    globalThis.m.get(1).marker
                ]));
                Promise.resolve().then(() => {
                    emit(new Uint8Array([82]));
                    let sum = 0;
                    for (let i = 0; i < 2048; i += 1) {
                        sum += i;
                    }
                    globalThis.retrySum = sum;
                });
            }"#,
        ),
        (
            "retry_read",
            r#"{
                const third = globalThis.retryCursor.next().value;
                const fourth = globalThis.retryCursor.next().value;
                const end = globalThis.retryCursor.next();
                emit(new Uint8Array([
                    globalThis.m.size,
                    globalThis.retryPair[0] === globalThis.k ? 1 : 0,
                    globalThis.retryPair[1] === globalThis.v ? 1 : 0,
                    globalThis.retrySecond[0] === 1 ? 1 : 0,
                    globalThis.retrySecond[1] === globalThis.v ? 1 : 0,
                    globalThis.m.get(1) === globalThis.retryValue ? 1 : 0,
                    globalThis.retryValue.marker,
                    third[0] === globalThis.twin ? 1 : 0,
                    third[1] === undefined ? 1 : 0,
                    fourth[0] === globalThis.retryKey ? 1 : 0,
                    fourth[1] === globalThis.retryValue ? 1 : 0,
                    end.done ? 1 : 0,
                    globalThis.retrySum === 2096128 ? 1 : 0
                ]));
            }"#,
        ),
        (
            "abort_write",
            r#"{
                globalThis.abortKey = { id: 4 };
                globalThis.abortValue = { marker: 91 };
                globalThis.m.set(globalThis.k, globalThis.abortValue);
                globalThis.m.set(globalThis.abortKey, globalThis.abortValue);
                emit(new Uint8Array([globalThis.m.get(globalThis.k).marker, globalThis.m.size]));
            }"#,
        ),
        (
            "abort_read",
            r#"{
                emit(new Uint8Array([
                    globalThis.m.size,
                    globalThis.m.get(globalThis.k) === globalThis.v ? 1 : 0,
                    globalThis.m.get(1) === globalThis.v ? 1 : 0,
                    globalThis.m.get(globalThis.k).marker,
                    globalThis.m.has({ id: 4 }) ? 1 : 0,
                    globalThis.abortKey === undefined ? 1 : 0,
                    globalThis.abortValue === undefined ? 1 : 0
                ]));
            }"#,
        ),
    ]
}

fn assert_empty(h: &mut impl Harness) {
    assert_eq!(
        h.state(),
        State {
            frontier: 0,
            transaction: vec![],
            pending: vec![],
        }
    );
}

fn assert_effects(state: &State, frontier: u64, transaction: &[u8], payloads: &[&[u8]]) {
    assert_eq!(state.frontier, frontier);
    assert_eq!(state.transaction, transaction);
    assert_eq!(state.pending.len(), payloads.len());
    for ((_, tag, actual), expected) in state.pending.iter().zip(payloads) {
        assert_eq!(*tag, 7);
        assert_eq!(actual.as_slice(), *expected);
    }
}

fn stage(h: &mut impl Harness, ordinal: u64, name: &str, fuel: u64) -> (u64, u64) {
    match h.input(ordinal, name, fuel) {
        ResultOfInput::Staged {
            raw,
            whole,
            remaining,
        } => {
            assert!(raw > 0);
            assert!(whole > 0);
            assert_eq!(whole.checked_add(remaining), Some(fuel));
            (raw, whole)
        }
        result => panic!("{name} at ordinal {ordinal}: {result:?}"),
    }
}

fn publish_reopen(h: &mut impl Harness, frontier: u64, transaction: &[u8], payloads: &[&[u8]]) {
    h.publish(transaction);
    let published = h.state();
    assert_effects(&published, frontier, transaction, payloads);
    h.reopen();
    assert_eq!(h.state(), published);
}

pub fn identity_and_presence(h: &mut impl Harness) {
    assert_empty(h);
    stage(h, 1, "identity_write", FUNDED);
    assert_empty(h);
    let before = &[1, 1, 1, 1, 0, 1, 1, 41];
    publish_reopen(h, 1, &[11], &[before]);
    stage(h, 2, "identity_read", FUNDED);
    publish_reopen(h, 2, &[12], &[before, &[3, 1, 1, 73, 1, 1]]);
}

pub fn cycles_and_fresh_objects(h: &mut impl Harness) {
    assert_empty(h);
    stage(h, 1, "cycle_write", FUNDED);
    assert_empty(h);
    publish_reopen(h, 1, &[21], &[&[1, 1]]);
    stage(h, 2, "cycle_read", FUNDED);
    publish_reopen(h, 2, &[22], &[&[1, 1], &[5, 52, 1, 1, 1, 1]]);
}

pub fn ordered_reference_edits(h: &mut impl Harness) {
    assert_empty(h);
    stage(h, 1, "order_start", FUNDED);
    let pair = &[1, 1, 41];
    publish_reopen(h, 1, &[31], &[pair]);
    stage(h, 2, "order_edit", FUNDED);
    let edits = &[1, 1, 1, 63, 1, 64, 41];
    publish_reopen(h, 2, &[32], &[pair, edits]);
    stage(h, 3, "order_read", FUNDED);
    publish_reopen(
        h,
        3,
        &[33],
        &[pair, edits, &[2, 1, 1, 41, 0, 1, 1, 1, 1, 63, 1]],
    );
}

pub fn no_key_coercion(h: &mut impl Harness) {
    assert_empty(h);
    stage(h, 1, "coercion_write", FUNDED);
    publish_reopen(h, 1, &[41], &[&[0, 1, 1, 0]]);
    stage(h, 2, "coercion_read", FUNDED);
    publish_reopen(h, 2, &[42], &[&[0, 1, 1, 0], &[4, 1, 0, 0]]);
}

pub fn failed_suffix_retry(h: &mut impl Harness) {
    assert_empty(h);
    let funded_a = stage(h, 1, "retry_a", FUNDED);
    let funded_b = stage(h, 2, "retry_b", FUNDED);
    assert_empty(h);
    h.abort();
    assert_empty(h);

    assert_eq!(stage(h, 1, "retry_a", FUNDED), funded_a);
    assert_eq!(h.input(2, "retry_b", funded_b.1 - 1), ResultOfInput::Fuel);
    assert_empty(h);
    assert_eq!(stage(h, 2, "retry_b", funded_b.1), funded_b);
    assert_empty(h);

    let a = &[81];
    let b = &[1, 41, 81];
    let suffix = &[82];
    publish_reopen(h, 2, &[51], &[a, b, suffix]);
    stage(h, 3, "retry_read", FUNDED);
    publish_reopen(
        h,
        3,
        &[52],
        &[a, b, suffix, &[4, 1, 1, 1, 1, 1, 81, 1, 1, 1, 1, 1, 1]],
    );
}

pub fn aborted_references(h: &mut impl Harness) {
    assert_empty(h);
    stage(h, 1, "abort_write", FUNDED);
    assert_empty(h);
    h.abort();
    h.reopen();
    assert_empty(h);
    stage(h, 1, "abort_read", FUNDED);
    publish_reopen(h, 1, &[61], &[&[3, 1, 1, 41, 0, 1, 1]]);
}
