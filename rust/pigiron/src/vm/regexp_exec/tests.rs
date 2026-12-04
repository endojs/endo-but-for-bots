use super::*;
use crate::{
    compiler::ScriptProfile,
    heap::Heap,
    program_wire::{compile_artifact_for_profile, install_for_profile},
    store::{MemoryStore, Store},
    vm::{
        compartment_global, create_regexp_compartment, create_regexp_lookahead_compartment,
        evaluate_delivery, promises::ActiveScript, DeliveryProgress, Frame, FuelAccounting,
    },
};

type MemoryGroup<'a> = <MemoryStore as Store>::Group<'a>;

const PROFILE: ScriptProfile = ScriptProfile::RegExp43;

fn exec_vm<'a, 's>(
    group: &'a mut MemoryGroup<'s>,
    global: ObjectId,
    budget: u64,
    profile: ScriptProfile,
) -> Vm<'a, MemoryGroup<'s>> {
    Vm {
        heap: Heap::new(group),
        frame: Frame::new(1, global, Value::Undefined, None, Vec::new()),
        call_depth: 0,
        private_live_owners: Default::default(),
        active_array_iterators: Vec::new(),
        executing_generators: Vec::new(),
        aggregate_error_list: Default::default(),
        reflect_list: Default::default(),
        descriptor_keys: Default::default(),
        json_usage: Default::default(),
        code_cache: Default::default(),
        meter_artifact_loads: false,
        fuel: FuelAccounting {
            schedule: profile.schedule(),
            initial: budget,
            consumed: 0,
            remaining: budget,
        },
        profile,
        script_association: ActiveScript::Bound(None),
        output_records: 0,
        output_bytes: 0,
    }
}

fn create(
    group: &mut MemoryGroup<'_>,
    source: &str,
    flags: &[u8],
    profile: ScriptProfile,
) -> (ObjectId, ObjectId) {
    provision(group, profile);
    let global = compartment_global(group, 1).unwrap().unwrap();
    group.begin_delivery().unwrap();
    let mut heap = Heap::new(group);
    let reservation = heap.reserve_regexp(Value::Null).unwrap();
    let id = heap
        .install_regexp(reservation, &key_units(source), flags)
        .unwrap();
    heap.set_property(id, LAST_INDEX, &Value::Number(0.0))
        .unwrap();
    group.finish_delivery().unwrap();
    (id, global)
}

#[test]
fn exec_exact_fuel_and_rollback_at_every_short_boundary() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    let (id, global) = create(&mut group, "a", b"ig", PROFILE);
    let input = [Value::from("A")];
    let receiver = Value::Object(id);
    // Registry's 23 RegExp-specific credits, plus input conversion and the
    // ordinary lastIndex Get and Set. This test calls the native body directly.
    for budget in 0..=26 {
        group.begin_delivery().unwrap();
        let mut vm = exec_vm(&mut group, global, budget, PROFILE);
        let result = vm.regexp_exec(&receiver, &input);
        assert_eq!(vm.fuel.consumed, budget, "budget {budget}");
        if budget == 26 {
            let Ok(Value::Object(result)) = result else {
                panic!("{result:?}")
            };
            assert_eq!(
                vm.heap.get_property(result, &key_units("0")).unwrap(),
                Value::from("A")
            );
            assert_eq!(
                vm.heap.get_property(id, LAST_INDEX).unwrap(),
                Value::Number(1.0)
            );
            group.discard_delivery().unwrap();
            continue;
        }
        assert!(matches!(result, Err(Stop::Fuel)), "{budget}: {result:?}");
        group.discard_delivery().unwrap();
        assert_eq!(
            Heap::new(&mut group).get_property(id, LAST_INDEX).unwrap(),
            Value::Number(0.0)
        );
    }
}

#[test]
fn matcher_scratch_limit_and_one_short_fuel_map_to_distinct_stops() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    let (id, global) = create(&mut group, "a*", b"y", PROFILE);
    let (_, compile_work) = compile_pattern(PROFILE, &key_units("a*"), &key_units("y"), 65_536);
    let input = [Value::String(vec![u16::from(b'a'); 4096])];
    // 64 for ToString, 1 for Get, 2 for the companions, 4096 matcher
    // Decode events, and 28676 matcher events through the failing Fork.
    let exact = 64 + 1 + 2 + compile_work + 4096 + 28_676;
    for budget in [exact - 1, exact] {
        group.begin_delivery().unwrap();
        let mut vm = exec_vm(&mut group, global, budget, PROFILE);
        let result = vm.regexp_exec(&Value::Object(id), &input);
        if budget < exact {
            assert!(matches!(result, Err(Stop::Fuel)), "{result:?}");
        } else {
            assert!(
                matches!(result, Err(Stop::Resource("regexp-scratch"))),
                "{result:?}"
            );
        }
        assert_eq!(vm.fuel.consumed, budget);
        group.discard_delivery().unwrap();
    }
}

fn provision(group: &mut MemoryGroup<'_>, profile: ScriptProfile) {
    match profile {
        ScriptProfile::RegExp43 => create_regexp_compartment(group, 1, &[]).unwrap(),
        ScriptProfile::RegExpLookahead44 => {
            create_regexp_lookahead_compartment(group, 1, &[]).unwrap()
        }
        _ => unreachable!(),
    }
}

fn expect(source: &str) {
    expect_for_profile(source, PROFILE);
}

fn expect_for_profile(source: &str, profile: ScriptProfile) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group, profile);
    let bytes = compile_artifact_for_profile(source, profile).unwrap();
    install_for_profile(&mut group, 1, &bytes, profile).unwrap();
    let (progress, result) = evaluate_delivery(&mut group, 1, source, 100_000).unwrap();
    assert!(
        matches!(progress, DeliveryProgress::Quiescent { .. }),
        "{progress:?}"
    );
    match result {
        Some(Ok(value)) => assert_eq!(value, Value::Bool(true), "{source}"),
        Some(Err(crate::vm::GuestAbrupt::Error(error))) => panic!("{error:?}: {source}"),
        Some(Err(crate::vm::GuestAbrupt::Throw(value))) => panic!("{value:?}: {source}"),
        None => panic!("missing guest completion: {source}"),
    }
}

#[test]
fn test_observes_input_coercion_exec_get_and_callable_result_shape() {
    expect(
        r#"
        let trace = '';
        const text = { toString() { trace += 't'; return 'a'; } };
        const receiver = { get exec() {
            trace += 'e';
            return function (input) {
                trace += input;
                return this === receiver ? {} : null;
            };
        }};
        const test = RegExp.prototype.test;
        const result = test.call(receiver, text);
        let errors = 0;
        try { test.call({ exec() { return 1; } }, 'a'); } catch (e) { errors++; }
        try { RegExp.prototype.exec.call({}, text); } catch (e) { errors++; }
        try { test.call(null, text); } catch (e) { errors++; }
        const fallback = new RegExp('a');
        Object.defineProperty(fallback, 'exec', { value: 1 });
        result && errors === 3 && trace === 'tea' &&
            test.call(fallback, 'a') && !test.call({ exec() { return null; } }, 'a');
    "#,
    );
}

#[test]
fn exec_uses_strict_last_index_and_keeps_matching_after_failed_interior_probe() {
    expect(
        r#"
        let trace = '';
        const plain = new RegExp('a');
        plain.lastIndex = { valueOf() { trace += 'n'; return Infinity; } };
        Object.freeze(plain);
        const matches = plain.exec({ toString() { trace += 's'; return 'a'; } });
        const global = new RegExp('x', 'gu');
        global.lastIndex = 2;
        const later = global.exec('a😀x');
        const atEnd = global.lastIndex;
        global.lastIndex = 1e30;
        const tooFar = global.exec('a😀x') === null && 1 / global.lastIndex === Infinity;
        const sticky = new RegExp('x', 'gy');
        const stuck = sticky.exec('ax') === null && 1 / sticky.lastIndex === Infinity;
        const frozen = new RegExp('a*', 'g');
        Object.freeze(frozen);
        let rejected = false;
        try { frozen.exec(''); } catch (e) { rejected = true; }
        const repeats = new RegExp('a*', 'g');
        matches.index === 0 && trace === 'sn' && later.index === 3 && atEnd === 4 &&
            tooFar && stuck && rejected && repeats.test('') && repeats.lastIndex === 0;
    "#,
    );
}

#[test]
fn result_arrays_use_utf16_captures_explicit_undefined_and_fresh_pairs() {
    expect(
        r#"
        const r = new RegExp('(😀)(r)?(x*)', 'duy');
        r.lastIndex = 1;
        const m = r.exec('a😀');
        const index = Object.getOwnPropertyDescriptor(m, 'index');
        const hole = Object.getOwnPropertyDescriptor(m, '2');
        const indexHole = Object.getOwnPropertyDescriptor(m.indices, '2');
        const fold = new RegExp('k', 'iu').test('K');
        m.length === 4 && m.index === 1 && m.input === 'a😀' &&
            m[0] === '😀' && m[1] === '😀' && m[2] === undefined && m[3] === '' &&
            r.lastIndex === 3 && m.groups === undefined &&
            m.indices.length === 4 && m.indices[0][0] === 1 && m.indices[0][1] === 3 &&
            m.indices[0] !== m.indices[1] &&
            m.indices[3][0] === 3 && m.indices[3][1] === 3 && m.indices.groups === undefined &&
            index.writable && index.enumerable && index.configurable &&
            hole.enumerable && indexHole.enumerable && fold;
    "#,
    );
}

#[test]
fn lookahead_exec_pays_every_prefix_and_completes_at_exact_fuel() {
    let profile = ScriptProfile::RegExpLookahead44;
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    let (id, global) = create(&mut group, r"(?=(a))\1", b"dgu", profile);
    let input = [Value::from("a")];
    let receiver = Value::Object(id);
    // 84 RegExp credits plus ordinary input conversion and lastIndex Get.
    for budget in 0..=88 {
        group.begin_delivery().unwrap();
        let mut vm = exec_vm(&mut group, global, budget, profile);
        let result = vm.regexp_exec(&receiver, &input);
        assert_eq!(vm.fuel.consumed, budget.min(86), "budget {budget}");
        if budget >= 86 {
            let Ok(Value::Object(result)) = result else {
                panic!("{budget}: {result:?}")
            };
            assert_eq!(
                vm.heap.get_property(result, &key_units("0")).unwrap(),
                Value::from("a")
            );
            assert_eq!(
                vm.heap.get_property(result, &key_units("1")).unwrap(),
                Value::from("a")
            );
            assert_eq!(
                vm.heap.get_property(id, LAST_INDEX).unwrap(),
                Value::Number(1.0)
            );
        } else {
            assert!(matches!(result, Err(Stop::Fuel)), "{budget}: {result:?}");
        }
        group.discard_delivery().unwrap();
        assert_eq!(
            Heap::new(&mut group).get_property(id, LAST_INDEX).unwrap(),
            Value::Number(0.0)
        );
    }
}

#[test]
fn lookahead_results_project_each_capture_and_preserve_unicode_units() {
    expect_for_profile(
        r#"
        const a = /(?=(a))\1/dgu;
        const b = new RegExp('(?=(a))\\1', 'dgu');
        const x = a.exec('a');
        const y = b.exec('a');
        const r = /(?=(.))/dgu;
        const m = r.exec('😀');
        const n = /(?!(a)b)\1a/d.exec('a');
        const f = /\1(a)/d.exec('a');
        const u = /(?=(s))s\1/diu.exec('ſs');
        const interior = /(?!.)/uy;
        interior.lastIndex = 1;
        a !== b && Object.getPrototypeOf(a) === Object.getPrototypeOf(b) &&
            x !== y && x[0] === 'a' && x[1] === 'a' && y[0] === 'a' && y[1] === 'a' &&
            a.lastIndex === 1 && b.lastIndex === 1 && x.indices[0] !== x.indices[1] &&
            m.length === 2 && m[0] === '' && m[1] === '😀' && m.index === 0 &&
            m.indices[0][0] === 0 && m.indices[0][1] === 0 &&
            m.indices[1][0] === 0 && m.indices[1][1] === 2 && r.lastIndex === 0 &&
            n[0] === 'a' && n[1] === undefined && n.indices[1] === undefined &&
            Object.getOwnPropertyDescriptor(n, '1').enumerable &&
            Object.getOwnPropertyDescriptor(n.indices, '1').enumerable &&
            f[0] === 'a' && f[1] === 'a' &&
            /(?=(a|ab))\1c/.exec('abc') === null &&
            /(?:(?=(abc)))a/.exec('abc')[1] === 'abc' &&
            /(?:(?=(abc))){1,1}a/.exec('abc')[1] === 'abc' &&
            /(?:(?=(abc)))?a/.exec('abc')[1] === undefined &&
            /(?:(?=(abc))){0,1}a/.exec('abc')[1] === undefined &&
            u[0] === 'ſs' && u[1] === 'ſ' && u.indices[0][1] === 2 && u.indices[1][1] === 1 &&
            /(?=(s))s\1/di.exec('ſs') === null &&
            interior.exec('😀') === null && 1 / interior.lastIndex === Infinity;
        "#,
        ScriptProfile::RegExpLookahead44,
    );
}

#[test]
fn property_execution_stops_at_each_exact_matching_fuel_boundary() {
    for (body, flags, input, cost, end) in [
        (r"\p{Ll}", "u", "a", 7, Some(1)),
        (r"\p{Ll}", "iu", "a", 9, Some(1)),
        (r"\P{Ll}", "iu", "a", 8, Some(1)),
        (r"\P{Any}", "iu", "a", 8, None),
        (r"\p{Any}", "u", "", 3, None),
        (r"\p{Any}", "u", "𐐀", 7, Some(2)),
    ] {
        let (program, _) = compile_pattern(
            ScriptProfile::RegExpProperties54,
            &key_units(body),
            &key_units(flags),
            100,
        );
        let program = program.unwrap();
        let units = key_units(input);
        for budget in 0..=cost + 1 {
            let (matched, spent) =
                execute_matcher(&units, Mode::Unicode, &program, 0, true, budget);
            assert_eq!(spent, cost.min(budget), "{body}/{flags} at {budget}");
            if budget < cost {
                assert!(
                    matches!(matched, Err(Stop::Fuel)),
                    "{body}/{flags} at {budget}"
                );
            } else {
                assert_eq!(matched.unwrap().map(|found| found.full.end), end);
            }
        }
    }
}

mod scoped_tests;
