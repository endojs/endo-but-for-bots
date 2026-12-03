---
id: native-reclamation-frame-slot-candidates
kind: registry
target: rust
depends: [heap, store, heap-reclamation]
affects: [RECLAIM-LIVE-1, RECLAIM-BOUNDS-1, RECLAIM-COMPAT-1]
---

# Ordinary async frame scope and value candidates

`sqlite::classify_async_frame_slot(format, key, record, budget)` inspects one already
acquired logical point.
The caller supplies the checkpoint format, a `&PointKey`, a `&[u8]` value and an
`InventoryBudget`.
It returns `AsyncFrameSlotStep` with `progress: Result<AsyncFrameSlotProgress, StoreError>`
and `work: InventoryWork`.
Progress is `Deferred`, `OtherPoint` or `Candidate(AsyncFrameSlotCandidate)`.
The candidate has public fields `owner: ContinuationId`, `index: u32`,
`kind: AsyncFrameSlotKind` and `edge: Option<PointEdge>`.

`AsyncFrameSlotKind` is `Scope` or `Value(AsyncFrameValueEncoding)`.
Value encodings are `Empty`, `Required` and `PresentOptional`.
Identities in candidate edges retain their existing type.
Use the same continuation point and Value decoders as whole-inventory reachability.

## Interpretation

For a sufficient budget, first require format 16, 55 or 56, including the consumer invocation
tuples for 55 and 56.
Any other format yields `UnsupportedFormat`.
Ordinary async frames use the same scope and optional-Value framing in these tuples.
The selected profile governs native identity admission within each encoded Value.
Generator frames have distinct addresses and remain outside this classifier.
Only Execution namespace points bearing the exact `script-async-scope/` or
`script-async-value/` prefix are candidates.
The suffix must be a nonzero eight-byte big-endian continuation ID and a four-byte
big-endian index, with no trailing bytes.
Use the existing scope and value index limits.
Other points yield `OtherPoint` without decoding their values.
Malformed addresses or malformed codec payloads under a supported prefix yield `Corrupt`.

A scope point uses the scope codec.
It yields at most one object edge.
A value point uses the exact bytes and profile interpretation of the continuation slot codec.
The one-byte `[0]` encoding is `Empty`, which represents either the required undefined value
or an absent optional value.
The one-byte `[1]` encoding is required null.
The `[1, …]` encoding holds a present optional Value.
Other canonical Value encodings are `Required`.
Index zero rejects present optional encodings.
Index one rejects required encodings other than the ambiguous empty representation.
The candidate reports at most one edge and preserves its object, canonical native, endowment,
or well-known Symbol type.
Format 55 and its consumer tuple also preserve dynamic Symbol identities as typed targets.
Scalar contents, including canonical BigInts in the current profiles, confer no edge.

Candidate metadata applies to the supplied point even if no owner is present or an
otherwise legal index or encoding disagrees with an owner's layout.
Using its edge in a liveness proof requires a coherent revision, the exact owning header
and applicable verified code layout, admission and membership at the committed boundary,
and validation of the typed edge target.
The API returns no proof of those conditions and performs no traversal or publication.
The general diagnostic `classify_point` continues to report frame slots as
`Unclassified`.

## Work allowance

Charge one operation and one namespace byte plus key and value byte lengths for an
attempted point inspection.
Reserve all charges before format, namespace or payload inspection.
An insufficient operation or byte grant yields `Deferred` and zero work, including
when the point or format would fail validation.
On sufficient grants the same charge applies to successful, irrelevant, unsupported and
malformed inputs.
No store I/O, SQL VM steps, full scans, sorts or automatic indexes occur in this call.
A consumer that also reads the point adds the read and classification work.
One operation and 131,106 logical bytes suffice for any valid candidate.
This covers the one-byte namespace, the 31-byte key, and the largest optional value
encoding of one tag byte plus 131,073 encoded Value bytes.
Decoding and temporary allocation are bounded by the admitted input lengths.
The inspection visits no sibling points and does no work proportional to any header
count, snapshot cardinality, or continuation fanout.

## Native vectors

| Point or checkpoint | Expected observation |
| --- | --- |
| Commit and reopen a plain format 16 checkpoint with one suspended ordinary async call, then inventory its scope and value slots. | Exact continuation owner and local slot indices for all five emitted points. Candidate edges agree with the independently known scope objects and the whole-inventory reachability diagnostic. |
| Read current ordinary async slots carrying a scope, a dynamic Symbol or a BigInt. | Plain and consumer format 55 preserve the scope and Symbol identity types and report no edge for the BigInt. The same new Value tags fail format 16 decoding. |
| Copy out just a valid slot, or pair a locally admissible index with a header whose layout excludes it. | Return the same local candidate. The whole-inventory diagnostic reports invalid membership and does not follow an invalid scope reference. |
| Short or extra key suffix, zero owner ID, out-of-range index, invalid scope marker, inappropriate fixed-index value encoding, or oversized value. | Return corruption when the bytes fit the grant. No candidate leaks from a malformed point. |
| Same bytes with another namespace or family, another checkpoint format, or a one-short byte grant. | Other namespace and family yield `OtherPoint`; other format yields `UnsupportedFormat`; the one-short grant returns zero-work `Deferred`. |
| The identical point in a store with unrelated growth or many siblings. | Classification has the same one-operation charge and the same typed result independent of fanout. Exact-point acquisition is separately metered. |
