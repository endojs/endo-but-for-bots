pub(super) const CHILD: &str = r#"
    let home = globalThis;
    ({
        call: function (fn, argument) { return fn.call({ foreign: true }, argument, 99); },
        cleanup: function () {
            out(this === undefined && arguments.length === 0 && globalThis === home ? 71 : 99);
            return cleanupResult();
        },
        resolve: function (value) {
            out(this === undefined && arguments.length === 1 && globalThis === home ? value : 99);
            throw value;
        },
        reject: function (reason) {
            out(this === undefined && arguments.length === 1 && globalThis === home
                && reason === undefined ? 86 : 99);
            throw reason;
        }
    });
"#;

pub(super) const CREATE: &str = "
    let original = {};
    let marker = {};
    let finish;
    let gate = new Promise(function (resolve) { finish = resolve; });
    let mode = 0;
    let shell = Promise.resolve();
    Object.defineProperty(shell, 'then', {value: function (continuation) {
        if (this !== shell || arguments.length !== 1) throw 99;
        return mode === 0 ? continuation : marker;
    }});
    function cleanupResult() { return shell; }
    var child = new Compartment({out: out, cleanupResult: cleanupResult});
";

pub(super) fn setup() -> String {
    format!(
        r#"
        let foreign = child.evaluate({CHILD:?});
        let nativeCatch = Promise.prototype.catch;
        let nativeFinally = Promise.prototype.finally;
        function wrappers(callback) {{
            let receiver = {{then: function (a, b) {{
                if (this !== receiver || arguments.length !== 2) throw 99;
                return [a, b];
            }}}};
            return nativeFinally.call(receiver, callback);
        }}
        let pair = wrappers(foreign.cleanup);
        let alias = pair[0];
        let good = foreign.call(pair[0], original);
        let bad = foreign.call(pair[1], original);
        let saved = good;
        let nativePair = wrappers(lockdown);
        wrappers(nativeCatch);
        wrappers(emit);
        async function suspend() {{
            let wrapper = wrappers(foreign.cleanup)[0];
            let valueContinuation = wrapper(original);
            let throwContinuation = wrappers(foreign.cleanup)[1](original);
            await gate;
            mode = 1;
            out(foreign.call(wrapper, original) === marker ? 81 : 99);
            out(valueContinuation() === original ? 82 : 99);
            try {{
                throwContinuation();
                out(99);
            }} catch (reason) {{
                out(reason === original ? 83 : 99);
            }}
        }}
        suspend();

        let yes, no, cleanYes, cleanNo;
        let p = new Promise(function (resolve) {{ yes = resolve; }});
        let q = new Promise(function (_, reject) {{ no = reject; }});
        let cleanupYes = new Promise(function (resolve) {{ cleanYes = resolve; }});
        let cleanupNo = new Promise(function (_, reject) {{ cleanNo = reject; }});
        p.finally(function () {{ return cleanupYes; }}).then(out);
        q.finally(function () {{ return cleanupNo; }}).catch(out);

        let send, fail, nativeSend;
        let a = new Promise(function (resolve) {{ send = resolve; }});
        let b = new Promise(function (_, reject) {{ fail = reject; }});
        let c = new Promise(function (resolve) {{ nativeSend = resolve; }});
        let result = {{}};
        function Custom(executor) {{
            executor(foreign.resolve, foreign.reject);
            return result;
        }}
        function NativeResolvers(executor) {{
            executor(Promise.prototype.then, Promise.prototype.then);
            return result;
        }}
        let species = {{}};
        species[Symbol.species] = Custom;
        Object.defineProperty(a, 'constructor', {{value: species}});
        Object.defineProperty(b, 'constructor', {{value: species}});
        let nativeSpecies = {{}};
        nativeSpecies[Symbol.species] = NativeResolvers;
        Object.defineProperty(c, 'constructor', {{value: nativeSpecies}});
        out(a.then() === result
            && b.then(undefined, function () {{ throw undefined; }}) === result
            && c.then(out) === result ? 72 : 99);
        species[Symbol.species] = function () {{ throw 99; }};
        Promise.resolve(73).then(out);
        "#
    )
}

pub(super) const SETTLE: &str = "
    out(90);
    yes(76);
    no(77);
    send(84);
    nativeSend(85);
    fail(42);
    finish();
    cleanYes(99);
    cleanNo(87);
    Promise.resolve(88).then(out);
";

pub(super) const VERIFY: &str = "
    function lockedMethod(name, method) {
        let d = Object.getOwnPropertyDescriptor(Promise.prototype, name);
        let keys = Reflect.ownKeys(method);
        return d.value === method && !d.writable && !d.enumerable && !d.configurable
            && method.name === name && method.length === 1 && keys.length === 2
            && keys[0] === 'length' && keys[1] === 'name';
    }
    out(lockedMethod('catch', nativeCatch) && lockedMethod('finally', nativeFinally) ? 91 : 99);
    out(alias === pair[0] && saved === good && good() === original && alias.length === 1
        && alias.name === '' && good.length === 0 && good.name === '' ? 92 : 99);
    try { bad(); out(99); } catch (reason) { out(reason === original ? 93 : 99); }
    let receiver = { then: function (fulfilled, rejected) {
        return this === receiver && arguments.length === 2 && fulfilled === undefined
            && rejected === 6 ? marker : null;
    }};
    out(nativeCatch.call(receiver, 6, 9) === marker ? 94 : 99);
    nativePair[0](95).then(out);
";
