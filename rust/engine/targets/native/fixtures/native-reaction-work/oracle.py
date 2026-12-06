"""Static arithmetic for input.disasm. Does not import or execute Ironhorse."""
import json

CODE = 65_536
SLOT = 256
TOP_LEVEL_DISPATCH = [0, 2, 5, 8, 9, 12, 13, 16, 41, 42, 43, 45, 46, 48]
ARROW_DISPATCH_FALSE = [18, 20, 22, 25, 27, 29, 30, 32, 37, 39, 40]
ARROW_DISPATCH_TRUE = ARROW_DISPATCH_FALSE[:8] + [34, 36] + ARROW_DISPATCH_FALSE[8:]
BODY_SIZE = 23

script = {
    "dispatch": len(TOP_LEVEL_DISPATCH) * CODE,
    "program_invocation": 3 * CODE,
    "program_environment": 17_688,
    "anonymous_function": 67_816,
    "function_code_chunk": 16 + ((BODY_SIZE + 7) // 8) * 8,
    "one_function_local": 280,
    "then_frame": 278_536,
    "capability_frame": 261_888,
    "capability_callback_and_home_slots": 8 * SLOT,
    "derived_promise_slots": 6 * SLOT,
    "resolving_pair_slots": 13 * SLOT,
    "reaction_slots": 6 * SLOT,
    "job_slots": 6 * SLOT,
    "uncaught_throw_dispatch_credit": -CODE,
    "uncaught_throw_escape": 32_768,
}

def arm(arrow_dispatch):
    job = {
        "reaction_job_frame": 393_752,
        "arrow_dispatch": len(arrow_dispatch) * CODE,
        "resolve_primitive": 32_488,
    }
    raw = sum(script.values()) + sum(job.values())
    whole, fraction = divmod(raw, CODE)
    return {
        "job": job,
        "job_raw": sum(job.values()),
        "raw": raw,
        "whole": whole,
        "fraction": fraction,
        "exact_budget": whole,
        "one_short_budget": whole - 1,
        "expected_one_short_attempted_raw": raw,
        "expected_one_short_attempted_whole": whole,
    }

false = arm(ARROW_DISPATCH_FALSE)
true = arm(ARROW_DISPATCH_TRUE)
assert true["raw"] - false["raw"] == 2 * CODE
print(json.dumps({
    "script": script,
    "script_raw": sum(script.values()),
    "completion": "Throw",
    "effects": [],
    "false": false,
    "true": true,
}, indent=2))
