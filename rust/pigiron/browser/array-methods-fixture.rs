pub(super) const SETUP: &str = "
    let release, visits = 0;
    const gate = new Promise(resolve => { release = resolve; });
    const source = [4, 6,,];
    const callbackReceiver = {};
    const pushing = { '0': 1, length: 0 };
    Object.preventExtensions(pushing);
    const popping = { '0': 8 };
    Object.defineProperty(popping, 'length', { value: 1 });

    const each = Array.prototype.forEach.bind(source, function (value, index, object) {
        visits++;
        if (object !== source || this !== callbackReceiver) { out(99); return; }
        if (index === 0 && value === 4) {
            out(182);
            delete source[1];
            source[2] = 7;
            source[3] = 9;
        } else {
            out(index === 2 && value === 7 ? 183 : 99);
        }
    }, callbackReceiver);
    const saved = { each, push: Array.prototype.push.bind(pushing),
        pop: Array.prototype.pop.bind(popping) };

    async function task() {
        const alias = saved.each;
        await gate;
        if (alias !== saved.each || alias() !== undefined) out(99);
        try { saved.push(2, 3); out(99); }
        catch (error) {
            out(error instanceof TypeError && pushing[0] === 2
                && !(1 in pushing) && pushing.length === 0 ? 184 : 99);
        }
        try { saved.pop(); out(99); }
        catch (error) {
            out(error instanceof TypeError && !(0 in popping) && popping.length === 1 ? 185 : 99);
        }
    }
    task();
    out(180);
";

pub(super) const SETTLE: &str = "release(); out(181);";

pub(super) const VERIFY: &str = "
    out(Array.isArray(source) && saved.each === each && visits === 2
        && !(1 in source) && source[2] === 7 && source[3] === 9
        && pushing[0] === 2 && pushing.length === 0
        && !(0 in popping) && popping.length === 1 ? 186 : 99);
";
