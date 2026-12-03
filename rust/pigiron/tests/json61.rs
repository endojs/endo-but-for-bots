//! Guest observations for native JSON parse, reviver and stringify.
#![forbid(unsafe_code)]
#![cfg(feature = "conformance-cli")]

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, Store},
    vm::{create_json_compartment, evaluate, DeliveryProgress, Evaluation},
};

const PROFILE: ScriptProfile = ScriptProfile::Json61;

fn run(source: &str, fuel: u64) -> (DeliveryProgress, Option<Evaluation>) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_json_compartment(&mut group, 1, &[]).unwrap();
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    evaluate(&mut group, 1, source, fuel).unwrap()
}

fn succeeds(source: &str) -> u64 {
    let outcome = run(source, 4_000_000);
    match outcome {
        (DeliveryProgress::Quiescent { fuel }, Some(Evaluation::Completed(Value::Bool(true)))) => {
            fuel.consumed
        }
        other => panic!("JSON guest failed: {other:?}"),
    }
}

#[test]
fn parse_uses_json_grammar_and_creates_own_data_properties() {
    succeeds(
        r#"
        const p = JSON.parse;
        const source = '{"x":1,"__proto__":7,"0":false,"\\u0078":2,"s":"\\ud800","a":[null,true,-0,1e999,-1e-999]}';
        const value = p.call(null, source);
        let invalid = 0;
        const fail = function () { throw 4; };
        for (const text of ['[]x', '[1,]', '{"k":01}', '"\\x41"', '\uFEFF{}']) {
            try { p(text, fail); } catch (error) { if (error instanceof SyntaxError) invalid++; }
        }
        let sym = false;
        try { p(Symbol(), fail); } catch (error) { sym = error instanceof TypeError; }
        invalid === 5 && sym && Reflect.ownKeys(value).join(',') === '0,x,__proto__,s,a'
            && Object.getPrototypeOf(value) === Object.prototype && value.__proto__ === 7
            && value.x === 2 && value.s === '\ud800' && Array.isArray(value.a)
            && value.a.length === 5 && value.a[0] === null && value.a[1]
            && 1 / value.a[2] === -Infinity && value.a[3] === Infinity
            && 1 / value.a[4] === -Infinity;
    "#,
    );
}

#[test]
fn reviver_observes_live_children_and_false_writebacks() {
    succeeds(
        r#"
        let trace = '';
        let root;
        const obj = JSON.parse('{"a":1,"b":2,"c":3}', function (key, val) {
            if (arguments.length !== 2) throw 8;
            trace += key + ',';
            if (key === 'a') {
                root = this;
                Object.defineProperty(this, 'b', {get: function () { trace += 'get,'; return 41; }, configurable: true});
                Object.defineProperty(this, 'a', { value: 9, configurable: false, writable: false });
                this.later = 13;
                return 77;
            }
            if (key === 'b') return val + 1;
            if (key === 'c') return undefined;
            return val;
        });
        const arr = JSON.parse('[1,2,3]', function (key, val) {
            if (key === '0') this.length = 1;
            if (key === '1') return 18;
            return val;
        });
        obj === root && obj.a === 9 && obj.b === 42 && !('c' in obj) && obj.later === 13
            && trace === 'a,get,b,c,,' && arr.length === 2 && arr[1] === 18
            && JSON.parse('1', function () { return undefined; }) === undefined;
    "#,
    );
}

#[test]
fn stringify_hooks_escaping_and_cycles_follow_guest_order() {
    succeeds(
        r#"
        const write = JSON.stringify;
        const record = { n: -0, inf: Infinity, s: '\ud800' };
        if (write(record) !== '{"n":0,"inf":null,"s":"\\ud800"}') throw 1;
        if (write([undefined, function () {}, Symbol()]) !== '[null,null,null]') throw 2;
        let log = '';
        const second = { get toJSON() { throw 3; } };
        const third = { n: 7 };
        Object.defineProperty(third, 'toJSON', { get: function () { throw 4; } });
        const one = { toJSON: function (key) { log += 'hook' + key; return second; } };
        const out = write.call(undefined, one, function (key, val) {
            log += 'replacer' + key;
            if (key === '') { if (val !== second) throw 5; return third; }
            return val;
        });
        let cyclic = {};
        cyclic.self = cyclic;
        let threw = false;
        try { write(cyclic); } catch (error) { threw = error instanceof TypeError; }
        out === '{"n":7}' && log === 'hookreplacerreplacern' && threw
            && write([record, record]) === '[' + write(record) + ',' + write(record) + ']'
            && write({a: 1, b: 2}, ['b','b','a'], 1) === '{\n "b": 2,\n "a": 1\n}';
    "#,
    );
}

#[test]
fn nested_json_calls_share_the_delivery_budget() {
    let script = r#"
        JSON.stringify(JSON.parse('{"a":[1,2]}', function(k,v) {
            if (k === '0') return JSON.parse(JSON.stringify(v + 6));
            return v;
        })) === '{"a":[7,2]}';
    "#;
    let exact = succeeds(script);
    assert!(matches!(
        run(script, exact - 1),
        (DeliveryProgress::FuelExhausted { .. }, None)
    ));
    assert!(matches!(
        run(script, exact),
        (
            DeliveryProgress::Quiescent { .. },
            Some(Evaluation::Completed(Value::Bool(true)))
        )
    ));
}

#[test]
fn namespace_and_borrowed_calls_are_frozen_shared_intrinsics() {
    succeeds(
        r#"
        const ns = JSON;
        const desc = Object.getOwnPropertyDescriptor;
        const tag = Symbol.toStringTag;
        const keys = Reflect.ownKeys(ns);
        function testShadow(JSON) {
            return ns.parse.call(JSON, '3') === 3 && ns.stringify.call(JSON, 3) === '3';
        }
        keys.length === 3 && keys[0] === 'parse' && keys[1] === 'stringify' && keys[2] === tag
            && ns[tag] === 'JSON' && Object.getPrototypeOf(ns) === Object.prototype
            && desc(ns, 'parse').writable === false && !desc(ns, tag).enumerable
            && !Object.isExtensible(ns) && ns.parse.length === 2 && ns.stringify.length === 3
            && testShadow(null);
    "#,
    );
}

#[test]
fn depth_limit_is_shared_across_reentry_and_rolls_back() {
    let text = |depth| format!("{}0{}", "[".repeat(depth), "]".repeat(depth));
    let full = text(256);
    let over = text(257);
    succeeds(&format!(
        "JSON.stringify(JSON.parse('{full}')) === '{full}';"
    ));
    for source in [
        format!("try {{ JSON.parse('{over}'); }} catch (_) {{}}"),
        format!("JSON.parse('[0]', function(k,v) {{ if (k === '0') JSON.parse('{full}'); return v; }});"),
    ] {
        assert!(matches!(run(&source, 4_000_000), (DeliveryProgress::ResourceExhausted { resource: "json-frames", .. }, None)));
    }
}

#[test]
fn object_key_omitted_before_quotation_consumes_no_output_capacity() {
    succeeds(
        r#"
        let k = '\u0001';
        for (let i = 0; i < 14; i++) k += k;
        let calls = 0;
        const source = {};
        Object.defineProperty(source, k, {enumerable: true, get: function () { calls++; return 9; }});
        const string = JSON.stringify(source, function(key,val) {
            if (key !== '') return undefined;
            return val;
        });
        calls === 1 && string === '{}';
    "#,
    );
}

#[test]
fn decimal_rounding_and_throwing_index_conversion() {
    succeeds(
        r#"
        if (JSON.parse('1.00000000000000011102230246251565404236316680908203125') !== 1) throw 1;
        if (JSON.parse('1.00000000000000011102230246251565404236316680908203126') === 1) throw 2;
        const view = new Uint8Array(1);
        let thrown = {};
        let caught;
        try {
            JSON.parse('{"early":0,"later":0}', function (k,v) {
                if (k === 'early') this.later = view;
                if (k === '0') return {valueOf: function() { throw thrown; }};
                return v;
            });
        } catch (error) {
            caught = error;
        }
        caught === thrown && view[0] === 0;
    "#,
    );
}

#[test]
fn maximum_length_text_reaches_guest_and_deep_errors_are_catchable_only_for_syntax() {
    succeeds(
        r#"
        let blanks = ' ';
        for (let i = 0; i < 16; i++) blanks += blanks;
        const ending = blanks.slice(1);
        const num = JSON.parse('1' + ending);
        let calls = 0;
        let syntax = false;
        try {
            JSON.parse(ending + '?', () => { calls++; });
        } catch (e) { syntax = e instanceof SyntaxError; }
        num === 1 && ending.length === 65535 && syntax && calls === 0;
    "#,
    );
}
