---
id: prototype-overrides
kind: decision
status: decided
affects: [INTRINSIC-SHAPE-1, TEST262-RUN-1]
---

# Assigning inherited methods on a descendant

## Decision

For the current PigIron lockdown profile, keep `Object.prototype.toString` as a
nonwritable, nonconfigurable data property. A strict assignment to that inherited
property on an ordinary descendant throws a guest `TypeError` and creates no own
property. Reopening a checkpoint preserves this behavior. An extensible descendant
can still define an own method explicitly with `Object.defineProperty`.

The owner selected this behavior for now. A later lockdown profile can revisit
inherited method overrides through a new decision.

## Alternatives

A later profile could install an accessor that lets assignment create an own
property on the receiver. Its descriptor on the shared prototype would then
be observable as an accessor. A separate conformance configuration could also
measure ordinary strict ECMAScript using a different primordial setup.

## Conformance consequence

The pinned Test262 `harness/sta.js` assigns to the inherited method when it defines
`Test262Error`. Run the original harness and record its exception as a harness error.
These cases stay in the selected denominator and contribute zero passing test bodies.
The [reproducer and acceptance checks](../holes/test262-prototype-overrides.md)
track the guest behavior independently of the upstream helper.
