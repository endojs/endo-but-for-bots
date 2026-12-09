//! `%TypedArray%.prototype.sort` without a comparator must not be quadratic.
//!
//! The default numeric and BigInt orderings compare in Rust and charge no
//! computrons per comparison, and the whole sort runs inside one native call
//! that dispatches no opcodes. A quadratic algorithm there spins for a wall
//! time that neither the dispatch ceiling nor the computron meter can
//! interrupt: a reverse-ordered `Float64Array` of 200000 elements took tens of
//! seconds under the insertion sort this replaces, against a charge linear in
//! the length. These tests pin the default sort to `O(n log n)` by wall time,
//! with a generous absolute budget and a doubling ratio, and pin its output to
//! a Rust-side `sort_by` of the same data, including NaN placement and the
//! order of -0 before +0.
//!
//! Only the sort is timed. The reverse-ordered data is built once per machine
//! by an interpreted loop, and each timed run sorts a fresh `slice()` of it.
mod common;
use common::TestCompiler;

use std::time::{Duration, Instant};

use ironhorse_vm::{parse_symbols, Interp, RunOutcome};

/// The doubling ratio below which the sort counts as sub-quadratic. A
/// quadratic sort measures about 4, `n log n` about 2.1.
const RATIO_CEILING: f64 = 3.0;

/// The budget for sorting 200000 reverse-ordered elements once. The
/// insertion sort took more than 30 s in a release build; the merge sort
/// takes milliseconds in release and well under a second in debug.
const LARGE_SORT_BUDGET: Duration = Duration::from_secs(2);

struct Machine {
    machine: Interp,
}

impl Machine {
    fn new() -> Self {
        let mut machine = Interp::new();
        machine.set_source_compiler(std::rc::Rc::new(TestCompiler));
        Machine { machine }
    }

    fn run(&mut self, source: &str) -> RunOutcome {
        let machine = &mut self.machine;
        let (code, symbols) =
            ironhorse_compile::compile_atoms_goal(source, ironhorse_compile::Goal::Script, false)
                .expect("compiles");
        let names = parse_symbols(&symbols);
        let code = if machine.program_symbol_names().is_empty() {
            machine.link_intrinsics(&names);
            code
        } else {
            machine.relink_crank(&code, &names).expect("relinks")
        };
        machine.run(&code)
    }

    fn eval(&mut self, source: &str) -> String {
        let outcome = self.run(source);
        assert!(outcome.completed, "{source:.80}: {:?}", outcome.halt);
        outcome.result
    }

    /// The shortest of `repetitions` timed runs of `source`.
    fn fastest(&mut self, source: &str, repetitions: usize) -> Duration {
        (0..repetitions)
            .map(|_| {
                let start = Instant::now();
                let result = self.eval(source);
                let elapsed = start.elapsed();
                assert_eq!(result, "true", "{source}");
                elapsed
            })
            .min()
            .expect("at least one repetition")
    }
}

/// A machine holding `globalThis.data`, a `Float64Array` of `length`
/// elements in strictly decreasing order (`length`, ..., 1): the worst case
/// for an insertion sort.
fn reverse_ordered(length: usize) -> Machine {
    let mut machine = Machine::new();
    machine.eval(&format!(
        "var data = new Float64Array({length});\
         for (var i = 0; i < data.length; i++) data[i] = data.length - i;\
         data.length"
    ));
    machine
}

/// Sort a fresh copy of `data` and check the result is 1, 2, ..., n.
const SORT_COPY: &str = "var sorted = data.slice().sort();\
     sorted[0] === 1 && sorted[sorted.length - 1] === sorted.length";

const SORT_COPY_CHECKED: &str = "var sorted = data.slice().sort();\
     sorted.every(function (value, index) { return value === index + 1; })";

#[test]
fn default_sort_scales_sub_quadratically() {
    let mut small = reverse_ordered(50_000);
    let mut large = reverse_ordered(100_000);
    small.eval(SORT_COPY_CHECKED);
    large.eval(SORT_COPY_CHECKED);
    let small_time = small.fastest(SORT_COPY, 5);
    let large_time = large.fastest(SORT_COPY, 5);
    // Floor each time at a millisecond so that timer granularity on a fast
    // host cannot manufacture a large ratio out of two tiny durations.
    let floor = Duration::from_millis(1);
    let ratio = large_time.max(floor).as_secs_f64() / small_time.max(floor).as_secs_f64();
    eprintln!(
        "typed_array_sort_scaling: n=50000 {small_time:?}, n=100000 {large_time:?}, ratio {ratio:.2}"
    );
    assert!(
        ratio < RATIO_CEILING,
        "doubling the length multiplied the sort time by {ratio:.2} \
         ({small_time:?} -> {large_time:?}); the default sort is quadratic"
    );
}

#[test]
fn default_sort_of_200000_reverse_ordered_elements_is_fast() {
    let mut machine = reverse_ordered(200_000);
    let elapsed = machine.fastest(SORT_COPY, 1);
    eprintln!("typed_array_sort_scaling: n=200000 {elapsed:?}");
    assert!(
        elapsed < LARGE_SORT_BUDGET,
        "sorting 200000 reverse-ordered elements took {elapsed:?}, over {LARGE_SORT_BUDGET:?}"
    );
    assert_eq!(machine.eval(SORT_COPY_CHECKED), "true");
}

/// The values the correctness test sorts: integers, halves, both zeros,
/// both infinities and NaN, in a pseudo-random order shared by both sides.
fn mixed_values(length: usize) -> Vec<f64> {
    let mut state: u32 = 12345;
    (0..length)
        .map(|_| {
            state = state.wrapping_mul(1_103_515_245).wrapping_add(12345) & 0x7fff_ffff;
            match state % 13 {
                0 => f64::NAN,
                1 => 0.0,
                2 => -0.0,
                3 => f64::INFINITY,
                4 => f64::NEG_INFINITY,
                remainder => ((state >> 8) % 2001) as f64 / 2.0 - 500.0 + remainder as f64,
            }
        })
        .collect()
}

fn guest_literal(value: f64) -> String {
    if value.is_nan() {
        "NaN".into()
    } else if value == f64::INFINITY {
        "Infinity".into()
    } else if value == f64::NEG_INFINITY {
        "-Infinity".into()
    } else if value == 0.0 && value.is_sign_negative() {
        "-0".into()
    } else {
        format!("{value}")
    }
}

/// The default `%TypedArray%` order: numeric, -0 before +0, NaN last.
fn default_order(left: &f64, right: &f64) -> std::cmp::Ordering {
    match (left.is_nan(), right.is_nan()) {
        (true, true) => std::cmp::Ordering::Equal,
        (true, false) => std::cmp::Ordering::Greater,
        (false, true) => std::cmp::Ordering::Less,
        (false, false) if *left == 0.0 && *right == 0.0 => {
            right.is_sign_negative().cmp(&left.is_sign_negative())
        }
        (false, false) => left.partial_cmp(right).expect("not NaN"),
    }
}

const RENDER: &str = "Array.prototype.map.call(sorted, function (value) {\
       return Object.is(value, -0) ? '-0' : String(value);\
     }).join(',')";

#[test]
fn default_sort_matches_a_rust_sort_of_the_same_data() {
    for length in [0, 1, 2, 3, 17, 64, 1000, 5001] {
        let values = mixed_values(length);
        let literal = values
            .iter()
            .map(|value| guest_literal(*value))
            .collect::<Vec<_>>()
            .join(",");
        let mut expected = values.clone();
        expected.sort_by(default_order);
        let expected = expected
            .iter()
            .map(|value| guest_literal(*value))
            .collect::<Vec<_>>()
            .join(",");
        for constructor in ["Float64Array", "Float32Array"] {
            let mut machine = Machine::new();
            let result = machine.eval(&format!(
                "var sorted = new {constructor}([{literal}]).sort(); {RENDER}"
            ));
            assert_eq!(result, expected, "{constructor} of {length}");
        }
        let mut machine = Machine::new();
        let result = machine.eval(&format!(
            "var sorted = new Float64Array([{literal}]).toSorted(); {RENDER}"
        ));
        assert_eq!(result, expected, "toSorted of {length}");
    }
}

#[test]
fn default_sort_orders_integer_and_bigint_views() {
    let values: Vec<i64> = mixed_values(3001)
        .iter()
        .map(|value| {
            if value.is_finite() {
                (*value * 2.0) as i64
            } else {
                7
            }
        })
        .collect();
    let literal = values
        .iter()
        .map(i64::to_string)
        .collect::<Vec<_>>()
        .join(",");
    let mut expected = values.clone();
    expected.sort();
    let expected = expected
        .iter()
        .map(i64::to_string)
        .collect::<Vec<_>>()
        .join(",");
    let mut machine = Machine::new();
    let result = machine.eval(&format!(
        "var sorted = new Int32Array([{literal}]).sort(); sorted.join(',')"
    ));
    assert_eq!(result, expected, "Int32Array");
    let big_literal = values
        .iter()
        .map(|value| format!("{value}n"))
        .collect::<Vec<_>>()
        .join(",");
    let result = machine.eval(&format!(
        "var bigSorted = new BigInt64Array([{big_literal}]).sort(); bigSorted.join(',')"
    ));
    assert_eq!(result, expected, "BigInt64Array");
    let result = machine.eval(&format!(
        "var view = new BigInt64Array([{big_literal}, 0n, 0n]).subarray(0, {}).sort(); view.join(',')",
        values.len()
    ));
    assert_eq!(result, expected, "BigInt64Array subarray");
}
