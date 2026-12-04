// @ts-check
'use strict';

function check(condition) {
  if (!condition) throw new Error('unexpected Proxy dispatch');
}

function Target(value) {
  if (new.target) this.value = value;
  else return this.base + value;
}
function Other() {}
const receiver = { base: 8 };
const parent = {};
const key = Symbol('key');
Target[key] = 11;
const operations = [];
const lookups = [];
let last;
const handler = new Proxy({}, {
  get(_, method) {
    lookups.push(method);
    return function (target, ...args) {
      check(this === handler && target === Target);
      operations.push(method);
      last = args;
      return Reflect.apply(Reflect[method], Reflect, [target, ...args]);
    };
  },
});
const pair = Proxy.revocable(Target, handler);
const proxy = pair.proxy;

check(Reflect.getPrototypeOf(proxy) === Object.getPrototypeOf(Other));
check(Reflect.setPrototypeOf(proxy, parent) && last[0] === parent);
check(Reflect.isExtensible(proxy));
check(Reflect.getOwnPropertyDescriptor(proxy, key).value === 11 && last[0] === key);
check(Reflect.defineProperty(proxy, 'change', { value: 13, configurable: true }));
check(last[0] === 'change' && last[1].value === 13 && !('writable' in last[1]));
check(Reflect.has(proxy, key));
check(Reflect.get(proxy, key, receiver) === 11 && last[1] === receiver);
check(Reflect.set(proxy, key, 17, receiver) && last[2] === receiver);
check(receiver[key] === 17 && Target[key] === 11);
check(Reflect.deleteProperty(proxy, 'change'));
const keys = Reflect.ownKeys(proxy);
check(keys[keys.length - 1] === key && !('change' in Target));
check(Reflect.apply(proxy, receiver, [19]) === 27);
check(last[0] === receiver && Array.isArray(last[1]) && last[1][0] === 19);
const instance = Reflect.construct(proxy, [23], Other);
check(last[1] === Other && instance.value === 23 && Object.getPrototypeOf(instance) === Other.prototype);
check(Reflect.preventExtensions(proxy) && !Object.isExtensible(Target));
const expected = 'getPrototypeOf,setPrototypeOf,isExtensible,getOwnPropertyDescriptor,defineProperty,has,get,set,deleteProperty,ownKeys,apply,construct,preventExtensions';
check(operations.join(',') === expected && lookups.join(',') === expected);
true;
