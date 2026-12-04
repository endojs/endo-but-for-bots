---
id: array-search-admission
kind: decision
status: decided
affects: [ARRSEARCH-INTRINSIC-1, ARRSEARCH-ENTRY-1, ARRSEARCH-VISIT-1, ARRSEARCH-WORK-1, ARRSEARCH-REPLAY-1]
---

# Reuse live Array traversal for native search

## Decision

Keep a synchronous cursor in the VM and share reduction's receiver boxing,
length capture and generic point-access paths.
This admits borrowed calls and permits arbitrary guest code during length
conversion and live property walks.
Use the inherited ordinary call and metered equality paths.
Implement SameValueZero through the strict equality path with the additional
Number NaN match and preserve the same non-Number comparison and validation costs.

Reflect.apply can call the search methods through its existing argument-list
preparation, whose eager Get sequence and list ceiling concern that separate
operation.
Search inside the method is bounded by the captured array-like length and the
per-step grant, with a different set of observable property operations.
The search method's receiver therefore uses the live array-like traversal
instead of Reflect.apply's argument-list allocation.

The successor must have an exact opt-in manifest and delivery tuple before
persistent runtime use.
The [qualification registry](../registries/array-search-qualification.md)
records candidate charges and the routes needed to qualify the eventual
admission.
Profile, wire, checkpoint, schedule and manifest assignments are outside this
decision.

## Alternatives

An indexed snapshot would require work and memory before the first match and
would hide the effects of earlier getters on later reads.
A sparse key walk would omit holes seen by includes and alter has and get trap
observations on ordinary and inherited proxies.
A separate unmetered host comparison could make repeated wide String or BigInt
comparisons consume substantial work behind a fixed index charge.
