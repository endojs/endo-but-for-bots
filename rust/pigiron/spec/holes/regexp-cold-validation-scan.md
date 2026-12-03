---
id: regexp-cold-validation-scan
kind: hole
about: [REPROFILE-STATE-1, WAKE-HIT-1, WAKE-ACCOUNTING-1]
found-by: spec-author
class: clarification
status: resolved
applied: [regexp-profile, vat-wake]
---

# RegExp validation from cold open must not enumerate the heap

A cold open can return the right Map value while inspecting every unrelated object header.
The native prototype read 134 logical points and 116 tracked SQLite records at both fixture
sizes, but the untracked owner query itself used 1,616 SQLite VM steps with 64 Map entries
and 24,656 with 1,024. An index range can hide linear work from a counter that only tracks
returned records or a full table scan.

## Resolution

A native checkpoint carries transaction-maintained validation metadata.
Publication verifies changed owners and records its proof atomically with the checkpoint.
Cold readers check the proof without enumerating objects or patterns.
A dirty or missing proof fails before dispatch, and logical import still verifies its whole image.
The native work counters include the proof query. Out-of-band point writes invalidate the proof,
including a write that restores the original bytes. Arbitrary forgery of the SQLite schema and
its validation metadata is outside the trust placed in a native checkpoint.

The replacement's separate-process Map wakes at both sizes took 384 SQLite VM steps to open
and read the initial head, and 8,750 through publication. Those totals include 292 and 876
VM steps respectively for the RegExp schema catalog checks. SQLite's full-scan counters
reported 52 and 156 steps over the schema catalog, and zero full-scan steps over guest
tables. Both fixtures read 134 logical points and 117 SQLite records. The extra SQLite
record at publication was the changed allocation frontier.

A second check compared checkpoints with zero and 128 unrelated RegExp instances.
Each open took 192 VM steps including 146 schema-check steps from four SQL statements.
Each run through an ordinary lastIndex publication took 2,877 VM steps, including 292
schema-check steps, and 16 SQLite record reads. Catalog full-scan steps were 26 at open
and 52 through publication for both populations. The negative controls cover invalid
public group writes and direct SQL writes that bypass publication.

The RegExp triggers also add work to unrelated writes. In one native run, inserting
100 ordinary properties took 39,983 SQLite VM steps in profile 42 and 83,184 in
profile 43. Overwriting them took 24,000 and 40,400 respectively. Both profiles wrote
500 records for the insertions and 200 for the overwrites. Publication after the two
deliveries took 51 VM steps in profile 42 and 118 in profile 43.
The initial triggers took 99,331 steps for those same profile 43 insertions and
73,400 for the overwrites. Filtering by the point address before entering the journal
reduced both counts while keeping the full validation for candidate points.

The native instrumented SQLite build also measured a cold middle-key lookup in the
1,024-object and 1,000,000-object Map fixtures through publication and store close.
Each read 134 logical points (7,143 bytes), 117 SQLite records (7,371 bytes), and used
68 guest credits. The acquisitions attributed to the collection were 36 and 41,
including 25 mixed-page acquisitions in each run. The scoped charges were 149,547
and 171,100 bytes. These results fit the provisional 48- and 84-page budgets defined
in [vat wake](../nodes/vat-wake.md).
Reproduce with `python3 rust/pigiron/tests/support/sqlite-page-probe.py cold_bound_object_map_current_profile_at_two_scales`.
