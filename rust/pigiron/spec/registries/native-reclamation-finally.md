---
id: native-reclamation-finally
kind: registry
target: rust
depends: [native-reclamation-roots]
affects: [RECLAIM-LIVE-1, RECLAIM-DEAD-1]
---

# Format 16 Promise finally capture inventory

The format 16 point `Execution/script-promise-finally/<ObjectId>` is a companion
of exactly one native Promise finally function header.
The owner identity is a nonzero, eight-byte object ID.
The four tags distinguish fulfillment and rejection wrappers and continuations.
The [runtime codec](../../src/heap/promise_finally.rs) requires the exact tag-specific
record length and nonzero captured value IDs.

| Variant | Outgoing references |
| --- | --- |
| Fulfillment or rejection wrapper | Registered home compartment, callback value cell and constructor value cell. Require a callable callback and a constructible constructor. |
| Fulfillment or rejection continuation | Registered home compartment and original value cell. The original may be a scalar, object, intrinsic, Symbol or an authorized endowment. |

Keep the companion only through the branded header.
Record an unresolved relationship for the header when its capture is missing or invalid.
A capture with a missing or wrong-kind owner, invalid home, or missing or wrongly typed value
cell is unresolved and supplies no positive edges.
Validate these relations for unrooted functions as well.
The tags and identities shared with other point families confer no independent root.
A value cell may itself have an outgoing edge to its decoded guest value.

The [format 16 SQLite witness](../../tests/inventory_promises/finally.rs) commits and
reopens guest-created wrappers and continuations.
It roots selected functions and checks that their otherwise unrooted captured values follow
only those functions.
Invalid owner, home, target and local wire cases exercise the fail-closed diagnostics.
The earlier execution diagnostic returned an unclassified role for this point family.
This change establishes positive traversal for the described family in a coherent inventory.
Tuple qualification still requires the full root and edge registry.
