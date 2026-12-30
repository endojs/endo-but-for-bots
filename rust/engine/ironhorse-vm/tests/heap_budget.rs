//! The heap budget is the host's, per machine ([`HeapBudget`]): both arena
//! ceilings set together. The verdict under a given budget stays the same on
//! every host: a program past its budget halts `HeapExhausted` at the same
//! point however much memory the host has, and a larger budget lets the same
//! program finish.
use ironhorse_vm::value::{DEFAULT_CHUNK_CEILING, DEFAULT_SLOT_CEILING};
use ironhorse_vm::{
    Halt, HeapBudget, Interp, CONSENSUS_MAX_CHUNK_CEILING, CONSENSUS_MAX_SLOT_CEILING,
};

fn compile(source: &str) -> (Vec<u8>, Vec<ironhorse_vm::SymbolName>) {
    let (code, symbols) = ironhorse_compile::compile_atoms(source).unwrap();
    (code, ironhorse_vm::parse_symbols(&symbols))
}

/// Keeps `count` objects alive at once, so its slot need grows with `count`.
fn retaining(count: u32) -> String {
    format!(
        "var keep = []; for (var i = 0; i < {count}; i++) {{ keep.push({{a: i}}); }} keep.length;"
    )
}

#[test]
fn the_default_budget_is_the_default_profile() {
    assert_eq!(
        HeapBudget::DEFAULT,
        HeapBudget {
            slots: DEFAULT_SLOT_CEILING,
            chunk_bytes: DEFAULT_CHUNK_CEILING,
        }
    );
    assert_eq!(HeapBudget::default(), HeapBudget::DEFAULT);
    assert_eq!(
        HeapBudget::CONSENSUS_MAX,
        HeapBudget {
            slots: CONSENSUS_MAX_SLOT_CEILING,
            chunk_bytes: CONSENSUS_MAX_CHUNK_CEILING,
        }
    );
    assert_eq!(Interp::new().heap_budget(), HeapBudget::DEFAULT);
    assert_eq!(HeapBudget::DEFAULT.check(), Ok(()));
    assert_eq!(HeapBudget::CONSENSUS_MAX.check(), Ok(()));
}

#[test]
fn a_budget_sets_both_ceilings() {
    let mut vm = Interp::new();
    let budget = HeapBudget {
        slots: 3_000_000,
        chunk_bytes: 300 << 20,
    };
    assert_eq!(vm.set_heap_budget(budget), Ok(()));
    assert_eq!(vm.heap_budget(), budget);
    assert_eq!(vm.slots().ceiling(), 3_000_000);
    assert_eq!(vm.chunks().ceiling(), 300 << 20);
}

/// Run `source` on a fresh machine whose host granted `slots` slot records
/// more than linking took.
fn run_with_headroom(source: &str, slots: u32) -> ironhorse_vm::RunOutcome {
    let (code, names) = compile(source);
    let mut vm = Interp::new();
    vm.link_intrinsics(&names);
    let budget = HeapBudget {
        slots: vm.slots().capacity() + slots,
        ..HeapBudget::DEFAULT
    };
    vm.set_heap_budget(budget).unwrap();
    vm.run(&code)
}

#[test]
fn exhausting_a_budget_is_the_same_verdict_every_time_and_a_larger_one_finishes() {
    let source = retaining(20_000);
    let tight: Vec<_> = (0..3)
        .map(|_| run_with_headroom(&source, 2_000))
        .map(|out| (out.halt, out.completed, out.meter_raw))
        .collect();
    assert_eq!(tight[0].0, Halt::HeapExhausted);
    assert!(!tight[0].1);
    assert!(tight.iter().all(|run| *run == tight[0]), "{tight:?}");

    let roomy = run_with_headroom(&source, 200_000);
    assert!(roomy.completed, "{:?}", roomy.halt);
}

#[cfg(feature = "consensus")]
#[test]
fn consensus_refuses_a_budget_above_a_cap_and_changes_neither_ceiling() {
    let mut vm = Interp::new();
    let before = vm.heap_budget();
    for budget in [
        HeapBudget {
            slots: CONSENSUS_MAX_SLOT_CEILING + 1,
            chunk_bytes: 1 << 20,
        },
        HeapBudget {
            slots: 2_000_000,
            chunk_bytes: CONSENSUS_MAX_CHUNK_CEILING + 1,
        },
    ] {
        assert!(budget.check().is_err());
        assert!(vm.set_heap_budget(budget).is_err());
        assert_eq!(vm.heap_budget(), before);
    }
}

#[cfg(not(feature = "consensus"))]
#[test]
fn other_builds_accept_any_budget() {
    let mut vm = Interp::new();
    let budget = HeapBudget {
        slots: u32::MAX,
        chunk_bytes: 1 << 30,
    };
    assert_eq!(vm.set_heap_budget(budget), Ok(()));
    assert_eq!(vm.heap_budget(), budget);
}

#[test]
fn full_regexp_captures_share_the_input_within_the_chunk_budget() {
    // Keep the match arrays live. Each whole-string capture may refer to
    // the same immutable bytes as input, but the suffix needs its own slice.
    let (code, names) = compile(
        r#"var s = "a".repeat(40000) + "\uD800";
           var matches = [];
           for (var i = 0; i < 8; ++i) matches.push(/^(.+(.)$)/.exec(s));
           matches.every(m => m[0] === s && m[1] === s && m[2] === "\uD800" && m.input === s);"#,
    );
    let mut vm = Interp::new();
    vm.link_intrinsics(&names);
    vm.set_heap_budget(HeapBudget {
        chunk_bytes: vm.chunks().byte_size() + (1 << 20),
        ..HeapBudget::DEFAULT
    })
    .unwrap();
    let out = vm.run(&code);
    assert!(out.completed, "{:?}", out.halt);
    assert_eq!(out.result, "true");
}
