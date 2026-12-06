//! Work checkpoints, cancellation, and scratch admission for T1.
use super::*;
use crate::{
    DeliveryCompletion, DeliveryControl, DeliveryError, DeliveryLimits, DeliveryOutcome,
    DeliveryQuota,
};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

const FUNDED: u64 = 1_000_000;
const RAW_STEP: u128 = 16_384;

struct ObserverGuard;

impl Drop for ObserverGuard {
    fn drop(&mut self) {
        SORT_T1_OBSERVER.with(|observer| *observer.borrow_mut() = None);
    }
}

fn run(
    vm: &mut Interp,
    source: &str,
    fuel: u64,
    cancel_after: Option<&'static str>,
) -> (Result<DeliveryOutcome, DeliveryError>, Vec<SortT1Event>) {
    let (code, names) = ironhorse_compile::compile_atoms(source).unwrap();
    let code = vm
        .relink_native_delivery(&code, &crate::parse_symbols(&names))
        .unwrap();
    let events = Rc::new(RefCell::new(Vec::new()));
    let journal = Rc::clone(&events);
    let flag = cancel_after.map(|_| Arc::new(AtomicBool::new(false)));
    let cancel = flag.clone();
    SORT_T1_OBSERVER.with(|observer| {
        assert!(observer.borrow().is_none());
        *observer.borrow_mut() = Some(Box::new(move |event| {
            journal.borrow_mut().push(event);
            if matches!(event, SortT1Event::Work { site, .. } if Some(site) == cancel_after) {
                cancel.as_ref().unwrap().store(true, Ordering::Relaxed);
            }
        }));
    });
    let guard = ObserverGuard;
    let result = vm.run_typed_sort_delivery_controlled(
        code.into(),
        DeliveryLimits {
            fuel,
            max_output_records: 0,
            max_output_bytes: 0,
        },
        DeliveryControl {
            cancellation: flag,
            ..DeliveryControl::default()
        },
    );
    drop(guard);
    (result, Rc::try_unwrap(events).unwrap().into_inner())
}

fn assert_fuel(result: Result<DeliveryOutcome, DeliveryError>, raw: u128) {
    let raw = u64::try_from(raw).unwrap();
    assert!(
        matches!(
            result,
            Err(DeliveryError::Fuel {
                attempted_raw: Some(actual),
                attempted_whole: Some(whole),
                ..
            }) if actual == raw && whole == raw >> 16
        ),
        "expected fuel refusal at {raw} raw, got {result:?}"
    );
}

#[test]
fn scheduled_work() {
    for (ascending, expected) in [(true, [0, 2, 30, 62]), (false, [0, 2, 79, 287])] {
        for (length, steps) in [0, 1, 8, 16].into_iter().zip(expected) {
            let mut elements: Vec<_> = (0..length).map(|n| n.to_string()).collect();
            if !ascending {
                elements.reverse();
            }
            for method in ["sort", "toSorted"] {
                let source = format!(
                    "'use strict'; new Int16Array([{}]).{method}(undefined);",
                    elements.join(",")
                );
                let fresh = |fuel| run(&mut Interp::new(), &source, fuel, None);
                let (funded, events) = fresh(FUNDED);
                let funded = funded.unwrap();
                assert_eq!(funded.completion, DeliveryCompletion::Return);
                let (exact, repeat) = fresh(funded.receipt.whole);
                let mut exact = exact.unwrap();
                assert_eq!(exact.receipt.remaining, 0);
                exact.receipt.remaining = funded.receipt.remaining;
                assert_eq!(exact, funded);
                assert_eq!(repeat, events);
                assert!(matches!(
                    fresh(funded.receipt.whole - 1).0,
                    Err(DeliveryError::Fuel { .. }),
                ));

                let mut expected_sites = vec![("collect", length)];
                for index in 1..length {
                    if ascending {
                        expected_sites.push(("compare", 1));
                    } else {
                        for _ in 0..index {
                            expected_sites.extend([("compare", 1), ("shift", 1)]);
                        }
                    }
                    expected_sites.push(("place", 1));
                }
                expected_sites.push(("writeback", length));
                let checks: Vec<_> = events
                    .iter()
                    .filter_map(|event| match *event {
                        SortT1Event::Check {
                            site,
                            raw,
                            passed: true,
                        } => Some((site, raw)),
                        _ => None,
                    })
                    .collect();
                assert_eq!(checks.len(), expected_sites.len());
                let initial = checks[0].1 - RAW_STEP * length as u128;
                let mut previous = initial;
                for ((site, raw), (expected, count)) in checks.into_iter().zip(expected_sites) {
                    assert_eq!(site, expected);
                    assert_eq!(raw - previous, RAW_STEP * count as u128);
                    previous = raw;
                }
                assert_eq!(previous - initial, RAW_STEP * steps);
                assert_eq!(
                    events[1],
                    SortT1Event::Reserve {
                        bytes: length * 8,
                        outstanding: 0,
                        admitted: true
                    }
                );
                assert_eq!(
                    events.last(),
                    Some(&if length == 0 {
                        SortT1Event::Check {
                            site: "writeback",
                            raw: previous,
                            passed: true,
                        }
                    } else {
                        SortT1Event::Release { outstanding: 0 }
                    })
                );
            }
        }
    }
}

#[test]
fn first_refused_charge() {
    let mut remaining = ["collect", "compare", "shift", "place", "writeback"].to_vec();
    for elements in ["8,7,6,5,4,3,2,1", "2,1,3,4,5,6,7,8", "1,2,3,4,5,6,7,8"] {
        let source = format!("'use strict'; new Uint8Array([{elements}]).sort();");
        let fresh = |fuel| run(&mut Interp::new(), &source, fuel, None);
        let (outcome, funded) = fresh(FUNDED);
        assert_eq!(outcome.unwrap().completion, DeliveryCompletion::Return);
        remaining.retain(|target| {
            let mut previous = 0;
            for (index, event) in funded.iter().enumerate() {
                let SortT1Event::Check {
                    site,
                    raw,
                    passed: true,
                } = *event
                else {
                    continue;
                };
                let whole = (raw >> 16) as u64;
                let crossed = whole > previous;
                previous = whole;
                if site != *target || !crossed {
                    continue;
                }
                let (refused, events) = fresh(whole - 1);
                assert_fuel(refused, raw);
                assert_eq!(events[..index], funded[..index]);
                assert_eq!(
                    events[index],
                    SortT1Event::Check {
                        site,
                        raw,
                        passed: false
                    }
                );
                let tail = if site == "collect" {
                    &[][..]
                } else {
                    &[SortT1Event::Release { outstanding: 0 }]
                };
                assert_eq!(&events[index + 1..], tail);
                let (_, exact) = fresh(whole);
                assert_eq!(exact[..=index], funded[..=index]);
                assert!(exact[index + 1..]
                    .iter()
                    .take_while(|event| !matches!(event, SortT1Event::Check { .. }))
                    .any(
                        |event| matches!(event, SortT1Event::Work { site, .. } if site == target)
                    ));
                return false;
            }
            true
        });
        if remaining.is_empty() {
            break;
        }
    }
    assert!(
        remaining.is_empty(),
        "missing fuel boundaries for {remaining:?}"
    );
}

#[test]
fn linear_block_cancellation() {
    let source = "'use strict'; new Uint8Array(1025).sort();";
    let (outcome, funded) = run(&mut Interp::new(), source, FUNDED, None);
    assert_eq!(outcome.unwrap().completion, DeliveryCompletion::Return);
    for phase in ["collect", "writeback"] {
        let (outcome, events) = run(&mut Interp::new(), source, FUNDED, Some(phase));
        assert_eq!(outcome, Err(DeliveryError::Cancelled));
        let growth: Vec<_> = funded
            .iter()
            .filter_map(|event| match *event {
                SortT1Event::Work { site, count } if site == phase => Some(count),
                _ => None,
            })
            .collect();
        assert_eq!(growth, [1024, 1]);
        let checks: Vec<_> = events
            .iter()
            .filter_map(|event| match *event {
                SortT1Event::Check { site, raw, passed } if site == phase => Some((raw, passed)),
                _ => None,
            })
            .collect();
        assert_eq!(checks, [(checks[0].0, true), (checks[0].0, false)]);
        assert_eq!(
            &events[events.len() - 3..],
            &[
                SortT1Event::Work {
                    site: phase,
                    count: 1024
                },
                SortT1Event::Check {
                    site: phase,
                    raw: checks[0].0,
                    passed: false
                },
                SortT1Event::Release { outstanding: 0 },
            ]
        );
    }
}

#[test]
fn scratch_ceiling_after_fuel() {
    const LENGTH: usize = 16_384;
    const BYTES: usize = LENGTH * 8;
    const SORT: &str = "'use strict'; values.sort();";
    let fresh = |ceiling| {
        let mut vm = Interp::new();
        let setup = format!("'use strict'; globalThis.values = new Uint8Array({LENGTH});");
        let (outcome, _) = run(&mut vm, &setup, FUNDED, None);
        assert_eq!(outcome.unwrap().completion, DeliveryCompletion::Return);
        vm.set_chunk_ceiling(ceiling).unwrap();
        vm
    };
    let (outcome, events) = run(&mut fresh(BYTES), SORT, FUNDED, None);
    assert_eq!(outcome.unwrap().completion, DeliveryCompletion::Return);
    assert_eq!(
        events.last(),
        Some(&SortT1Event::Release { outstanding: 0 })
    );
    let (outcome, refused) = run(&mut fresh(BYTES - 1), SORT, FUNDED, None);
    assert!(
        matches!(outcome, Err(DeliveryError::Quota { resource: DeliveryQuota::Heap, limit, .. }) if limit == (BYTES - 1) as u64)
    );
    let SortT1Event::Check {
        site: "collect",
        raw,
        passed: true,
    } = refused[0]
    else {
        panic!("missing collection check");
    };
    assert_eq!(refused.len(), 2);
    assert_eq!(
        refused[1],
        SortT1Event::Reserve {
            bytes: BYTES,
            outstanding: 0,
            admitted: false
        }
    );
    let (outcome, refused) = run(&mut fresh(BYTES - 1), SORT, (raw >> 16) as u64 - 1, None);
    assert_fuel(outcome, raw);
    assert_eq!(
        refused,
        [SortT1Event::Check {
            site: "collect",
            raw,
            passed: false
        }]
    );
}

#[test]
fn raw_record_order_and_nan_bytes() {
    for (kind, mut values) in [
        (
            0,
            vec![i64::MIN as u64, (-1_i64) as u64, 0, i64::MAX as u64],
        ),
        (1, vec![0, 1, i64::MAX as u64 + 1, u64::MAX]),
        (
            2,
            vec![0xff80_0000, 0x8000_0000, 0, 0x7f80_0000, 0x7fc0_0000],
        ),
        (
            3,
            vec![
                0xfff0_0000_0000_0000,
                1 << 63,
                0,
                0x7ff0_0000_0000_0000,
                0x7ff8_0000_0000_0000,
            ],
        ),
        (4, vec![0x80, 0xff, 0, 0x7f]),
        (5, vec![0x8000, 0xffff, 0, 0x7fff]),
        (6, vec![0x8000_0000, 0xffff_ffff, 0, 0x7fff_ffff]),
        (7, vec![0, 1, 0x80, 0xff]),
        (8, vec![0, 1, 0x8000, 0xffff]),
        (9, vec![0, 1, 0x8000_0000, 0xffff_ffff]),
        (10, vec![0, 1, 0x80, 0xff]),
        (11, vec![0xfc00, 0x8000, 0, 0x7c00, 0x7e00]),
    ] {
        let size = TYPED_ARRAY_TYPES[kind as usize].size as usize;
        for bits in &values {
            assert_eq!(sort_record(kind, &bits.to_le_bytes()[..size]), *bits);
            assert!(!record_less(kind, *bits, *bits));
        }
        for pair in values.windows(2) {
            assert!(record_less(kind, pair[0], pair[1]));
            assert!(!record_less(kind, pair[1], pair[0]));
        }
        if let Some(nan) = match kind {
            2 => Some(0xffa0_4321_u64),
            3 => Some(0xfff0_1234_5678_9abc),
            11 => Some(0xfc01),
            _ => None,
        } {
            assert_eq!(
                sort_record(kind, &nan.to_le_bytes()[..size]),
                values.pop().unwrap()
            );
        }
    }
}
