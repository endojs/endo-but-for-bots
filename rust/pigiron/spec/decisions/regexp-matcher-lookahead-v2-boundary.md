---
id: regexp-matcher-lookahead-v2-boundary
kind: decision
target: rust
status: convention
affects: [regexp-matcher-lookahead-v2]
sources: [upstream:ecma262-regexp-pattern, upstream:ecma262-regexp-compile, upstream:ecma262-regexp-execution]
---

# Successor matcher boundary and debit schedule

## Decision

Expose the successor as a closed Rust unit called through typed values by trusted native code.
Validate the guest-derived contents at that interface.
Reuse the locked v1 value types and provider trait, and give the successor separate term,
event, meter, compiled program, prepared input and result types.
An injected Unicode 16 provider implements the same trait, so the library does not add a
case-table dependency.

Keep the v1 deterministic debit schedule on the shared normalized domain.
Charge a unit per reference validation, assertion entry, discarded assertion choice,
assertion resolution, reference slot read and compared reference pair.
Check assertion-local choice operations against one attempt-wide choice ceiling.
Limit suspended and active continuations as one logical state, plus a separate frame ceiling.
These limits permit nested assertion execution without either a second work balance or a
per-assertion allowance for additional pending choices.

Frontend parsing and verification own strict grammar, eligibility of decimal escapes,
normalization, and deferral decisions before invoking this interface.
A separate frontend roadmap must decide parser changes, admission routing and evidence.
Guest lastIndex, result projection, wire and runtime fuel mapping are later integration work.

## Alternatives

Reusing v1 terms and events would require changing locked enum variants or an extensibility API
and would obscure whether a caller can supply or meter the new terms.
Splitting the choice ceiling by scope would multiply the maximum pending choices by nesting depth.
A flat debit for assertion success would hide the number of choices discarded on that path.
Charging backreferences by source units would change costs when a Unicode character takes two units.
