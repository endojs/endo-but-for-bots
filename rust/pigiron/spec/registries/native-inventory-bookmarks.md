---
id: native-inventory-bookmarks
kind: registry
target: rust
depends: [native-reclamation-roots, sqlite]
affects: [RECLAIM-BOUNDS-1, RECLAIM-COMPAT-1, RECLAIM-RACE-1]
---

# Durable positions in the native format 16 point inventory

The host may serialize an existing key-order native inventory cursor and restore it in
another process using the same source and exact committed head.
The feature covers plain format 16 in the existing shared, split Map, split Map and Set,
and packed-capable layouts with an empty pack.
The conformance-only rowid locator and storage-order fixture cursors have no bookmark
encoding here.

A bookmark identifies the trusted embedding's 32-byte lineage token and the absolute
database path used to open the inventory.
The legacy format contains no embedded lineage identity.
The embedding issues distinct tokens for distinct lineages, keeps the path and physical
layout stable while using the inventory, and supplies a new token on replacement even
when the replacement shares checkpoint metadata.
A bookmark belongs to the recorded path, including its spelling.
It cannot be restored under a detached or different path, or under a different token,
head, or physical layout.
Source and path checks occur before a restored cursor is returned.
The adapter verifies the expected head and empty-pack condition in one source read
transaction during both capture and restore.
Later inventory calls continue to verify the head as usual.

Version 1 is the four bytes `50 49 42 01`, followed by one byte each for physical
layout, table, namespace, and position variant, then the 32-byte lineage token.
Layout discriminants are shared (0), split Map (1), split Map and Set (2), and
packed-capable (3).
Table discriminants are record (0) and collection (1), and namespace discriminants are
the native `Space` values.
The remaining fields are the path's exact OS-encoded bytes, UTF-8 revision, UTF-8
frontier, opaque consumer bytes, and opaque exclusive lower-bound key, in that order.
Each field is prefixed by its byte length as an unsigned big-endian 64-bit integer.
The format version in the head is fixed to plain format 16 by this encoding.
A range boundary has position variant 0 and an empty key field.
A consumed point has variant 1, even when the actual key has zero bytes.
The collection table has only a Heap range in split layouts.
A record boundary may name only a namespace subsequent to Root.
Reject invalid discriminants, truncated or excess bytes, invalid lengths, and impossible
positions before returning a cursor.
Path encoding is for resumption on the same platform and compatible Rust OS-string
encoding. The adapter compares path bytes and never decodes them into a filesystem path.

For restore, preflight the input width against the caller's logical-byte allowance before
parsing. Charge the encoded input and the ordinary head and layout probes.
Restore copies only the exclusive key and revision after validation.
For capture, preflight and charge the encoded output width before comparing variable
binding fields or emitting any bytes, in addition to ordinary head and layout probes.
An admitted encode attempt may still defer at the subsequent head check.
Both operations use at most three source-record probes including an optional pack
probe. Zero allowance in either dimension performs no source work.
Three operations and bytes for the bookmark, 33 fixed probe bytes and conservative head
contents suffice for a valid input.
Valid key widths follow the point inventory. The caller can supply a fitting allowance
without introducing a new width restriction into the checkpoint format.
Filesystem path metadata, byte parsing, and native pager costs are separate from logical
record probe counts.

The bookmark is a positional hint for trusted scratch state.
A syntactically well-formed bookmark confers no proof that any prior point was inventoried,
that the scan was exhaustive, or that any record may be removed.
It is not authenticated and its lower bound is not checked as a member of the snapshot.
Repeated restores to the same source and head repeat the same exclusive continuation.
