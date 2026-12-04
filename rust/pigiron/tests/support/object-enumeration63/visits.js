// @ts-check
'use strict';
function check(value) {
  if (!value) throw new Error('Object enumeration visit mismatch');
}
function visit(method, pairs) {
  const inherited = { removed: 91 };
  const target = Object.create(inherited);
  let log = '';
  const survivor = {};
  Object.defineProperty(target, 'first', {
    enumerable: true,
    get() {
      log += 'F';
      delete target.removed;
      Object.defineProperty(target, 'hidden', { enumerable: false });
      delete target.recreated;
      target.recreated = survivor;
      Object.defineProperty(target, 'revealed', { enumerable: true });
      target.extra = 92;
      return target;
    }
  });
  target.removed = 1;
  target.hidden = 2;
  target.recreated = 3;
  Object.defineProperty(target, 'revealed', {
    configurable: true,
    get() { log += 'V'; return undefined; }
  });
  Object.defineProperty(target, Symbol('extra'), {
    enumerable: true,
    get() { throw 93; }
  });
  const result = Reflect.apply(method, null, [target, { bad: true }]);
  check(Object.getPrototypeOf(result) === Array.prototype && result.length === 3 && log === 'FV');
  const names = ['first', 'recreated', 'revealed'];
  const values = [target, survivor, undefined];
  for (let index = 0; index < names.length; index++) {
    const item = Object.getOwnPropertyDescriptor(result, index);
    check(item.writable && item.enumerable && item.configurable);
    if (pairs) {
      const pair = item.value;
      check(Object.getPrototypeOf(pair) === Array.prototype && pair.length === 2);
      check(pair[0] === names[index] && pair[1] === values[index]);
      check(index === 0 || result[index - 1] !== pair);
    } else {
      check(item.value === values[index]);
    }
  }
}
visit(Object.entries, true);
visit(Object.values, false);
true;
