//! Park and refill on the interpreter path: a run that reaches the meter's
//! park line stops with `Halt::MeterPark`, the host raises the line and
//! calls `resume_parked`, and the crank ends with the same halt, the same
//! completion value, the same meter index, the same dispatch count and the
//! same host consultations as a run that never paused.
//!
//! The corpus crosses many park points: the 80 frozen release vectors
//! (`fixtures/computrons.tsv`), the 33 version-2 raw meter pins the
//! test262 crate keeps (`ironhorse-262/tests/w2_meter_support/raw.tsv`), and
//! a generated loop at several budgets. Each program runs at park steps from
//! one computron (a park at nearly every boundary) upward.

use ironhorse_vm::{Halt, Interp, RunOutcome};
use std::cell::RefCell;
use std::rc::Rc;

fn compile(src: &str) -> (Vec<u8>, Vec<ironhorse_vm::SymbolName>) {
    let (b, s) = ironhorse_compile::compile_atoms(src).expect("compiles");
    (b, ironhorse_vm::parse_symbols(&s))
}

/// What must not differ between a parked run and an unpaused one.
#[derive(Debug, PartialEq)]
struct Observed {
    halt: String,
    result: String,
    meter_index: u64,
    computrons: u64,
    dispatched: u64,
    /// The computron counts the armed host was shown, in order.
    consulted: Vec<u64>,
}

fn halt_label(halt: &Halt) -> String {
    match halt {
        Halt::Return => "return".to_string(),
        Halt::Throw { rendered, .. } => format!("throw:{rendered}"),
        other => format!("{other:?}"),
    }
}

/// A machine with the program linked and, when `host_limit` is given, an
/// armed meter consulted every `interval` computrons that refuses past the
/// limit and records what it was shown.
fn machine(
    names: &[ironhorse_vm::SymbolName],
    meter: Option<(u64, u64)>,
) -> (Interp, Rc<RefCell<Vec<u64>>>) {
    let mut m = Interp::new();
    m.link_intrinsics(names);
    let consulted = Rc::new(RefCell::new(Vec::new()));
    if let Some((interval, limit)) = meter {
        let seen = consulted.clone();
        m.arm_meter(
            interval,
            Box::new(move |computrons| {
                seen.borrow_mut().push(computrons);
                computrons <= limit
            }),
        );
    }
    (m, consulted)
}

fn observe(m: &Interp, out: &RunOutcome, consulted: &Rc<RefCell<Vec<u64>>>) -> Observed {
    Observed {
        halt: halt_label(&out.halt),
        result: out.result.clone(),
        meter_index: m.meter_index(),
        computrons: out.computrons,
        dispatched: out.dispatched,
        consulted: consulted.borrow().clone(),
    }
}

fn unpaused(src: &str, meter: Option<(u64, u64)>) -> (Observed, u64) {
    let (code, names) = compile(src);
    let (mut m, consulted) = machine(&names, meter);
    let out = m.run(&code);
    assert!(!m.is_parked());
    (observe(&m, &out, &consulted), out.meter_raw_this_run)
}

/// Run with a park line `step` computrons ahead, refilling by `step` at
/// every park. Returns what the crank observed, how many times it parked,
/// and the sum of its runs' raw receipts.
fn parked(src: &str, step: u64, meter: Option<(u64, u64)>) -> (Observed, u64, u64) {
    let (code, names) = compile(src);
    let (mut m, consulted) = machine(&names, meter);
    let mut line = step;
    m.set_meter_park_line(Some(line));
    let mut out = m.run(&code);
    let mut parks = 0u64;
    let mut receipts = out.meter_raw_this_run;
    while out.halt == Halt::MeterPark {
        parks += 1;
        assert!(m.is_parked());
        assert!(!out.completed);
        assert!(!m.is_quiescent(), "a parked machine is mid-crank");
        assert!(
            out.computrons >= line,
            "parked below its line: {} < {line}",
            out.computrons
        );
        // Refill: raise the line until it is ahead of the meter again.
        while line <= out.computrons {
            line += step;
        }
        m.set_meter_park_line(Some(line));
        out = m.resume_parked().expect("a parked run resumes");
        receipts += out.meter_raw_this_run;
    }
    assert!(!m.is_parked());
    assert!(m.resume_parked().is_none());
    (observe(&m, &out, &consulted), parks, receipts)
}

fn assert_equal_at_steps(label: &str, src: &str, steps: &[u64], meter: Option<(u64, u64)>) -> u64 {
    let (expected, expected_receipts) = unpaused(src, meter);
    let mut total_parks = 0;
    for &step in steps {
        let (actual, parks, receipts) = parked(src, step, meter);
        assert_eq!(actual, expected, "{label} at park step {step}: {src}");
        assert_eq!(
            receipts, expected_receipts,
            "{label} at park step {step}: the runs' receipts must sum to the unpaused run's"
        );
        total_parks += parks;
    }
    total_parks
}

const STEPS: &[u64] = &[1, 3, 10, 37];

#[test]
fn the_release_vectors_end_the_same_after_any_number_of_parks() {
    let corpus = include_str!("fixtures/computrons.tsv");
    let mut parks = 0;
    let mut programs = 0;
    for line in corpus.lines().skip(1) {
        let fields: Vec<_> = line.split('\t').collect();
        let (label, source) = (fields[0], fields[1]);
        parks += assert_equal_at_steps(label, source, STEPS, None);
        programs += 1;
    }
    assert_eq!(programs, 80);
    // Every vector costs at least a dozen computrons, so a one-computron
    // step parks each of them several times.
    assert!(
        parks > 80 * 10,
        "the corpus crossed only {parks} park points"
    );
}

#[test]
fn the_test262_raw_meter_pins_end_the_same_after_any_number_of_parks() {
    let corpus = include_str!("../../ironhorse-262/tests/w2_meter_support/raw.tsv");
    let mut parks = 0;
    let mut programs = 0;
    for line in corpus.lines() {
        let (_, source) = line.split_once('\t').expect("raw<TAB>source fixture");
        parks += assert_equal_at_steps("w2", source, STEPS, None);
        programs += 1;
    }
    assert_eq!(programs, 33);
    assert!(
        parks > 33 * 10,
        "the corpus crossed only {parks} park points"
    );
}

fn generated_loop(n: u64) -> String {
    format!(
        "var s = 0; var o = {{}}; \
         for (var i = 0; i < {n}; i++) {{ s = (s * 31 + i) % 1000003; o['k' + (i % 7)] = s; }} \
         [s, Object.keys(o).length, o.k3].join(',')"
    )
}

#[test]
fn a_generated_loop_ends_the_same_at_several_budgets() {
    let src = generated_loop(2_000);
    let (expected, _) = unpaused(&src, None);
    assert_eq!(expected.halt, "return");
    for step in [50, 500, 5_000, 50_000] {
        let (actual, parks, _) = parked(&src, step, None);
        assert_eq!(actual, expected, "park step {step}");
        assert!(
            parks >= expected.computrons / step / 2,
            "step {step}: {parks} parks over {} computrons",
            expected.computrons
        );
    }
}

#[test]
fn an_armed_host_sees_the_same_consultations_and_refuses_at_the_same_point() {
    let src = generated_loop(1_000);
    let (complete, _) = unpaused(&src, None);
    // Consulted every 100 computrons and never refusing: the parked run
    // shows the host the same counts in the same order.
    let generous = Some((100, u64::MAX));
    assert_equal_at_steps("generous host", &src, &[7, 300, 4_000], generous);
    // A host that refuses partway: the parked run aborts where the
    // unpaused one does, with the same cost, so a park does not move the
    // refusal function of the crank's cost.
    let strict = Some((100, complete.computrons / 2));
    let (refused, _) = unpaused(&src, strict);
    assert_eq!(refused.halt, "MeterAbort");
    assert_equal_at_steps("refusing host", &src, &[7, 300, 4_000], strict);
}

#[test]
fn callbacks_defer_the_park_to_the_outermost_loop() {
    // The work is inside `forEach` and `map` callbacks, nested dispatch
    // loops a park cannot leave: parks land between the outer statements,
    // and the result and cost are still those of an unpaused run.
    let src = "var a = []; for (var i = 0; i < 50; i++) a.push(i); \
               var t = 0; a.forEach(function (x) { for (var j = 0; j < 20; j++) t += x * j; }); \
               var b = a.map(function (x) { var u = 0; for (var j = 0; j < 20; j++) u += j; return u + x; }); \
               t + b.length + b[49]";
    let parks = assert_equal_at_steps("callbacks", src, &[5, 200, 3_000], None);
    assert!(parks > 0);
}

#[test]
fn starting_another_run_abandons_a_park() {
    let (code, names) = compile(&generated_loop(500));
    let mut m = Interp::new();
    m.link_intrinsics(&names);
    m.set_meter_park_line(Some(100));
    let out = m.run(&code);
    assert_eq!(out.halt, Halt::MeterPark);
    assert!(m.is_parked());
    m.set_meter_park_line(None);
    let (other, other_names) = compile("1 + 2");
    m.link_intrinsics(&other_names);
    let out = m.run(&other);
    assert_eq!(out.halt, Halt::Return);
    assert_eq!(out.result, "3");
    assert!(!m.is_parked());
    assert!(m.resume_parked().is_none());
    assert!(m.is_quiescent());
}

#[test]
fn no_park_line_never_parks() {
    let src = generated_loop(300);
    let (code, names) = compile(&src);
    let mut m = Interp::new();
    m.link_intrinsics(&names);
    m.set_meter_park_line(Some(10));
    m.set_meter_park_line(None);
    let out = m.run(&code);
    assert_eq!(out.halt, Halt::Return);
}

#[test]
fn a_park_keeps_the_recursion_budget_of_the_frames_it_holds() {
    // `f` recurses through `Reflect.apply`, a forwarding hop the outermost
    // loop runs in place, where parks land, and each hop's frame holds a
    // native-recursion charge; at the bottom, `h` nests callbacks until the
    // budget refuses. A park that released the held charges would let `h`
    // nest deeper after a resume.
    let src = "function h(d) { return [d].map(function (x) { return h(x + 1); })[0]; } \
               function f(n) { return n === 0 ? h(0) : 1 + Reflect.apply(f, null, [n - 1]); } \
               f(300)";
    on_contract_stack(move || {
        let (expected, _) = unpaused(src, None);
        assert!(
            expected.halt.starts_with("ReentryLimit"),
            "the callbacks must reach the native recursion budget: {expected:?}"
        );
        for step in [7, 97, 1_000] {
            let (actual, parks, _) = parked(src, step, None);
            assert_eq!(actual, expected, "park step {step}");
            assert!(parks > 0, "{expected:?} step {step}");
        }
    });
}

/// Run `f` on a thread of the documented native stack size, as
/// `native_recursion_budget.rs` does: the default test thread is smaller.
fn on_contract_stack(f: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new()
        .stack_size(ironhorse_vm::NATIVE_STACK_BYTES)
        .spawn(f)
        .expect("spawn the contract-stack thread")
        .join()
        .expect("the engine must halt, never panic or abort");
}

#[test]
fn a_park_keeps_the_value_stack_it_holds() {
    let src = "function f(n) { return n === 0 ? 0 : 1 + f(n - 1); } f(1000000)";
    let (expected, _) = unpaused(src, None);
    assert!(expected.halt.starts_with("StackOverflow"), "{expected:?}");
    for step in [7, 97, 1_000] {
        let (actual, parks, _) = parked(src, step, None);
        assert_eq!(actual, expected, "park step {step}");
        assert!(parks > 0, "{expected:?} step {step}");
    }
}
