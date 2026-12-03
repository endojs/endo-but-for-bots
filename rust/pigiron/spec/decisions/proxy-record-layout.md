---
id: proxy-record-layout
kind: decision
status: decided
affects: [PROXY-DURABLE-1, PROXY-RECORD-HEADER-1, PROXY-RECORD-LIVE-1, PROXY-RECORD-REFERENCE-1, PROXY-RECORD-REVOKER-1, PROXY-RECORD-BOUNDS-1]
---

# Durable Proxy and revoker layout

## Decision

Use the [Proxy record codec](../nodes/proxy-record.md) as the complete payload
of the existing Heap `01` object header point.
Reserve object tags `23` and `24` for Proxy and revoker respectively, immediately
above the `01` through `22` assignments in the
[profile 61 inventory](../registries/native-reclamation-heap-61.md).
These bytes are object metadata tags in the existing key family.
The exact successor profile tuple must explicitly admit these tags before
writers or readers use them.
Existing tuples retain their frozen bounds and reject both tags.
The payload requires no independent version byte, slot companions or tombstones.

Use the existing Value wire spellings for heap references and ByteOut references.
Use the exact manifest name form for every intrinsic, including those whose
ordinary Value encoding uses a compact selector.
The encoder's embedding converts a native intrinsic to its canonical name.
The decoder's embedding resolves that name in the tuple's manifest, maps it
to the same guest identity as ordinary Value decoding, and verifies that the
name is the canonical spelling for that identity.
ByteOut carries both the identity and the output tag, which the embedding
validates against the authorized endowment home.
The closed codec checks bounded syntax and returns a borrowed reference.
The heap adapter alone interprets it as a guest Value or verifies its authority.

Use bounded header reads through the normal heap admission, role classification,
revocation and raw brand paths.
The existing indexed header cap is 25 bytes.
The admitting profile needs a profile-aware allowance of 265 bytes when the
reader determines the header family from the full point, including probes
that receive arbitrary object IDs.
Apply the narrow cap for an already known family and preserve the narrower
caps of existing tuples.
Account for actual bytes on the existing read and write quota paths.
Do not put owned record bytes into the common metadata type merely to fit
the codec into generic header admissions.
A raw header read can borrow the payload for local classification or return
the small roles and typed references needed by its caller.

At creation, derive the role from the target by raw classification and validate
both references.
On admission, use the enclosing key and admitted records to validate object
identity, target-role agreement when live, and the active revoker's Proxy
association.
An inactive revoker carries no such association.
For an active revoker, the heap adapter reads and validates the named Proxy
in the current transaction before applying the
[slot transition](../nodes/proxy-slots.md).
Stage both complete header replacements together.
The embedding retains sole responsibility for publication, rollback and error
classification.

Heap inventory, marking and projection use the same decoder to classify local
references and then apply their own reference validation.
A live Proxy contributes target and handler in that order, and an active revoker
contributes its Proxy.
Each heap edge names a heap object, each ByteOut edge names the authorized
endowment by identity and tag, and an intrinsic edge names its shared manifest
identity.
Revoked and inactive records contribute no internal references.
The revoker's ordinary wrapper properties and prototype continue to use the
existing independent point families.
No Proxy wrapper property can substitute for an internal slot edge.

Retain the same canonical point bytes on supported checkpoint export and import.
Gate transfer on the exact admitted tuple and validate shape, identity, reference
authority, role and ownership through existing transfer rules before publication.
Transfer admission must cover these header tags, and projection or reclamation
gates that lack matching edge coverage must reject or report unsupported
coverage under their existing policies.
Quiescent checkpoint transfer carries no in-flight trap state.

## Alternatives

Splitting Proxy links into companion points would permit partial local state
and require extra point reads to validate revocation.
Encoding a generic Value would admit unnecessary primitive payloads and
multiple intrinsic spellings.
A pair of length-prefixed, bounded references preserves occurrence order and
allows independent validation without allocating, copying names or resolving
authority at the codec boundary.
