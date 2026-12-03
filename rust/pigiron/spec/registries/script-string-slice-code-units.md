---
id: script-string-slice-code-units
kind: registry
target: rust
depends: [string-slice-code-units, intrinsic-manifest-string-slice-code-units, script-regexp, script-spread, script-reflect-call, script-wire-evolution, fuel]
affects: [STRCU-COMPAT-1, STRCU-FUEL-1, STRCU-QUAL-1, INTRINSIC-STRING-ID-1, INTRINSIC-STRING-SHAPE-1]
---

# Candidate String method successor tuple

The predecessor for qualification is the reviewed native strict Script RegExp tuple
specified by [Script RegExp ABI](script-regexp.md), whose runtime is staged separately
from the main repository. Apply the String successor on top of that reviewed native
RegExp baseline after its own qualification. Main-branch registration and release
selection are separate from this proposal.

| Field | Successor assignment |
| --- | --- |
| Script profile | Assign at release integration after reconciling parallel profile work. |
| Header | Wire 2, assigned Script profile, Script goal 1 and reserved zero. |
| Checkpoint and work | Assign unique matching checkpoint and Script work identifiers for the chosen profile. |
| Manifest | Assign an unused revision to the corresponding locked manifest; apply only the delta specified by the manifest node. |
| Consumer invocation extension | Derive the extended checkpoint and work qualifiers from the assigned base tuple using the inherited consumer-invoke-1 suffix and routing. |

Inherit the verified Script and consumer extension routing from the selected successor predecessor, with
each corresponding successor qualifier checked before using the successor
manifest or tariff. Earlier histories use their authenticated tuples.
Native qualification covers the safe Rust VM, checkpoint transfer, SQLite reopen
and the original Test262 release inventory. RegExp and runtime compilation
retain their separately specified scope and gates.

At release integration, preserve the complete selected predecessor shape. If
additional String keys were admitted since profile 43, record the exact resulting
key order and check it before qualification. Profile 43 is the current baseline
for the relative insertion points and official report. No profile ID, manifest
revision, checkpoint value or work ID is allocated by this proposal.
