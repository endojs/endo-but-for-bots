//! Independent successor checks using the delivery harness surface.
use super::checks::{Harness, ResultOfInput, Scripts, State};

const FUNDED: u64 = 100_000_000;
const HIT: &[u8] = &[0x78, 0x56, 0x34, 0x12];

pub fn scripts() -> Scripts {
    vec![
        (
            "map_pub_hit",
            r#""use strict";
const v = globalThis.m.get(1099511627776);
if (v === undefined) {
    emit(new Uint8Array([0]));
} else {
    const n = v.marker;
    emit(new Uint8Array([n & 255, (n >>> 8) & 255, (n >>> 16) & 255, n >>> 24]));
}"#,
        ),
        (
            "map_pub_miss",
            r#""use strict";
const v = globalThis.m.get(1099511627778);
emit(new Uint8Array([v === undefined ? 0 : 255]));"#,
        ),
        (
            "map_pub_emit",
            r#""use strict";
const b = new Uint8Array([99, 41, 42, 98]);
const view = new Uint8Array(b.buffer, 1, 2);
const result = emit(view);
b[1] = 51;
b[2] = 52;
let rejected = false;
try {
    emit({buffer: b.buffer, byteOffset: 1, byteLength: 2});
} catch (e) {
    rejected = e instanceof TypeError;
}
const ready = Promise.resolve();
ready.then(() => {
    emit(new Uint8Array([result === undefined && rejected ? 61 : 255]));
    ready.then(() => emit(new Uint8Array([63])));
});
ready.then(() => emit(view));
throw 17;"#,
        ),
        (
            "map_pub_a",
            r#""use strict";
const m = globalThis.m;
const a = m.get(1099511627776);
m.set(1099511627776, { marker: 41 });
emit(new Uint8Array([a.marker === 305419896 ? 41 : 255]));"#,
        ),
        (
            "map_pub_b",
            r#""use strict";
const m = globalThis.m;
const a = m.get(1099511627776);
const b = m.get(1099511627780);
m.set(1099511627780, { marker: 42 });
emit(new Uint8Array([a.marker === 41 && b.marker === 123 ? 42 : 255]));
const ready = Promise.resolve();
ready.then(() => {
    ready.then(() => {
        let n = 0;
        for (let i = 0; i < 4096; i++) {
            n += i;
        }
        globalThis.mapPubDone = n;
    });
});"#,
        ),
        (
            "map_pub_inspect",
            r#""use strict";
const m = globalThis.m;
const a = m.get(1099511627776);
const b = m.get(1099511627780);
const done = globalThis.mapPubDone;
emit(new Uint8Array([
    a.marker === 305419896 ? 120 : a.marker,
    b.marker,
    done === undefined ? 0 : done === 8386560 ? 1 : 255
]));"#,
        ),
    ]
}

fn stage(h: &mut impl Harness, ordinal: u64, name: &str, fuel: u64) -> (u64, u64) {
    match h.input(ordinal, name, fuel) {
        ResultOfInput::Staged {
            raw,
            whole,
            remaining,
        } => {
            assert_eq!(whole, raw / 65_536, "{name} raw-to-whole receipt");
            assert_eq!(whole.checked_add(remaining), Some(fuel), "{name} remaining");
            (raw, whole)
        }
        other => panic!("{name} at ordinal {ordinal}: expected staged, got {other:?}"),
    }
}

fn initial(h: &mut impl Harness) -> State {
    h.reopen();
    let state = h.state();
    assert_eq!(state.frontier, 0);
    assert!(state.pending.is_empty());
    state
}

fn committed(h: &mut impl Harness, frontier: u64, transaction: &[u8], bytes: &[&[u8]]) -> State {
    let state = h.state();
    assert_eq!(state.frontier, frontier);
    assert_eq!(state.transaction, transaction);
    assert_eq!(state.pending.len(), bytes.len());
    for ((id, tag, payload), expected) in state.pending.iter().zip(bytes) {
        assert!(!id.is_empty());
        assert_eq!(*tag, 7);
        assert_eq!(payload.as_slice(), *expected);
    }
    for (index, (id, _, _)) in state.pending.iter().enumerate() {
        assert!(state.pending[..index]
            .iter()
            .all(|(previous, _, _)| previous != id));
    }
    h.reopen();
    assert_eq!(h.state(), state, "reopened tuple and occurrence identities");
    state
}

pub fn map_pub_wake(h: &mut impl Harness) {
    let zero = initial(h);
    stage(h, 1, "map_pub_hit", FUNDED);
    assert_eq!(h.state(), zero);
    h.publish(b"wake-hit");
    let hit = committed(h, 1, b"wake-hit", &[HIT]);
    stage(h, 2, "map_pub_miss", FUNDED);
    assert_eq!(h.state(), hit);
    h.publish(b"wake-miss");
    let miss = committed(h, 2, b"wake-miss", &[HIT, &[0]]);
    assert_eq!(miss.pending[0], hit.pending[0]);
}

pub fn map_pub_emit(h: &mut impl Harness) {
    let zero = initial(h);
    stage(h, 1, "map_pub_emit", FUNDED);
    assert_eq!(h.state(), zero);
    h.publish(b"emit");
    committed(h, 1, b"emit", &[&[41, 42], &[61], &[51, 52], &[63]]);
}

fn measure_b(h: &mut impl Harness, zero: &State) -> ((u64, u64), (u64, u64)) {
    let a = stage(h, 1, "map_pub_a", FUNDED);
    let b = stage(h, 2, "map_pub_b", FUNDED);
    assert_eq!(&h.state(), zero);
    h.abort();
    assert_eq!(&h.state(), zero);
    (a, b)
}

pub fn map_pub_rollback(h: &mut impl Harness) {
    let zero = initial(h);
    let (a, b) = measure_b(h, &zero);
    assert_eq!(stage(h, 1, "map_pub_a", a.1), a);
    let one_short = b.1.checked_sub(1).expect("positive B whole receipt");
    assert_eq!(h.input(2, "map_pub_b", one_short), ResultOfInput::Fuel);
    assert_eq!(h.state(), zero);
    h.publish(b"rollback-a");
    let prefix = committed(h, 1, b"rollback-a", &[&[41]]);
    assert_eq!(stage(h, 2, "map_pub_b", b.1), b);
    assert_eq!(h.state(), prefix);
    h.publish(b"rollback-b");
    let retried = committed(h, 2, b"rollback-b", &[&[41], &[42]]);
    assert_eq!(retried.pending[0], prefix.pending[0]);
    stage(h, 3, "map_pub_inspect", FUNDED);
    assert_eq!(h.state(), retried);
    h.publish(b"rollback-inspect");
    committed(h, 3, b"rollback-inspect", &[&[41], &[42], &[41, 42, 1]]);
}

pub fn map_pub_rollback_inspect(h: &mut impl Harness) {
    let zero = initial(h);
    let (a, b) = measure_b(h, &zero);
    assert_eq!(stage(h, 1, "map_pub_a", a.1), a);
    // The nested loop dominates B's work. The adapter can locate exhaustion
    // precisely with the phase instrumentation outside this harness.
    assert!(b.1 > 2);
    assert_eq!(h.input(2, "map_pub_b", b.1 / 2), ResultOfInput::Fuel);
    assert_eq!(h.state(), zero);
    stage(h, 2, "map_pub_inspect", FUNDED);
    h.publish(b"private-prefix-inspect");
    committed(h, 2, b"private-prefix-inspect", &[&[41], &[41, 123, 0]]);
}

pub fn map_pub_abort(h: &mut impl Harness) {
    let zero = initial(h);
    stage(h, 1, "map_pub_a", FUNDED);
    h.abort();
    assert_eq!(h.state(), zero);
    h.reopen();
    assert_eq!(h.state(), zero);
    stage(h, 1, "map_pub_a", FUNDED);
    assert_eq!(h.state(), zero);
    h.reopen();
    assert_eq!(h.state(), zero);
    stage(h, 1, "map_pub_inspect", FUNDED);
    h.publish(b"abort-inspect");
    committed(h, 1, b"abort-inspect", &[&[120, 123, 0]]);
}

pub fn map_pub_backlog(h: &mut impl Harness) {
    let zero = initial(h);
    stage(h, 1, "map_pub_a", FUNDED);
    assert_eq!(h.state(), zero);
    h.publish(b"backlog-a");
    let a = committed(h, 1, b"backlog-a", &[&[41]]);
    stage(h, 2, "map_pub_b", FUNDED);
    assert_eq!(h.state(), a);
    h.publish(b"backlog-b");
    let ab = committed(h, 2, b"backlog-b", &[&[41], &[42]]);
    assert_eq!(ab.pending[0], a.pending[0]);
}
