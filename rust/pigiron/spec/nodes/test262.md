---
id: test262
kind: behaviour
depends: [language, aot, realm, turn, browser]
---

# Strict ECMAScript conformance

## Contract

The conformance runner inventories the pinned official Test262 corpus and records a disposition
for each file and execution variant.
A run identifies the corpus revision, language and lockdown profiles, selector revision, engine
build, host target, selected paths and exclusions.
An in-scope feature awaiting implementation counts against release conformance.

```ts
export type CaseResult =
  | 'passed' | 'failed' | 'unimplemented' | 'harness-error'
  | 'timed-out' | 'excluded' | 'unclassified';
```

## Requirements

- **TEST262-SELECT-1** — Select the strict Script variants for ES2025 grammar and standard
  built-ins by default. Read flags, features, includes and negative phase/type at the pinned
  revision. Process raw tests without rewriting when their as-written semantics apply.
  Exclude non-strict-only and Module variants, fixtures as standalone tests, later proposals,
  and host features outside the profile under named rules with accountable counts.
  A test requiring mutable primordial descriptors may need a per-case lockdown exclusion.
  Preserve applicable tests in the same directory or with the same feature.
  A Script-profile-specific exact exclusion applies only to a matching path, variant,
  explicit profile number, and original source digest.
  Unknown metadata or uncertain applicability requires review.
  Implementation failures cannot justify an exclusion.
- **TEST262-RUN-1** — Run each selected variant in a fresh PigIron Realm using the actual
  compiler, verifier and runtime for its target. Load harness includes in the prescribed order
  and retain source line endings. Execute a strict variant with the prescribed directive.
  Raw tests use the upstream raw conventions. Require exact negative phase and exception type.
  A compiler reporting an unsupported construct cannot satisfy a negative case.
  Use the official async completion protocol. A quiescent vat with a missing completion
  signal remains incomplete. An infrastructure or harness failure cannot pass the test.
- **TEST262-REPORT-1** — Report native and browser totals by outcome, feature and variant,
  with individually reproducible failures. A release requires all selected variants to pass,
  zero unclassified cases, and a reviewed exclusion ledger.
  Report an explicitly named development shard separately from the release denominator.
  A separately requested own-method diagnostic may attempt every selected variant with
  the pinned `sta.js` assignment replaced by explicit definition of the same own method.
  Use the original selection and report only diagnostic outcomes, without qualifying the
  target or changing the original-harness release gate.
  Keep orthogonal persistence, metering, authority and cold I/O acceptance under their
  PigIron requirements; Test262 supplies language conformance evidence.

## Vectors

- **TEST262-SELECT-1** — Select a default strict variant and an onlyStrict case.
  Exclude only the sloppy-only or module variant when its metadata requires that.
  A failing strict Array or Promise case stays in the denominator.
  Inject an unknown flag and require an unclassified case until reviewed.
  Compare the profile 62 inventory with default and profile 61 inventories to confirm the
  23 reviewed strict variants are the only profile-specific exclusions.
  Change a per-case digest in an isolated selector copy and require the corresponding case
  to remain selected.
  Alter the pinned corpus in a separate copy and require rejection.
- **TEST262-RUN-1** — Run a strict delete-identifier parse negative and a Promise async case.
  An error from an unavailable compiler feature, the wrong error phase or type, and early
  process termination before async completion each fail the expected outcome.
  A fresh second test cannot observe bindings left by the first.
- **TEST262-REPORT-1** — Omit a selected case from a shard and remove the runner's completion
  record for another. Both remain visible as unexecuted or incomplete in release reporting.
  Repeat the same pinned selection on native and browser.
  Run the full-selection diagnostic and compare its attempted IDs with the original
  selection. Require separate report fields and an exit status based on diagnostic
  outcomes. Reject invocations that combine this mode with inventory, a shard or a case.

## Decisions

- [Profile and source admission](../decisions/aot-artifact.md)
- [Hardened environment](../decisions/realm-capabilities.md)
- [Upstream test interpretation](../upstream/test262-interpretation.md)

## Open questions

Engineering maintains the per-case lockdown exceptions and the reviewed ES edition feature
mapping as the upstream suite changes.
