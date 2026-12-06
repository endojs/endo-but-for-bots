#!/usr/bin/env python3
"""Price both selected loop checks with corrected instruction widths."""

import json
from pathlib import Path

here = Path(__file__).resolve().parent
first = json.loads((here / "expected.json").read_text())
holdout = json.loads((here / "holdout.json").read_text())
unit = 65_536


def dispatched_offsets(name, first_pc, last_pc):
    rows = [
        (int(pc), opcode, operands)
        for pc, opcode, operands in (
            line.split(maxsplit=2)
            for line in (here / f"{name}.disasm").read_text().splitlines()[1:]
        )
    ]
    # VM exec_new_property_at consumes two operands and advances three bytes,
    # while disassemble() emits a phantom instruction at pc + 1 here.
    by_pc = {pc: (opcode, operands) for pc, opcode, operands in rows}
    operand_rows = {pc + 1 for pc, opcode, _ in rows if opcode == "new_property_at"}
    assert all(by_pc[pc] == ("integer", "[00]") for pc in operand_rows
               if first_pc <= pc <= last_pc)
    return [pc for pc, _, _ in rows if first_pc <= pc <= last_pc and pc not in operand_rows]


root = [
    pc for pc in dispatched_offsets("fulfill", 0, 172)
    if not (25 <= pc <= 73 or 118 <= pc <= 166)
]
first_job = dispatched_offsets("fulfill", 25, 73)
inc = dispatched_offsets("child", 70, 86)
resumed = [
    pc for pc in dispatched_offsets("child", 333, 479)
    if pc not in (335, 336) and not 417 <= pc <= 465
]
counts = tuple(map(len, (root, first_job, resumed, inc)))
assert counts == (40, 26, 51, 10)

residual = sum(first["residual_components"].values()) + 2 * (48 + 16_384) + (256 + 280)


def predict(case, prior_phase, attempted_phase):
    budget = case["budget_whole"]
    iteration = case["failing_iteration"]
    base = sum(counts) + (iteration - 1) * 26
    prior, attempted = base + prior_phase, base + attempted_phase
    prior_raw, attempted_raw = prior * unit + residual, attempted * unit + residual
    assert prior_raw // unit <= budget < attempted_raw // unit
    assert prior // 4096 == attempted // 4096
    return {
        "budget_whole": budget,
        "loop_iterations": case["loop_iterations"],
        "failing_iteration": iteration,
        "site": case["site"],
        "dispatch_ordinal": attempted,
        "last_settled_dispatch_ordinal": prior,
        "attempted_raw": attempted_raw,
        "attempted_whole": attempted_raw // unit,
        "last_settled_raw": prior_raw,
        "settled_delta_raw": attempted_raw - prior_raw,
    }


print(json.dumps({
    "dispatches_before_first_loop_test": sum(counts),
    "loop_residual_raw": residual,
    "first_run_reconstruction": predict(first, 0, 11),
    "holdout_prediction": predict(holdout, 17, 26),
}, indent=2))
