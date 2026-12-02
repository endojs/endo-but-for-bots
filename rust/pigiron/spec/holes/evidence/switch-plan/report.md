# Switch-plan check port

The original graph check passed 11 tests, and the wide-input port brought the suite to 14.
The [complete port check](port-check.txt) passed 21 tests.
The wide Rust file is byte-for-byte identical to the supplied probe.
The six bounded-memory checks preserve the independent fixtures, memory budgets and expected
outcomes.
The host reports an invalid probe result or an unrelated trap as a tool failure.
It reports observable contract failures, including a wrong step count or duplicate index,
as assertion failures.

The [original campaign](before-port.json) ran all 46 [semantic variants](semantic-mutants.json).
It recorded 26 assertion kills and 20 survivors.
The [wide-only campaign](wide-port-replay.txt) recorded 38 kills and eight survivors.
The current ruling classifies S42 as unpromised.
It computes the actual step count and rounds only the reservation up by at most one slot.
The contract leaves that reservation upper bound unspecified, so the extra slot can change
a result to `Capacity` at an exact allocator limit.
S12 computes the wrong total when a default exists, which violates SWITCH-PLAN-WORK-1.
The [complete campaign](port-replay.txt) recorded 45 named assertion failures, including
the six resource variants and the downstream compiler verdict for S45.
It reported zero invalid variants or timeouts, with S42 the only survivor.

| Retained Cargo check | Primary baseline survivors rejected by the check |
| --- | --- |
| `adv-wide-switch-plan::reports_second_default_past_the_small_index_boundary` | S06, S08 |
| `adv-wide-switch-plan::keeps_full_width_mixed_addresses` | S06, S07, S08, S18, S19, S20, S24, S26, S35, S40, S44, S46 |
| `adv-wide-switch-plan::each_owned_plan_can_be_borrowed_repeatedly_after_its_input_drops` | S46 |
| `adv-switch-plan-resources::reserves_the_actual_step_count_with_a_default` | S12 |
| `adv-switch-plan-resources::reservation_failure_returns_capacity_for_a_large_plan` | S13 |
| `adv-switch-plan-resources::reports_duplicate_default_when_output_allocation_would_fail` | S14 |
| `adv-switch-plan-resources::plans_within_a_budget_that_cannot_hold_an_input_clone` | S15 |
| `adv-switch-plan-resources::plans_within_a_budget_that_cannot_hold_staged_case_indices` | S16 |
| `adv-switch-plan-resources::reserves_before_the_first_output_write` | S43 |
| `adv-switch-plan-resources::step_enum_supports_downstream_exhaustive_matches` | S45, downstream compile mismatch |

## Repeating the evidence

Run from `rust/pigiron` with the pinned workflow and Rust 1.91.1.
The resource checks also require the `wasm32-unknown-unknown` standard library for that
toolchain and Node, verified with v22.23.4.
If the Rust target is missing, install it with
`rustup target add --toolchain 1.91.1 wasm32-unknown-unknown`.

```sh
evidence=spec/holes/evidence/switch-plan
node .specgraph/workflow/tools/specgraph.ts --root . check switch-plan --allow-unlocked-changes
python3 "$evidence/replay-pairs.py"
```

The [paired replay](paired-replay.txt) compares the unchanged crate to each stated variant.
For the wide probes, it records test harness exit statuses and verifies the named assertion result.
For the six resource variants, it runs the original independent probe with the graph's pinned
compiler.
A 256-page control checks each fixture with ample memory, and a fresh memory instance applies
the recorded cap.
The probes distinguish the six concrete allocation variants.
The general work and storage bounds still require source review.

The replay also compiles the original library and S45 library, then compiles the same
[downstream exhaustive match](step-contract.rs) against both.
The original downstream compilation succeeds and S45 fails with E0004 for `Step::Extension`.
The Cargo integration test reports that expected diagnostic as a named assertion failure
after the main suite and mutated library have compiled.
The raw compiler diagnostic identifies the source of the failure separately from runtime assertions.

The historical [original check](independent-original.txt), [12-variant run](independent-mutants.txt),
[classified baseline](before-port.txt) and [independent resource results](independent-resources/results.txt)
retain the supplied review logs.
The [paired replay](paired-replay.txt) preserves both compiler exit statuses and the full
S45 diagnostic.

Run the full port campaign with the following command.
It updates the current unit's `mutation.json`.

```sh
node .specgraph/workflow/tools/specgraph.ts --root . mutate switch-plan \
  --extra "$evidence/semantic-mutants.json" --rerun --jobs 4
```
