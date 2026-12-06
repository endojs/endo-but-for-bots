---
id: native-compartment-restart-witness
kind: hole
about: [native-compartment-restart]
found-by: spec-author
class: check-gap
status: open
evidence: [spec/registries/native-code-restart-vectors.md]
---

# Combined execution state needs a native consumer witness

The retained carry suites exercise promises, async frames, proxies and compartment behavior
in component tests. Establish R1, R2 and F1 together across the native consumer's durable
publication boundary. Compare exact observable traces, authority, continuation validation,
raw and whole fuel and failed-input recovery in fresh-process and warm controls.
