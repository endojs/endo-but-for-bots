pub(super) const SETUP: &str = "
    let bytes = new Uint8Array([12]);
    let home = { bytes };
    let release;
    let gate = new Promise(resolve => { release = resolve; });
    function check(payload, value) {
        out(this === home && payload === home.bytes && payload[0] === 17 ? 113 : 99);
        return value;
    }
    let callback = check.bind(home, bytes).bind(null);
    let root = { callback, alias: callback, send: emit.bind(null, bytes) };
    gate.then(root.callback).then(out);
    let keys = Object.getOwnPropertyNames(root.callback);
    out(keys.length === 2 && keys[0] === 'length' && keys[1] === 'name' ? 110 : 99);
";

pub(super) const SETTLE: &str = "
    out(root.callback === root.alias ? 112 : 99);
    bytes[0] = 17;
    root.send();
    release(114);
";

pub(super) const VERIFY: &str = "
    let names = Object.getOwnPropertyNames(root.alias);
    out(root.callback === root.alias && root.alias.name === 'bound bound check'
        && root.alias.length === 1 && bytes === home.bytes && bytes[0] === 17
        && names.length === 2 && names[0] === 'length' && names[1] === 'name'
        ? 115 : 99);
";
