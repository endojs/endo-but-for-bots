//! Native semantic witnesses for public class element execution.

#![cfg(feature = "conformance-cli")]

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, Store, StoreGroup},
    vm::{create_public_class_elements_compartment, evaluate, DeliveryProgress, Evaluation},
};

const PROFILE: ScriptProfile = ScriptProfile::PublicClassElements;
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
    create_public_class_elements_compartment(&mut group, 1, &[]).unwrap();
    for source in sources {
        let artifact = compile_artifact_for_profile(source, PROFILE)
            .unwrap_or_else(|error| panic!("{error:?}: {source}"));
        install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
        execute(&mut group, source);
    }
}

#[test]
fn construction_orders_fields_and_preserves_successful_derived_binding() {
    run(&["
        let log = '', escaped;
        class Base {
            x = (log += 'x', 1);
            constructor(a = (log += 'p', this.x)) { log += a; }
        }
        class Derived extends Base {
            y = (log += 'y', 2);
            z = (log += 'z', (() => { throw 17; })());
            never = (log += '!');
            constructor() {
                const get = () => this;
                try { (() => super(...[]))(); }
                catch (err) { if (err === 17) escaped = get; }
                try { super(); }
                catch (err) { if (err instanceof ReferenceError) log += 'r'; }
                this.after = 3;
            }
        }
        const instance = new Derived();
        class Default extends Base { y = (log += 'd', this.x + 1); }
        const automatic = new Default();
        class Replacement extends Base {
            y = (log += '!', 0);
            constructor() { return {}; }
        }
        const replacement = new Replacement();
        log === 'xp1yzxp1rxp1d' && instance.x === 1 && instance.y === 2
            && instance.after === 3 && escaped() === instance
            && automatic.y === 2 && !('y' in replacement);
    "]);
}

#[test]
fn static_elements_see_sealed_constructor_and_abrupt_exit_keeps_it() {
    run(&[
        "
        let log = '', C, instance, saved;
        const key = { toString() { log += 'k'; return 'later'; } };
        try {
            class Local {
                field = (log += 'f', this.method());
                static {
                    var local = 5;
                    function get() { return local; }
                    saved = get;
                    log += 's';
                    C = Local;
                    instance = new this();
                }
                static [key] = (log += 'l', 9);
                method() { return 7; }
                static ['prototype'] = (log += 'p', 10);
                static ['pending'] = (log += '!', 11);
            }
        } catch (err) { if (err instanceof TypeError) log += 't'; }
        log === 'ksflpt' && C.later === 9 && instance.field === 7
            && saved() === 5 && !('pending' in C);
    ",
        "const after = new C();
        log === 'ksflptf' && after.field === 7 && saved() === 5;",
    ]);
}

#[test]
fn selected_keys_and_named_evaluation_are_stable() {
    run(&["
        let conversions = 0, observed;
        const symbol = Symbol('dynamic');
        const key = { [Symbol.toPrimitive]() { conversions++; return symbol; } };
        class C {
            [key] = () => this;
            nested = class { static { observed = this.name; } };
            replaced = 'own';
            empty;
            static static = 1;
        }
        const c = new C(), other = new C();
        c[symbol].name === '[dynamic]' && c[symbol]() === c
            && other[symbol]() === other && conversions === 1
            && c.nested.name === 'nested' && observed === 'nested'
            && c.empty === undefined && C.static === 1
            && Object.getOwnPropertyDescriptor(c, symbol).enumerable;
    "]);
}

#[test]
fn instance_and_static_arrows_use_live_home_and_private_new_target() {
    run(&[
        "
        let resume;
        const gate = new Promise(r => { resume = r; });
        class Base {
            get x() { return this.v; }
            static get y() { return this.v; }
        }
        class C extends Base {
            v = 4;
            f = () => () => [super.x, new.target];
            target = () => new.target;
            static v = 7;
            static f = async () => { await gate; return super.y; };
        }
        let result;
        const c = new C();
        const get = c.f();
        C.f().then(value => { result = value; });
        Object.setPrototypeOf(C, { get y() { return this.v + 1; } });
        Object.setPrototypeOf(C.prototype, { get x() { return this.v + 2; } });
        get()[0] === 6 && get()[1] === undefined && c.target() === undefined;
        ",
        "resume(); true;",
        "result === 8 && get()[0] === 6;",
    ]);
}

#[test]
fn own_definitions_apply_to_replacement_arrays_and_indexed_objects() {
    run(&["
        let setters = 0, changes = 0;
        class Base {
            constructor(receiver) { return receiver; }
            set x(value) { setters += value; }
        }
        class C extends Base {
            x = 2;
            [0] = 7;
        }
        const ordinary = Object.create(Base.prototype);
        const array = [];
        const typed = new Uint8Array(1);
        class Incompatible extends Base {
            length = (changes++, 2);
            y = (changes += 10, 1);
        }
        try { new Incompatible(array); } catch (error) { if (error instanceof TypeError) changes++; }
        new C(ordinary) === ordinary && ordinary.x === 2 && setters === 0
            && new C(array) === array && array.length === 1 && array[0] === 7
            && new C(typed) === typed && typed[0] === 7 && typed.x === 2
            && changes === 2;
    "]);
}

#[test]
fn throwing_base_fields_override_defaults_and_effective_targets_keep_active_plans() {
    run(&["
        let trace = '';
        class Fails {
            x = (trace += 'f', (() => { throw 7; })());
            constructor(arg = (trace += '!', 1)) { trace += '!'; }
        }
        try { new Fails(); } catch (error) { if (error === 7) trace += 'e'; }
        class Base {
            x = (trace += 'b', 3);
        }
        class Derived extends Base {
            y = (trace += 'd', this.x + 1);
            constructor(unused = super()) { trace += 'c'; }
        }
        class Alternate { never = (trace += '!', 5); }
        const Bound = Derived.bind(null);
        const value = Reflect.construct(Bound, [], Alternate);
        trace === 'febdc' && value instanceof Alternate && !(value instanceof Base)
            && value.x === 3 && value.y === 4 && !('never' in value);
    "]);
}
