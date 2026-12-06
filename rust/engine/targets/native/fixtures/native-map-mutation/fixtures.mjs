import assert from 'node:assert/strict';

const nan = bits => {
  const view = new DataView(new ArrayBuffer(8));
  view.setBigUint64(0, bits);
  return view.getFloat64(0);
};
const key = value => Number.isNaN(value) ? 'NaN' : Object.is(value, -0) ? '-0' : value;
const value = x => x === undefined ? 'undefined' : x;
const step = result => result.done ? ['done'] :
  Array.isArray(result.value) ? result.value.map((x, i) => i === 0 ? key(x) : value(x)) :
    [key(result.value)];
const point = (map, k) => [map.has(k), value(map.get(k))];

export function e2() {
  const m = new Map([[1, 1], [2, 2], [3, 3]]);
  const cursor = m.entries();
  const first = cursor.next();
  const pair = first.value;
  const trace = [];
  const snapshot = () => trace.push([m.size, point(m, 1), point(m, 2), point(m, 3)]);
  snapshot();
  assert.equal(m.set(3, 30), m);
  snapshot();
  assert.equal(m.delete(2), true);
  snapshot();
  assert.equal(m.delete(1), true);
  snapshot();
  assert.equal(m.delete(1), false);
  snapshot();
  m.set(1, 10);
  snapshot();
  m.set(2, 20);
  snapshot();
  const rest = Array.from({length: 4}, () => cursor.next());
  assert.equal(new Set([first, ...rest]).size, 5);
  assert.equal(new Set([pair, ...rest.slice(0, 3).map(r => r.value)]).size, 4);
  assert.equal(first.value, pair);
  return {trace, cursor: [first, ...rest].map(step), order: [...m], ordinals: [2, 3, 4]};
}

export function equality() {
  const n1 = nan(0x7ff8000000000001n);
  const n2 = nan(0xfff8000000000010n);
  const m = new Map([[-0, 'zero'], [n1, undefined], [42, 'integer']]);
  const before = [point(m, +0), point(m, n2), point(m, 43), point(m, 42.0)];
  m.set(n2, 'replacement');
  assert.equal(m.delete(+0), true);
  m.set(-0, 'new zero');
  return {before, entries: [...m].map(([k,v]) => [key(k), v]), size: m.size};
}

export function i2() {
  const m = new Map([[1, 1]]);
  const independent = new Map([[1, 99]]);
  const untouched = m.entries();
  const stepped = m.entries();
  const alias = stepped;
  const done = m.entries();
  const other = independent.entries();
  const saved = stepped.next();
  const savedPair = saved.value;
  stepped.tag = 'ordinary property';
  done.next();
  const firstDone = done.next();
  assert.equal(m.clear(), undefined);
  assert.equal(m.clear(), undefined);
  m.set(1, 10);
  const later = alias.next();
  const finalDone = done.next();
  assert.notEqual(firstDone, finalDone);
  assert.notEqual(saved, later);
  assert.notEqual(savedPair, later.value);
  assert.equal(stepped, alias);
  assert.equal(stepped.tag, 'ordinary property');
  return {
    saved: step(saved),
    active: [step(untouched.next()), step(later), step(alias.next())],
    exhausted: [step(firstDone), step(finalDone)],
    other: step(other.next()),
    defaultAlias: m[Symbol.iterator] === m.entries,
    nativeReturn: typeof stepped.return,
  };
}

export function callbacks() {
  const m = new Map([[1, 1], [2, 2]]);
  const sentinel = {};
  const receiver = {};
  const override = () => { throw Error('called a guest override'); };
  m.get = override;
  m[Symbol.iterator] = override;
  const outer = [];
  const inner = [];
  const r = m.forEach(function (v, k, owner) {
    assert.equal(this, receiver);
    assert.equal(owner, m);
    outer.push([k, v]);
    if (outer.length === 1) {
      m.clear();
      m.set(1, 10);
      m.set(3, 30);
      m.forEach(function (iv, ik, io) {
        assert.equal(this, receiver);
        assert.equal(io, m);
        inner.push([ik, iv]);
      }, receiver);
    }
  }, receiver);
  let calls = 0;
  assert.throws(() => m.forEach(() => { calls++; throw sentinel; }), e => e === sentinel);
  assert.throws(() => m.forEach(null), TypeError);
  return {outer, inner, result: value(r), abruptCalls: calls};
}

export function rollback(edit) {
  const base = () => new Map([[1, 1], [2, 2]]);
  const a = (m, c) => {
    m.set(2, 22);
    return {next: step(c.next()), outbox: [41]};
  };
  const b = (m, c) => {
    if (edit === 'clear') {
      m.clear();
    } else {
      assert.equal(m.delete(1), true);
    }
    m.set(1, 11);
    return {next: step(c.next()), outbox: [42]};
  };
  const attempted = base();
  const c = attempted.entries();
  const accepted = a(attempted, c);
  const discarded = b(attempted, c);
  const observerBeforePublish = [...base()];
  const replay = base();
  const rc = replay.entries();
  const acceptedAgain = a(replay, rc);
  assert.deepEqual(acceptedAgain, accepted);
  const prefixRows = [...replay];
  const prefixExpectedNext = [2, 22]; // Observe using a shadow cursor, not the live one.
  const shadow = base();
  const sc = shadow.entries();
  a(shadow, sc);
  assert.deepEqual(step(sc.next()), prefixExpectedNext);
  const retried = b(replay, rc);
  const funded = base();
  const fc = funded.entries();
  assert.deepEqual(a(funded, fc), accepted);
  assert.deepEqual(b(funded, fc), retried);
  assert.deepEqual([...funded], [...replay]);
  return {accepted, discarded, observerBeforePublish, prefixRows, prefixExpectedNext,
    frontiers: [0, 1, 2], finalRows: [...replay], publishedBytes: [accepted.outbox, retried.outbox]};
}
