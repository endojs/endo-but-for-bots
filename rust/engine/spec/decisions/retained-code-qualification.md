---
id: retained-code-qualification
kind: decision
status: decided
affects: [IH-ARR-ATTR-1, IH-ARR-SOURCE-1, IH-U8H-SEM-1, IH-U8H-WORK-1, IH-U8H-RESUME-1, native-delivery-accounting, native-delivery, native-publication, native-selective-wake, native-durable-map, native-verified-artifact, native-compartment-restart]
sources: [specgraph, ironhorse-baseline]
---

# Retained-code qualification version 1

## Decision

A release tuple can earn retained-code integration qualification by retaining existing
implementation and collecting independent checks against a reviewed contract.
The tuple binds the base and candidate source, compiler, features, schedule and format versions,
bounds, graph, recipes, cases, binary and dependency digests.

1. Inventory affected source and record inherited implementation provenance and inherited
   witness results.
2. Review and freeze the contract, vector packet and harness interface.
   Record the packet digest, then give only that packet to a check author in a clean
   environment without source, history, existing tests or implementation reports.
   Record the check author's identity and first submission digest before revealing the
   implementation.
3. Integrate and run exact named checks, recording independent verdicts separately from
   inherited provenance.
   A distinct adversarial reviewer confirms both ownership coverage and assertion failure
   when an alleged work optimization still scans indexed keys or when hardening skips an
   ordinary descendant.
4. A separate adjudicator resolves adverse findings, verifies prerequisite evidence and
   records a scoped disposition.
   Only a current, complete run with passing witnesses, reviewed adverse evidence and
   closed blocking holes earns qualification.

## Alternatives

An alternative is generated-unit qualification with a blind implementer and blind check
author, followed by the pinned tool's lock process.
The retained route preserves working production code and keeps its ancestry auditable.
Generated-unit locks apply to generated files and dependencies.
The integrated evidence manifest carries retained-code results independently.
A blind-generation claim requires the original submissions and isolation of both blind roles.
This decision applies only to IronHorse.
