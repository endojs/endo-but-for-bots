---
id: native-projection-receipts
kind: registry
target: rust
depends: [native-projection-verification, native-projection-targets]
affects: [RECLAIM-BOUNDS-1, RECLAIM-COMPAT-1]
---

# Private projection verification receipt

The receipt records the ordered role and outcome for each local verification obligation and the
source point's coverage gaps.
It is private scratch evidence for the original typed key and workspace head.
The corresponding local fact retains target identities and local classification data.
Encoding checks the obligations against that fact without copying its payload.

Version 1 uses a three-byte prefix followed by two bytes per outcome, with at most four outcomes.
The prefix contains the version byte `1`, the outcome count, and a coverage bit mask.
The receipt is 3 to 11 bytes long.
The exact width can be determined from the outcome count before encoding.

| Coverage bit | Gap |
| --- | --- |
| 0 | Uncovered source family |
| 1 | Own-key index agreement |
| 2 | Prototype chain |
| 3 | Async frame ownership, layout, and membership |

Version 1 admits zero or one gap because each current local fact contributes at most one.
Zero outcomes can accompany zero gaps, an uncovered source family, or an unresolved async slot.
Each outcome encodes the role byte followed by the status byte.

| Role byte | Role | Status byte | Status |
| --- | --- | --- | --- |
| 1 | Root value | 1 | Header present with any required kind |
| 2 | Prototype owner | 2 | Intrinsic valid |
| 3 | Prototype value | 3 | Missing header |
| 4 | Descriptor owner | 4 | Not callable |
| 5 | Descriptor value | 5 | Not ordinary |
| 6 | Getter | 6 | Pending endowment |
| 7 | Setter | | |
| 8 | Descriptor symbol key | | |
| 9 | Async scope | | |
| 10 | Async value | | |

The decoder rejects unknown versions, reserved gap bits, incorrect lengths, invalid role sequences,
and impossible role and status combinations.
A standalone receipt provides no target identity, source validity, or authority to modify a
checkpoint.
