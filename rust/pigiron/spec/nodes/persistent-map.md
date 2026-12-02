---
id: persistent-map
kind: behaviour
prefix: MAP
depends: [heap, meter]
---

# Persistent native Map

## Contract

A guest uses the ECMAScript `Map` in a compartment. The Map wrapper and its entries have
different storage lifetimes during delivery execution. Loading the wrapper resolves its identity,
prototype and ordinary properties. An operation on a key asks the snapshot for the associated
entry. A returned object reference can then be dereferenced through the normal heap interface.
The [language baseline](language.md) covers the ES2025 Map surface. The first durable
Map milestone exercises point operations independently of general traversal.

```ts
export interface MapPointRead<Key, ValueRef> {
  getEntry(mapIdentity: string, key: Key):
    | { readonly found: true; readonly value: ValueRef }
    | { readonly found: false }
    | { readonly failure: 'stale' | 'corrupt' | 'storage-error' };
}
```

This describes an internal snapshot operation. Guest code uses normal JavaScript calls.
The presence bit distinguishes a missing entry from a stored `undefined`.
Stale snapshots and storage failures propagate to the delivery boundary without producing a guest
lookup result.

## Requirements

- **MAP-KEY-1** — Compare keys using ECMAScript SameValueZero equality. Preserve object identity,
  primitive type distinctions, NaN equality and zero equivalence at the store boundary.
  Durable lookup must resolve hash collisions correctly. An identity key can be looked up
  without invoking guest conversion methods or dereferencing its properties.
  Key equivalence belongs to the Map index. Input encodings can preserve signed zero.
  Preserve BigInt equality by mathematical value and Symbol equality by identity,
  including distinctions between symbols with equal descriptions. Preserve shared
  references to a symbol key across restart wherever the heap permits that key to persist.
- **MAP-INDEX-1** — Commit a point-searchable representation of entries with their owning Map.
  A cold hit or miss uses the committed index immediately. For fixed-width keys and fixed-size
  values, the point lookup may perform logarithmic index navigation in the number of entries.
  Only the matching entry's value may be materialized; a miss materializes none.
  Index pages may contain bounded neighboring keys or references. Their read/decode size must
  be bounded independently of collection size. Verification, cache initialization and reference
  resolution obey the same bounds. A full-index rebuild on vat wake fails this contract.
- **MAP-WRITE-1** — Apply inserts, replacements and deletes to individual logical entries.
  Commit modified entries, index paths and required metadata with the heap snapshot.
  Preserve the Map's identity, size and the identity of unmodified values. Replacement
  keeps the entry's order position. Deletion followed by reinsertion appends a new entry.
  Reads consult staged entry and size updates before the base snapshot, including across
  quiescent deliveries in the same unpublished checkpoint group.
  A pending deletion masks a base entry. A stored undefined still counts as present.
  Read-only calls leave the collection records clean. Checkpoint publication may still write metadata and staged syscalls.
- **MAP-ITERATION-1** — Traversal explicitly requested through Map iterators or `forEach`
  may inspect all entries. Traverse in ECMAScript order and observe mutations as required
  by the language, including deletion, reinsertion, and clearing during iteration.
  Retain the Map through an unfinished iterator. Persist the iterator's identity, kind
  (keys, values or entries), logical cursor and completion state. Resume without
  reconstructing unrelated values. A yielded position does not pin its old key or value
  through the cursor. Skipping deleted positions or reclaiming old records must preserve
  traversal order and visibility of later inserts. Keep the constructor's iterable consumption, entry access, adder calls and
  iterator closing in language order. User iterators and callbacks run under the active
  delivery budget. An operation whose language semantics perform traversal does not relax
  the point-search contract for an independent `get` or `has`.
  [ECMAScript Map iterators](https://262.ecma-international.org/16.0/#sec-map-iterator-objects)
- **MAP-STATE-1** — The wrapper and its entries retain different kinds of state.
  Native hardening traverses ordinary properties and prototypes; Map entries occupy internal
  slots and preserve their specified mutability. Retention follows both keys and values,
  including an entry whose value points to the Map itself. A clean retained Map is a durable
  root of its already committed entries without rereading them at every checkpoint.

## Vectors

| Requirement | Input | Expected observation |
| --- | --- | --- |
| MAP-KEY-1 | Store under an object and retrieve using a second reference to it after restart. Try a different object with equal properties. Give both objects a throwing conversion method. | The alias hits; the distinct object misses. Neither method is called. Number 1 and string "1" remain distinct keys. All NaNs address the same entry and either signed zero finds the same zero entry. |
| MAP-KEY-1 | Persist a Map keyed with two distinct symbols of the same description and independently computed equal BigInts. Retain both symbols and reopen. | Both symbol aliases select their original distinct entries. Equal BigInts address one entry and remain distinct from a Number with the same mathematical value. |
| MAP-INDEX-1 | Open a cleanly closed vat with one million object-valued entries. Retrieve the last inserted value and read one scalar field. Repeat from a fresh process for an absent key. | Only the selected value body can be materialized on the hit. The miss materializes zero value bodies. Both operations meet the [cold wake budget](vat-wake.md), including when a backend serves the pages from memory. |
| MAP-WRITE-1 | In a million-entry Map replace one value and stage a syscall in a quiescent delivery. In the next delivery delete its successor, stage a second syscall and exhaust fuel. Retry that delivery with sufficient fuel, then commit the group and reopen. | The replacement stays staged across the failed attempt. The live retry starts with the successor and original size visible. The final checkpoint changes only the two selected entries and bounded index and heap metadata. Each successful delivery's syscall appears in the output once. A read-only delivery writes zero Map entries. |
| MAP-WRITE-1 | In one delivery insert a fresh key, replace its value and delete it. Read the entry and size after each change. | Reads see each update immediately. Relative sizes are +1, +1 and 0. A stale or corrupt snapshot yields a delivery failure distinct from a successful missing-key result. |
| MAP-WRITE-1 | Start with a committed key storing undefined. Delete it, check size and membership before commit, then reinsert it with a different value and reopen. | Initially the key counts toward size and has returns true. The pending deletion decreases size and has returns false even though get still returns undefined. Reinsertion restores size and the new value survives reopen. |
| MAP-ITERATION-1 | Start a Map iterator and consume one item. Delete a pending key, replace an existing key's value and reinsert the deleted key. Retain the iterator, commit, and reopen before consuming the rest. | The iterator skips the deleted position, observes the replacement in its original position, and yields the reinserted key at the end. Exhaustion remains permanent after new entries are added. |
| MAP-ITERATION-1 | Construct a Map from a custom iterable whose entry getter throws and whose iterator has an observable return method. Separately add an entry during `forEach` and clear the original entries. | Construction performs the specified iterator close. `forEach` observes the live insertion order, and callback work shares the delivery budget. |
| MAP-STATE-1 | Harden a Map with an object value. Mutate that value and add an entry pointing to the Map. Retain only the Map across a restart. | The wrapper remains frozen. The updates survive, the self-reference compares equal to the Map, and a subsequent scalar lookup performs no reachability walk. |

## Registry

The [native Map iteration registry](../registries/script-map-iteration.md) specifies
the iterator, forEach and clear behavior and its durability and fuel acceptance vectors.

## Decisions

The [cold lookup requirement](../decisions/cold-map-lookup.md) governs the future persistence
acceptance gate. The [realm profile](../decisions/realm-capabilities.md) governs native
authority and hardening.

## Open questions

The first durable layout can use a native store index or a bounded persistent tree.
Both must pass the same cold-read, equality and interrupted-update vectors.
