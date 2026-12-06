---
id: native-map-sources
kind: registry
target: rust
depends: [native-selective-wake, native-durable-map]
affects: [IH-WAKE-FIXTURE-1, IH-WAKE-POINT-1, IH-WAKE-ACCOUNTING-1, IH-WAKE-QUIET-1, IH-WAKE-RELEASE-1, IH-MAP-TRACE-1]
---

# Native Map source and revision crosswalk

| Provenance | Revision and scope |
| --- | --- |
| Roadmap and contract source | [Handoff tree][handoff] at `43958514e62f8bb16cd5cbc5ce27d8340d445b54`. Storage and collection §§1–2, with PigIron contract and workload sources listed below. |
| Stock engine inventory and COLL baseline | `372e6adc087e4ca66700caa6380001a5b6cffc73`, schema 38, meter 10. |
| Indexed Map trial | `017ebfbe424fdb575b5e151d6496b8ef79774171` plus the handoff's recorded experiment patch, with a distinct lock and build. |
| M3 delivery integration reference | `6a52af6b3eabdc8e51311f0e5b973202fbeea69e`, separately from `82aa45fb6`, which supplied the original-interface paired rollback baseline. Use the reviewed candidate commit actually under test for successor qualification. |
| ECMAScript source | `84b38ad852ff426795fa29cebc06949027336c64`. See [Map Objects](../upstream/ecma262-map.md), [AddEntriesFromIterable](../upstream/ecma262-map-add-entries.md), [IteratorClose](../upstream/ecma262-iterator-close.md) [CreateIteratorResultObject](../upstream/ecma262-iterator-result.md) and [Iterator Helper Objects](../upstream/ecma262-iterator-helpers.md). |

Freeze the actual archived stock and candidate revisions, patch and lock digests,
features, toolchains, artifact and binaries, SQLite build and settings, physical
discriminator, schema/meter, collection cadence and limits before a paired rebaseline.
Use the stock whole-COLL and trial one-row/co-resident-page results as failed
body-isolation controls in the recipe. Timing comparisons retain their separate
historical build scope. The M3 archived numeric red uses the same source revision
for the ordinary lazy stock control and an eager publication-path fixture, with distinct
platform/consensus Math builds. The isolated eager fixture's elevated capacity is
experimental. The default profile refuses the million-entry fixture after reading it.
Neither baseline supplies candidate access or idle work evidence. [Native evidence](../../targets/native/evidence/README.md#map-controls)

| Pinned source and requirement | IronHorse adoption |
| --- | --- |
| [WAKE-FIXTURE-1][wake] | IH-WAKE-FIXTURE-1, W1. Separate committed two-scale seeds and independent markers. |
| [WAKE-HIT-1][wake] | IH-WAKE-POINT-1 and IH-WAKE-RELEASE-1, W1. Selected body trace and byte-exact committed marker. |
| [WAKE-MISS-1][wake] | IH-WAKE-POINT-1 and IH-WAKE-RELEASE-1, W1. Interior and outside misses, no value body, committed zero. |
| [WAKE-ACCOUNTING-1][wake] | IH-WAKE-ACCOUNTING-1 and IH-WAKE-QUIET-1, W2. Count repeated work through close and challenge all scan paths. |
| [SQLITE-LAYOUT-1 and SQLITE-POINT-LOOKUP-1][layout] | IH-WAKE-POINT-1, IH-WAKE-ACCOUNTING-1 and IH-WAKE-QUIET-1. Compare mixed/isolated candidate acquisitions and WAL work. Use the source's layout verification vectors without importing its physical identifiers. |
| [PERF-HISTORY-1 and PERF-PUBLICATION-1][histories] | IH-WAKE-QUIET-1 and IH-WAKE-ACCOUNTING-1. Compare accepted and failed work, staged/published rows, grouped cadence and retained bytes. |
| [HEAP-LAZY-1, HEAP-EXECUTION-1 and TURN-PUBLISH-1][histories] | IH-WAKE-QUIET-1, IH-WAKE-RELEASE-1 and IH-MAP-PUBLISH-1. Verify idle-state isolation and the authoritative frontier/output. |
| [WAKE object-key and pin vectors][wake], [persistent Map][map] and [iteration registry][iteration] | Apply W1 to IronHorse wake, and E1/I1/P1/F1 to the successor Map profile. Borrow the guest identity fixture structure. The inherited pin protocol is outside the engine scope. |

[handoff]: https://github.com/endojs/endo-but-for-bots/tree/43958514e62f8bb16cd5cbc5ce27d8340d445b54
[wake]: https://github.com/endojs/endo-but-for-bots/blob/43958514e62f8bb16cd5cbc5ce27d8340d445b54/rust/pigiron/spec/nodes/vat-wake.md
[layout]: https://github.com/endojs/endo-but-for-bots/blob/43958514e62f8bb16cd5cbc5ce27d8340d445b54/rust/pigiron/spec/decisions/sqlite-collection-layout.md
[histories]: https://github.com/endojs/endo-but-for-bots/blob/43958514e62f8bb16cd5cbc5ce27d8340d445b54/rust/pigiron/spec/registries/native-workload-history.md
[map]: https://github.com/endojs/endo-but-for-bots/blob/43958514e62f8bb16cd5cbc5ce27d8340d445b54/rust/pigiron/spec/nodes/persistent-map.md
[iteration]: https://github.com/endojs/endo-but-for-bots/blob/43958514e62f8bb16cd5cbc5ce27d8340d445b54/rust/pigiron/spec/registries/script-map-iteration.md
