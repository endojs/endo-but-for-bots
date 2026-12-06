use super::checks::{Harness, ResultOfInput, Scripts, State};

const FUNDED: u64 = 100_000;

pub fn scripts() -> Scripts {
    vec![
        (
            "order_start",
            r#""use strict";
            {
                globalThis.keys = m.keys();
                globalThis.values = m.values();
                globalThis.keyAlias = keys;
                emit(new Uint8Array([keys.next().value]));
            }
        "#,
        ),
        (
            "order_edit",
            r#""use strict";
            {
                m.set(2, 42);
                m.delete(3);
                m.set(4, 44);
                m.set(3, 73);
                emit(new Uint8Array([keyAlias.next().value, keys.next().value, keys.next().value,
                    values.next().value, values.next().value, values.next().value,
                    values.next().value]));
            }
        "#,
        ),
        (
            "order_clear",
            r#""use strict";
            {
                m.clear();
                m.clear();
            }
        "#,
        ),
        (
            "order_reinsert",
            r#""use strict";
            {
                m.set(3, 83);
                m.set(1, 81);
                emit(new Uint8Array([keys.next().value, keys.next().value, values.next().value,
                    values.next().value, +(keys === keyAlias)]));
            }
        "#,
        ),
        (
            "liveness_start",
            r#""use strict";
            {
                globalThis.last = m.keys();
                globalThis.dead = m.keys();
                globalThis.unstarted = m.keys();
                for (let j = 0; j < 3; j += 1) {
                    last.next();
                    dead.next();
                }
                emit(new Uint8Array([+dead.next().done]));
            }
        "#,
        ),
        (
            "liveness_edit",
            r#""use strict";
            {
                m.clear();
                m.set(2, 62);
                emit(new Uint8Array([last.next().value, +dead.next().done, unstarted.next().value]));
            }
        "#,
        ),
        (
            "liveness_later",
            r#""use strict";
            {
                const reachedEnd = last.next();
                m.set(1, 61);
                emit(new Uint8Array([+reachedEnd.done, +last.next().done, +dead.next().done,
                    unstarted.next().value]));
            }
        "#,
        ),
        (
            "identity_start",
            r#""use strict";
            {
                globalThis.mapAlias = m;
                globalThis.entries = m[Symbol.iterator]();
                globalThis.entriesAlias = entries;
                globalThis.first = entries.next();
                globalThis.pair = first.value;
                entries.note = pair;
                m.note = entries;
                emit(new Uint8Array([pair[0], pair[1], +(first.done === false)]));
            }
        "#,
        ),
        (
            "identity_read",
            r#""use strict";
            {
                const second = entriesAlias.next();
                const third = entries.next();
                const end = entries.next();
                const again = entries.next();
                emit(new Uint8Array([+(mapAlias === m), +(m.note === entriesAlias),
                    +(entries === entriesAlias), +(entries.note === pair),
                    +(first.value === pair), +(first !== second),
                    +(second !== third), +(pair !== second.value),
                    +(second.value !== third.value), +(end !== again),
                    +(end.done === true && again.done === true && end.value === undefined &&
                        again.value === undefined), pair[0], pair[1], second.value[0],
                    second.value[1], third.value[0], third.value[1], +(first.done === false)]));
            }
        "#,
        ),
        (
            "protocol",
            r#""use strict";
            {
                const cursor = m.entries();
                const next = cursor.next;
                let badNext = 0;
                let badMap = 0;
                try { next.call({}); } catch (error) { badNext = +(error instanceof TypeError); }
                try { Map.prototype.keys.call({}); } catch (error) {
                    badMap = +(error instanceof TypeError);
                }
                const spread = [...m];
                let key = 0;
                let value = 0;
                for (const item of cursor) {
                    key = item[0];
                    value = item[1];
                    break;
                }
                const continued = cursor.next();
                let sum = 0;
                for (const n of m.values()) { sum += n; }
                emit(new Uint8Array([badNext, badMap, +(Map.prototype[Symbol.iterator] === Map.prototype.entries),
                    +(cursor[Symbol.iterator]() === cursor), +(cursor.return === undefined),
                    spread[0][0], spread[0][1], spread[1][0], spread[1][1],
                    spread[2][0], spread[2][1], key, value, continued.value[0],
                    continued.value[1], sum]));
            }
        "#,
        ),
        (
            "prefix_a",
            r#""use strict";
            {
                globalThis.it = m.entries();
                m.set(2, 42);
                const step = it.next();
                emit(new Uint8Array([41, step.value[0], step.value[1]]));
            }
        "#,
        ),
        (
            "prefix_b",
            r#""use strict";
            {
                const before = it.next();
                const key = before.value[0];
                const value = before.value[1];
                m.clear();
                m.set(1, 71);
                const after = it.next();
                emit(new Uint8Array([42, key, value, after.value[0], after.value[1]]));
                Promise.resolve().then(() => {
                    Promise.resolve().then(() => {
                        let total = 0;
                        for (let j = 0; j < 1_024; j += 1) { total += j; }
                        globalThis.suffixDone = total === 523776;
                    });
                });
            }
        "#,
        ),
        (
            "prefix_read",
            r#""use strict";
            {
                m.set(8, 88);
                const step = it.next();
                emit(new Uint8Array([+(suffixDone === true), m.size, m.get(1), step.value[0], step.value[1]]));
            }
        "#,
        ),
        (
            "done_a",
            r#""use strict";
            {
                globalThis.it = m.keys();
                emit(new Uint8Array([it.next().value, it.next().value, it.next().value]));
            }
        "#,
        ),
        (
            "done_b",
            r#""use strict";
            {
                emit(new Uint8Array([+(it.next().done === true)]));
                Promise.resolve().then(() => {
                    let total = 0;
                    for (let j = 0; j < 1_024; j += 1) { total += j; }
                    globalThis.suffixDone = total === 523776;
                });
            }
        "#,
        ),
        (
            "done_retry",
            r#""use strict";
            {
                m.set(4, 44);
                const step = it.next();
                emit(new Uint8Array([+(step.done === false), step.value, +(globalThis.suffixDone === undefined)]));
            }
        "#,
        ),
    ]
}

fn state_is(h: &mut impl Harness, frontier: u64, transaction: &[u8], expected: &[&[u8]]) {
    let State {
        frontier: actual,
        transaction: cursor,
        pending,
    } = h.state();
    assert_eq!(actual, frontier);
    assert_eq!(cursor.as_slice(), transaction);
    assert_eq!(pending.len(), expected.len());
    for (index, ((id, tag, bytes), expected_bytes)) in pending.iter().zip(expected).enumerate() {
        assert_eq!(*tag, 7);
        assert_eq!(bytes.as_slice(), *expected_bytes);
        assert!(!pending[..index].iter().any(|(prior, _, _)| prior == id));
    }
}

fn staged(h: &mut impl Harness, ordinal: u64, name: &str, fuel: u64) -> (u64, u64) {
    match h.input(ordinal, name, fuel) {
        ResultOfInput::Staged {
            raw,
            whole,
            remaining,
        } => {
            assert_eq!(whole, raw / 65_536);
            assert_eq!(remaining, fuel - whole);
            (raw, whole)
        }
        other => panic!("{name} at {ordinal}: {other:?}"),
    }
}

fn publish_and_reopen(h: &mut impl Harness, transaction: &[u8]) {
    h.publish(transaction);
    let published = h.state();
    h.reopen();
    assert_eq!(h.state(), published);
}

pub fn ordered_edits(h: &mut impl Harness) {
    staged(h, 1, "order_start", FUNDED);
    publish_and_reopen(h, b"initial");
    staged(h, 2, "order_edit", FUNDED);
    publish_and_reopen(h, b"edited");
    staged(h, 3, "order_clear", FUNDED);
    publish_and_reopen(h, b"cleared");
    staged(h, 4, "order_reinsert", FUNDED);
    publish_and_reopen(h, b"reinserted");
    state_is(
        h,
        4,
        b"reinserted",
        &[&[1], &[2, 4, 3, 11, 42, 44, 73], &[3, 1, 83, 81, 1]],
    );
}

pub fn live_and_exhausted(h: &mut impl Harness) {
    staged(h, 1, "liveness_start", FUNDED);
    publish_and_reopen(h, b"exhaustion");
    staged(h, 2, "liveness_edit", FUNDED);
    publish_and_reopen(h, b"new-generation");
    staged(h, 3, "liveness_later", FUNDED);
    publish_and_reopen(h, b"later-insert");
    state_is(h, 3, b"later-insert", &[&[1], &[2, 1, 2], &[1, 1, 1, 1]]);
}

pub fn persisted_result_identity(h: &mut impl Harness) {
    staged(h, 1, "identity_start", FUNDED);
    publish_and_reopen(h, b"retained");
    staged(h, 2, "identity_read", FUNDED);
    publish_and_reopen(h, b"identity");
    state_is(
        h,
        2,
        b"identity",
        &[
            &[1, 11, 1],
            &[1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 11, 2, 22, 3, 33, 1],
        ],
    );
}

pub fn iterator_protocol(h: &mut impl Harness) {
    staged(h, 1, "protocol", FUNDED);
    publish_and_reopen(h, b"protocol");
    state_is(
        h,
        1,
        b"protocol",
        &[&[1, 1, 1, 1, 1, 1, 11, 2, 22, 3, 33, 1, 11, 2, 22, 66]],
    );
}

pub fn suffix_retry_same_group(h: &mut impl Harness) {
    let seed = h.state();
    let a = staged(h, 1, "prefix_a", FUNDED);
    let b = staged(h, 2, "prefix_b", FUNDED);
    assert!(b.1 > 0);
    assert_eq!(h.state(), seed);
    h.abort();
    h.reopen();
    assert_eq!(h.state(), seed);

    assert_eq!(staged(h, 1, "prefix_a", FUNDED), a);
    assert_eq!(h.input(2, "prefix_b", b.1 - 1), ResultOfInput::Fuel);
    assert_eq!(h.state(), seed);
    assert_eq!(staged(h, 2, "prefix_b", b.1), b);
    publish_and_reopen(h, b"both");
    state_is(h, 2, b"both", &[&[41, 1, 11], &[42, 2, 42, 1, 71]]);

    staged(h, 3, "prefix_read", FUNDED);
    publish_and_reopen(h, b"inspect");
    state_is(
        h,
        3,
        b"inspect",
        &[&[41, 1, 11], &[42, 2, 42, 1, 71], &[1, 2, 71, 8, 88]],
    );
}

pub fn suffix_retry_published_prefix(h: &mut impl Harness) {
    let seed = h.state();
    staged(h, 1, "prefix_a", FUNDED);
    let b = staged(h, 2, "prefix_b", FUNDED);
    assert!(b.1 > 0);
    h.abort();
    assert_eq!(h.state(), seed);

    staged(h, 1, "prefix_a", FUNDED);
    assert_eq!(h.input(2, "prefix_b", b.1 - 1), ResultOfInput::Fuel);
    assert_eq!(h.state(), seed);
    publish_and_reopen(h, b"prefix");
    state_is(h, 1, b"prefix", &[&[41, 1, 11]]);

    assert_eq!(staged(h, 2, "prefix_b", b.1), b);
    publish_and_reopen(h, b"both");
    state_is(h, 2, b"both", &[&[41, 1, 11], &[42, 2, 42, 1, 71]]);
}

pub fn rolled_back_exhaustion(h: &mut impl Harness) {
    staged(h, 1, "done_a", FUNDED);
    let b = staged(h, 2, "done_b", FUNDED);
    assert!(b.1 > 0);
    h.abort();

    staged(h, 1, "done_a", FUNDED);
    assert_eq!(h.input(2, "done_b", b.1 - 1), ResultOfInput::Fuel);
    publish_and_reopen(h, b"active-after-failure");
    state_is(h, 1, b"active-after-failure", &[&[1, 2, 3]]);
    staged(h, 2, "done_retry", FUNDED);
    publish_and_reopen(h, b"still-active");
    state_is(h, 2, b"still-active", &[&[1, 2, 3], &[1, 4, 1]]);
}
