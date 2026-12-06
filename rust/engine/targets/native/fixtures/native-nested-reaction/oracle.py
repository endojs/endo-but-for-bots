"""Static arithmetic for input.disasm. Does not import or execute Ironhorse."""
import json

CODE = 65_536
SLOT = 256
TOP_LEVEL_DISPATCH = [0, 2, 5, 8, 9, 12, 13, 16, 68, 69, 70, 72, 73, 75]
OUTER_DISPATCH = [18, 20, 23, 26, 27, 30, 31, 34, 59, 60, 61, 63, 64, 66, 67]
INNER_FALSE_DISPATCH = [36, 38, 40, 43, 45, 47, 48, 50, 55, 57, 58]
INNER_TRUE_DISPATCH = INNER_FALSE_DISPATCH[:8] + [52, 54] + INNER_FALSE_DISPATCH[8:]

THEN = {
    "then_frame": 278_536,
    "capability_frame": 261_888,
    "capability_callback_and_home_slots": 8 * SLOT,
    "derived_promise_slots": 6 * SLOT,
    "resolving_pair_slots": 13 * SLOT,
    "reaction_slots": 6 * SLOT,
    "job_slots": 6 * SLOT,
}
JOB_FRAME = 393_752
RESOLVE_PRIMITIVE = 32_488


def chunk(body_size):
    return 16 + ((body_size + 7) // 8) * 8


script = {
    "dispatch": len(TOP_LEVEL_DISPATCH) * CODE,
    "program_invocation": 3 * CODE,
    "program_environment": 17_688,
    "outer_anonymous_function": 67_816,
    "outer_code_chunk": chunk(50),
    **THEN,
    "uncaught_throw_dispatch_credit": -CODE,
    "uncaught_throw_escape": 32_768,
}
first_job = {
    "reaction_job_frame": JOB_FRAME,
    "outer_dispatch": len(OUTER_DISPATCH) * CODE,
    "inner_anonymous_function": 67_816,
    "inner_code_chunk": chunk(23),
    "inner_one_local": 280,
    **THEN,
    "resolve_primitive": RESOLVE_PRIMITIVE,
}
script_raw = sum(script.values())
first_job_raw = sum(first_job.values())
prior_raw = script_raw + first_job_raw


def arm(inner_dispatch):
    job = {
        "reaction_job_frame": JOB_FRAME,
        "inner_dispatch": len(inner_dispatch) * CODE,
        "resolve_primitive": RESOLVE_PRIMITIVE,
    }
    raw = prior_raw + sum(job.values())
    whole, fraction = divmod(raw, CODE)
    return {
        "job": job,
        "job_raw": sum(job.values()),
        "raw": raw,
        "whole": whole,
        "fraction": fraction,
        "exact_budget": whole,
        "one_short_budget": whole - 1,
        "expected_one_short_prior_raw": prior_raw,
        "expected_one_short_prior_whole": prior_raw // CODE,
        "expected_one_short_attempted_raw": raw,
        "expected_one_short_attempted_whole": whole,
    }


false = arm(INNER_FALSE_DISPATCH)
true = arm(INNER_TRUE_DISPATCH)
assert true["raw"] - false["raw"] == 2 * CODE
print(json.dumps({
    "script": script,
    "script_raw": script_raw,
    "first_job": first_job,
    "first_job_raw": first_job_raw,
    "completion": "Throw",
    "effects": [],
    "false": false,
    "true": true,
}, indent=2))
