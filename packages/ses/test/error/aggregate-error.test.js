import test from 'ava';
import '../../index.js';

const { getOwnPropertyDescriptor } = Object;

lockdown();

// TODO(#1763): Remove after dropping support for pre-AggregateError implementations (ses next major).
const testIfAggregateError =
  typeof AggregateError !== 'undefined' ? test : test.skip;

testIfAggregateError('aggregate error', t => {
  const e1 = Error('e1');
  const e2 = Error('e2', { cause: e1 });
  const u3 = URIError('u3', { cause: e1 });

  const a4 = AggregateError([e2, u3], 'a4', { cause: e1 });
  t.is(a4.message, 'a4');
  t.is(a4.cause, e1);
  t.deepEqual(getOwnPropertyDescriptor(a4, 'cause'), {
    value: e1,
    writable: true,
    enumerable: false,
    configurable: true,
  });
  t.deepEqual(getOwnPropertyDescriptor(a4, 'errors'), {
    value: [e2, u3],
    writable: true,
    enumerable: false,
    configurable: true,
  });
});

testIfAggregateError('Promise.any aggregate error', async t => {
  await null;
  const e1 = Error('e1');
  const e2 = Error('e2', { cause: e1 });
  const u3 = URIError('u3', { cause: e1 });

  try {
    await Promise.any([Promise.reject(e2), Promise.reject(u3)]);
  } catch (a4) {
    const error = /** @type {AggregateError} */ (a4);
    t.false('cause' in error);
    t.deepEqual(getOwnPropertyDescriptor(error, 'errors'), {
      value: [e2, u3],
      writable: true,
      enumerable: false,
      configurable: true,
    });
  }
});

// TODO(#1763): Remove after dropping support for pre-SuppressedError implementations (ses next major).
const testIfSuppressedError =
  typeof SuppressedError !== 'undefined' ? test : test.skip;

testIfSuppressedError('suppressed error', t => {
  const e1 = Error('e1');
  const e2 = Error('e2', { cause: e1 });
  const u3 = URIError('u3', { cause: e1 });

  const s4 = SuppressedError(e2, u3, 's4');
  t.is(s4.message, 's4');
  t.false('cause' in s4);
  t.deepEqual(getOwnPropertyDescriptor(s4, 'error'), {
    value: e2,
    writable: true,
    enumerable: false,
    configurable: true,
  });
  t.deepEqual(getOwnPropertyDescriptor(s4, 'suppressed'), {
    value: u3,
    writable: true,
    enumerable: false,
    configurable: true,
  });
});

testIfSuppressedError('DisposableStack suppressed error', t => {
  const e1 = Error('e1');
  const e2 = Error('e2', { cause: e1 });
  const u3 = URIError('u3', { cause: e1 });

  const stack = new DisposableStack();
  stack.defer(() => {
    throw e2;
  });
  stack.defer(() => {
    throw u3;
  });
  try {
    stack.dispose();
    t.fail('dispose should throw');
  } catch (s4) {
    const error = /** @type {SuppressedError} */ (s4);
    t.true(error instanceof SuppressedError);
    t.false('cause' in error);
    // Disposal runs in reverse, so `u3` is thrown first and then suppressed
    // by `e2`.
    t.deepEqual(getOwnPropertyDescriptor(error, 'error'), {
      value: e2,
      writable: true,
      enumerable: false,
      configurable: true,
    });
    t.deepEqual(getOwnPropertyDescriptor(error, 'suppressed'), {
      value: u3,
      writable: true,
      enumerable: false,
      configurable: true,
    });
  }
});
