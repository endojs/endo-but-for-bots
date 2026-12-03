---
id: intrinsic-manifest-string-slice-code-units
kind: behaviour
target: rust
world: closed
prefix: INTRINSIC-STRING
depends: [intrinsic-manifest-v18]
sources: [upstream:ecma262-string-slice, upstream:ecma262-string-from-char-code, upstream:ecma262-string-built-in-metadata, upstream:ecma262-integrity, upstream:hardenedjs]
---

# Locked intrinsic manifest for the String method successor

## Contract

Expose the candidate successor manifest through the inherited versioned
enumeration, descriptor, name lookup and native reference codec APIs.
The profile 43 manifest defines the baseline for the proposed delta. If
an intervening release precedes this successor, lift its full manifest and
qualify the re-based delta before selection.

## Requirements

- **INTRINSIC-STRING-ID-1** Lift predecessor identities bijectively and add exactly
  `String.fromCharCode` and `String.prototype.slice` in the complete byte-sorted
  canonical enumeration. Admit only exact names in both directions, while
  preserving predecessor revisions’ enumerations and lookup results.
- **INTRINSIC-STRING-SHAPE-1** Both added methods have `Function.prototype` prototype, native call and absent construct,
  own keys length then name, lengths 1 and 2 respectively, and names
  `fromCharCode` and `slice`. Both are nonextensible and have absent scalar slots. The own descriptors and
  the two links from String and String.prototype are locked data properties,
  with writable, enumerable and configurable all false.
  Over the profile 43 baseline, String own keys become length, name, prototype, fromCharCode.
  String.prototype own keys become length, constructor, slice, toString,
  valueOf, followed by the existing Symbol.iterator. On any intervening predecessor,
  insert fromCharCode after String’s prototype, and slice after String.prototype’s
  constructor. All retained keys preserve
  their relative order, descriptors and identity. Lift all object-bearing edges and preserve all other shapes, global recipes,
  protected names, aliases, symbols, scalar slots and accessor edges.

## Vectors

| Directed check | Requirement | Probe | Expected |
| --- | --- | --- | --- |
| SCM-01 | INTRINSIC-STRING-ID-1 | Enumerate complete predecessor and successor IDs. Compare round trips, lookup of both added names in the predecessor, and names with case changes, NUL, added spaces and altered punctuation in the successor. | Exact predecessor list plus two sorted additions only in the successor; altered names and predecessor additions are absent. |
| SCM-02 | INTRINSIC-STRING-SHAPE-1 | Enumerate every descriptor and global recipe, compare the lifted predecessor, and inspect both added function shapes and property edges. | Exactly two added properties and callable nodes, with the specified key order, roles, descriptors and lengths. Every other predecessor edge and slot has its corresponding lifted value. |

SCN-10 and SCN-14 exercise the same identities through the native guest VM.

## Decisions

[Successor admission and native work](../decisions/string-slice-code-units-admission.md).

## Open questions

The release integration will assign the manifest revision after predecessor selection.
