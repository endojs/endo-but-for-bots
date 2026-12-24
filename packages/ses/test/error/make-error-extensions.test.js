import test from 'ava';
import '../../index.js';

const { getOwnPropertyDescriptor } = Object;

lockdown();

const { makeError } = assert;

// `makeError` freezes the error it makes, so each extension is a
// non-enumerable data property, no longer writable or configurable.
const dataDesc = value => ({
  value,
  writable: false,
  enumerable: false,
  configurable: false,
});

test('makeError tolerates every extension on a plain Error', t => {
  const e1 = Error('e1');
  const e2 = Error('e2');
  const u3 = URIError('u3');
  const err = makeError('m', Error, {
    cause: e1,
    errors: [e2],
    error: e2,
    suppressed: u3,
  });
  t.is(err.message, 'm');
  t.deepEqual(getOwnPropertyDescriptor(err, 'cause'), dataDesc(e1));
  t.deepEqual(getOwnPropertyDescriptor(err, 'errors'), dataDesc([e2]));
  t.deepEqual(getOwnPropertyDescriptor(err, 'error'), dataDesc(e2));
  t.deepEqual(getOwnPropertyDescriptor(err, 'suppressed'), dataDesc(u3));
});

test('makeError omits absent extensions', t => {
  const err = makeError('m', Error, { cause: undefined, error: undefined });
  t.false('cause' in err);
  t.false('errors' in err);
  t.false('error' in err);
  t.false('suppressed' in err);
});

// TODO(#1763): Remove after dropping support for pre-SuppressedError implementations (ses next major).
const testIfSuppressedError =
  typeof SuppressedError !== 'undefined' ? test : test.skip;

testIfSuppressedError('makeError makes a SuppressedError', t => {
  const e1 = Error('e1');
  const e2 = Error('e2');
  const u3 = URIError('u3');
  const err = makeError('m', SuppressedError, {
    cause: e1,
    error: e2,
    suppressed: u3,
  });
  t.true(err instanceof SuppressedError);
  t.is(err.message, 'm');
  t.deepEqual(getOwnPropertyDescriptor(err, 'error'), dataDesc(e2));
  t.deepEqual(getOwnPropertyDescriptor(err, 'suppressed'), dataDesc(u3));
  // The SuppressedError constructor takes no `cause`, so makeError adds it.
  t.deepEqual(getOwnPropertyDescriptor(err, 'cause'), dataDesc(e1));
});

testIfSuppressedError(
  'makeError gives a SuppressedError its own error and suppressed even when undefined',
  t => {
    const err = makeError('m', SuppressedError);
    t.deepEqual(getOwnPropertyDescriptor(err, 'error'), dataDesc(undefined));
    t.deepEqual(
      getOwnPropertyDescriptor(err, 'suppressed'),
      dataDesc(undefined),
    );
  },
);

// TODO(#1763): Remove after dropping support for pre-AggregateError implementations (ses next major).
const testIfAggregateError =
  typeof AggregateError !== 'undefined' ? test : test.skip;

testIfAggregateError(
  'makeError tolerates error, suppressed on an AggregateError',
  t => {
    const e2 = Error('e2');
    const u3 = URIError('u3');
    const err = makeError('m', AggregateError, {
      errors: [e2],
      error: e2,
      suppressed: u3,
    });
    t.true(err instanceof AggregateError);
    t.deepEqual(getOwnPropertyDescriptor(err, 'errors'), dataDesc([e2]));
    t.deepEqual(getOwnPropertyDescriptor(err, 'error'), dataDesc(e2));
    t.deepEqual(getOwnPropertyDescriptor(err, 'suppressed'), dataDesc(u3));
  },
);
