---
id: prototype-overrides
kind: decision
status: needs-owner
affects: [INTRINSIC-SHAPE-1, TEST262-RUN-1]
---

# Assigning inherited methods on a descendant

## Decision

The current manifest specifies frozen data properties on the shared Object prototype.
The upstream Test262 support file `harness/sta.js` assigns to an inherited
`toString` while defining its error helper.
PigIron raises a strict-mode TypeError before the test body can run.
The [reproducer](../holes/test262-prototype-overrides.md) records the public behavior.

## Alternatives

- Install SES-style override accessors for selected methods.
  Assignment on a descendant can create its own method while the shared intrinsic stays frozen.
  This changes the observable own descriptor on the shared prototype.
- Keep the data descriptors and adapt the harness assignment only.
  Record the adaptation and its upstream revision in each conformance report.
- Keep the data descriptors and upstream harness, report the hardened configuration's
  incompatibility, and measure ordinary strict ECMAScript conformance separately.

The owner determines which compatibility behavior the release exposes.
