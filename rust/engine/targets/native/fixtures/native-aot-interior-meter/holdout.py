#!/usr/bin/env python3
"""Target the backward-branch check using compiler-only loop arithmetic."""

import json
from pathlib import Path

here = Path(__file__).resolve().parent
first = json.loads((here / "expected.json").read_text())
unit = 65_536
iteration = 1_751
budget = 45_735
# The original prediction missed the delivery-relative count by two.
# Widen the prefix count accordingly. The target PC, debit spacing, and
# budget choice use the disassembly and audited schedule totals below.
prefix_min, prefix_max = 127, 129
prior_phase, failed_phase = 17, 26
base = (iteration - 1) * 26
prior_min, prior_max = prefix_min + base + prior_phase, prefix_max + base + prior_phase
attempt_min, attempt_max = prefix_min + base + failed_phase, prefix_max + base + failed_phase

# Refine the residual model with the explicitly omitted allocation charges:
# two fresh compact [byte] array literals, plus the first write of witness.
# Allow two whole units above the revised subtotal for other prefix costs.
array_item_growth = 32 + 16
array_item_definition = 16_384
witness_creation = 256 + 280
residual_min = first["residual_raw_min"] + (
    2 * (array_item_growth + array_item_definition) + witness_creation
)
residual_max = residual_min + 2 * unit
assert (prior_max * unit + residual_max) // unit <= budget
assert budget < (attempt_min * unit + residual_min) // unit
assert prior_min // 4096 == attempt_max // 4096

print(json.dumps({
    "budget_whole": budget,
    "loop_iterations": first["loop_iterations"],
    "failing_iteration": iteration,
    "site": {"entry": "child", "pc": 518, "kind": "backward-branch"},
    "dispatch_ordinal_min": attempt_min,
    "dispatch_ordinal_max": attempt_max,
    "last_settled_dispatch_ordinal_min": prior_min,
    "last_settled_dispatch_ordinal_max": prior_max,
    "attempted_raw_min": attempt_min * unit + residual_min,
    "attempted_raw_max": attempt_max * unit + residual_max,
    "last_settled_raw_min": prior_min * unit + residual_min,
    "last_settled_raw_max": prior_max * unit + residual_max,
    "settled_delta_raw": (failed_phase - prior_phase) * unit,
    "residual_raw_min": residual_min,
    "residual_raw_max": residual_max,
}, indent=2))
