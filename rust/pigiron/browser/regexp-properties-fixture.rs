//! Exercise profile 54 property matching after reopening a pending delivery.

pub const SETUP: &str = r#"
    let finish, captured;
    const gate = new Promise(resolve => { finish = resolve; });
    let history = '';
    function make() { return /(?=(\p{sc=Dsrt}))/dgu; }
    const item = make();
    const alias = item;
    const saved = RegExp.prototype.exec;
    const start = { valueOf() { history += 'v'; return 0; } };
    item.lastIndex = start;
    async function resume() {
        await gate;
        if (item !== alias || item.lastIndex !== start ||
            item.exec !== saved || Object.getPrototypeOf(alias) !== RegExp.prototype) throw 1;
        const text = '\uD801\uDC00';
        const result = saved.call(alias, { toString() { history += 's'; return text; } });
        if (result[0] !== '' || result[1] !== text || result.index !== 0 ||
            result.indices[0][0] !== 0 || result.indices[0][1] !== 0 ||
            result.indices[1][0] !== 0 || result.indices[1][1] !== 2 ||
            item.lastIndex !== 0 || history !== 'sv') throw 2;
        const complement = new RegExp('\\P{Ll}', 'iu');
        if (saved.call(complement, 'a')[0] !== 'a' ||
            saved.call(/[^\P{Ll}]/iu, 'a') !== null) throw 3;
        captured = result;
        out(108);
    }
    resume();
    out(item.source === '(?=(\\p{sc=Dsrt}))' && item.flags === 'dgu' &&
        item.lastIndex === start && history === '' ? 107 : 99);
"#;

pub const SETTLE: &str = "finish(42);";

pub const VERIFY: &str = r#"
    out(item === alias && item.lastIndex === 0 && item.exec === saved &&
        item.source === '(?=(\\p{sc=Dsrt}))' && item.flags === 'dgu' &&
        captured[1] === '\uD801\uDC00' && captured.indices[1][1] === 2 &&
        history === 'sv' ? 109 : 99);
"#;

pub const CONSUMER_SETUP: &str = r#"
    var reply;
    const gate = new Promise(resolve => { reply = resolve; });
    const item = /([\p{scx=Hira}])\1/dgu;
    const alias = item;
    const saved = RegExp.prototype.exec;
    let history = '';
    const start = { valueOf() { history += 'v'; return 1; } };
    item.lastIndex = start;
    async function resume() {
        const value = await gate;
        if (item !== alias || item.lastIndex !== start ||
            item.exec !== saved || Object.getPrototypeOf(alias) !== RegExp.prototype) throw 1;
        const result = saved.call(alias, { toString() { history += 's'; return 'aーー'; } });
        if (result[0] !== 'ーー' || result[1] !== 'ー' || result.index !== 1 ||
            result.indices[1][0] !== 1 || result.indices[1][1] !== 2 ||
            item.lastIndex !== 3 || history !== 'sv' ||
            item.source !== '([\\p{scx=Hira}])\\1') throw 2;
        emit(new Uint8Array([value, result.index, item.lastIndex, history.length]));
    }
    resume();
"#;
