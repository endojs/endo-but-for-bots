# Capacity refusal during required iterator installation

On `541e3efac`, both iterator readiness sites reach a genuine partial installation
under the standalone native delivery API.
A slot ceiling refuses after one property is installed.
A chunk ceiling refuses after three method properties are installed, when the installer
tries to allocate the pending Intl string data.
Both failures restore the original installation floor and leave the interrupted VM
unable to produce a checkpoint.
Reconstruction from the predecessor and exact-fuel retry produce the same output and
byte-identical successor snapshot as the uninterrupted reference.

## Fixture and results

The [probe](probe.rs) starts with one unlocked native snapshot containing the normal
delivery emit binding.
The script interns `get` and `__ironhorseDataVersion` as JSON keys.
Neither key is in the compiled symbol atoms or the reconstructed predecessor.
The acquired-`next` route interns the keys in the source iterator method before
returning a native Array Iterator.
The Array route parses them before constructing from an Array.
The reference installs the corresponding Map and Intl properties and emits byte 31
through a subsequent observable Proxy read.

The [instrumentation](instrument.py) sets real arena limits at the first armed
installer call with both names above the floor.
The slot limit allows one additional arena record.
The chunk limit allows the occupied bytes plus already reserved side storage and
permits no new chunk allocation.
Setting the limits at the installer isolates the required work from admission, JSON
parsing, and the earlier iterator method.
The wrapper records the actual partial descriptor state and resumes the original
allocation unwind.

| Preparation site | Quota | Limit | Refusal raw | Whole | Remaining from 1,000,000 | Installed slots before refusal |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Acquired `next` | HeapSlots | 1,136 slots | 7,957,496 | 121 | 999,879 | 1 |
| Acquired `next` | Heap | 18,118 bytes | 7,957,496 | 121 | 999,879 | 3 |
| Intrinsic Array | HeapSlots | 1,125 slots | 6,019,192 | 91 | 999,909 | 1 |
| Intrinsic Array | Heap | 18,076 bytes | 6,019,192 | 91 | 999,909 | 3 |

Each receipt reports the raw debit measured at installer entrance.
The slot failure leaves `Map.prototype.get` installed, ahead of `WeakMap.prototype.get`.
The chunk failure leaves both methods installed and still lacks
`Intl.__ironhorseDataVersion`.
The chunk arena gains no bytes before either failure.
The installer restores floor 93 for acquired `next` and floor 92 for the Array.
The old VM retains the fresh name suffix and partial property slots in memory.
The delivery returns a quota failure and the failed VM refuses snapshot creation.

The retry discards that VM, restores the original checkpoint, and uses the reference's
exact whole fuel budget.
Acquired `next` returns raw and gross 11,698,656, and the Array returns raw and gross
9,694,256.
Both emit byte 31, finish with zero remaining fuel, and match the uninterrupted
dispatch count and all successor snapshot bytes.
The snapshot equality covers name layout, property order and allocation outcome.

## Identifier exhaustion

The separate diagnostic reproduces the existing
`repeated_suffix_that_exhausts_during_expansion_preserves_legacy_installation`
fixture with a duplicate `all` spelling and one real identifier left.
It calls the iterator preparation helper against that state and compares with the
existing positional fallback.
Both create `resolve` at ID 86 and reach the exhaustion placeholder for `then`
at ID 87.
The flag, floor 86, name-table length 86, complete name list, selected reverse IDs,
binding history, and raw debit all match.
This is a direct helper control with a synthetic ID boundary, outside armed delivery.

## Reproduction and scope

Run from an Endo checkout holding the [pinned candidate](../candidate-base.txt) with
Rust 1.91.1 and cached Cargo dependencies.

```sh
probe=rust/engine/targets/native/evidence/m3/ready-qualification/capacity-refusal
"$probe/run.sh" | cmp - "$probe/observed.txt"
```

Only the disposable engine export receives the instrumentation.
The direct unlocked VM entry makes relevant pending intrinsic installation reachable.
The locked Endo adapter fixture and its MemoryStore and SQLite publication/replay are
covered by the [paired qualification](../README.md).
Here recovery is explicit reconstruction of a native snapshot container.
The experiment does not claim that an interrupted VM can be retried in place or that
the installer has a deterministic price for every fallback.
