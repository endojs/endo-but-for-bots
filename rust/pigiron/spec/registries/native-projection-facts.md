---
id: native-projection-facts
kind: registry
target: rust
depends: [native-reclamation-roots, native-inventory-bookmarks, native-reclamation-frame-slot-candidates]
affects: [RECLAIM-BOUNDS-1, RECLAIM-COMPAT-1]
---

# Local projection facts for native format 16

A classifier is a pure operation on one supplied point in plain checkpoint format 16.
It performs no store reads.
Before inspecting either byte string, reserve one logical byte for the namespace and
the entire encoded key and value lengths from the caller's allowance.
A short grant reports the required width without inspecting the key or value payload.
The subsequent work and temporary data are at most linear in the admitted point width.
No access pattern depends on the number of points in the checkpoint.

| Address family | Local fact |
| --- | --- |
| Root with the named heap root prefix | Exact UTF-8 name and any reference from its encoded Value |
| Ordinary object header | Owner identity taken from the key |
| Own prototype override | Owner identity and any reference from the encoded prototype |
| Own string descriptor | Owner identity, exact UTF-16 key, data or accessor role, and stored references |
| Own well-known symbol descriptor | Owner identity, symbol identity, data or accessor role, and stored references including the symbol key |
| Execution async frame scope or value slot | Exact continuation owner, index, scope or Value encoding role, optional typed reference, and original validated payload including scalars |

The classifier uses the native format's Value, descriptor, object header, own symbol, and
[async frame slot candidate](native-reclamation-frame-slot-candidates.md) codecs.
A descriptor contributes the reference in its data value, or the references from its
getter and setter in that order when present.
The fact records getter and setter presence independently, including absent slots.
The symbol key reference follows the descriptor references.
There are at most three references in a fact, and an equal reference may occur twice.
Null and other non-reference values contribute no references.
The prototype decoder also checks the permitted reference form and rejects a locally
visible prototype self-link.

An invalid key or payload for a decoded family is an error.
Other format 16 object header kinds and all point families outside this table
produce coverage blockers without invoking an unbounded verifier.
This includes code artifacts, scheduler records, collection entries, and layout
companions.
An async slot candidate also remains a coverage blocker until its owning frame and
layout, checkpoint membership, and any typed target can be verified.
Property and prototype candidates and references from decoded facts give rise to separate
[object-header and intrinsic obligations](native-projection-targets.md).
A fact or a complete pass through local classification supplies no transitive
liveness proof, reclamation eligibility, or authority to modify the source.
