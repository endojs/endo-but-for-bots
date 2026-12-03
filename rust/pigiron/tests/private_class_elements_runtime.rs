//! Native semantic witnesses for lexical private class elements.

#![cfg(feature = "conformance-cli")]

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, Store, StoreGroup},
    vm::{create_private_class_elements_compartment, evaluate, DeliveryProgress, Evaluation},
};

const PROFILE: ScriptProfile = ScriptProfile::PrivateClassElements;
const BUDGET: u64 = 1_000_000;

fn execute(group: &mut impl StoreGroup, source: &str) -> u64 {
    let (progress, result) = evaluate(group, 1, source, BUDGET).unwrap();
    let DeliveryProgress::Quiescent { fuel, .. } = progress else {
        panic!("{progress:?}");
    };
    assert!(
        matches!(result, Some(Evaluation::Completed(Value::Bool(true)))),
        "{result:?}: {source}"
    );
    fuel.consumed
}

fn run(sources: &[&str]) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_private_class_elements_compartment(&mut group, 1, &[]).unwrap();
    for source in sources {
        let artifact = compile_artifact_for_profile(source, PROFILE)
            .unwrap_or_else(|error| panic!("{error:?}: {source}"));
        install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
        execute(&mut group, source);
    }
}

#[test]
fn fields_follow_private_methods_and_interleave_with_public_fields() {
    run(&["
        let log = '';
        class C {
            public = (log += 'p', this.#method());
            #empty;
            #field = (log += 'f', this.public + 1);
            #fn = function () {};
            last = (log += 'l', this.#field);
            #method() { return 6; }
            static {
                log += this.#staticMethod();
                log += #later in this ? '!' : 'b';
            }
            static #later = (log += 's', 9);
            static #staticMethod() { return 'a'; }
            static read() { return this.#later; }
            read() { return [#empty in this, this.#empty, this.#fn.name, this.last]; }
        }
        const c = new C(), values = c.read();
        log === 'abspfl' && values[0] && values[1] === undefined
            && values[2] === '#fn' && values[3] === 7 && C.read() === 9
            && !('#field' in c);
    "]);
}

#[test]
fn distinct_evaluations_and_shadowing_use_lexical_identity() {
    run(&["
        function build(value) {
            return class {
                #x = value;
                read(other) { return #x in other ? other.#x : false; }
                nested() {
                    return class {
                        #x = 9;
                        read(other) { return #x in other ? other.#x : false; }
                    };
                }
                inherit() { return class { read(other) { return other.#x; } }; }
            };
        }
        const A = build(1), B = build(2), a = new A(), b = new B();
        const N = a.nested(), n = new N(), I = a.inherit();
        a.read(a) === 1 && a.read(b) === false && b.read(b) === 2
            && n.read(a) === false && n.read(n) === 9 && new I().read(a) === 1;
    "]);
}

#[test]
fn native_and_frozen_receivers_accept_unrelated_private_brands() {
    run(&["
        let attempts = 0;
        class Return {
            constructor(object) { return object; }
        }
        class Method extends Return {
            #m() { return this; }
            #field = (attempts++, 8);
            static has(object) { return #m in object; }
            static read(object) { return object.#m(); }
        }
        class Field extends Return {
            #field = (attempts++, 4);
            static read(object) { return object.#field; }
        }
        const frozen = Object.freeze({});
        let caught = 0;
        new Method(Map);
        new Method(frozen);
        new Field(Map);
        try { new Method(Map); } catch (error) { caught += error instanceof TypeError; }
        try { new Field(Map); } catch (error) { caught += error instanceof TypeError; }
        Method.has(Map) && Method.read(Map) === Map && Method.has(frozen)
            && Method.read(frozen) === frozen && Field.read(Map) === 4
            && caught === 2 && attempts === 4;
    "]);
}

#[test]
fn accessor_updates_use_inherited_calls_and_reentrant_field_values() {
    run(&["
        let gets = 0, sets = 0;
        class C {
            #value = 4;
            get #accessor() { gets++; return this.#value; }
            set #accessor(value) { sets++; this.#value = value; }
            get #half() { return 3; }
            set #writeOnly(value) { this.#value = value; }
            #method() {}
            update() { return [this.#accessor++, ++this.#accessor]; }
            reenter() {
                this.#value = { valueOf: () => { this.#value = 99; return 6; } };
                return this.#value++;
            }
            write(value) { this.#writeOnly = value; return this.#value; }
            reject() {
                let caught = 0;
                try { this.#half = 1; } catch (error) { caught += error instanceof TypeError; }
                try { this.#writeOnly; } catch (error) { caught += error instanceof TypeError; }
                try { this.#method = 1; } catch (error) { caught += error instanceof TypeError; }
                try { #value in 2; } catch (error) { caught += error instanceof TypeError; }
                return caught;
            }
            read() { return this.#value; }
        }
        const c = new C(), result = c.update(), old = c.reenter();
        result[0] === 4 && result[1] === 6 && gets === 2 && sets === 2
            && old === 6 && c.read() === 7 && c.write(3) === 3 && c.reject() === 4;
    "]);
}

#[test]
fn escaped_computed_key_closure_can_observe_abandoned_environment() {
    run(&[
        "
        let escaped, seen;
        function use(fn) { return fn({}); }
        try {
            (class {
                #method() { return 3; }
                [(escaped = object => #method in object,
                  seen = use(escaped),
                  (() => { throw 5; })())]() {}
            });
        } catch (error) { if (error !== 5) throw error; }
        seen === false && escaped({}) === false;
    ",
        "
        escaped(Map) === false;
    ",
    ]);
}

#[test]
fn escaped_closure_authenticates_live_and_saved_generator_builders() {
    run(&[
        "
        let escaped;
        function* build() {
            return class {
                #method() { return 3; }
                [(escaped = object => #method in object, yield escaped({}))]() {}
                check(object) { return #method in object; }
            };
        }
        const builder = build();
        const pending = builder.next();
        !pending.done && pending.value === false && escaped(Map) === false;
    ",
        "
        const completed = builder.next('public');
        const C = completed.value, c = new C();
        completed.done && escaped(c) && c.check(c);
    ",
    ]);
}

#[test]
fn saved_async_owner_preserves_the_private_lexical_environment() {
    run(&[
        "
        let escaped, resume, result, observed;
        const gate = new Promise(resolve => { resume = resolve; });
        async function build() {
            return class {
                get #accessor() { return 6; }
                [(escaped = object => #accessor in object,
                  observed = Reflect.apply(escaped, undefined, [{}]), await gate)]() {}
                set #accessor(value) {}
                read() { return this.#accessor; }
            };
        }
        build().then(Class => { result = new Class(); });
        observed === false && escaped(Map) === false;
        ",
        "resume('public'); true;",
        "escaped(result) && result.read() === 6;",
    ]);
}

#[test]
fn throwing_initializers_leave_only_the_completed_private_field_prefix() {
    run(&["
        let instance, Class, after;
        try {
            Class = class {
                static #method() { return 9; }
                static test(object) {
                    return #method in object && #first in object && !(#fail in object)
                        && !(#after in object) && object.#method() === 9;
                }
                static #first = 1;
                static #fail = (Class = this, (() => { throw 2; })());
                static #after = (after = true);
            };
        } catch (error) { if (error !== 2) throw error; }
        class C {
            #first = (instance = this, 3);
            #fail = (() => { throw 4; })();
            #after = (after = true);
            #method() { return 5; }
            static test(object) {
                return #method in object && #first in object && !(#fail in object)
                    && !(#after in object) && object.#method() === 5;
            }
        }
        try { new C(); } catch (error) { if (error !== 4) throw error; }
        Class.test(Class) && C.test(instance) && after === undefined;
    "]);
}
