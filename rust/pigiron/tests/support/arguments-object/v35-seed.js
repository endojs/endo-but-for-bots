var reply;
const input = new Promise(resolve => { reply = resolve; });
var apply = Reflect.apply;
var construct = Reflect.construct;
var saved;
var capture;
async function park(x) {
    saved = arguments;
    capture = () => arguments;
    const value = await input;
    const p = Object.getPrototypeOf(function () {});
    const caller = Object.getOwnPropertyDescriptor(p, "caller");
    const args = Object.getOwnPropertyDescriptor(p, "arguments");
    function Build(a) { this.value = a; }
    const peer = construct(Build, {0: 7, length: 1});
    out(new Uint8Array([
        value, x, capture() === saved, arguments === saved,
        Object.getOwnPropertyDescriptor(saved, "length").enumerable,
        saved.callee === undefined, saved[Symbol.iterator] === undefined,
        Object.prototype.toString.call(saved) === "[object Object]",
        caller.get === caller.set, caller.get === args.get, args.get === args.set,
        apply === Reflect.apply, peer.value
    ]));
}
apply(park, null, {0: 5, length: 1});
