# Native successor frontend qualification

The independently authored ten-check suite and blind implementation were paired before adversarial
checks were added.
The adjudicator matched both files byte for byte against their separately staged originals.
The code review exercised provider call ordering and Unicode flag and escape boundaries.
The check review classified survivors and supplied eleven held-out cases for grammar, work and
quota observations. [Initial check audit](initial-check-audit.md)

The adjudicator compiled three public integration targets in an isolated featureless Cargo
profile with Rust 1.91.1.
All 22 tests passed in exact-name executions.
The four-package Cargo closure consists of the unit and the local predecessor frontend,
successor matcher and predecessor matcher.
The dependency manifests, source, Cargo locks and graph locks match the reviewed main-tree
versions byte for byte. [Cargo receipt](native-cargo-receipt.json),
[dependency metadata](dependency-lock.json)

The final native mutation run exercised three mechanical edits and 58 semantic edits.
The public ledger records 49 kills, three invalid outcomes, four equivalents and five gaps
across 61 candidates, for a score of 49/54 (90.7%).
Two invalid mechanical mutations panic from decimal index overflow and capture-counter
underflow. The public run also labels `S41` invalid because the changed projection debit
prevents at least one clean verdict. The targeted held-out run distinguishes `S41`;
the main batch remains unchanged. [Classifications](classified-native.txt),
[public run](ported-mutation.txt), [targeted projection run](projection-verdict.txt)

The adjudicator reviewed the equivalence arguments and reran the auxiliary safe Rust probes
with pinned dependency and source digests.
The original passed all four probes and all five exact public gaps produced the expected
distinctions.
One probe observes a private decimal accumulator.
The other probes check projection under a controlled capacity refusal, zero fuel and ordinary
successful allocation.
The selector substitutes `usize::MAX` in temporary crates and delegates the refusal to the
actual vector reservation API.
It does not exhaust memory or cover all allocation sites.
The auxiliary observations leave the public mutation score at 49/54.
[Equivalent rulings](../../regexp-frontend-lookahead-equivalents.md),
[decimal gap](../../regexp-frontend-lookahead-decimal-saturation.md),
[allocation gaps](../../regexp-frontend-lookahead-allocation.md),
[reproduced transcript](auxiliary/reproduced-results.txt)

From the graph root at commit `ba3be8565`, run
`python3 spec/holes/evidence/regexp-frontend-lookahead-v2/auxiliary/run.py .`
to reproduce the auxiliary evidence.
The semantic edit list has the same bytes as the original native port's root-level
`extra.json`. It now lives under [auxiliary](auxiliary/extra.json).
The [port receipt](native-port-receipt.json) uses original scratch-root-relative paths.
The graph recorded a full lock with the expected five public gap warnings.
[Graph check](graph-check.txt), [lock transcript](graph-lock.txt)

The reviewed contract is the native frontend leaf.
The initial qualification covers scanner goals, admission, normalized terms and matcher-facing
projection through the two pinned native interfaces.
The [profile 44 decision](../../../decisions/regexp-guest-lookahead-development.md) and
[qualification registry](../../../registries/regexp-test262-lookahead-v2.md) record the
guest integration.
The roadmap update refreshed the scoped graph stamp and reran all 22 public checks and all 61
mutation candidates.
Every candidate reproduced its original verdict and killing checks.
The five gap rulings and four equivalence rulings carry forward.
