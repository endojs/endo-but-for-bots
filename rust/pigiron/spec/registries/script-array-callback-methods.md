---
id: script-array-callback-methods
kind: registry
target: rust
depends: [array-callback-methods, intrinsic-manifest-v21, script-string-char-code-at, script-wire-evolution, heap, store, sqlite]
affects: [ARRCB-WORK-1, ARRCB-RESTART-1, ARRCB-QUAL-1, INTRINSIC-ARRCB-ID-1]
---

# Candidate native Array callback tuple

| Field | Native development candidate |
| --- | --- |
| Script profile | 49 (ArrayCallbackMethods49) |
| Header after PIGIRON with NUL | 02 00 31 00 01 00 00 00 00 00 00 00 |
| Wire and goal | Wire 2, Script 1, reserved zero |
| Base checkpoint | 49 |
| Base work schedule | pigiron-script-work-49 |
| Realm manifest | locked-realm-bootstrap-v21 |
| Consumer invocation checkpoint | 49+consumer-invoke-1 |
| Consumer invocation work schedule | pigiron-script-work-49+consumer-invoke-1 |

Inherit profile 48 grammar, instructions, verifier and record layout, digest
domains, Value formats, and limits except where this successor explicitly
replaces predecessor map behavior and removes its method-local length cap.
Select 49 explicitly for native development. Preserve every prior manifest,
map and forEach behavior, Code and native reference codec, schedule, checkpoint
format, and selector. Browser enrollment remains a separate qualification.

Add exactly the following names to existing named native reference records,
each encoded as bytes `07 11` followed by the exact indicated UTF-8 bytes
with no terminator, alternate spelling or compact selector.

| Name | UTF-8 length |
| --- | --- |
| `Array.get [@@species]` | 21 |
| `Array.prototype.every` | 21 |
| `Array.prototype.filter` | 22 |
| `Array.prototype.some` | 20 |

Keep the existing canonical map/forEach names and wire bytes. Their dispatch
under the verified originating profile governs behavior. No opcodes, flags,
Value tags, continuation kinds, new symbols or durable records are allocated.
Require exact agreement of originating profile, Code header, authenticated
grants, work schedule, manifest and checkpoint, including checkpoints that
contain only retained identities. On SQLite open authenticate the tuple
before decoding a reference at the first normal point read and before use
or publication. Validate the entire typed transfer image before publication.

Verify base and consumer-invocation composition with persisted result aliases,
saved native callables and dormant bound/closure references. Replay after a
new process and after typed transfer, with original Code and grants, through
the selected SQLite and Memory entry points. Substitute each new name into a
predecessor reference and require rejection at the proper boundary. Check
mismatched schedule, manifest, coordinated Code and grant tuple, as well as
corrupt canonical selector/name. Run earlier map and forEach histories through
their own selectors before and after the change with exact artifact bytes,
callback traces, state and fuel. Exercise unchanged profile 48 charCodeAt,
47, and the inherited profile 18 Array programs. Run native Rust tests and
unchanged Test262 input and harness before any browser work. Future browser
qualification must repeat same-budget operation and transfer to and from Wasm.
