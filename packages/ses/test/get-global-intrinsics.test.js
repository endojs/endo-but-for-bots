import test from 'ava';
import '../index.js';

const { isFrozen } = Object;

lockdown();

// Each of these globals is a universal property: after `lockdown`, a new
// compartment's global shares the start compartment's frozen intrinsic,
// when the platform has it at all.
const universalNames = [
  'Array',
  'ArrayBuffer',
  'Boolean',
  'DataView',
  'EvalError',
  'Map',
  'Promise',
  'RangeError',
  'ReferenceError',
  'Set',
  'SyntaxError',
  'TypeError',
  'URIError',
  'WeakMap',
  'WeakSet',
  // https://github.com/endojs/endo/issues/550
  'AggregateError',
  // https://github.com/tc39/proposal-explicit-resource-management
  'AsyncDisposableStack',
  'DisposableStack',
  'SuppressedError',
];

test('universal globals are shared and frozen', t => {
  const c = new Compartment();
  for (const name of universalNames) {
    const value = globalThis[name];
    t.is(c.globalThis[name], value, name);
    if (value !== undefined) {
      t.true(isFrozen(value), name);
      t.true(isFrozen(value.prototype), `${name}.prototype`);
    }
  }
});
