//! Focused checks for the schedule-specific native Uint8Array hardening walk.
use ironhorse_vm::{parse_symbols, Interp, RunOutcome};

fn run(vm: &mut Interp, source: &str) -> RunOutcome {
    let (code, symbols) = ironhorse_compile::compile_atoms(source).expect("source compiles");
    vm.link_intrinsics(&parse_symbols(&symbols));
    let outcome = vm.run(&code);
    assert!(outcome.completed, "{:?}: {source}", outcome.halt);
    outcome
}

fn harden_cost(fixture: &str, length: u32) -> u64 {
    let mut vm = Interp::new();
    run(
        &mut vm,
        &format!(
            r#""use strict"; var n = {length}; globalThis.view = {fixture}; view.edge = {{}};"#
        ),
    );
    let (code, symbols) =
        ironhorse_compile::compile_atoms(r#""use strict"; harden(view) === view;"#)
            .expect("hardening script compiles");
    let linked = vm
        .relink_crank(&code, &parse_symbols(&symbols))
        .expect("hardening script links");
    let outcome = vm.run(&linked);
    assert!(outcome.completed, "{fixture}: {:?}", outcome.halt);
    assert_eq!(outcome.result, "true", "{fixture}");
    outcome.meter_raw_this_run
}

#[test]
fn native_view_walk_charges_for_ordinary_keys_under_the_selected_schedule() {
    let cost = |length| harden_cost("new Uint8Array(new ArrayBuffer(4096), 8, n)", length);
    let small = cost(8);
    let large = cost(2048);
    if ironhorse_meter::NATIVE_VIEW_HARDEN {
        assert_eq!(small, large);
    } else {
        assert!(large > small);
    }
}

#[test]
fn other_live_views_keep_the_indexed_walk() {
    for fixture in [
        "new Uint8ClampedArray(n)",
        "new (class extends Uint8Array {})(n)",
        "Object.setPrototypeOf(new Uint8Array(n), null)",
        "new Uint8Array(new SharedArrayBuffer(n))",
        "new Uint8Array(new SharedArrayBuffer(n, {maxByteLength: 4096}), 0, n)",
    ] {
        let small = harden_cost(fixture, 8);
        let large = harden_cost(fixture, 2048);
        assert!(large > small, "{fixture}: {small} vs {large}");
    }
}

#[test]
fn hardening_a_resizable_array_buffer_view_retains_the_existing_refusal() {
    let mut vm = Interp::new();
    let outcome = run(
        &mut vm,
        r#"
        "use strict";
        const buffer = new ArrayBuffer(8, {maxByteLength: 16});
        [new Uint8Array(buffer, 0, 8), new Uint8Array(buffer)].every(view => {
            view.edge = {};
            try { harden(view); } catch (e) {
                return e instanceof TypeError &&
                    Object.isExtensible(view) && !Object.isFrozen(view.edge);
            }
            return false;
        });
        "#,
    );
    assert_eq!(outcome.result, "true");
}

#[test]
fn hardening_a_view_keeps_aliases_and_ordinary_descriptors() {
    let mut vm = Interp::new();
    let outcome = run(
        &mut vm,
        r#"
        "use strict";
        const buffer = new ArrayBuffer(32);
        const alias = new Uint8Array(buffer);
        const view = new Uint8Array(buffer, 8, 12);
        const symbol = Symbol("edge");
        const edge = {parent: view};
        const desc = key => Object.getOwnPropertyDescriptor(view, key);
        let calls = 0;
        const get = () => { calls++; return edge; };
        const set = () => { calls++; };
        Object.defineProperty(view, "hidden", {get, set, configurable: true});
        view.edge = edge;
        view[symbol] = edge;
        alias[8] = 31;
        alias[19] = 46;
        const before = JSON.stringify(desc("0"));
        const same = harden(view) === view;
        const unchanged = JSON.stringify(desc("0")) === before &&
            view[0] === 31 && view[11] === 46;
        alias[19] = 53;
        view[0] = 79;
        const getter = desc("hidden");
        const data = desc("edge");
        const listed = Reflect.ownKeys(view);
        same && unchanged && !Object.isExtensible(view) && !Reflect.set(view, "extra", 1) &&
            Object.isFrozen(edge) && edge.parent === view &&
            view.edge === view[symbol] && data.value === edge &&
            data.enumerable && !data.configurable && !data.writable &&
            getter.get === get && getter.set === set && !getter.configurable && !getter.enumerable &&
            Object.isFrozen(get) && Object.isFrozen(set) && calls === 0 &&
            alias[8] === 79 && view[11] === 53 &&
            listed.length === 15 && listed[0] === "0" && listed[11] === "11" &&
            listed[12] === "hidden" && listed[13] === "edge" && listed[14] === symbol &&
            harden(view) === view;
        "#,
    );
    assert_eq!(outcome.result, "true");
}

#[test]
fn proxy_over_empty_view_observes_both_key_passes() {
    let mut vm = Interp::new();
    let outcome = run(
        &mut vm,
        r#"
        "use strict";
        const view = new Uint8Array(0);
        view.edge = {};
        let passes = "";
        const proxy = new Proxy(view, {
            ownKeys(target) {
                passes += Object.getOwnPropertyDescriptor(target, "edge").writable ? "w" : "f";
                return Reflect.ownKeys(target);
            }
        });
        harden(proxy) === proxy && passes === "wf" && Object.isFrozen(view.edge);
        "#,
    );
    assert_eq!(outcome.result, "true");
}

#[test]
fn detached_and_proxy_views_keep_general_semantics() {
    let mut vm = Interp::new();
    let outcome = run(
        &mut vm,
        r#"
        "use strict";
        const detached = new Uint8Array(8);
        detached.buffer.transfer();
        detached.edge = {};
        const view = new Uint8Array(8);
        let keyPasses = 0;
        const proxy = new Proxy(view, {
            ownKeys(target) {
                keyPasses++;
                return Reflect.ownKeys(target);
            }
        });
        let refused = false;
        try { harden(proxy); } catch (e) { refused = e instanceof TypeError; }
        refused && keyPasses === 1 &&
            harden(detached) === detached && !Object.isExtensible(detached) &&
            Object.isFrozen(detached.edge) && Reflect.ownKeys(detached).join() === "edge";
        "#,
    );
    assert_eq!(outcome.result, "true");
}
