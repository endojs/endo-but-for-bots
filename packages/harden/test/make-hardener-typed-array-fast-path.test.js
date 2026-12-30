// @ts-nocheck
/* eslint-disable max-classes-per-file */
// The purely indexed TypedArray fast path of `harden`
// (designs/hardener-indexed-cardinality.md): a genuine TypedArray with no
// expando is hardened without reading a property descriptor, and every other
// shape still takes the generic walk and comes out exactly as before.
// `getFreezeTypedArrayFastPathCount` observes which path each case took, so
// the matrix is not vacuous. This is the `@endo/harden` copy of the SES
// matrix in packages/ses/test/make-hardener-typed-array-fast-path.test.js,
// run under both `traversePrototypes` settings.

import test from 'ava';
import {
  makeHardener as makeHardenerWith,
  getFreezeTypedArrayFastPathCount,
} from '../make-hardener.js';

const fastPathsDuring = thunk => {
  const before = getFreezeTypedArrayFastPathCount();
  thunk();
  return getFreezeTypedArrayFastPathCount() - before;
};

/** A prototype that does not lead to the realm's intrinsics. */
const isolatedPrototype = () => ({ __proto__: null, marker: {} });

const typedArrayLength = Object.getOwnPropertyDescriptor(
  Object.getPrototypeOf(Uint8Array.prototype),
  'length',
).get;

const assertIndicesUntouched = (t, a) => {
  // The intrinsic length: a view may carry an own `length` expando.
  const length = Reflect.apply(typedArrayLength, a, []);
  if (length === 0) return;
  const last = String(length - 1);
  t.like(Object.getOwnPropertyDescriptor(a, last), {
    writable: true,
    enumerable: true,
    configurable: true,
  });
};

for (const traversePrototypes of [false, true]) {
  const makeHardener = () => makeHardenerWith({ traversePrototypes });

  test(`a large dense Uint8Array takes the fast path and stays usable (traversePrototypes: ${traversePrototypes})`, t => {
    const h = makeHardener();
    const a = new Uint8Array(65_536);
    a[1234] = 56;
    t.is(
      fastPathsDuring(() => t.is(h(a), a)),
      1,
    );
    t.false(Object.isExtensible(a));
    t.true(Object.isSealed(a));
    t.is(a[1234], 56);
    a[1234] = 78;
    t.is(a[1234], 78, 'elements stay writable, as before');
    assertIndicesUntouched(t, a);
  });

  test(`empty and large Number and BigInt TypedArrays take the fast path (traversePrototypes: ${traversePrototypes})`, t => {
    const constructors = [
      Int8Array,
      Uint8Array,
      Uint8ClampedArray,
      Int16Array,
      Uint16Array,
      Int32Array,
      Uint32Array,
      Float32Array,
      Float64Array,
      BigInt64Array,
      BigUint64Array,
    ];
    if (typeof Float16Array !== 'undefined') {
      constructors.push(Float16Array);
    }
    for (const TypedArray of constructors) {
      for (const length of [0, 1, 4096]) {
        const h = makeHardener();
        const a = new TypedArray(length);
        t.is(
          fastPathsDuring(() => h(a)),
          1,
          `${TypedArray.name}(${length})`,
        );
        t.false(Object.isExtensible(a));
        assertIndicesUntouched(t, a);
      }
    }
  });

  test(`the prototype of a fast-path view is still hardened (traversePrototypes: ${traversePrototypes})`, t => {
    const h = makeHardener();
    const proto = isolatedPrototype();
    const a = new Uint8Array(4096);
    Object.setPrototypeOf(a, proto);
    t.is(
      fastPathsDuring(() => h(a)),
      1,
    );
    t.is(Object.isFrozen(proto), traversePrototypes);
    t.is(Object.isFrozen(proto.marker), traversePrototypes);
  });

  test(`a Proxy prototype of a fast-path view is still reached (traversePrototypes: ${traversePrototypes})`, t => {
    const h = makeHardener();
    const target = { __proto__: null, marker: {} };
    const traps = [];
    const proxy = new Proxy(target, {
      preventExtensions(tgt) {
        traps.push('preventExtensions');
        return Reflect.preventExtensions(tgt);
      },
    });
    const a = new Uint8Array(16);
    Object.setPrototypeOf(a, proxy);
    t.is(
      fastPathsDuring(() => h(a)),
      1,
    );
    t.is(traps.includes('preventExtensions'), traversePrototypes);
    t.is(Object.isFrozen(proxy), traversePrototypes);
    t.is(Object.isFrozen(target.marker), traversePrototypes);
  });

  test(`the generic path still snapshots descriptors before the prototype trap (traversePrototypes: ${traversePrototypes})`, t => {
    const h = makeHardener();
    const log = [];
    const target = { a: {}, __proto__: isolatedPrototype() };
    const handler = {};
    for (const trap of [
      'getPrototypeOf',
      'ownKeys',
      'getOwnPropertyDescriptor',
      'preventExtensions',
      'defineProperty',
    ]) {
      handler[trap] = (...args) => {
        log.push(trap);
        return Reflect[trap](...args);
      };
    }
    const proxy = new Proxy(target, handler);
    t.is(
      fastPathsDuring(() => h(proxy)),
      0,
    );
    if (traversePrototypes) {
      const prototypeRead = log.lastIndexOf('getPrototypeOf');
      t.true(prototypeRead > 0);
      t.true(
        log.lastIndexOf('getOwnPropertyDescriptor') < prototypeRead,
        log.join(),
      );
    }
    t.true(log.includes('getOwnPropertyDescriptor'));
    t.true(Object.isFrozen(target.a));
  });

  /**
   * Add `value` under `key` to a fresh view of `length`, harden it, and check
   * that the slow path ran and hardened the value.
   */
  const assertExpandoHardened = (t, key, length = 1) => {
    const h = makeHardener();
    const a = new Uint8Array(length);
    const value = { deep: {} };
    Object.defineProperty(a, key, {
      value,
      writable: true,
      enumerable: true,
      configurable: true,
    });
    t.is(
      fastPathsDuring(() => h(a)),
      0,
      `${String(key)} forces the slow path`,
    );
    t.like(Object.getOwnPropertyDescriptor(a, key), {
      value,
      writable: false,
      configurable: false,
    });
    t.true(Object.isFrozen(value), `${String(key)}'s value is hardened`);
    t.true(Object.isFrozen(value.deep));
    assertIndicesUntouched(t, a);
  };

  test(`string and symbol expandos force the slow path (traversePrototypes: ${traversePrototypes})`, t => {
    assertExpandoHardened(t, 'x');
    assertExpandoHardened(t, 'x', 4096);
    assertExpandoHardened(t, Symbol('unique'));
    assertExpandoHardened(t, Symbol.for('registered'));
  });

  test(`a symbol described as the last index forces the slow path (traversePrototypes: ${traversePrototypes})`, t => {
    assertExpandoHardened(t, Symbol('0'), 1);
    assertExpandoHardened(t, Symbol.for('0'), 1);
  });

  test(`an own length expando forces the slow path (traversePrototypes: ${traversePrototypes})`, t => {
    assertExpandoHardened(t, 'length');
    assertExpandoHardened(t, 'length', 0);
  });

  test(`index-shaped non-canonical expandos force the slow path (traversePrototypes: ${traversePrototypes})`, t => {
    for (const key of ['1e21', '00', '1.0']) {
      assertExpandoHardened(t, key);
    }
  });

  test(`an expando on an empty view forces the slow path (traversePrototypes: ${traversePrototypes})`, t => {
    assertExpandoHardened(t, 'x', 0);
    assertExpandoHardened(t, Symbol('x'), 0);
  });

  test(`an accessor expando forces the slow path and is hardened (traversePrototypes: ${traversePrototypes})`, t => {
    // https://github.com/endojs/endo/issues/3402
    const h = makeHardener();
    const a = new Uint8Array(2);
    const get = () => 1;
    Object.defineProperty(a, 'x', { get, configurable: true });
    t.is(
      fastPathsDuring(() => t.is(h(a), a)),
      0,
      'x forces the slow path',
    );
    t.false(Object.isExtensible(a));
    t.deepEqual(Object.getOwnPropertyDescriptor(a, 'x'), {
      get,
      set: undefined,
      enumerable: false,
      configurable: false,
    });
    t.true(Object.isFrozen(get), 'the getter is hardened');
    assertIndicesUntouched(t, a);
  });

  test(`engine invariant: out-of-range canonical numeric keys are not definable (traversePrototypes: ${traversePrototypes})`, t => {
    // Lemma 2: no key that both passes the canonical index test and is not a
    // live element can ever be an own key of a genuine view.
    for (const key of ['1e+21', '9007199254740992', '-0', '-1', '4']) {
      t.false(
        Reflect.defineProperty(new Uint8Array(4), key, { value: 9 }),
        key,
      );
    }
  });

  test(`engine invariant: accessors are not definable at an in-range index (traversePrototypes: ${traversePrototypes})`, t => {
    t.false(
      Reflect.defineProperty(new Uint8Array(4), '1', {
        get: () => 1,
        configurable: true,
      }),
    );
  });

  /**
   * Harden a view over a resizable or growable buffer. ECMA-262 refuses
   * `preventExtensions` on such a view unless its length is fixed and its
   * buffer cannot shrink, and newer engines (V8 in Node.js 24) enforce that, so
   * `harden` throws there before the fast-path decision, exactly as it did
   * before the fast path; older engines (Node.js 22) allow it, and then the view
   * is purely indexed. Either way the fast path changes nothing about which
   * views `harden` accepts.
   */
  const assertResizableViewHardens = (t, view, label) => {
    const extensible = Object.isExtensible(view);
    const probe = Reflect.preventExtensions(new Uint8Array(view.buffer));
    if (extensible && !probe) {
      let count;
      t.throws(
        () => {
          count = fastPathsDuring(() => makeHardener()(view));
        },
        { instanceOf: TypeError },
        `${label}: the engine refuses preventExtensions`,
      );
      t.is(count, undefined);
      return false;
    }
    t.is(
      fastPathsDuring(() => makeHardener()(view)),
      1,
      label,
    );
    return true;
  };

  test(`detached and resizable views (traversePrototypes: ${traversePrototypes})`, t => {
    if (typeof ArrayBuffer.prototype.transfer === 'function') {
      const buffer = new ArrayBuffer(8);
      const detached = new Uint8Array(buffer);
      buffer.transfer();
      t.is(
        fastPathsDuring(() => makeHardener()(detached)),
        1,
        'detached',
      );
      const buffer2 = new ArrayBuffer(8);
      const detachedWithExpando = new Uint8Array(buffer2);
      detachedWithExpando.x = {};
      buffer2.transfer();
      t.is(
        fastPathsDuring(() => makeHardener()(detachedWithExpando)),
        0,
        'detached with expando',
      );
      t.true(Object.isFrozen(detachedWithExpando.x));
    }
    let resizable;
    try {
      resizable = new ArrayBuffer(8, { maxByteLength: 16 });
    } catch {
      // No resizable buffers on this engine.
    }
    if (resizable !== undefined && resizable.resizable) {
      assertResizableViewHardens(
        t,
        new Uint8Array(resizable),
        'length-tracking',
      );
      const fixed = new Uint8Array(resizable, 4, 4);
      resizable.resize(2);
      assertResizableViewHardens(t, fixed, 'out of bounds');
    }
  });

  test(`a length-tracking view over a growable SharedArrayBuffer (traversePrototypes: ${traversePrototypes})`, t => {
    let shared;
    try {
      shared = new SharedArrayBuffer(4, { maxByteLength: 8 });
    } catch {
      t.pass('no growable SharedArrayBuffer');
      return;
    }
    if (!shared.growable) {
      t.pass('no growable SharedArrayBuffer');
      return;
    }
    const view = new Uint8Array(shared);
    if (!assertResizableViewHardens(t, view, 'growable shared')) {
      return;
    }
    // The pre-existing gap the design notes (endojs/endo-but-for-bots#1062),
    // not one the fast path introduces: growth still exposes fresh writable
    // indices on a hardened length-tracking view.
    shared.grow(8);
    view[6] = 3;
    t.is(view[6], 3);
  });

  test(`hardening is idempotent (traversePrototypes: ${traversePrototypes})`, t => {
    const h = makeHardener();
    const a = new Uint8Array(64);
    t.is(
      fastPathsDuring(() => h(a)),
      1,
    );
    t.is(
      fastPathsDuring(() => h(a)),
      0,
      'the same hardener remembers it',
    );
    t.is(
      fastPathsDuring(() => makeHardener()(a)),
      1,
      'another hardener finds it purely indexed again',
    );
  });

  test(`a TypedArray subclass (traversePrototypes: ${traversePrototypes})`, t => {
    class Plain extends Uint8Array {}
    class WithField extends Uint8Array {
      field = { deep: {} };
    }
    Object.setPrototypeOf(Plain.prototype, isolatedPrototype());
    Object.setPrototypeOf(WithField.prototype, isolatedPrototype());
    const plain = new Plain(8);
    const withField = new WithField(8);
    t.is(
      fastPathsDuring(() => makeHardener()(plain)),
      1,
    );
    t.is(Object.isFrozen(Plain.prototype), traversePrototypes);
    t.is(
      fastPathsDuring(() => makeHardener()(withField)),
      0,
    );
    t.true(Object.isFrozen(withField.field.deep));
  });

  test(`a Proxy around a TypedArray takes the generic path (traversePrototypes: ${traversePrototypes})`, t => {
    t.is(
      fastPathsDuring(() =>
        t.throws(() => makeHardener()(new Proxy(new Uint8Array(1), {})), {
          instanceOf: TypeError,
        }),
      ),
      0,
    );
    const empty = new Proxy(new Uint8Array(0), {});
    t.is(
      fastPathsDuring(() => makeHardener()(empty)),
      0,
    );
    t.true(Object.isFrozen(empty));
  });

  test(`holey and accessor-bearing Arrays and objects take the generic path (traversePrototypes: ${traversePrototypes})`, t => {
    const value = {};
    const getter = () => value;
    // eslint-disable-next-line no-sparse-arrays
    const holey = [1, , { deep: {} }];
    const withAccessor = [1, 2];
    Object.defineProperty(withAccessor, '1', { get: getter, enumerable: true });
    const object = { 0: 1, 1: { deep: {} } };
    Object.defineProperty(object, 'x', { get: getter });
    for (const subject of [holey, withAccessor, object]) {
      t.is(
        fastPathsDuring(() => makeHardener()(subject)),
        0,
      );
      t.true(Object.isFrozen(subject));
    }
    t.true(Object.isFrozen(holey[2].deep));
    t.true(Object.isFrozen(object[1].deep));
    t.true(Object.isFrozen(getter));
  });

  test(`an inbound frame around a large view (traversePrototypes: ${traversePrototypes})`, t => {
    const h = makeHardener();
    const frame = { done: false, value: new Uint8Array(65_536) };
    t.is(
      fastPathsDuring(() => h(frame)),
      1,
    );
    t.true(Object.isFrozen(frame));
    t.false(Object.isExtensible(frame.value));
  });
}
