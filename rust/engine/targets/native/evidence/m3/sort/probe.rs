//! Diagnostic for default array sorting in strict native deliveries.
#![cfg(feature = "native-delivery")]
#![forbid(unsafe_code)]

use endo::ironhorse_delivery::{DeliveryMachine, Limits, Program};
use ironhorse_snapshot::store::MemoryStore;

const BUDGET: u64 = 1_000_000_000;
const COUNTS: [usize; 2] = [64, 256];
const LENGTHS: [usize; 3] = [1, 64, 4096];
const MEASURED: [(&str, &str); 2] = [
    ("sort", r#""use strict"; globalThis.result = input.sort();"#),
    (
        "toSorted",
        r#""use strict"; globalThis.result = input.toSorted();"#,
    ),
];

#[test]
fn native_sort_probe() {
    let mut seeds = Vec::new();
    for count in COUNTS {
        for units in LENGTHS {
            let prefix = "p".repeat(units - 1);
            seeds.push((
                format!("seed-{count}-{units}"),
                format!(
                    r#""use strict";
                    globalThis.count = {count};
                    globalThis.input = [];
                    globalThis.lower = "{prefix}a";
                    globalThis.upper = "{prefix}b";
                    for (let i = 0; i < count; i++) {{
                        input[i] = i % 2 === 0 ? upper : lower;
                    }}
                    "#,
                ),
                count,
                units,
            ));
        }
    }
    let readbacks = [("read-sort", false), ("read-toSorted", true)].map(|(name, copy)| {
        (
            name,
            format!(
                r#""use strict";
                let ok = Array.isArray(globalThis.result) &&
                    ((result !== input) === {copy}) &&
                    input.length === count && result.length === count;
                for (let i = 0; ok && i < count; i++) {{
                    const sorted = i < count / 2 ? lower : upper;
                    const original = i % 2 === 0 ? upper : lower;
                    ok = result[i] === sorted && input[i] === ({copy} ? original : sorted);
                }}
                emit(new Uint8Array([ok ? 1 : 0]));
                "#,
            ),
        )
    });
    let mut entries = MEASURED.to_vec();
    entries.extend(
        seeds
            .iter()
            .map(|(name, source, _, _)| (name.as_str(), source.as_str())),
    );
    entries.extend(
        readbacks
            .iter()
            .map(|(name, source)| (*name, source.as_str())),
    );
    let program = || Program::compile(&entries, 7).expect("compile verified strict entries");
    let limits = Limits::default();

    for (seed, _, count, units) in &seeds {
        for ((method, _), (readback, _)) in MEASURED.iter().zip(&readbacks) {
            let mut machine =
                DeliveryMachine::create(MemoryStore::new(), program(), limits, b"").unwrap();
            machine.deliver(1, seed, BUDGET).unwrap();
            machine.publish([1; 16], b"seed").unwrap();
            let mut machine =
                DeliveryMachine::resume(machine.into_store(), program(), limits).unwrap();

            let receipt = machine.deliver(2, method, BUDGET).unwrap();
            assert_eq!(receipt.whole, receipt.raw >> 16);
            assert_eq!(receipt.remaining, BUDGET - receipt.whole);
            machine.publish([2; 16], b"measurement").unwrap();

            machine.deliver(3, readback, BUDGET).unwrap();
            machine.publish([3; 16], b"readback").unwrap();
            let outputs: Vec<_> = machine
                .committed()
                .unwrap()
                .pending
                .into_iter()
                .flat_map(|batch| batch.effects.into_iter().map(|effect| effect.bytes))
                .collect();
            assert_eq!(outputs, [vec![1]], "{method} count={count} units={units}");
            let marker = outputs[0][0];
            println!(
                "SORT1 {{\"method\":\"{method}\",\"count\":{count},\"units\":{units},\"raw\":{},\"whole\":{},\"remaining\":{},\"budget\":{BUDGET},\"marker\":{marker}}}",
                receipt.raw, receipt.whole, receipt.remaining
            );
        }
    }
}
