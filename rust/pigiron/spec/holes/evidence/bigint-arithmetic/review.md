# Native arithmetic review

An independent check writer produced seven native tests.
The separate code reviewer used Python arbitrary-precision integers to verify
233,652 native operation calls on 38,942 operand pairs and 360,000 scalar preflights.
The corpus included dense operands through 1,024 limbs and uneven operands through 12,000.
The reviewer checked results, canonical signs, exact debits, shortfalls and scratch bounds
on Rust 1.91.1 with overflow checks enabled.

The initial mutation run killed 26 of 48 changes.
Eight additional native tests detected 13 changes that the first suite missed.
An independent adjudicator reviewed each repaired gap and each of the nine equivalent
survivors against the contract.
All fifteen tests passed with empty crate features.
The [Cargo receipt](native-cargo-receipt.json) identifies the tested binaries and sources.
The [classifications](classification.txt) explain the observable behavior of each survivor.

This evidence covers arithmetic with caller-provided storage.
Guest BigInt syntax, value representation, checkpoint identity, metering integration
and native Test262 execution have separate obligations in the integration roadmap.
