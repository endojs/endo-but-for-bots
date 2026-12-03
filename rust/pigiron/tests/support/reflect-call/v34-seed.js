var reply;
var savedOwnKeys = Reflect.ownKeys;
const gate = new Promise(resolve => { reply = resolve; });
function Base() { this.target = () => new.target; }
class Derived extends Base {}
const derived = new Derived();
(async () => {
    const value = await gate;
    const names = savedOwnKeys(Reflect);
    let hasOwnKeys = false;
    let hasNewMethod = false;
    for (let i = 0; i < names.length; i++) {
        if (names[i] === 'ownKeys') hasOwnKeys = true;
        if (names[i] === 'apply' || names[i] === 'construct') hasNewMethod = true;
    }
    out(new Uint8Array([
        value,
        hasOwnKeys && !hasNewMethod,
        savedOwnKeys === Reflect.ownKeys,
        derived.target() === Derived,
    ]));
})();
