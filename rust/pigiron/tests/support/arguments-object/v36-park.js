total = 5;
out(new Uint8Array([7]));
Promise.resolve().then(() => { out(new Uint8Array([9])); });
escape(3, 5, 8);
poison = Object.getOwnPropertyDescriptor(saved, "callee").get;
values = saved[Symbol.iterator];
for (const key of Reflect.ownKeys(saved)) {
    Object.defineProperty(copy, key, Object.getOwnPropertyDescriptor(saved, key));
}
Object.setPrototypeOf(saved, {1: 5, [Symbol.toStringTag]: 3});
delete saved[1];
saved.length = 3;
Object.freeze(saved);
iterator = values.call(saved);
iterator.next();
g1 = simple(21);
g2 = complex(22);
g1.next();
g2.next();
a1 = first(31);
a2 = second(32);
a1.then(pair => { total += pair[1] * pair[0]; });
a2.then(pair => {
    out(new Uint8Array([
        pair[2], iterator.next().value, iterator.next().value, capture() === saved,
        pair[0], pair[1] === 32, total === 36
    ]));
});
stripped = (function () { return arguments; })(17);
delete stripped.length;
delete stripped[Symbol.iterator];
(function () {})();
