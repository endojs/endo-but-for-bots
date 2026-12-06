---
id: native-chunk-free-spans
kind: registry
target: rust
depends: [native-wake-startup, native-indexed-publication-vectors]
affects: [IH-WAKE-FIXTURE-1, IH-WAKE-POINT-1, IH-WAKE-ACCOUNTING-1, IH-WAKE-RELEASE-1, IH-DLV-ROLLBACK-1, IH-PUB-ATOMIC-1, IH-PUB-RECONCILE-1]
---

# Qualify persistent nonempty chunk free-space lookup

Use the [nonempty chunk probe](../../targets/native/evidence/m4/chunk-free-spans/README.md)
to reproduce the legacy cost and observable selection.
That probe uses the raw VM backing boundary.
A proposed indexed format also needs an end-to-end publication witness
under the [startup observation rules](native-wake-startup.md).

## Selection and bounds

For a request of `q` bytes including the ordinary block header, admit a
span of size `q`, or a span that leaves room for an ordinary remainder
header.
Choose the smallest eligible span and the lowest admissible address at that
size.
Preserve the existing exclusive address-space limit and inclusive host
ceiling for the allocation end.
A remainder of one to three bytes disqualifies the span.
A remainder of four to seven bytes becomes an ordinary dead block.
Larger remainders retain the encoded free marker.
A lowered ceiling applies to the allocation end, so the old span or remainder
may extend beyond it.
An exact fit removes the marker.
A failed fit still takes the original append or refusal path.

Measure cold capacity preflight, direct first allocation, allocation after
preflight, warm repeat, dirty export, and acknowledgment separately.
On a certified generation, candidate selection and a proved miss must use
bounded index work independently of the number of unrelated chunk headers.
Account for index node or row reads, records decoded, comparisons, and
temporary memory.
The qualification must also bound eliminated candidates and query work
when a lowered ceiling excludes all spans, or the best admissible span
follows many smaller spans whose addresses exceed the ceiling.
A scan over the full set of candidates cannot qualify as a bounded miss.
Count selected chunk reads separately and derive their extent bound from the
actual header, payload, and split-marker write range.
Preflight should retain its read-only behavior with respect to canonical
chunk bytes and dirty state.

The shape and storage engine of the index remain open.
Document the query bound and its assumptions, including the limits on
index height, encoded node width, rejected candidates and proof size.
Compare the result against both an independently enumerated BLOC oracle
and the resident allocator.
Include exact fits, equal-size address ties, a remainder of one to three
bytes that disqualifies a candidate, a short ordinary remainder, an encoded
split remainder, ceiling-constrained selection of a larger span, and no
admissible span.
Vary the number of spans while holding prior byte length fixed, and vary
prior length while holding the selected span and payload fixed.
Reuse the 1, 16, and 128 MiB early-hole, late-hole and competing-hole cases.

## Certification and transitions

Treat BLOC bytes as the canonical allocator history.
Bind a complete index, or a verifiable commitment to it, to the same epoch,
commit token and logical chunk length as its canonical rows.
An attachment captures the certified view under the same exclusive writer
lease as the heap.
The implementation must establish both validity of a returned span and
completeness for the queried range.
Re-reading a selected marker, by itself, cannot establish that an omitted
better span or an omitted eligible span on a miss does not exist.
Explain which checks are supplied by authenticated storage, a validated
controlled writer, or the query proof.
Require validation that the selected marker encodes the expected span at the
expected boundary before reusing its bytes.
A missing, unsupported, stale, or unproved index runs the legacy checked
discovery path. Define how a malformed claimed-current index fails closed.
Do not authorize an arbitrary public checkpoint batch to attest an index.

Build an initial index from a complete verified chain or from known typed
allocator transitions in a fresh history.
Carry additions and removals from exact reuse, remainder writes, local
compaction, full compaction, and truncation.
Show how changes to the provisional allocator view are seen by later
operations in the same group and how discarded changes are rolled back.
Publish index updates and chunk rows in one validated successor
transaction with the head, frontier, and outbox.
Ordinary publication of one fixed-size allocation should apply its
bounded delta without rebuilding or validating unrelated chunk bodies.
Account separately for explicitly requested bulk compaction, migration,
and index rebuilding.

## Recovery and evidence

Use the historical-reader fixtures to preserve legacy discovery and
corruption checks for existing histories.
Create both old-format and certified histories with the same selected
output and reclaimed-span geometry.
Exercise cold open and replay of an unpublished prefix after a refused
successor, failed commit before transaction completion, lost successful
reply, repeated resume, stale writer refusal, and externally reopened
reader after commit.
Show that no recovery exposes an index from one generation with chunk
rows from another.
Compare selected addresses, exact and one-short fuel, durable heap bytes,
ordered effects and proof semantics across the resident and SQLite paths.
Exercise a missing marker, span-size and address mismatches, omission of
the best candidate, and a false empty or false miss claim.
Keep the previous publication and lifecycle acceptance rules.

Report logical chunk and index row requests, bytes transferred, selected
payload and dirty bytes, and the allocation and index work at each phase.
Measure native pager and WAL requests separately where the experiment
makes claims about that boundary.
Identify work moved into certification, compaction, cold open, export, or
close.
A benefit measured at the raw arena boundary does not establish a
publication or storage-device bound.

The [SQLite lookup prototype](../../targets/native/evidence/m4/chunk-free-spans/prototype/README.md)
compares direct selection, per-size minima, and a size-prefix directory.
Use its competing-order cases, equal-size ties, and update costs when qualifying a
publication-backed implementation.
