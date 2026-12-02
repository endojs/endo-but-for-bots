---
id: persistent-set
kind: behaviour
prefix: SET
depends: [heap, meter, vat-wake, persistent-map]
---

# Persistent native Set

## Contract

The [Set Objects clause] defines the observable collection behavior.
The [durable Set registry](../registries/script-durable-set.md) defines the admitting
profile, and the [point records](../registries/set-order-records.md) govern storage.
Apply the owner's [cold Map lookup decision](../decisions/cold-map-lookup.md)
to Set membership with the Set-specific acceptance measurements below.

The internal snapshot operation distinguishes membership from store failure.
Guest code uses the ordinary JavaScript Set methods.

```ts
export interface SetPointRead<Value> {
  hasMember(setIdentity: string, value: Value):
    | { readonly present: boolean }
    | { readonly failure: 'stale' | 'corrupt' | 'storage-error' };
}
```

## Requirements

- **SET-KEY-1** — Use SameValueZero on the admitted Value domain. Normalize -0 to +0
  before storage and use canonical NaN. Distinguish primitives of different types.
  Compare object, function and symbol identities, including distinct symbols with equal
  descriptions. No guest property lookup, coercion or key-object dereference is needed.
- **SET-INDEX-1** — Commit a directly point-searchable membership index. Cold has
  resolves the wrapper and a single canonical membership point. A hit or miss reads
  zero order records, masks or element bodies. Size reads only wrapper metadata.
  Include store open, group setup, lookup, effect staging and publication in the
  measured operation. Cache initialization, validation, reference resolution and
  reachability must obey the same bounds. Physical pages can include bounded neighboring
  key bytes. The storage index may navigate logarithmically in collection size. The
  logical read budget and fixed-size record decode are independent of live and retired size.
- **SET-WRITE-1** — Stage membership, size and order edits atomically within the existing
  snapshot. A duplicate add and a missing delete leave membership and order records
  clean. Reads see staged additions, deletions and clear across quiescent deliveries
  of the group. Read-only has and size publish no collection records.
- **SET-ITERATION-1** — Persist iterator identity, kind, source edge and logical cursor.
  Next and forEach select incrementally from live order and skip deleted or cleared
  ranges without examining historical ordinals. A next reads at most the order search
  path and selected member, whose reference can be returned without loading its body.
  Clear never causes a cursor to repeat an ordinal or lose a later insertion. Completion
  is permanent. No cursor retains the last yielded element through its position.
- **SET-STATE-1** — Retain a Set's live member references, including a reference to
  itself. An active iterator retains its source and a completed iterator releases it.
  Preserve ordinary property and prototype edges independently. Hardening follows
  ordinary objects and leaves the internal SetData mutable. A clean retained Set
  retains committed membership without rereading it at each checkpoint. Retired
  records are not live member edges of the current Set.

## Vectors

| Requirement | Native SQLite probe and expected observation |
| --- | --- |
| SET-KEY-1 | Retain object, function and Symbol aliases plus a Set across restart. Include two same-description symbols, two distinct objects with throwing conversion hooks, a self reference, duplicate NaNs, -0, +0, undefined, 1 and "1". Each alias resolves as itself, zero yields +0, each distinct identity counts separately, and no conversion hook runs. |
| SET-INDEX-1 | With 1,024 and 1,000,000 object members, independently reopen for hit, miss and size. Use fixed-width identity probes and equal-length scripts. Include retired generations and a retained iterator in a separate fixture. Instrument membership, wrapper, order and body reads, decoded records and bytes, adapter page work, writes and logical fuel from before open through publication. Has uses one membership point and zero order/mask or element-body reads; a miss and size load no element bodies; size uses zero membership reads. Fuel agrees for equal work warm and cold. The vat-wake page and byte ceilings apply to the index at each live scale. Compare equal fuel and bounded physical work with controls lacking retired generations. |
| SET-WRITE-1 | Stage add, delete and clear across two quiescent deliveries. Make a later attempt mutate and advance a cursor before exhaustion. Retry, publish and reopen. Pending deletions mask the base snapshot; earlier sealed work survives, and the successful effects appear once. |
| SET-ITERATION-1 | In a continuously open SQLite control and a separate-process SQLite reopen, save aliases of a partially advanced entries iterator and a completed values iterator. Delete and reinsert a yielded element, delete an upcoming element, and consume only the next result. In another branch clear repeatedly before resuming and append a self reference. Compare exact results, order, identity, fuel and publication. An active cursor sees later additions, the finished one stays done, and neither run scans retired generations. |
| SET-ITERATION-1 | In forEach clear and insert during the first callback, then clear and reinsert during the next callback. Reenter forEach once with its own cursor. Assert (value, value, set), exact thisArg, exact sentinel propagation and ordinary callback effects. Compare sequential live entries with the continuously open SQLite control. |
| SET-ITERATION-1 | Build short-gap and long-gap fixtures with identical cardinality and future selected elements, including an all-deleted suffix. Measure one next and one next-to-done separately from has. Require bounded mask reads, at most one order record and zero unrelated body reads, with the same fuel per equivalent step. |
| SET-STATE-1 | Retain just a frozen Set iterator and an async frame across publication. After reopen invoke a retained resolver and mutate that same Set in the resumed job. Include delete, reinsert, clear and addition after clear before the iterator resumes. Compare against a continuously open SQLite run, including reference identity, frozen wrapper behavior, exact typed reply, schedule, cursor/group frontier and effects. A completed iterator alone does not keep the source Set live. |

[Set Objects clause]: https://262.ecma-international.org/16.0/#sec-set-objects

## Decisions

- [Durable Set storage and manifest](../decisions/durable-set-storage.md)

## Open questions

None.
