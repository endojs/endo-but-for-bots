use std::collections::HashSet;

pub type Scripts = Vec<(&'static str, &'static str)>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct State {
    pub frontier: u64,
    pub transaction: Vec<u8>,
    pub pending: Vec<(String, u32, Vec<u8>)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResultOfInput {
    Staged { raw: u64, whole: u64, remaining: u64 },
    Fuel,
    Quota,
    Rejected,
}

pub trait Harness {
    fn input(&mut self, ordinal: u64, name: &str, fuel: u64) -> ResultOfInput;
    fn publish(&mut self, transaction: &[u8]);
    fn abort(&mut self);
    fn reopen(&mut self);
    fn state(&mut self) -> State;
}

pub fn scripts() -> Scripts {
    vec![
        ("seed", r#"
            "use strict";
            globalThis.n = 7;
            globalThis.trace = "";
        "#),
        ("prefix_a", r#"
            "use strict";
            if (globalThis.n !== 7 || globalThis.prefixMemo !== undefined) {
                emit(new Uint8Array([201]));
            }
            globalThis.n = 41;
            globalThis.prefixMemo = { witness: 73 };
            emit(new Uint8Array([41]));
        "#),
        ("prefix_b", r#"
            "use strict";
            try {
                if (globalThis.n !== 41 || globalThis.prefixMemo?.witness !== 73) {
                    emit(new Uint8Array([202]));
                }
                globalThis.n += 1;
                emit(new Uint8Array([globalThis.n]));
                for (let i = 0; i < 4096; i += 1) {
                    globalThis.prefixMemo.witness = i;
                }
            } catch (error) {
                globalThis.n = 203;
                emit(new Uint8Array([203]));
            } finally {
                globalThis.finishedB = globalThis.n === 42 &&
                    globalThis.prefixMemo.witness === 4095;
            }
        "#),
        ("prefix_read", r#"
            "use strict";
            emit(new Uint8Array([
                globalThis.n,
                globalThis.prefixMemo?.witness === 4095 && globalThis.finishedB ? 1 : 0
            ]));
        "#),
        ("jobs", r#"
            "use strict";
            if (globalThis.n !== 7 || globalThis.trace !== "" ||
                globalThis.release !== undefined || globalThis.finishedJ3 !== undefined) {
                emit(new Uint8Array([210]));
            }
            globalThis.n = 10;
            const gate = new Promise(resolve => { globalThis.release = resolve; });
            (async () => {
                await gate;
                if (globalThis.n !== 30 || globalThis.trace !== "123" ||
                    globalThis.finishedJ3 !== 4095) {
                    emit(new Uint8Array([211]));
                }
                globalThis.trace += "4";
                emit(new Uint8Array([40]));
            })().catch(() => emit(new Uint8Array([212])));
            Promise.resolve().then(() => {
                if (globalThis.n !== 10 || globalThis.trace !== "") {
                    emit(new Uint8Array([213]));
                }
                globalThis.trace += "1";
                emit(new Uint8Array([10]));
                Promise.resolve().then(() => {
                    if (globalThis.trace !== "12") {
                        emit(new Uint8Array([214]));
                    }
                    globalThis.trace += "3";
                    globalThis.n = 30;
                    emit(new Uint8Array([30]));
                    try {
                        for (let i = 0; i < 4096; i += 1) {
                            globalThis.finishedJ3 = i;
                        }
                    } catch (error) {
                        emit(new Uint8Array([215]));
                    } finally {
                        if (globalThis.finishedJ3 !== 4095) {
                            emit(new Uint8Array([216]));
                        }
                    }
                }).catch(() => emit(new Uint8Array([217])));
            }).catch(() => emit(new Uint8Array([218])));
            Promise.resolve().then(() => {
                if (globalThis.trace !== "1") {
                    emit(new Uint8Array([219]));
                }
                globalThis.trace += "2";
                emit(new Uint8Array([20]));
                throw 98;
            }).catch(error => {
                if (error !== 98 || globalThis.trace !== "123") {
                    emit(new Uint8Array([220]));
                }
            });
            throw 99;
        "#),
        ("reply", r#"
            "use strict";
            if (typeof globalThis.release !== "function") {
                emit(new Uint8Array([221]));
            } else {
                globalThis.release();
                globalThis.release();
            }
        "#),
        ("effects", r#"
            "use strict";
            {
                if (globalThis.trace !== "1234" || globalThis.n !== 30) {
                    emit(new Uint8Array([230]));
                }
                const backing = new Uint8Array([99, 41, 42, 98]);
                const alias = new Uint8Array(backing.buffer);
                const view = new Uint8Array(backing.buffer, 1, 2);
                if (emit(view) !== undefined) emit(new Uint8Array([231]));
                alias[1] = 51;
                alias[2] = 52;
                if (emit(view) !== undefined) emit(new Uint8Array([232]));
                emit(view);
                globalThis.backing = backing;
                let traps = 0;
                let allInvalid = true;
                const invalid = call => {
                    try {
                        call();
                        allInvalid = false;
                    } catch (error) {
                        if (!(error instanceof TypeError)) allInvalid = false;
                    }
                };
                const impostor = {
                    get buffer() { traps += 1; return backing.buffer; },
                    get byteLength() { traps += 1; return 2; },
                    get byteOffset() { traps += 1; return 1; },
                    get length() { traps += 1; return 2; },
                    get 0() { traps += 1; return 41; },
                    valueOf() { traps += 1; return 0; },
                };
                invalid(() => emit(impostor));
                invalid(() => emit());
                invalid(() => emit(view, view));
                invalid(() => emit(new Proxy(view, {
                    get(target, key) { traps += 1; return target[key]; },
                    getPrototypeOf() { traps += 1; return Uint8Array.prototype; },
                })));
                if (typeof SharedArrayBuffer === "function") {
                    invalid(() => emit(new Uint8Array(new SharedArrayBuffer(2))));
                }
                if (typeof ArrayBuffer.prototype.transfer === "function") {
                    const buffer = new ArrayBuffer(2);
                    const detached = new Uint8Array(buffer);
                    buffer.transfer();
                    invalid(() => emit(detached));
                }
                if (typeof ArrayBuffer.prototype.resize === "function") {
                    const buffer = new ArrayBuffer(4, { maxByteLength: 4 });
                    const fixed = new Uint8Array(buffer, 2, 2);
                    buffer.resize(2);
                    invalid(() => emit(fixed));
                    buffer.resize(4);
                    if (emit(fixed) !== undefined) allInvalid = false;
                } else {
                    if (emit(new Uint8Array(2)) !== undefined) allInvalid = false;
                }
                globalThis.validEffects = allInvalid && traps === 0;
                emit(new Uint8Array(backing.buffer, 2, 0));
            }
        "#),
        ("read_effects", r#"
            "use strict";
            emit(new Uint8Array([
                globalThis.backing[0], globalThis.backing[1],
                globalThis.backing[2], globalThis.backing[3],
                globalThis.validEffects ? 1 : 0
            ]));
        "#),
        ("return_view", r#"
            "use strict";
            new Uint8Array([240]);
        "#),
    ]
}

const FUNDED: u64 = 1_000_000;

fn staged(h: &mut impl Harness, ordinal: u64, name: &str, fuel: u64) -> (u64, u64) {
    let result = h.input(ordinal, name, fuel);
    let ResultOfInput::Staged { raw, whole, remaining } = result else {
        panic!("{name} at ordinal {ordinal} with budget {fuel}: {result:?}");
    };
    assert_eq!(whole, raw / 65_536, "{name} receipt rounding");
    assert!(whole <= fuel, "{name} staged above budget");
    assert_eq!(remaining, fuel - whole, "{name} remaining allowance");
    (raw, whole)
}

fn durable(h: &mut impl Harness, frontier: u64, transaction: &[u8], bytes: &[&[u8]]) -> State {
    let state = h.state();
    assert_eq!(state.frontier, frontier);
    assert_eq!(state.transaction, transaction);
    assert_eq!(state.pending.len(), bytes.len());
    let mut occurrences = HashSet::new();
    for ((id, tag, payload), expected) in state.pending.iter().zip(bytes) {
        assert!(occurrences.insert(id), "duplicate occurrence identity: {id}");
        assert_eq!(*tag, 7);
        assert_eq!(payload.as_slice(), *expected);
    }
    state
}

fn seed(h: &mut impl Harness) -> State {
    assert_eq!(h.state().frontier, 0);
    assert!(h.state().pending.is_empty());
    staged(h, 1, "seed", FUNDED);
    h.publish(b"seed cursor");
    durable(h, 1, b"seed cursor", &[])
}

fn require_one_short(h: &mut impl Harness, ordinal: u64, name: &str, whole: u64) {
    assert!(whole > 0, "{name} must cost whole computrons");
    assert_eq!(h.input(ordinal, name, whole - 1), ResultOfInput::Fuel, "{name}");
}

pub fn prefix_rollback(h: &mut impl Harness) {
    let initial = seed(h);
    let a = staged(h, 2, "prefix_a", FUNDED);
    assert_eq!(h.state(), initial);
    let b = staged(h, 3, "prefix_b", FUNDED);
    assert_eq!(h.state(), initial);
    h.abort();
    h.reopen();
    assert_eq!(h.state(), initial);

    assert_eq!(staged(h, 2, "prefix_a", FUNDED), a);
    assert_eq!(h.input(3, "unknown_entry", FUNDED), ResultOfInput::Rejected);
    assert_eq!(h.state(), initial);
    require_one_short(h, 3, "prefix_b", b.1);
    assert_eq!(h.state(), initial);
    assert_eq!(staged(h, 3, "prefix_b", b.1), b);
    assert_eq!(h.state(), initial);

    h.publish(b"prefix cursor");
    let committed = durable(h, 3, b"prefix cursor", &[&[41], &[42]]);
    h.reopen();
    assert_eq!(h.state(), committed);
    staged(h, 4, "prefix_read", FUNDED);
    assert_eq!(h.state(), committed);
    h.publish(b"prefix reading");
    let read = durable(h, 4, b"prefix reading", &[&[41], &[42], &[42, 1]]);
    assert_eq!(read.pending[..2], committed.pending);
}

pub fn jobs_and_effects(h: &mut impl Harness) {
    let initial = seed(h);
    let jobs = staged(h, 2, "jobs", FUNDED);
    assert_eq!(h.state(), initial);
    h.abort();
    h.reopen();
    assert_eq!(h.state(), initial);

    require_one_short(h, 2, "jobs", jobs.1);
    assert_eq!(h.state(), initial);
    assert_eq!(staged(h, 2, "jobs", jobs.1), jobs);
    assert_eq!(h.state(), initial);
    h.publish(b"jobs cursor");
    let job_bytes: &[&[u8]] = &[&[10], &[20], &[30]];
    let committed_jobs = durable(h, 2, b"jobs cursor", job_bytes);
    let reply = staged(h, 3, "reply", FUNDED);
    assert_eq!(h.state(), committed_jobs);
    h.abort();
    h.reopen();
    assert_eq!(h.state(), committed_jobs);

    if reply.1 > 0 {
        require_one_short(h, 3, "reply", reply.1);
        assert_eq!(h.state(), committed_jobs);
    }
    assert_eq!(staged(h, 3, "reply", reply.1), reply);
    assert_eq!(h.state(), committed_jobs);
    h.publish(b"reply cursor");
    let committed_reply = durable(h, 3, b"reply cursor", &[&[10], &[20], &[30], &[40]]);
    assert_eq!(committed_reply.pending[..3], committed_jobs.pending);

    staged(h, 4, "effects", FUNDED);
    staged(h, 5, "return_view", FUNDED);
    assert_eq!(h.state(), committed_reply);
    h.publish(b"effects cursor");
    let effects: &[&[u8]] = &[&[10], &[20], &[30], &[40], &[41, 42], &[51, 52], &[51, 52], &[0, 0], &[]];
    let committed_effects = durable(h, 5, b"effects cursor", effects);
    assert_eq!(committed_effects.pending[..4], committed_reply.pending);
    h.reopen();
    assert_eq!(h.state(), committed_effects);

    staged(h, 6, "read_effects", FUNDED);
    h.publish(b"effects reading");
    let mut observed = effects.to_vec();
    observed.push(&[99, 51, 52, 98, 1]);
    let committed_read = durable(h, 6, b"effects reading", &observed);
    assert_eq!(committed_read.pending[..effects.len()], committed_effects.pending);
}
