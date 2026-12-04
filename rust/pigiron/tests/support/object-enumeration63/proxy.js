// @ts-check
'use strict';
function check(value) {
  if (!value) throw new Error('Object enumeration trap mismatch');
}
function visit(method, pairs) {
  const symbol = Symbol('skip');
  const marker = {};
  const target = {};
  const order = [];
  const handler = {
    ownKeys(t) {
      check(t === target && this === handler);
      order.push('keys');
      return ['b', symbol, '2', 'a'];
    },
    getOwnPropertyDescriptor(t, k) {
      check(t === target && this === handler && typeof k === 'string');
      order.push('d' + k);
      return k === '2' ? undefined : { enumerable: true, configurable: true, value: 99 };
    },
    get(t, k, r) {
      check(r === proxy && t === target && this === handler);
      order.push('g' + k);
      return k === 'b' ? marker : undefined;
    }
  };
  const proxy = new Proxy(target, handler);
  const result = method(proxy);
  check(order.join(',') === 'keys,db,gb,d2,da,ga' && result.length === 2);
  if (pairs) {
    check(result[0][0] === 'b' && result[1][0] === 'a');
    check(result[0][1] === marker && result[1][1] === undefined);
  } else check(result[0] === marker && result[1] === undefined);
  order.length = 0;
  handler.get = function () { order.push('throw'); throw marker; };
  let caught;
  try { method(proxy); } catch (e) { caught = e; }
  check(caught === marker && order.join(',') === 'keys,db,throw');
}
visit(Object.entries, true);
visit(Object.values, false);
true;
