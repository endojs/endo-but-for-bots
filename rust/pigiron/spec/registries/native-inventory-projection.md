---
id: native-inventory-projection
kind: registry
target: rust
depends: [native-inventory-bookmarks, native-projection-facts, native-projection-receipts, native-projection-staging, native-projection-verification, native-reclamation-roots, sqlite]
affects: [RECLAIM-BOUNDS-1, RECLAIM-COMPAT-1, RECLAIM-RACE-1]
---

# Incremental native point projection

A trusted host may build an offline projection in a separate private SQLite workspace.
The source is one exact committed plain format 16 head under a host-supplied lineage
token and the original native source path.
The host is responsible for assigning distinct lineage tokens on replacement, including
replacement with byte-for-byte identical head metadata.
The source adapter verifies the native head and supported layout on every admitted call,
even after the scratch scan has reached its end.
Only native key-order inventory and its durable bookmarks are used.
The workspace is bound to the original path, lineage token, and every field of the head.

One call attempts at most one native inventory successor probe.
A point is classified from its namespace, key, and value.
Its [local evidence](native-projection-facts.md) and exclusive successor bookmark commit
together in the [scratch database](native-projection-staging.md).
An empty range can install a boundary bookmark without evidence.
Exhausting the final range installs a scan-exhausted state.
Reopening resumes from the committed state.
Deferral leaves the prior position and facts in place.
A scratch error with an uncertain transaction outcome returns a distinct typed error
with the storage cause.
The host reopens the workspace to establish the durable position before retrying.
A conflicting workspace writer must reopen or retry from the current position.
Source verification and scratch publication are separate transactions.
A concurrent source publication can supersede a verified historical head.
The scratch evidence stays bound to its original head, and subsequent calls reject a
superseded head.

Each call has independent record-operation and logical-byte allowances.
The aggregate work includes source head and layout probes, bookmark restore and capture,
successor probes (including absences), input bytes examined by classification, binding
checks, scratch position size probes and reads, and the atomic comparison and installation
of the new position and facts.
A scratch position's length is obtained before its body, and guarded reads suppress
an oversized body.
Native source probes suppress oversized point values.
Classification runs only with a grant covering its input.
Scratch installation requires a grant for its complete logical read and write set.
The caller can retry with more allowance without having to retain temporary evidence
or advance the position.
Native SQLite pager and filesystem work are outside the logical budget.
The source native statement counters are reported separately from logical work.

An exhausted scan is positional evidence.
Coverage blockers remain durable evidence and are distinct from scan exhaustion.
The scan supplies no reachability judgment, completeness certificate, promotion, or
deletion authority.

Once ingestion is exhausted, `sqlite::projection::verify_next` can verify at most
one staged source key per call and record its compact receipt.
Each admitted verification call checks the authoritative head and layout and the
workspace binding, including on a terminal call.
The least unverified key in native namespace and BLOB key order is selected through
the pending index.
Selection obtains the key's length before materializing it.
[Point verification](native-projection-verification.md) derives its input from the
source, including a new exact lookup for the staged key.
A staged point missing from the bound head is corruption.

A single scratch transaction compares the pending position and records the receipt.
An ambiguous outcome requires reopening the workspace.
All logical source, selection, receipt encoding, comparison and write work is
charged before it is performed.
Deferral leaves the key pending with no partial receipt.
Reopening retains previously committed receipts and resumes at the least pending
key.

[Receipts](native-projection-receipts.md) retain per-role outcomes and explicit coverage gaps, including missing
or wrong-kind headers and remaining cross-point obligations.
Verification exhaustion reports that there is no pending key.
It leaves the receipts available for inspection and supplies no certification or
reclamation authority.

## Native checkpoint acceptance

The [guest fixture](../../tests/projection_guest.rs) creates a rooted pair with a
back-reference, an unrooted self-cycle, and two accessor descriptors.
A child process stages three source points and exits without closing the workspace.
The parent reopens it and compares the staged record for every original typed key with
the evidence decoded directly from the committed source, including coverage blockers.
It independently checks the root, both cycles and the identities and positions of the
getter and setter, including a setter with no getter.
It then advances the guest head and checks that a further call on the exhausted workspace
rejects the superseded head.
