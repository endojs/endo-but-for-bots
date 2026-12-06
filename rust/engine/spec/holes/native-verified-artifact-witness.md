---
id: native-verified-artifact-witness
kind: hole
about: [native-verified-artifact]
found-by: spec-author
class: check-gap
status: open
evidence: [spec/registries/native-code-restart-vectors.md]
---

# Portable verification and grant isolation need independent witnesses

The M3 fixture path establishes internal entry compatibility and refuses an attached runtime
compiler. Establish A1 and A2 with independently generated canonical bytes and malformed
fixtures, a bounded verifier and trusted source mappings with compartment-specific grants.
Run the restored executable with no available compiler. Record coverage against
applicable Test262 and the legacy runtime source regressions.
