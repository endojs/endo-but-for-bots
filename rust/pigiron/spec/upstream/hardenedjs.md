---
id: hardenedjs
kind: upstream
source: hardenedjs-site:src/content/docs/index.md
section: Mechanisms
lines: 27-53
sha256: faeff0efd7a598bf107fd9e9ef7577630580623af0e690ae68945a77e325384c
affects: [realm, heap]
---

Lockdown, compartments, and harden define the confinement model.
Compartments isolate global objects, lexical scopes, and evaluators while sharing
hardened intrinsics. PigIron's first profile limits source-string evaluation to
pre-admitted artifacts and specifies its exotic hardening policies in the realm decision.
[Read the primary source.](https://hardenedjs.org/)
