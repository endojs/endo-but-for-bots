---
affects:
  - IH-U8H-RESUME-1
  - IH-U8H-SEM-1
  - IH-U8H-WORK-1
---

# Native Uint8Array hardening vector packet

## Execution profile

Call the VM-provided native `harden(view)` directly from strict Script.
Use Rust 1.91.1, native release, the `consensus` feature for software Math,
`ironhorse-meter-U1`, snapshot container 26, VM row schema 6 and store schema 38.
The SQLite configuration uses bundled SQLite 3.45.0 through rusqlite 0.31, WAL,
`synchronous=FULL`, one million slots, and 256 MiB of chunks.
Start with a dispatch bound of one billion steps, a receipt bound of one billion computrons
and 1,024-computron periodic meter checks.
Record configured bounds and effective limits for each run.
Record the guest work as raw 16.16 units and the host delivery receipt as whole computrons.
Keep the dispatch limit and periodic check interval fixed during receipt-budget trials.
A candidate with different charges needs an explicitly versioned schedule and a reviewed rerun
of the vectors.

## Harness interface

An adapter seeds a fixture, evaluates a strict Script to completion, and returns the completion,
remaining budget, charged fuel and phase-scoped operation counters.
For SQLite it can explicitly checkpoint, close, restore the committed heap in a new
process and rerun the input with caller-supplied dispatch and fuel limits.
Report resource faults separately from assertion failures and report missing probes as holes.
Use guest-visible assertions for state and a phase boundary around native hardening for host
work counters.
Report matched empty-delivery overhead and preserve the unadjusted receipts.
Collect allocation, seed, checkpoint and reopen observations independently.

## Fixtures and observations

- **SEM** — Use 8-byte, 1 MiB and 100 MiB views.
  Test full-buffer views and 8-byte subviews of a 100 MiB buffer.
  Alias the first and last byte with short views, using a nonzero buffer offset for the last.
  Place the 8-byte subview at offset 4096 and start an alias at offset 4095 that covers
  both endpoints of that subview.
  For each geometry, use a view with only indexed own properties and a view with ordinary own
  string and symbol properties that reference a shared graph.
  Include a cycle, an enumerable writable configurable data edge, and one accessor whose
  getter and setter each increment a counter if called.
  Record indexed and ordinary descriptors before hardening, then require the returned view to
  be identical, nonextensible and unable to accept a new ordinary property.
  Require frozen descendants, preserved sharing and cycles, fixed ordinary data descriptors,
  preserved getter and setter identities and accessor enumerability, frozen accessor
  functions, and zero getter and setter counters.
  Require unchanged indexed descriptors and endpoint values immediately after hardening.
  Write distinct values at each endpoint through each view in turn and read them through
  the other view at the corresponding offsets.
  A second harden returns the same view and leaves the descriptors and alias writes intact.
- **WORK** — For each SEM geometry run an empty ordinary graph and the same fixed expando
  graph using sparsely marked and densely populated backings wherever both are supported.
  For sparse population, write a nonzero marker every 4 KiB before the measured delivery.
  For dense population, fill every byte before that delivery.
  For each fixed graph, require equal hardening fuel across geometries and populations,
  zero indexed key enumerations, materializations and name-table additions, zero indexed
  payload reads or backing traversal, and no size-dependent scratch allocation.
  Vary only the number of ordinary edges as a positive control and require traversal and
  charged fuel to increase.
  Report logical payload operations independently of physical SQLite I/O and wall time.
- **RESUME** — Stage each SEM fixture as a committed seed with markers and aliases in guest
  state, then close it.
  Compare a successful uninterrupted delivery against a successful fresh-process delivery
  from a distinct copy of the same closed seed.
  Require identical SEM observations and equal hardening fuel and WORK counters.
  Use the successful whole-computron receipt as the exact input fuel allowance.
  Execute with one whole computron less and require fuel exhaustion.
  Discard the attempted live state and restore the committed seed in a fresh process.
  Verify from a separate restore that descendants can still be changed and aliases still work.
  Retry at the exact allowance from the restored seed.
  Explicitly checkpoint one successor and confirm its reopened state passes the SEM observations.
  Use work counters or a private observation from the failed attempt to confirm that it
  reached partial ordinary traversal.
