const r1 = g1.next().value;
const r2 = g2.next().value;
let threw = false;
try { saved.callee; } catch (error) { threw = error instanceof TypeError; }
const toString = Object.prototype.toString;
out(new Uint8Array([
    r1[0], r1[1], r2[0], r2[1],
    g1.next().done, g2.next().done, iterator.next().done,
    Object.isFrozen(saved), Object.getPrototypeOf(saved)[1],
    Object.getOwnPropertyDescriptor(saved, "callee").get === poison,
    Object.getOwnPropertyDescriptor(copy, "callee").set === poison,
    saved[Symbol.iterator] === values, values === Array.prototype.values,
    toString.call(saved) === "[object Arguments]", toString.call(copy) === "[object Object]", threw,
    toString.call(stripped) === "[object Arguments]" && stripped[0] === 17 &&
        stripped.length === undefined && stripped[Symbol.iterator] === undefined
]));
