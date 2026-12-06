#![forbid(unsafe_code)]

pub fn added_raw(count: usize, units: usize) -> u64 {
    // Initially each pair is b,a. Every run of width two or more
    // starts each later pass with equal numbers of a and b.
    let mut comparisons = count / 2;
    let mut moved = 2 * count; // Initial copy and the width-one pass.
    let mut width = 2;
    while width < count {
        // A merge consumes the left a's, then the right a's, then
        // the left b's, exhausting the left run.
        comparisons += (count / (2 * width)) * (3 * width / 2);
        moved += count;
        width *= 2;
    }
    // Each comparison decodes both operands and charges for pairs
    // across their full shared length, regardless of the common prefix.
    (moved as u64 + comparisons as u64 * (1 + 3 * units as u64)) * 16_384
}

pub fn controls(method: &str) -> Vec<(&'static str, String, Vec<u8>)> {
    assert!(matches!(method, "sort" | "toSorted"));
    let script = |body: &str| {
        let body = body.replace("@METHOD@", method);
        format!(
            "\"use strict\";\n{{\nlet trace = '';\n{body}\nemit(new Uint8Array([...trace].map(c => c.charCodeAt(0))));\n}}"
        )
    };
    let mut cases = Vec::new();
    let mut add = |label: &'static str, body: &str, expected: &str| {
        cases.push((label, script(body), expected.as_bytes().to_vec()));
    };

    let getters_expected = if method == "sort" {
        "01LlRrxyRL"
    } else {
        "01LlRrRL"
    };
    add(
        "getters",
        r#"
const left = {
    id: 'L',
    get [Symbol.toPrimitive]() {
        trace += 'L';
        return hint => { trace += 'l' + (hint === 'string' ? '' : '!'); return 'b'; };
    }
};
const right = {
    id: 'R',
    get [Symbol.toPrimitive]() {
        trace += 'R';
        return hint => { trace += 'r' + (hint === 'string' ? '' : '!'); return 'a'; };
    }
};
const values = [left, right];
let first = left;
let second = right;
Object.defineProperties(values, {
    0: { get() { trace += '0'; return first; }, set(v) { trace += 'x'; first = v; } },
    1: { get() { trace += '1'; return second; }, set(v) { trace += 'y'; second = v; } }
});
const result = values.@METHOD@();
trace += result === values ? first.id + second.id : result[0].id + result[1].id;
"#,
        getters_expected,
    );

    add(
        "repeated",
        r#"
function key(id, ...keys) {
    let step = 0;
    return { id, toString() { trace += id; return keys[step++]; } };
}
const values = [key('A', 'b', 'a'), key('B', 'a', 'z', 'a'),
                key('C', 'a', 'a'), key('D', 'b', 'a', 'a')];
const result = values.@METHOD@();
trace += result.map(item => item.id).join('');
"#,
        "ABCDBCBDADCBAD",
    );

    add(
        "fallback",
        r#"
const left = {
    id: 'L',
    get toString() {
        trace += 't';
        return function () { trace += 'T'; return {}; };
    },
    get valueOf() {
        trace += 'v';
        return function () { trace += 'V'; return 'b'; };
    }
};
const right = {
    id: 'R',
    toString() { trace += 'R'; return 'a'; },
    valueOf() { trace += '!'; return 'c'; }
};
const result = [left, right].@METHOD@();
trace += result[0].id + result[1].id;
"#,
        "tTvVRRL",
    );

    let throwing = r#"
const stop = {};
const left = { [Symbol.toPrimitive]() { trace += 'L'; @LEFT@ return 'b'; } };
const right = { [Symbol.toPrimitive]() { trace += 'R'; @RIGHT@ return 'a'; } };
const values = [left, right];
Object.defineProperties(values, {
    0: { get() { return left; }, set() { trace += '!'; } },
    1: { get() { return right; }, set() { trace += '!'; } }
});
try {
    values.@METHOD@();
    trace += '!';
} catch (error) {
    trace += error === stop ? 'X' : '!';
}
trace += values[0] === left && values[1] === right ? 'U' : '!';
"#;
    add(
        "throw-left",
        &throwing
            .replace("@LEFT@", "throw stop;")
            .replace("@RIGHT@", ""),
        "LXU",
    );
    add(
        "throw-right",
        &throwing
            .replace("@LEFT@", "")
            .replace("@RIGHT@", "throw stop;"),
        "LRXU",
    );

    add(
        "numeric",
        r#"
const result = [2, 1].@METHOD@((left, right) => {
    trace += left === 2 && right === 1 ? 'C' : '!';
    return {
        get valueOf() {
            trace += 'g';
            return function () { trace += 'V'; return left - right; };
        },
        toString() { trace += '!'; return '0'; }
    };
});
trace += result.join('');
"#,
        "CgV12",
    );

    add(
        "throw-result",
        r#"
const stop = {};
const values = [2, 1];
Object.defineProperties(values, {
    0: { get() { return 2; }, set() { trace += '!'; } },
    1: { get() { return 1; }, set() { trace += '!'; } }
});
try {
    values.@METHOD@((left, right) => {
        trace += left === 2 && right === 1 ? 'C' : '!';
        return {
            [Symbol.toPrimitive](hint) {
                trace += hint === 'number' ? 'N' : '!';
                throw stop;
            }
        };
    });
    trace += '!';
} catch (error) {
    trace += error === stop ? 'X' : '!';
}
trace += values.join('');
"#,
        "CNX21",
    );

    add(
        "undefined",
        r#"
const object = {
    [Symbol.toPrimitive]() { trace += '!'; return 'a'; }
};
const input = [undefined, object];
const result = input.@METHOD@();
trace += result.length === 2 && result[0] === object && result[1] === undefined ? 'A' : '!';
const reversed = [object, undefined].@METHOD@(() => { trace += '!'; return 1; });
trace += reversed.length === 2 && reversed[0] === object && reversed[1] === undefined ? 'B' : '!';
"#,
        "AB",
    );
    cases
}
