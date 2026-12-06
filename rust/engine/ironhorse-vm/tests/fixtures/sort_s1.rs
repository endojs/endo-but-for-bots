//! Internal checkpoints and the lifetime of delivery-local S1 scratch.
use super::*;
use crate::{
    DeliveryCompletion, DeliveryControl, DeliveryError, DeliveryLimits, DeliveryOutcome,
    DeliveryQuota,
};
use std::{
    cell::RefCell,
    rc::Rc,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

const FUNDED: u64 = 1_000_000;

fn run(
    vm: &mut Interp,
    source: &str,
    fuel: u64,
    control: DeliveryControl,
) -> Result<DeliveryOutcome, DeliveryError> {
    let (code, names) = ironhorse_compile::compile_atoms(source).unwrap();
    let code = vm
        .relink_native_delivery(&code, &crate::parse_symbols(&names))
        .unwrap();
    vm.run_sort_delivery_controlled(
        code.into(),
        DeliveryLimits {
            fuel,
            max_output_records: 0,
            max_output_bytes: 0,
        },
        control,
    )
}

struct Observer;
impl Drop for Observer {
    fn drop(&mut self) {
        SORT_S1_OBSERVER.with(|observer| *observer.borrow_mut() = None);
    }
}

fn observed(
    vm: &mut Interp,
    source: &str,
    fuel: u64,
    cancellation: Option<(&'static str, Arc<AtomicBool>)>,
) -> (Result<DeliveryOutcome, DeliveryError>, Vec<SortS1Event>) {
    let events = Rc::new(RefCell::new(Vec::new()));
    let journal = Rc::clone(&events);
    let flag = cancellation.as_ref().map(|(_, flag)| Arc::clone(flag));
    SORT_S1_OBSERVER.with(|observer| {
        assert!(observer.borrow().is_none());
        *observer.borrow_mut() = Some(Box::new(move |event| {
            journal.borrow_mut().push(event);
            if let Some((target, flag)) = &cancellation {
                if matches!(event, SortS1Event::Work { site, .. } if site == *target) {
                    flag.store(true, Ordering::Relaxed);
                }
            }
        }));
    });
    let guard = Observer;
    let result = run(
        vm,
        source,
        fuel,
        DeliveryControl {
            cancellation: flag,
            ..DeliveryControl::default()
        },
    );
    drop(guard);
    (result, Rc::try_unwrap(events).unwrap().into_inner())
}

fn seed(left: usize, right: usize, first_mismatch: bool) -> Interp {
    let mut vm = Interp::new();
    let left = if first_mismatch {
        format!("b{}", "p".repeat(left - 1))
    } else {
        format!("{}b", "p".repeat(left - 1))
    };
    let right = if first_mismatch {
        format!("a{}", "p".repeat(right - 1))
    } else {
        format!("{}a", "p".repeat(right - 1))
    };
    let seed = format!(
        r#"'use strict'; globalThis.sortLeft = "{left}"; globalThis.sortRight = "{right}";"#
    );
    assert_eq!(
        run(&mut vm, &seed, FUNDED, DeliveryControl::default())
            .unwrap()
            .completion,
        DeliveryCompletion::Return
    );
    vm
}

fn assert_fuel(result: Result<DeliveryOutcome, DeliveryError>, raw: u128) {
    let raw = u64::try_from(raw).unwrap();
    match result {
        Err(DeliveryError::Fuel {
            attempted_raw,
            attempted_whole,
            ..
        }) => {
            assert_eq!(attempted_raw, Some(raw));
            assert_eq!(attempted_whole, Some(raw >> 16));
        }
        result => panic!("expected fuel refusal at {raw} raw, got {result:?}"),
    }
}

#[test]
fn interruption_points() {
    const SORT: &str = "'use strict'; [sortLeft, sortRight].sort();";
    const SITES: [&str; 6] = [
        "initial-copy",
        "dispatch",
        "left-decode",
        "right-decode",
        "pairs",
        "move",
    ];
    let mut remaining = SITES.to_vec();
    // Shift the raw phase before sort so a one-step checkpoint can cross
    // a whole boundary even when its charge is less than one computron.
    let mut prelude = String::from("'use strict';");
    for _ in 0..32 {
        for right in 2049..2053 {
            let left = 2049;
            let source =
                format!("{prelude} sortRight.toUpperCase(); [sortLeft, sortRight].sort();");
            let (outcome, funded) = observed(&mut seed(left, right, false), &source, FUNDED, None);
            assert_eq!(outcome.unwrap().completion, DeliveryCompletion::Return);
            remaining.retain(|target| {
                let mut previous_whole = 0;
                let mut failed = None;
                for (index, event) in funded.iter().enumerate() {
                    if let SortS1Event::Check {
                        site,
                        raw,
                        passed: true,
                    } = *event
                    {
                        let whole = (raw >> 16) as u64;
                        if site == *target && whole > previous_whole {
                            failed = Some((index, raw, whole));
                            break;
                        }
                        previous_whole = whole;
                    }
                }
                let Some((index, raw, whole)) = failed else {
                    return true;
                };
                let (first, events) = observed(&mut seed(left, right, false), &source, whole - 1, None);
                if !matches!(events.get(index), Some(SortS1Event::Check { site, passed: false, .. }) if site == target) {
                    return true;
                }
                assert_fuel(first, raw);
                for warm in [false, true] {
                    let fresh = || {
                        let mut vm = seed(left, right, false);
                        if warm {
                            let start = vm.meter_index();
                            run(
                                &mut vm,
                                "'use strict'; for (let i = 0; i < 10; i++) {}",
                                FUNDED,
                                DeliveryControl::default(),
                            )
                            .unwrap();
                            assert!(vm.meter_index() > start);
                        }
                        vm
                    };
                    let (short, events) = observed(&mut fresh(), &source, whole - 1, None);
                    assert_fuel(short, raw);
                    assert_eq!(&events[..index], &funded[..index], "{target}");
                    assert_eq!(
                        events[index],
                        SortS1Event::Check {
                            site: target,
                            raw,
                            passed: false
                        }
                    );
                    assert!(events[index + 1..]
                        .iter()
                        .all(|event| matches!(event, SortS1Event::Release { .. })));
                    let (_, exact) = observed(&mut fresh(), &source, whole, None);
                    assert_eq!(&exact[..=index], &funded[..=index], "{target}");
                    assert!(exact[index + 1..]
                        .iter()
                        .take_while(|event| !matches!(event, SortS1Event::Check { .. }))
                        .any(|event| matches!(event, SortS1Event::Work { site, count } if site == target && *count > 0)),
                        "exact checkpoint budget never reached {target} work");
                }
                false
            });
            if remaining.is_empty() {
                break;
            }
        }
        if remaining.is_empty() {
            break;
        }
        prelude.push_str(" (0).valueOf();");
    }
    assert!(
        remaining.is_empty(),
        "no exact whole boundary for {remaining:?}"
    );

    let (long, long_events) = observed(&mut seed(2049, 2049, false), SORT, FUNDED, None);
    let (short, short_events) = observed(&mut seed(2049, 2049, true), SORT, FUNDED, None);
    assert_eq!(long.unwrap().receipt, short.unwrap().receipt);
    let work = |events: Vec<_>, target| {
        events
            .into_iter()
            .filter_map(|event| match event {
                SortS1Event::Work { site, count } if site == target => Some(count),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(work(long_events, "pairs"), [1024, 1024, 1]);
    assert_eq!(work(short_events, "pairs"), [1]);

    const LONG_COLLECT: &str = "'use strict'; Array(1025).fill(sortLeft).sort();";
    for (target, source, unreached) in [
        ("initial-copy", LONG_COLLECT, "dispatch"),
        ("left-decode", SORT, "right-decode"),
        ("right-decode", SORT, "pairs"),
        ("pairs", SORT, "move"),
    ] {
        let flag = Arc::new(AtomicBool::new(false));
        let (cancelled, events) = observed(
            &mut seed(2049, 2049, false),
            source,
            FUNDED,
            Some((target, flag)),
        );
        assert_eq!(cancelled, Err(DeliveryError::Cancelled), "{target}");
        let checks: Vec<_> = events
            .iter()
            .filter_map(|event| match *event {
                SortS1Event::Check { site, raw, passed } if site == target => Some((raw, passed)),
                _ => None,
            })
            .collect();
        assert_eq!(
            checks,
            [(checks[0].0, true), (checks[0].0, false)],
            "{target}"
        );
        assert!(
            !events.iter().any(|event| matches!(
                event, SortS1Event::Check { site, .. } if *site == unreached
            )),
            "{target} cancellation reached {unreached}"
        );
        assert_eq!(
            events.last(),
            Some(&SortS1Event::Release { outstanding: 0 })
        );
        assert_eq!(work(events, target), [1024], "{target}");
    }
}

#[test]
fn scratch_lifetime() {
    const UNITS: usize = 16_384;
    // Four two-slot buffers and three String operands overlap in the nested
    // comparison. The outer left operand stays live across right coercion.
    const PEAK: usize = 4 * 2 * 24 + 3 * 2 * UNITS;
    const NESTED: &str = r#"'use strict';
        [sortLeft, { [Symbol.toPrimitive]() {
            [sortLeft, sortLeft].sort();
            return sortLeft;
        } }].sort();
    "#;
    let fresh = |ceiling| {
        let mut vm = Interp::new();
        let source = format!(
            r#"'use strict'; globalThis.sortLeft = "{}";"#,
            "p".repeat(UNITS)
        );
        run(&mut vm, &source, FUNDED, DeliveryControl::default()).unwrap();
        vm.set_chunk_ceiling(ceiling).unwrap();
        vm
    };
    let (outcome, events) = observed(&mut fresh(PEAK), NESTED, FUNDED, None);
    assert_eq!(outcome.unwrap().completion, DeliveryCompletion::Return);
    let peak = events
        .iter()
        .position(|event| {
            matches!(event, SortS1Event::Reserve {
        site: "right-decode", bytes, outstanding, admitted: true,
    } if *bytes == 2 * UNITS && outstanding + bytes == PEAK)
        })
        .expect("nested right operand fills the scratch budget");
    assert_eq!(
        events.last(),
        Some(&SortS1Event::Release { outstanding: 0 })
    );

    let ceiling = PEAK - 2;
    let (quota, refused) = observed(&mut fresh(ceiling), NESTED, FUNDED, None);
    let raw = match quota {
        Err(DeliveryError::Quota {
            resource: DeliveryQuota::Heap,
            limit,
            receipt,
        }) => {
            assert_eq!(limit, ceiling as u64);
            receipt.raw
        }
        result => panic!("expected scratch quota, got {result:?}"),
    };
    assert_eq!(&refused[..peak], &events[..peak]);
    assert!(matches!(refused[peak], SortS1Event::Reserve {
        site: "right-decode", bytes, admitted: false, ..
    } if bytes == 2 * UNITS));
    assert_eq!(
        refused.last(),
        Some(&SortS1Event::Release { outstanding: 0 })
    );
    let (fuel, refused) = observed(&mut fresh(ceiling), NESTED, (raw >> 16) - 1, None);
    assert_fuel(fuel, u128::from(raw));
    assert_eq!(
        refused[peak - 1],
        SortS1Event::Check {
            site: "right-decode",
            raw: u128::from(raw),
            passed: false,
        }
    );
    assert!(refused[peak..]
        .iter()
        .all(|event| matches!(event, SortS1Event::Release { .. })));

    const CAUGHT: &str = r#"'use strict';
        try {
            [sortLeft, { [Symbol.toPrimitive]() { throw 71; } }].sort();
            throw 72;
        } catch (error) {
            if (error !== 71) throw error;
        }
        [sortLeft, sortLeft].sort();
    "#;
    let mut vm = fresh(PEAK);
    let (outcome, caught) = observed(&mut vm, CAUGHT, FUNDED, None);
    assert_eq!(outcome.unwrap().completion, DeliveryCompletion::Return);
    assert_eq!(
        caught
            .iter()
            .filter(|event| matches!(event, SortS1Event::Release { outstanding: 0 }))
            .count(),
        2
    );
    let (retry, events) = observed(&mut vm, NESTED, FUNDED, None);
    assert_eq!(retry.unwrap().completion, DeliveryCompletion::Return);
    assert_eq!(
        events.last(),
        Some(&SortS1Event::Release { outstanding: 0 })
    );

    const SPARSE: &str = r#"'use strict';
        const receiver = ["b", , "a"];
        let writes = 0;
        Object.defineProperty(receiver, "0", {
            get() { return "b"; },
            set(value) {
                if (value !== "a") throw 1;
                writes += 1;
                ["d", "c"].sort();
            },
            configurable: true,
        });
        receiver.sort();
        if (writes !== 1 || receiver[1] !== "b" || 2 in receiver) throw 2;
    "#;
    let (outcome, sparse) = observed(&mut vm, SPARSE, FUNDED, None);
    assert_eq!(outcome.unwrap().completion, DeliveryCompletion::Return);
    let collects: Vec<_> = sparse
        .iter()
        .filter_map(|event| match *event {
            SortS1Event::Reserve {
                site: "collect",
                bytes,
                outstanding,
                admitted: true,
            } => Some((bytes, outstanding)),
            _ => None,
        })
        .collect();
    // After one merge pass only the shorter, sorted buffer survives during
    // the indexed setter, even though collection reserved for three slots.
    assert_eq!(collects, [(3 * 24, 0), (2 * 24, 2 * 24)]);
    assert_eq!(
        sparse.last(),
        Some(&SortS1Event::Release { outstanding: 0 })
    );
}

thread_local! {
    static SAMPLES: RefCell<Option<Vec<u128>>> = const { RefCell::new(None) };
}

pub(super) fn sample(vm: &Interp) {
    if let Some(delivery) = &vm.meter.delivery {
        SAMPLES.with(|samples| {
            if let Some(samples) = samples.borrow_mut().as_mut() {
                samples.push(delivery.raw);
            }
        });
    }
}

/// Independent pins from the paired pre-S1 release diagnostic. Sample the
/// native boundary in addition to the receipt for the entire delivery.
#[test]
fn native_prices() {
    const BUDGET: u64 = 1_000_000_000;
    for (count, comparisons, moves, original) in [
        (64, 272_u64, 448_u64, [2_113_536_u64, 1_081_856]),
        (256, 1_472, 2_304, [8_454_144, 4_276_736]),
    ] {
        for units in [1_u64, 64, 4096] {
            let prefix = "p".repeat(units as usize - 1);
            let source = format!(
                "'use strict'; globalThis.input = []; globalThis.lower = '{prefix}a'; globalThis.upper = '{prefix}b'; \
                 for (let i = 0; i < {count}; ++i) input[i] = i % 2 === 0 ? upper : lower;"
            );
            let expected = (moves + comparisons * (1 + 3 * units)) * 16_384;
            for (method, baseline) in ["sort", "toSorted"].into_iter().zip(original) {
                let script =
                    format!("'use strict'; globalThis.result = globalThis.input.{method}();");
                let mut bills = Vec::new();
                for s1 in [false, true] {
                    let mut vm = Interp::new();
                    let (boot, symbols) =
                        ironhorse_compile::compile_atoms("'use strict'; lockdown();").unwrap();
                    vm.link_intrinsics(&crate::parse_symbols(&symbols));
                    vm.install_native_delivery_emit(7).unwrap();
                    assert!(vm.run(&boot).completed);
                    let seed = run(&mut vm, &source, BUDGET, DeliveryControl::default()).unwrap();
                    assert_eq!(seed.completion, DeliveryCompletion::Return);
                    let (code, names) = ironhorse_compile::compile_atoms(&script).unwrap();
                    let code = vm
                        .relink_native_delivery(&code, &crate::parse_symbols(&names))
                        .unwrap();
                    let limits = DeliveryLimits {
                        fuel: BUDGET,
                        max_output_records: 0,
                        max_output_bytes: 0,
                    };
                    SAMPLES.with(|samples| *samples.borrow_mut() = Some(Vec::new()));
                    let result = if s1 {
                        vm.run_sort_delivery_controlled(
                            code.into(),
                            limits,
                            DeliveryControl::default(),
                        )
                    } else {
                        vm.run_native_delivery(code.into(), limits)
                    }
                    .unwrap();
                    assert_eq!(
                        result.completion,
                        DeliveryCompletion::Return,
                        "{method} count {count} length {units} S1 {s1}"
                    );
                    let native = SAMPLES.with(|samples| {
                        let samples = samples.take().unwrap();
                        assert_eq!(samples.len(), 2);
                        samples[1] - samples[0]
                    });
                    assert_eq!(
                        native,
                        u128::from(baseline + if s1 { expected } else { 0 }),
                        "{method} count {count} length {units} S1 {s1}"
                    );
                    bills.push(result.receipt.raw);
                }
                assert_eq!(bills[1] - bills[0], expected);
            }
        }
    }
}
