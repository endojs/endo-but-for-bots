//! Guest resumed by both the native and browser retained-resolver transfer tests.

pub const SETUP: &str = r#"
    var reply;
    const gate = new Promise(resolve => { reply = resolve; });
    const item = /(a)(z)?/dg;
    const alias = item;
    const savedExec = item.exec;
    const history = [];
    const start = { valueOf() { history.push(43); return 1; } };
    item.lastIndex = start;
    async function resume() {
        const value = await gate;
        if (item !== alias || item.lastIndex !== start) throw 1;
        if (savedExec !== RegExp.prototype.exec ||
            Object.getPrototypeOf(alias) !== RegExp.prototype) throw 2;
        const found = savedExec.call(alias, "ba");
        if (found[0] !== "a" || found[1] !== "a" || found[2] !== undefined ||
            found.indices[1][0] !== 1 || found.indices[1][1] !== 2 ||
            found.indices[2] !== undefined) throw 3;
        if (alias.lastIndex !== 2 || history.length !== 1) throw 4;
        out(new Uint8Array([value, found.index, item.lastIndex, history[0]]));
    }
    resume();
"#;
