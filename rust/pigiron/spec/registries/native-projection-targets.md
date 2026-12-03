---
id: native-projection-targets
kind: registry
target: rust
depends: [native-projection-facts, native-inventory-bookmarks]
affects: [RECLAIM-BOUNDS-1, RECLAIM-COMPAT-1]
---

# Projection target checks

Each locally decoded projection fact yields at most four obligations.
A prototype or descriptor contributes its ownership obligation first.
Reference obligations follow in stored order, with getter and setter presence identifying their
respective roles even when only the setter is present.
An ordinary header and a coverage blocker contribute no obligations.

| Role | Heap header requirement |
| --- | --- |
| Named root value or data descriptor value | Exists |
| Prototype target | Exists |
| Prototype override or own descriptor owner | Exists |
| Present getter or setter | Exists and has function kind |
| Async frame scope slot | Exists and has ordinary kind |
| Async frame value slot | Exists |

Ownership checks accept any valid object header for the selected format: plain 16,
55 or 56, including the consumer invocation tuples for 55 and 56.
The inventory associates own descriptors and prototype companions with object identities across
header kinds.
A valid nonordinary header may discharge the header check while remaining a local coverage blocker.
The check uses the same profile-specific header decoder and accepted header kinds as local
classification.
A missing header and a valid header with a mismatched required kind are distinct results.
A malformed header is a corruption error.

For a heap object obligation the sole lookup address is the native object header key for its
identity.
The pure checker accepts the optional header bytes from its caller and performs no I/O.
Use `check_projection_obligation_for_format` with the same checkpoint format used to classify
the source fact and supply either the selected object header or Symbol metadata at the
obligation's key.
An unsupported format is rejected.
The historical `check_projection_obligation` wrapper checks format 16 object headers and
other format 16 targets.
The largest accepted header is 25 bytes, including the tag and the three indexed Map fields.
A longer record is rejected by length before decoding.
The caller supplies the record for the derived key or absence at that key.
The caller is responsible for metering key probes, record reads and admitted bytes.

A well-known symbol or intrinsic uses the selected profile's Value or descriptor-key codec and
manifest.
The checker confirms membership and, for getter and setter roles, native callability.
The checker rejects role and target combinations outside the codec.
Owners and scope slots require heap identities.
Symbol-key roles accept well-known symbols and also accept dynamic symbols in formats 55 and 56.
Prototype and accessor roles accept heap objects, intrinsics, or byte-out endowments.
A noncallable intrinsic cannot be encoded as an accessor.
The prototype decoder already verifies the required intrinsic reference encoding.
Byte-out references defer endowment verification, including home, authority identity and tag
agreement.
Format 55 dynamic symbol values and keys supply their decoded symbol identity in the obligation.
The verifier probes that identity's exact Symbol metadata key with a five-byte bound and checks
the metadata with the native Symbol codec.
It distinguishes an absent record, valid metadata framing, and corruption.
Symbol descriptions, registry agreement, and issuance against the allocation counter remain
unverified.
The same outcomes apply to the format 55 consumer checkpoint tuple.
Format 16 staged facts and receipts do not encode dynamic symbol obligations or outcomes.

A satisfied heap obligation verifies the header and any required object kind.
An async slot obligation leaves the slot’s frame ownership, layout, and membership unresolved.
It leaves companion records, shape and layout agreement, prototype chains, receiver brands,
function artifacts, and closure or method homes to subsequent verification.
It grants no reachability judgment, closure or completeness certificate, promotion, or deletion
authority.
