---
id: proxy-record-wire-boundaries
kind: hole
about: [PROXY-RECORD-HEADER-1, PROXY-RECORD-LIVE-1, PROXY-RECORD-REFERENCE-1, PROXY-RECORD-REVOKER-1, PROXY-RECORD-BOUNDS-1]
class: check-gap
status: resolved
applied: [proxy-record]
found-by: adversary-checks
evidence: [spec/holes/evidence/proxy-record/before-port.json, spec/holes/evidence/proxy-record/semantic-mutants.json, gen/proxy-record/check/adv-wire-boundaries.rs, gen/proxy-record/mutation.json]
---

# Proxy record payload and name boundaries

The first mutation run found eight surviving changes in the checks of complete headers,
reference selectors, large unsigned endowment identities and exact intrinsic name bytes.
Two more changes panicked in the original tests, which did not produce the explicit
failure verdict that the Rust mutation target requires.

## Resolution

The checks in [adv-wire-boundaries.rs](../../gen/proxy-record/check/adv-wire-boundaries.rs)
reject reserved tags and states on complete frames and reject alternate selectors on
full-width ByteOut payloads.
They round trip an intrinsic name with whitespace, a multibyte character and an interior
NUL, alongside the maximum endowment identity and output tag.
They also reject live frames whose declared reference widths exceed the available bytes.
The final mutation set replaces the two panic-inducing versions with an ASCII-only
encoder and a decoder that silently clamps widths to the available bytes.
