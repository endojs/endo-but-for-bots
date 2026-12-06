# D2 ordinary iterator lookup mutation controls

Revision `4e45b88941c4efcded49b3490fbd231be37cc239` provides the unchanged
control and the guest witness `ordinary_iterator_lookup_prices_and_replay`.
The witness derives the D2 whole-fuel boundary from the D1 receipt and the
number of ordinary owners and named slots that the guest layout requires the
lookup to examine.

The owner mutation removes the debit immediately before reading each owner.
The named mutation removes the debit immediately before reading each named
slot.
Each mutation runs independently and leaves the property traversal intact.
The unchanged run exercises both lookup sites on MemoryStore and SQLite.
Both mutants fail at the first MemoryStore one-short assertion
(`ironhorse_iterator_lookup.rs:174`) because the conversion succeeds with
529 whole fuel units.

| Run | Witness | Raw debit at one-short admission | Whole debit | Fuel remaining |
| --- | --- | ---: | ---: | ---: |
| Unchanged | Pass | Refused | — | 0 |
| No owner debit | Fails at one-short assertion | 34,661,568 | 528 | 1 |
| No named-slot debit | Fails at one-short assertion | 34,710,720 | 529 | 0 |

The tested pristine `property.rs` and `ironhorse_iterator_lookup.rs` matched
Git blobs `cc70595a4044a7f66cb3d30053a2a274087cd763` and
`fbfdfbb28351068015bd2d31e03660c21c84c358` in the pinned revision.

Run `./run.sh /path/to/endo /tmp/iterator-lookup-control-logs` from this
directory.
The runner extracts the pinned revision into a disposable source tree and
compiles there with Rust 1.91.1 and the offline Cargo cache.
It uses the checkout's Moddable submodule and generated XS bundles as inputs.
It leaves the full Cargo logs in the specified output directory.
