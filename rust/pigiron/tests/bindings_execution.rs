#![cfg(feature = "conformance-cli")]

use pigiron::{
    heap::{Heap, Value},
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{
        Change, MemoryStore, NextHead, PointKey, Publication, Space, Store, StoreErrorKind,
        StoreGroup, BINDINGS_FORMAT,
    },
    vm::{
        create_bindings_compartment, evaluate, run_delivery, DeliveryProgress, Evaluation,
        GuestError,
    },
};

const PROFILE: ScriptProfile = ScriptProfile::Bindings;
const BUDGET: u64 = 20_000;

fn install(group: &mut impl StoreGroup, source: &str) {
    let artifact = compile_artifact_for_profile(source, PROFILE)
        .unwrap_or_else(|error| panic!("compile {source}: {error:?}"));
    install_for_profile(group, 1, &artifact, PROFILE).unwrap();
}

fn run(group: &mut impl StoreGroup, source: &str) -> Evaluation {
    install(group, source);
    evaluate(group, 1, source, BUDGET).unwrap().1.unwrap()
}

fn assert_value(group: &mut impl StoreGroup, source: &str, expected: Value) {
    match run(group, source) {
        Evaluation::Completed(value) => assert_eq!(value, expected, "{source}"),
        result => panic!("{source}: {result:?}"),
    }
}

#[test]
fn declaration_instantiation_precedes_evaluation_without_partial_bindings() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_bindings_compartment(&mut group, 1, &[]).unwrap();
    assert_value(
        &mut group,
        "var effect = 0, held = 8; let lexical = 9; var held; held === globalThis.held;",
        Value::Bool(true),
    );
    assert!(matches!(
        run(&mut group, "effect = 1; var fresh; var lexical;"),
        Evaluation::Abrupt(GuestError::SyntaxError)
    ));
    assert_value(
        &mut group,
        "effect === 0 && !('fresh' in globalThis) && held === 8;",
        Value::Bool(true),
    );
    assert!(matches!(
        run(&mut group, "let held;"),
        Evaluation::Abrupt(GuestError::SyntaxError)
    ));
    assert_value(
        &mut group,
        "Object.preventExtensions(globalThis); held;",
        Value::Number(8.0),
    );
    assert!(matches!(
        run(&mut group, "let untouched; var missing;"),
        Evaluation::Abrupt(GuestError::TypeError)
    ));
    assert_value(
        &mut group,
        "let untouched = 9; untouched;",
        Value::Number(9.0),
    );
}

#[test]
fn hoisted_body_functions_close_over_live_cells_and_named_expressions_keep_self() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_bindings_compartment(&mut group, 1, &[]).unwrap();
    assert_value(
        &mut group,
        "function f(a) {
            if (false) { var skip = 1; }
            var a;
            function select() { return 0; }
            function select() { return x; }
            let before;
            try { select(); } catch (e) { before = e instanceof ReferenceError; }
            let x = 8;
            return before && skip === undefined && a === 7 && select() === 8;
            var skip = 9;
        }
        var original = function self(n) { return n ? self(n - 1) : self; };
        var alias = original;
        original = undefined;
        var a = [], b = [];
        for (var i = 0; i < 2; i++) a[i] = function () { return i; };
        for (let j = 0; j < 2; j++) b[j] = function () { return j; };
        alias(2) === alias && typeof self === 'undefined' && f(7)
            && a[0]() === 2 && a[1]() === 2 && b[0]() === 0 && b[1]() === 1;",
        Value::Bool(true),
    );
}

#[test]
fn an_instance_retains_its_constructor_prototype_across_reopen() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_bindings_compartment(&mut group, 1, &[]).unwrap();
    assert_value(
        &mut group,
        "function F(x) { this.x = x; return 0; }
         var proto = F.prototype, first = new F(3);
         proto.inherited = 4;
         var d = Object.getOwnPropertyDescriptor(F, 'prototype');
         var c = Object.getOwnPropertyDescriptor(proto, 'constructor');
         first instanceof F && d.value === proto && d.writable && !d.enumerable && !d.configurable
            && c.value === F && c.writable && !c.enumerable && c.configurable;",
        Value::Bool(true),
    );
    let result = group.commit(
        NextHead {
            revision: "initial".into(),
            format_version: BINDINGS_FORMAT.into(),
            consumer: Vec::new(),
        },
        &[],
    );
    assert!(matches!(result, Publication::Committed(_)), "{result:?}");
    let mut group = store.begin(Some("initial")).unwrap();
    assert_value(
        &mut group,
        "F.prototype = {};
         var second = new F(5);
         first.x === 3 && first.inherited === 4 && first.constructor === F
           && Object.getPrototypeOf(first) === proto && !(first instanceof F)
           && second.x === 5 && second instanceof F;",
        Value::Bool(true),
    );
}

#[test]
fn update_retains_the_original_receiver_and_converted_key() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_bindings_compartment(&mut group, 1, &[]).unwrap();
    assert_value(
        &mut group,
        "var log = '', assigned, thrown;
         var token = {}, base = {}, obj = Object.create(base);
         var key = { toString: function () { log += '2'; return 'data'; } };
         function keyExpr() { log += '1'; return key; }
         Object.defineProperty(base, 'data', {
             get: function () {
                 log += this === obj ? '3' : 'x';
                 return { valueOf: function () { log += '4'; return -0; } };
             },
             set: function (v) {
                 log += this === obj ? '5' : 'x';
                 assigned = v;
                 if (thrown) throw token;
             }
         });
         var old = obj[keyExpr()]++, firstTrace = log;
         thrown = true;
         log = '';
         var caught;
         try { obj[keyExpr()]++; } catch (e) { caught = e; }
         firstTrace === '12345' && log === '12345' && caught === token
             && assigned === 1 && 1 / old === -Infinity;",
        Value::Bool(true),
    );
}

#[test]
fn relational_operations_distinguish_presence_and_symbol_keys() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_bindings_compartment(&mut group, 1, &[]).unwrap();
    assert_value(
        &mut group,
        "var base = {}, obj = Object.create(base), log = 0, rejected;
         Object.defineProperty(base, 'trap', { get: function () { throw 1; } });
         var key = { toString: function () { log++; return 'trap'; } };
         var has = key in obj;
         try { key in 0; } catch (error) { rejected = error instanceof TypeError; }
         var check = {};
         check['Symbol.hasInstance'] = function () { throw 2; };
         check[Symbol.hasInstance] = function (value) {
             return this === check && value === obj ? {} : 0;
         };
         has && rejected && log === 1 && obj instanceof check && !(0 instanceof check)
             && !(0 in Array(1)) && 0 in [undefined];",
        Value::Bool(true),
    );
}

#[test]
fn constructors_use_fallback_preserve_object_returns_and_reject_async_after_arguments() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_bindings_compartment(&mut group, 1, &[]).unwrap();
    assert_value(
        &mut group,
        "var token = function () {}, effects = 0, rejected;
         function F(mode) {
             if (mode === 1) return token;
             this.mode = mode;
             return 42;
         }
         async function Async() {}
         F.prototype = 5;
         var instance = new F(2);
         try { new Async(effects++); } catch (e) { rejected = e instanceof TypeError; }
         var badProto;
         try { instance instanceof F; } catch (e) { badProto = e instanceof TypeError; }
         new F(1) === token && instance.mode === 2 && !('prototype' in Async)
             && Object.getPrototypeOf(instance) === Object.prototype
             && effects === 1 && rejected && badProto && !(1 instanceof F);",
        Value::Bool(true),
    );
}

#[test]
fn finally_preserves_the_typed_boundary_and_caught_throw_identity() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_bindings_compartment(&mut group, 1, &[]).unwrap();
    assert!(matches!(
        run(&mut group, "try { null.x; } finally {}"),
        Evaluation::Abrupt(GuestError::TypeError)
    ));
    assert_value(
        &mut group,
        "var caught;
         try {
             try { null.x; }
             catch (error) { caught = error; throw error; }
             finally {}
         } catch (error) { error === caught && error instanceof TypeError; }",
        Value::Bool(true),
    );
    assert!(matches!(
        run(
            &mut group,
            "var same;
             async function f() {
                 var retained = 8;
                 try { null.x; } finally { retained++; await 0; same = retained; }
             }
             f().then(undefined, function (error) {
                 same = same === 9 && error instanceof TypeError;
             });",
        ),
        Evaluation::Completed(_)
    ));
    assert_value(&mut group, "same;", Value::Bool(true));
}

#[test]
fn hardening_follows_receiver_prototypes_and_keeps_indexed_holes() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_bindings_compartment(&mut group, 1, &[]).unwrap();
    assert_value(
        &mut group,
        "function F() {}
         F.prototype.values = Array(2);
         F.prototype.values[1] = {};
         var instance = new F(), prototype = F.prototype, rejected;
         var frozen = harden(instance);
         try { prototype.values[2] = 8; } catch (e) { rejected = e instanceof TypeError; }
         frozen === instance && rejected && Object.isFrozen(prototype)
             && Object.isFrozen(F) && Object.isFrozen(prototype.values)
             && Object.isFrozen(prototype.values[1]) && !(0 in prototype.values);",
        Value::Bool(true),
    );
}

#[test]
fn harden_cycle_retries_at_the_exact_budget_after_reopen() {
    const SOURCE: &str = "harden(root);";
    // Seven instructions, one native dispatch, two nodes, two descriptors,
    // two data edges, and two prototype slots.
    const EXACT: u64 = 18;
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_bindings_compartment(&mut group, 1, &[]).unwrap();
    let root = match run(
        &mut group,
        "var root = {}, child = {}; root.self = root; root.child = child; root;",
    ) {
        Evaluation::Completed(root @ Value::Object(_)) => root,
        result => panic!("{result:?}"),
    };
    install(&mut group, SOURCE);
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "unhardened".into(),
                format_version: BINDINGS_FORMAT.into(),
                consumer: Vec::new(),
            },
            &[],
        ),
        Publication::Committed(_)
    ));
    {
        let mut group = store.begin(Some("unhardened")).unwrap();
        for budget in [EXACT - 3, EXACT - 3, EXACT - 1] {
            assert!(matches!(
                run_delivery(&mut group, 1, SOURCE, budget).unwrap(),
                DeliveryProgress::FuelExhausted { fuel } if fuel.consumed == budget
            ));
        }
        assert_value(
            &mut group,
            "!Object.isFrozen(root) && !Object.isFrozen(child);",
            Value::Bool(true),
        );
    }
    let mut group = store.begin(Some("unhardened")).unwrap();
    for _ in 0..2 {
        let (progress, result) = evaluate(&mut group, 1, SOURCE, EXACT).unwrap();
        assert!(matches!(
            progress,
            DeliveryProgress::Quiescent { fuel } if fuel.consumed == EXACT
        ));
        assert!(matches!(result, Some(Evaluation::Completed(value)) if value == root));
    }
    assert_value(
        &mut group,
        "Object.isFrozen(root) && Object.isFrozen(child) && root.self === root;",
        Value::Bool(true),
    );
}

#[test]
fn harden_charges_both_aliased_accessor_edges_and_the_null_prototype_slot() {
    const SOURCE: &str = "harden(root);";
    // Seven instructions, one native dispatch, one node, one descriptor,
    // two accessor edges, and one prototype slot. The callable is terminal.
    const EXACT: u64 = 14;
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_bindings_compartment(&mut group, 1, &[]).unwrap();
    assert_value(
        &mut group,
        "var root = Object.create(null), accessor = Object.prototype.valueOf;
         Object.defineProperty(root, Symbol.iterator, {get: accessor, set: accessor});
         !Object.isFrozen(root);",
        Value::Bool(true),
    );
    install(&mut group, SOURCE);
    let before_slot = EXACT - 3;
    assert!(matches!(
        run_delivery(&mut group, 1, SOURCE, before_slot).unwrap(),
        DeliveryProgress::FuelExhausted { fuel } if fuel.consumed == before_slot
    ));
    assert!(matches!(
        run_delivery(&mut group, 1, SOURCE, EXACT).unwrap(),
        DeliveryProgress::Quiescent { fuel } if fuel.consumed == EXACT
    ));
    assert_value(
        &mut group,
        "var descriptor = Object.getOwnPropertyDescriptor(root, Symbol.iterator);
         Object.isFrozen(root) && descriptor.get === accessor && descriptor.set === accessor;",
        Value::Bool(true),
    );
}

#[test]
fn harden_prices_frozen_roots_and_custom_prototypes_and_skips_native_contents() {
    const SOURCE: &str = "harden(root);";
    // Four nodes (root, prototype, Map, and view), six ordinary/prototype
    // edges, and four descriptors. Map entries and virtual view indices are excluded.
    const EXACT: u64 = 26;
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_bindings_compartment(&mut group, 1, &[]).unwrap();
    assert_value(
        &mut group,
        "var proto = {}, root = Object.create(proto), entry = {};
         var map = new Map([[1, entry]]), view = new Uint8Array(8);
         root.map = map; root.view = view; root.primitive = 7;
         proto[Symbol.iterator] = true;
         Object.freeze(root);
         !Object.isFrozen(map) && !Object.isFrozen(proto);",
        Value::Bool(true),
    );
    install(&mut group, SOURCE);
    assert!(matches!(
        run_delivery(&mut group, 1, SOURCE, EXACT).unwrap(),
        DeliveryProgress::Quiescent { fuel } if fuel.consumed == EXACT
    ));
    assert_value(
        &mut group,
        "view[0] = 5;
         Object.isFrozen(map) && Object.isFrozen(proto) && !Object.isFrozen(entry)
             && !Object.isExtensible(view) && !Object.isFrozen(view) && view[0] === 5;",
        Value::Bool(true),
    );
}

#[test]
fn harden_visits_own_indices_first_and_queues_their_descendants() {
    const SOURCE: &str = "harden(root);";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_bindings_compartment(&mut group, 1, &[]).unwrap();
    run(
        &mut group,
        "var root = Object.create({a: 1, b: 2});
         root.name = {a: 1, b: 2};
         root[1] = Object.create({});
         root[Symbol.iterator] = {a: 1, b: 2};",
    );
    install(&mut group, SOURCE);
    // Dispatch through the root's prototype slot costs 15 credits. Processing
    // the index's target costs three more. The next node debit needs two credits.
    assert!(matches!(
        run_delivery(&mut group, 1, SOURCE, 19).unwrap(),
        DeliveryProgress::FuelExhausted { fuel } if fuel.consumed == 18
    ));
    // The string-keyed target is next. Its node and two descriptors cost four
    // credits. A depth-first walk would spend three on the index's prototype.
    assert!(matches!(
        run_delivery(&mut group, 1, SOURCE, 22).unwrap(),
        DeliveryProgress::FuelExhausted { fuel } if fuel.consumed == 22
    ));
}

#[test]
fn harden_enqueues_the_getter_before_the_setter_and_prototype() {
    const SOURCE: &str = "harden(root);";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_bindings_compartment(&mut group, 1, &[]).unwrap();
    run(
        &mut group,
        "var root = Object.create({a: 1, b: 2, c: 3, d: 4});
         var getter = async function () {}, setter = async function () {};
         setter.a = 1; setter.b = 2;
         Object.defineProperty(root, 'accessor', {get: getter, set: setter});",
    );
    install(&mut group, SOURCE);
    // Twelve credits through the root's prototype slot, then five for the
    // getter node, name and length descriptors, and prototype slot.
    // If the setter or the prototype were first, its descriptors would use all 18.
    assert!(matches!(
        run_delivery(&mut group, 1, SOURCE, 18).unwrap(),
        DeliveryProgress::FuelExhausted { fuel } if fuel.consumed == 17
    ));
}

#[test]
fn reflection_reports_stable_key_order_and_canonical_has_instance_identity() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_bindings_compartment(&mut group, 1, &[]).unwrap();
    assert_value(
        &mut group,
        "var obj = {a: 1, b: 2, c: 3, d: 4};
         delete obj.b;
         obj[9] = 0;
         obj[1] = 0;
         obj[Symbol.hasInstance] = 0;
         obj.b = 2;
         var keys = Reflect.ownKeys(obj);
         var data = Object.keys(obj);
         function F() {}
         var fun = Object.getPrototypeOf(F);
         var op = Object.getOwnPropertyDescriptor(fun, Symbol.hasInstance);
         keys.length === 7 && keys[0] === '1' && keys[1] === '9'
             && keys[2] === 'a' && keys[3] === 'c' && keys[4] === 'd'
             && keys[5] === 'b' && keys[6] === Symbol.hasInstance
             && data.length === 6 && data[3] === 'c'
             && op.value === fun[Symbol.hasInstance] && op.value.call(F, new F())
             && !op.writable && !(new Map() instanceof F) && new Map() instanceof Map;",
        Value::Bool(true),
    );
}

#[test]
fn fuel_exhaustion_during_preflight_keeps_the_previous_global_environment() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_bindings_compartment(&mut group, 1, &[]).unwrap();
    assert_value(
        &mut group,
        "var observed = 0; observed;",
        Value::Number(0.0),
    );
    let source = "var staged; observed++; observed;";
    install(&mut group, source);
    assert!(matches!(
        run_delivery(&mut group, 1, source, 2).unwrap(),
        DeliveryProgress::FuelExhausted { fuel } if fuel.consumed == 2
    ));
    assert_value(
        &mut group,
        "!('staged' in globalThis) && observed === 0;",
        Value::Bool(true),
    );
    assert_value(&mut group, source, Value::Number(1.0));
}

#[test]
fn a_malformed_stored_prototype_edge_fails_before_inherited_access() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_bindings_compartment(&mut group, 1, &[]).unwrap();
    let Evaluation::Completed(Value::Object(instance)) = run(
        &mut group,
        "function F() {} var instance = new F(); instance;",
    ) else {
        panic!("construction should produce a receiver");
    };
    let source = "'missing' in instance;";
    install(&mut group, source);
    group
        .stage_group(&[Change::Put(
            PointKey {
                space: Space::Heap,
                key: [vec![7], instance.to_bytes().to_vec()].concat(),
            },
            vec![1, 1],
        )])
        .unwrap();
    let error = evaluate(&mut group, 1, source, BUDGET).unwrap_err();
    assert_eq!(error.kind, StoreErrorKind::Corrupt);
}

#[test]
fn uint8_index_definitions_use_the_shared_bytes_and_never_create_shadow_keys() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_bindings_compartment(&mut group, 1, &[]).unwrap();
    assert_value(
        &mut group,
        "var a = new Uint8Array(3), b = a.subarray(1, 3);
         var coercions = 0, rejected = 0;
         var value = {valueOf: function () { coercions++; return 259.9; }};
         Object.preventExtensions(b);
         Object.defineProperty(b, '0', {value: value});
         Object.defineProperty(b, '0', {});
         Object.defineProperty(b, '0', {writable: true, enumerable: true, configurable: true});
         try { Object.defineProperty(b, '0', {value: value, writable: false}); }
         catch (e) { if (e instanceof TypeError) rejected++; }
         try { Object.defineProperty(b, '0', {value: value, enumerable: false}); }
         catch (e) { if (e instanceof TypeError) rejected++; }
         try { Object.defineProperty(b, '0', {value: value, configurable: false}); }
         catch (e) { if (e instanceof TypeError) rejected++; }
         try { Object.defineProperty(b, '0', {get: undefined}); }
         catch (e) { if (e instanceof TypeError) rejected++; }
         var invalid = ['-0', '-1', '1.5', '2', 'NaN', 'Infinity', '4294967296', '1e+21'];
         var i = 0;
         while (i < invalid.length) {
           try { Object.defineProperty(b, invalid[i], {value: value}); }
           catch (e) { if (e instanceof TypeError) rejected++; }
           i++;
         }
         Object.defineProperty(a, '01', {value: 90, enumerable: true});
         var keys = Reflect.ownKeys(a), bKeys = Object.keys(b);
         var d = Object.getOwnPropertyDescriptor(b, '0');
         rejected === 12 && coercions === 1 && !('NaN' in b)
           && a[1] === 3 && b[0] === 3 && d.value === 3 && d.writable
           && d.enumerable && d.configurable && a['01'] === 90
           && keys.length === 4 && keys[0] === '0' && keys[1] === '1'
           && keys[2] === '2' && keys[3] === '01' && bKeys.length === 2;",
        Value::Bool(true),
    );
    let Evaluation::Completed(Value::Object(view)) = run(&mut group, "a;") else {
        panic!("missing byte view");
    };
    // Recreate ordinary records that the original profile-5 definition wrote.
    let mut heap = Heap::for_initialization(&mut group);
    for key in ["1", "NaN"] {
        heap.set_property(view, &key.encode_utf16().collect::<Vec<_>>(), &Value::Null)
            .unwrap();
    }
    let committed = group.commit(
        NextHead {
            revision: "bytes".into(),
            format_version: BINDINGS_FORMAT.into(),
            consumer: Vec::new(),
        },
        &[],
    );
    assert!(
        matches!(committed, Publication::Committed(_)),
        "{committed:?}"
    );
    let mut group = store.begin(Some("bytes")).unwrap();
    assert_value(
        &mut group,
        "Object.defineProperty(a, '2', {value: -1});
         a[1] === 3 && b[0] === 3 && b[1] === 255 && a.NaN === undefined
           && Reflect.ownKeys(b).length === 2 && Reflect.ownKeys(a).length === 4;",
        Value::Bool(true),
    );
}

#[test]
fn array_length_coerces_twice_and_keeps_partial_deletions_on_guest_failure() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_bindings_compartment(&mut group, 1, &[]).unwrap();
    assert_value(
        &mut group,
        "var a = [0, , 2, , 4, , 6], calls = 0, caught = 0;
         var length = {valueOf: function () { calls++; return '1'; }};
         Object.defineProperty(a, '2', {configurable: false});
         Object.defineProperty(a, '4', {get: function () { throw 'getter ran'; }});
         try { Object.defineProperty(a, 'length', {value: length, writable: false}); }
         catch (e) { if (e instanceof TypeError) caught++; }
         var d = Object.getOwnPropertyDescriptor(a, 'length');
         try { a.length = length; } catch (e) { if (e instanceof TypeError) caught++; }
         try { Object.defineProperty(a, 'length', {value: 1.5, configurable: true}); }
         catch (e) { if (e instanceof RangeError) caught++; }
         Object.defineProperty(a, 'length', {value: '3'});
         var b = [1, , 3], c = 0;
         try { b.length = {valueOf: function () { return ++c; }}; }
         catch (e) { if (e instanceof RangeError) caught++; }
         var inconsistent = b.length === 3 && b[2] === 3 && c === 2;
         b.length = {valueOf: function () { c++; return 1; }};
         b.length = 3;
         var survivor = a.length === 3 && '2' in a && !('4' in a) && !('6' in a);
         survivor && d.value === 3 && !d.writable && calls === 2 && caught === 4
           && inconsistent && c === 4 && !(2 in b) && !(1 in b) && b[0] === 1;",
        Value::Bool(true),
    );
}

#[test]
fn sparse_array_truncation_has_an_exact_replay_budget_and_rolls_back() {
    const SHRINK: &str = "a.length = 1;";
    const BEFORE: &str =
        "a.length === 4294967295 && a[4294967294] === 7 && a[9] === 6 && a[2] === 3;";
    const AFTER: &str =
        "a.length === 1 && !(4294967294 in a) && !(9 in a) && !(2 in a) && a[0] === 1;";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_bindings_compartment(&mut group, 1, &[]).unwrap();
    assert_value(
        &mut group,
        "var a = [1, , 3]; a[9] = 6; a[4294967294] = 7; a.length;",
        Value::Number(4_294_967_295.0),
    );
    install(&mut group, SHRINK);
    let committed = group.commit(
        NextHead {
            revision: "sparse".into(),
            format_version: BINDINGS_FORMAT.into(),
            consumer: Vec::new(),
        },
        &[],
    );
    assert!(
        matches!(committed, Publication::Committed(_)),
        "{committed:?}"
    );
    let mut control = store.begin(Some("sparse")).unwrap();
    let (progress, value) = evaluate(&mut control, 1, SHRINK, 100).unwrap();
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("{progress:?}");
    };
    assert!(matches!(
        value,
        Some(Evaluation::Completed(Value::Number(1.0)))
    ));
    assert_eq!(fuel.consumed, 17);
    assert_value(&mut control, AFTER, Value::Bool(true));
    drop(control);

    let mut retry = store.begin(Some("sparse")).unwrap();
    let (progress, value) = evaluate(&mut retry, 1, SHRINK, fuel.consumed - 1).unwrap();
    assert!(matches!(progress, DeliveryProgress::FuelExhausted { .. }));
    assert!(value.is_none());
    assert_value(&mut retry, BEFORE, Value::Bool(true));
    let (progress, value) = evaluate(&mut retry, 1, SHRINK, fuel.consumed).unwrap();
    assert!(matches!(
        progress,
        DeliveryProgress::Quiescent { fuel: exact }
            if exact.consumed == fuel.consumed && exact.remaining == 0
    ));
    assert!(matches!(
        value,
        Some(Evaluation::Completed(Value::Number(1.0)))
    ));
    assert_value(&mut retry, AFTER, Value::Bool(true));
    let committed = retry.commit(
        NextHead {
            revision: "shrunk".into(),
            format_version: BINDINGS_FORMAT.into(),
            consumer: Vec::new(),
        },
        &[],
    );
    assert!(
        matches!(committed, Publication::Committed(_)),
        "{committed:?}"
    );
    let mut reopened = store.begin(Some("shrunk")).unwrap();
    assert_value(&mut reopened, AFTER, Value::Bool(true));
}
