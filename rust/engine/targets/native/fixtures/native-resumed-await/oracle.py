"""Price the resumed delivery using artifacts.disasm and the U1 schedule."""
import json

CODE = 65_536
SLOT = 256
INPUT_THROUGH_RUN = [0, 2, 3, 6, 9, 10, 12]
INPUT_AFTER_RUN = [14, 15]
RESUMED_BODY = [85, 89, 92, 93]

script = {
    "dispatch": len(INPUT_THROUGH_RUN + INPUT_AFTER_RUN) * CODE,
    "program_invocation": 3 * CODE,
    "program_environment": 17_688,
    "pending_resolver_queue_slots": 6 * SLOT,
    "pending_resolver_settlement": 32_488,
}
job = {
    "reaction_job_frame": 393_752,
    "async_resume_frame": 65_536,
    "dispatch": len(RESUMED_BODY) * CODE,
    "async_step_settle": 0,
    "result_promise_settlement": 32_488,
}

script_raw = sum(script.values())
job_raw = sum(job.values())
raw = script_raw + job_raw
whole, fraction = divmod(raw, CODE)
print(json.dumps({
    "script": script,
    "pending_resolver_settled_raw": script_raw - len(INPUT_AFTER_RUN) * CODE,
    "script_raw": script_raw,
    "job": job,
    "job_raw": job_raw,
    "raw": raw,
    "whole": whole,
    "fraction": fraction,
    "exact_budget": whole,
    "one_short_budget": whole - 1,
    "expected_one_short_attempted_raw": raw,
    "expected_one_short_attempted_whole": whole,
    "expected_one_short_prior_raw": script_raw,
    "one_short_remaining": 0,
    "completion": "Return",
    "effects": [],
    "probe_bytes": [7],
}, indent=2))
