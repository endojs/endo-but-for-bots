#!/usr/bin/env python3
"""Derive the first unaffordable check from frozen bytecode and U1 weights."""

from pathlib import Path
import json

FIXTURE = Path(__file__).resolve().parent
UNIT = 65_536
ITERATIONS = 4096
BUDGET = 19_723
INTERIOR_ITERATION = 751  # One-based


def instructions(name):
    return {
        int(pc): (opcode, bytes.fromhex(operands.strip("[]").replace(",", "")))
        for pc, opcode, operands in (
            line.split(maxsplit=2)
            for line in (FIXTURE / f"{name}.disasm").read_text().splitlines()[1:]
        )
    }


def interval(code, first, last):
    return [pc for pc in code if first <= pc <= last]


child = instructions("child")
fulfill = instructions("fulfill")

# The outer Script defines, but does not dispatch, the two arrow bodies.
root = [pc for pc in fulfill if not (25 <= pc <= 73 or 118 <= pc <= 166)]
first_job = interval(fulfill, 25, 73)
inc = interval(child, 70, 86)
resumed = [
    pc for pc in interval(child, 333, 479)
    if pc not in (335, 336) and not 417 <= pc <= 465
]
prefix = sum(map(len, (root, first_job, resumed, inc)))
assert (len(root), len(first_job), len(resumed), len(inc), prefix) == (40, 27, 52, 10, 129)

assert child[483] == ("integer_2", ITERATIONS.to_bytes(2, "little"))
op, offset = child[518]
assert op == "branch"
loop_head = 518 + 2 + int.from_bytes(offset, "little", signed=True)
assert loop_head == 481
read = interval(child, 103, 112)
loop = interval(child, loop_head, 502) + read + interval(child, 504, 518)
assert len(loop) == 26
assert [(pc, loop.index(pc) + 1) for pc in (502, 112, 518)] == [
    (502, 11), (112, 17), (518, 26),
]
assert child[502][0] == "run_1" and child[112][0] == "end"

# Residual subtotals through the first write of witness, from U1 and the
# native paths. Use a bounded supplement for compact local/property/array
# bookkeeping (see README.md).
slot = 256
components = {
    "program": 3 * UNIT + 17_688,
    "resolve_static": 3 * (377_112 + 261_888 + 27 * slot + 32_488),
    "then": 3 * (278_536 + 261_888 + 39 * slot),
    "function_definition": 3 * (67_816 + 72),
    "reaction_frames_and_resume": 2 * 393_752 + UNIT,
    "gate_and_first_handler_settlement": 2 * 32_488 + 6 * slot,
    "array_to_emit": 2 * (16_896 + 280_320 + 24 + 16_384 + 16_408),
}
residual_lower = sum(components.values())
residual_upper = residual_lower + 7 * UNIT
before = prefix + (INTERIOR_ITERATION - 1) * len(loop)
failed = before + loop.index(502) + 1
prior_low, prior_high = before * UNIT + residual_lower, before * UNIT + residual_upper
attempt_low, attempt_high = failed * UNIT + residual_lower, failed * UNIT + residual_upper

assert prior_high // UNIT <= BUDGET < attempt_low // UNIT
assert before // 4096 == failed // 4096  # No periodic check in the gap.
assert 1 < INTERIOR_ITERATION < ITERATIONS

print(json.dumps({
    "budget_whole": BUDGET,
    "loop_iterations": ITERATIONS,
    "failing_iteration": INTERIOR_ITERATION,
    "dispatch_ordinal": failed,
    "last_settled_dispatch_ordinal": before,
    "site": {"entry": "child", "pc": 502, "kind": "call-entry"},
    "attempted_raw_min": attempt_low,
    "attempted_raw_max": attempt_high,
    "last_settled_raw_min": prior_low,
    "last_settled_raw_max": prior_high,
    "settled_delta_raw": (failed - before) * UNIT,
    "residual_components": components,
    "residual_raw_min": residual_lower,
    "residual_raw_max": residual_upper,
}, indent=2))
