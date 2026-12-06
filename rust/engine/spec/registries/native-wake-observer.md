---
id: native-wake-observer
kind: registry
target: rust
depends: [native-selective-wake]
affects: [IH-WAKE-FIXTURE-1, IH-WAKE-POINT-1, IH-WAKE-ACCOUNTING-1, IH-WAKE-QUIET-1]
---

# First logical wake observer

Use the [startup vectors](native-wake-startup.md) and existing M4R1 cases.
Measure the unmodified release and a separately built observation copy with fresh seeds.
Run each case in its own writer process.
Keep the existing M4R1 JSON rows and status checks intact.
Do not modify the original guest catalog, meter, heap format or production source.
The observation copy has its own conservative source fingerprint.
Its histories cannot be exchanged with the original.

## Independent check interface

The observer emits one JSON object for each of the sixteen M4R1 probes.
Use this Python 3 standard library interface in a standalone checker.

```python
def check(original, observed, traces):
    """Return a human-readable phase summary or raise ValueError on invalid evidence."""
```

All three arguments are lists of decoded JSON objects.
The two workload lists use the existing M4R1 shape and must also pass the existing
reference matrix verifier. Match every field except attachUs, deliverUs and remainderUs.
Each list covers cases first, middle, last, sample, miss, plain, edit and alias at
both 1024 and 1000000 entries exactly once.
A trace has size, case, version (1), source (a nonempty string unique per process),
events (an ordered array), count (the array length) and dropped (zero).
Each event is a five-element array with a zero-based contiguous sequence number,
operation, name, record index or work count, and bytes. Require nonnegative integers,
excluding booleans. Do not interpret elapsed time as work.
Operations are enter, exit and work. Scope boundaries have zero index and bytes.
Every exit matches the current innermost scope. Each name is a nonempty string.
Charge each work event to exactly its innermost phase.

Exactly these outer scopes occur once in order, with no events outside them.

```text
open attach deliver pre_metadata publish post_metadata detach proof close
```

Within attach require at least one scope each for globals, prototypes, native_names,
side_tables and finish, even if a particular one reads nothing.
Within publish require checkpoint and reconcile scopes.
Further nesting and additional named work are allowed.
Report SQL reads by outer phase and innermost scope, each distinct slot and its
repeat count. Partition the idle workload and each hit into restore, guest and
publication work. Return a JSON-serializable summary.

Between the start of attach and the end of proof, compare all sql.* events with
the existing M4R1 counters. Require the following mappings.

- sql.slot carries the slot index and 20 bytes. Match slotReads.
- sql.kind carries the index and two bytes. Match kinds in order.
- sql.row carries a Map ordinal and row width. Match selected in order.
- sql.page carries a page index and byte length. Match pages in order.
- sql.projections carries a row count and total bytes. Match projectionRows and
  the ordered counts from projected, whose entries are [page, count].
- sql.section, sql.header, sql.order, sql.extent and sql.page_length carry
  indices and logical byte lengths. No other sql.* event is admitted in this interval.
  Sum all sql.* bytes and require equality with logicalBytes.
- Report all additional work separately. At least one slot.cache event and one
  slot.miss event must occur. Require the slot.miss indices to match sql.slot
  transfers in order. Require at least one arena.chunk_reserve event during attach.
  Count both the chunk.reader_fetch and chunk.arena_fetch events, validating their
  combined ordered extent indices against sql.extent for these successful fixtures.

Flag extra and missing rows, changed observables, scope and sequence faults, dropped
events, a repeated transfer and a missing projection with synthetic negative controls.
Prove that the original gate output alone cannot supply this attribution.
An unknown or unobserved physical cost remains open. Keep a separate record of
instrumentation memory, build and input identity, seed lineage and raw results.
This observer alone cannot qualify pager, WAL, allocation or the wake ceilings.
