import test from 'ava';
import '../../index.js';

// Captured before `lockdown`, while these are still the platform's originals.
const FeralError = Error;

const { getPrototypeOf, isFrozen, getOwnPropertyDescriptor } = Object;

lockdown();

// TODO(#1763): Remove after dropping support for pre-SuppressedError implementations (ses next major).
const testIfSuppressedError =
  typeof SuppressedError !== 'undefined' ? test : test.skip;

// See https://github.com/endojs/endo/issues/2428
// An engine that supports explicit resource management makes SuppressedError
// instances itself, during disposal, whether or not SES permits the
// SuppressedError intrinsic. If SES does not, `lockdown` leaves that
// constructor unfrozen, with the platform's original `Error` as its
// [[Prototype]], so any code that can catch such an error can reach the
// original `Error`'s powers, `captureStackTrace` and a writable
// `stackTraceLimit`.

/**
 * @param {any} t
 * @param {unknown} err
 * @param {object} sharedGlobal the global of a compartment
 */
const assertTamed = (t, err, sharedGlobal) => {
  t.true(err instanceof Error);
  const error = /** @type {any} */ (err);
  t.is(error.name, 'SuppressedError');
  const SuppressedErrorCtor = error.constructor;
  t.true(isFrozen(SuppressedErrorCtor));
  t.true(isFrozen(getPrototypeOf(error)));
  const SuperCtor = getPrototypeOf(SuppressedErrorCtor);
  t.not(SuperCtor, FeralError);
  t.is(SuperCtor, getPrototypeOf(sharedGlobal.TypeError));
  t.true(isFrozen(SuperCtor));
  const limitDesc = getOwnPropertyDescriptor(SuperCtor, 'stackTraceLimit');
  t.false(limitDesc !== undefined && 'value' in limitDesc);
};

testIfSuppressedError(
  'SuppressedError from `using` does not reach the original Error',
  t => {
    const c = new Compartment();
    /** @type {any} */
    let err;
    try {
      err = c.evaluate(`
        (() => {
          try {
            using a = { [Symbol.dispose]() { throw Error('one'); } };
            using b = { [Symbol.dispose]() { throw Error('two'); } };
          } catch (e) {
            return e;
          }
          return undefined;
        })()
      `);
    } catch (e) {
      const syntaxError = /** @type {Error} */ (e);
      t.is(syntaxError.name, 'SyntaxError');
      t.pass('skip: this engine has SuppressedError but no `using`');
      return;
    }
    assertTamed(t, err, c.globalThis);
    t.is(err.constructor, c.globalThis.SuppressedError);
    // Disposal runs in reverse: `b`'s error is suppressed by `a`'s.
    t.is(err.error.message, 'one');
    t.is(err.suppressed.message, 'two');
  },
);

testIfSuppressedError(
  'SuppressedError from DisposableStack does not reach the original Error',
  t => {
    t.is(typeof DisposableStack, 'function');
    const stack = new DisposableStack();
    stack.defer(() => {
      throw Error('one');
    });
    stack.defer(() => {
      throw Error('two');
    });
    /** @type {any} */
    let err;
    try {
      stack.dispose();
    } catch (e) {
      err = e;
    }
    assertTamed(t, err, new Compartment().globalThis);
    t.is(err.error.message, 'one');
    t.is(err.suppressed.message, 'two');
  },
);

testIfSuppressedError('disposal intrinsics are frozen and shared', t => {
  const c = new Compartment();
  for (const name of [
    'SuppressedError',
    'DisposableStack',
    'AsyncDisposableStack',
  ]) {
    const ctor = globalThis[name];
    if (ctor !== undefined) {
      t.true(isFrozen(ctor), name);
      t.true(isFrozen(ctor.prototype), `${name}.prototype`);
      t.is(c.globalThis[name], ctor, name);
    }
  }
  t.is(typeof Symbol.dispose, 'symbol');
  t.is(typeof Symbol.asyncDispose, 'symbol');
  const IteratorPrototype = getPrototypeOf(
    getPrototypeOf([][Symbol.iterator]()),
  );
  const iterDispose = IteratorPrototype[Symbol.dispose];
  if (iterDispose !== undefined) {
    t.is(typeof iterDispose, 'function');
    t.true(isFrozen(iterDispose));
  }
});
