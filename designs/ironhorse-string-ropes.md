## Iron Horse — Ropes for String Concatenation

| | |
|---|---|
| **Created** | 2026-12-30 |
| **Updated** | 2026-12-31 |
| **Author** | Kris Kowal (prompted) |
| **Status** | **Prototype enabled at 128 units. Parity checks pending.** |

## Status

Part 1 measured and designed ropes on the head of
https://github.com/endojs/endo-but-for-bots/pull/1719 (`47907ccae671`).
Part 2 added the representation. Part 3 enabled it after auditing the
read sites and measuring three thresholds. Part 4 owns the test262,
hardened262 and XS oracle checks.

## Problem

Iron Horse stores a string as one chunk of UTF-16BE code units. `concat_add`
(`rust/engine/ironhorse-vm/src/interp/strings.rs`) allocates a fresh chunk of
`a + b` bytes for every `+`. #1719 made that copy a plain arena-to-arena
`memcpy` with no decode, which is the constant-factor win, but a loop that
grows one string by appending still copies the whole string every iteration:
quadratic bytes copied, and, worse, quadratic bytes **allocated**, because the
collector runs only at a quiescent boundary and every intermediate string
stays in the arena until the crank ends. With the default 256 MiB chunk
ceiling that is not slow but fatal: a `+=` loop halts with `HeapExhausted` at
about 16,000 code units (`sum(2i) = n²` bytes, `16,000² ≈ 256 MiB`).

## Measurements

Probe: `rust/engine/ironhorse-vm/examples/string_probe.rs`, release build,
`RUST_MIN_STACK=33554432`, median of three runs on an idle 32-core host, at
PR #1719's head `47907ccae671`. `meter_raw` is the raw 16.16 meter index of one
run (divide by 65,536 for computrons).

| Shape | 1 K | 64 K | 1 M |
|---|---|---|---|
| `s += 'x'` loop (`plus_eq`) | 0.6 ms | **HeapExhausted** | **HeapExhausted** |
| `` s = `${s}x` `` loop (`template`) | 1.0 ms | **HeapExhausted** | **HeapExhausted** |
| push 1-unit strings, `a.join('')` (`join`) | 0.9 ms | 58.7 ms | 852 ms |
| `` `${a}-${b}-${c}` `` of three `n/3` operands, 100 times (`tpl3`) | 0.2 ms | 9.8 ms | **HeapExhausted** |
| #1719's `t = s + 'x'`, 1,024-unit `s`, `n` times (`concat_const`) | 0.8 ms | 54.9 ms | **HeapExhausted** |

The `+=` loop's slope, below the ceiling:

| units | 1,000 | 2,000 | 4,000 | 8,000 | 11,000 | 16,000 | 23,000 |
|---|---|---|---|---|---|---|---|
| median | 0.6 ms | 1.6 ms | 4.4 ms | 14.6 ms | 28.1 ms | 54.3 ms | HeapExhausted |
| `meter_raw` | 1.28 G | 2.56 G | 5.12 G | 10.26 G | 14.12 G | 20.58 G | |

Time quadruples per doubling (quadratic); the meter grows linearly, about
1.28 M raw (19.5 computrons) per iteration, because the per-iteration opcode
cost dominates `string_chunk_cost(i)` at these sizes. So today a guest pays a
linear computron bill for quadratic host work and a quadratic arena footprint,
which is the shape of a denial of service in a metered engine, as
`str_unit_at`'s comment already records for the read side.

`join` is linear (15.2x the 64 K time for 15.3x the units) and needs no rope.
`tpl3` and `concat_const` are linear in time but exhaust the arena at 1 M,
because each iteration's result (2 MiB, 2 KiB) stays until the crank ends.
The prototype measurements below revisit how many copies each shape needs.

**Verdict:** the loop shapes (`plus_eq`, `template`) are quadratic in practice
and the arena copy does not dominate them; the arena *allocation* does, and
it halts the crank. A rope makes both linear. Proceed to the prototype.

### Prototype, part 2 (representation off)

Part 2 (`build-ironhorse-string-ropes-20261230-2-prototype`) landed the rope
representation with `ROPES_ENABLED = false`: `Payload::Rope`, the 16-byte
`RopeNode`, `ChunkArena::alloc_joined` (the n-leaf `alloc_concat`),
`flatten_rope`, `Interp::str_flat`, `str_slot_len`, the threshold-taking
`concat_add` and the GC `debug_assert!`, tested in `concat_tests` with the
threshold passed explicitly. The census above counted the exhaustive
matches inside `ironhorse-vm`; a sixth is `encode_payload` in
`ironhorse-snapshot/src/slot_codec.rs`, which now refuses a rope
(`unreachable!`), the image format having no tag for one. Part 3 should
grep `Payload::String(` across the whole `rust/engine` workspace, not the
one crate. Two more things the engine lane, not the unit tests, caught:
`tests/allocation_admission_audit.rs` exempts only `fn concat_add`'s body
from its raw-reservation scan, so the decode path stays in that body and
the string case is a helper, and the arena helpers use no sized `vec!`. The probe at the branch tip before
(`d1002360f3`) and after that commit, same host and method as above but at a
load average near 100, so the times are noisier than the table above and
only the `meter_raw` column is a gate:

| Shape | 1 K before / after | 64 K before / after | 1 M before / after |
|---|---|---|---|
| `s += 'x'` loop (`plus_eq`) | 0.7 ms / 1.1 ms | **HeapExhausted** / **HeapExhausted** | **HeapExhausted** / **HeapExhausted** |
| `` s = `${s}x` `` loop (`template`) | 1.0 ms / 1.0 ms | **HeapExhausted** / **HeapExhausted** | **HeapExhausted** / **HeapExhausted** |
| `a.join('')` (`join`) | 1.0 ms / 1.0 ms | 63.0 ms / 64.4 ms | 1024.3 ms / 1015.8 ms |
| three-operand template (`tpl3`) | 0.3 ms / 0.2 ms | 11.1 ms / 11.0 ms | **HeapExhausted** / **HeapExhausted** |
| `t = s + 'x'` (`concat_const`) | 1.1 ms / 1.1 ms | 63.2 ms / 74.4 ms | **HeapExhausted** / **HeapExhausted** |

| Shape | `meter_raw` 1 K | 64 K | 1 M | identical |
|---|---|---|---|---|
| `s += 'x'` loop (`plus_eq`) | 1.28 G | — | — | yes |
| `` s = `${s}x` `` loop (`template`) | 1.48 G | — | — | yes |
| `a.join('')` (`join`) | 1.59 G | 171.84 G | 19242.05 G | yes |
| three-operand template (`tpl3`) | 247.66 M | 1.33 G | — | yes |
| `t = s + 'x'` (`concat_const`) | 1.30 G | 83.84 G | — | yes |

Both `HeapExhausted` columns are the same halt as before: with the
representation off nothing observable moves, which is what the part was to
prove.

### Prototype, part 3 (ropes on)

The control was part 2 at `fe78e81e77d25516faba338d0ea0d95bcf75f17d`.
Both builds used the release `string_probe`, `RUST_MIN_STACK=33554432`
and the default ceiling. The sizes are 1,000, 65,536 and 1,048,576.
Each cell gives the median of three runs in milliseconds on a shared
host, first the control and then ropes at 128 units. A dash means the
control halted with `HeapExhausted`.

| Shape | 1 K off / on | 64 K off / on | 1 M off / on |
|---|---:|---:|---:|
| `plus_eq` | 0.8 / 0.5 | — / 30.8 | — / 509.5 |
| `template` | 1.2 / 0.6 | — / 36.2 | — / 568.5 |
| `join` | 1.1 / 0.9 | 62.7 / 58.4 | 1002.5 / 958.2 |
| `tpl3` | 0.2 / 0.1 | 10.2 / 0.3 | — / 3.6 |
| `concat_const` | 0.9 / 0.5 | 59.8 / 30.4 | — / 496.0 |

The 64 K `+=` loop took less time than the old 16,000-unit loop
(60.3 ms in this run, 54.3 ms at #1719). From 64 K to 1 M, the input grew
16-fold. Elapsed time grew 16.5-fold for `+=` and 15.7-fold for the
template. Even `tpl3` and `concat_const` finish at 1 M. Each iteration
overwrites the previous result before anything needs its contents, so
most of those results cost only nodes.

Exact `meter_raw` with ropes follows. All nine successful control cells
had the same raw count and result. The six previously exhausted cells
have no control count. All six successful sizes in the original `+=`
slope table also matched exactly, including 20,578,297,312 at 16,000.

| Shape | 1 K | 64 K | 1 M |
|---|---:|---:|---:|
| `plus_eq` | 1280842312 | 85904640352 | 1889835141472 |
| `template` | 1477994312 | 100939909472 | 2645795522912 |
| `join` | 1593253968 | 171839802792 | 19242053946792 |
| `tpl3` | 247663608 | 1330900368 | 17831226768 |
| `concat_const` | 1299049768 | 83842142632 | 1341173895592 |

For the threshold comparison, each cell is the median of three probe
medians (three runs each) in milliseconds, varying the run order.
The result and raw count agreed at every threshold. Differences varied
by size and shape, so the prototype keeps the proposed 128 units.

| Shape | Size | 64 units | 128 units | 256 units |
|---|---:|---:|---:|---:|
| `plus_eq` | 1 K | 0.5 | 0.6 | 0.5 |
| `plus_eq` | 64 K | 33.9 | 36.8 | 35.1 |
| `plus_eq` | 1 M | 532.6 | 552.5 | 514.0 |
| `template` | 1 K | 0.6 | 0.6 | 0.7 |
| `template` | 64 K | 38.0 | 40.4 | 36.2 |
| `template` | 1 M | 593.8 | 579.8 | 583.9 |

## Design

### The node

A rope is a `Kind::String` slot whose payload is a new variant
`Payload::Rope(ChunkOffset)` naming a **node chunk** in the chunk arena. The
node payload is 16 bytes:

```
[u32 left][u32 right][u32 units][u8 depth][u8 left_kind][u8 right_kind][u8 0]
```

`left` and `right` are payload offsets of a string chunk or another node;
`*_kind` says which (0 string, 1 node), because a chunk header carries only a
length and cannot tell them apart. `units` is the total code-unit length, so
`.length` stays O(1) without a walk. `depth` saturates at 255 and is
diagnostic (§ Depth). The arena charge is `chunk_cost(16) = 20` bytes per
node, so a 1 M-unit `+=` loop holds 20 MB of nodes plus 2 MB of leaves, well
under the ceiling where today it needs a terabyte.

`Payload::Rope` is a new variant rather than a flag on `Payload::String` so
that a reader cannot take a node offset for code units by accident: a site
that matches `Payload::String(off)` never sees a node. The compiler finds
only part of the surface, though. Adding the variant to `Payload` at this
head and running `cargo check --all-targets` breaks exactly five exhaustive
matches (`interp/strings.rs:181`, `interp/natives/collection.rs:3333`,
`interp/numeric.rs:529`, `interp.rs:3922`, `value.rs:651`). The other sites,
183 lines of `Payload::String(` outside tests across 43 files (the largest:
`natives/dispatch.rs` 22, `natives/regexp.rs` 19, `coerce.rs` 12,
`strings.rs` 10, `property.rs` 9, `property/keys.rs` 7), are `if let` or
wildcard matches that would **misclassify a rope as a non-string** (a
`TypeError`, a wrong `ToString`, a miss in a `Map`) rather than panic. So the
prototype's audit is that grep, site by site, with a rule that makes it
mechanical: a site under `Kind::String` reads the offset through one helper,
`str_flat(&mut self, &mut Slot) -> ChunkOffset`, which flattens a rope and
rewrites the caller's slot. `flat_slot` does this on a copy before a
payload match. Wrapper data, symbol descriptions, property keys and
collection keys enter their tables flat so readers with a shared borrow
can use the offset directly. The parity lanes are the net for a missed site (§ Parity
and consensus). `Kind::String` is unchanged, so `typeof`, kind checks,
`ToPrimitive` and property-key coercion see a string.

### When `concat_add` makes a node

Both operands strings (after today's `ToString` of a non-string, which
renders a fresh flat string first), and `a_units + b_units >= ROPE_MIN_UNITS`.
Below the threshold it copies as #1719 does; the `alloc_concat` fast path
stays as the small case. The measured threshold is 128 units (§ Measurements).
At or above that threshold an empty operand returns the other one
unchanged. Either operand may itself be a rope. The node points at it
without flattening and reads its `units` and `depth` directly.

### Flattening

`str_flat(&mut self, slot: &mut Slot) -> ChunkOffset` delegates to the
chunk arena so the array join path can borrow the array separately.
On a miss, check that the flat chunk can fit before expanding a shared
tree. Walk iteratively, pushing the right child first. Fault every leaf
resident before borrowing mutable bytes. `alloc_joined` places one
block for all the UTF-16BE code units and copies in leaf order, using
the same free-block and tail paths as `alloc_concat`.

A binding load copies its slot. Rewriting that copy alone made 4,096
`charCodeAt` calls on a 65,536-unit string halt with `HeapExhausted`.
The arena now remembers the flat offset by immutable node offset for
the rest of this crank. Only nodes actually flattened get entries.
Copies reuse the same flat chunk. The cache goes away before GC can
move either offset.

**Flattening points.** Content reads need flat strings. Length, truth
tests and concatenation can use the node header.

- property-key coercion (`to_property_key_slot`, `interp/property/keys.rs`),
  so keys stay flat and interning is unchanged;
- `===`, `==`, relational compare and `switch` (`compare_payloads` callers in
  `coerce.rs`, `dispatch/iteration.rs`, `function.rs`, `property.rs`); a
  length mismatch answers `!==` without flattening;
- every native that takes `str_units`, `str_content` or `str_unit_at`
  (`natives/string.rs`, `regexp.rs`, `json.rs`, `array.rs`, `intl.rs`,
  `collection.rs`, `dispatch.rs`), `charCodeAt`-class reads included:
  `str_unit_at` stays O(1) **after** the flatten, and a rope that is read one
  unit at a time flattens once at its first read;
- host transfers and completed values flatten before exposure. Read-only
  diagnostics, including an uncaught throw, can inspect an unfinished crank.
  They join the UTF-16 units in host memory before decoding, so a surrogate
  pair may straddle leaves and rendering cannot allocate a guest chunk or
  replace the throw with a quota failure. Shared restore reconstructs
  function names from validated flat chunks.
- At crank end, visit occupied slots on dirty pages in ascending slot order.
  Every slot write dirties its page, so untouched lazy pages stay cold.
  Then use the GC inventory to find slots outside the arena, including
  array elements, Map values, promises and saved frames. Flatten remaining
  nodes in offset order and rewrite the holders in a second pass. This
  keeps allocation independent of hash table order. Native delivery and
  shared collection use the same boundary. A refusal leaves GC closed.

No live node reaches GC, checkpoint or snapshot. Unreachable node bytes
are ordinary arena garbage until GC reclaims them. The slot codec still
rejects ropes and the snapshot format stays unchanged.

### Depth and rebalancing

A left-deep chain of n appends takes n node reads at the final flatten.
The walk uses an explicit stack, and the length is available directly.
The prototype stores a saturating depth for diagnostics and leaves
rebalancing for later. The joined length cannot exceed the largest
flat chunk the ceiling allows. A later flatten can still halt with
`HeapExhausted` if there is no space for the result alongside the nodes
and other live data.

### Metering

`concat_add` keeps `self.meter.tick_string(a_units + b_units)` at the same
point as today, whether it copies or makes a node. The flatten charges
nothing: the bytes it copies were charged at each `+`, as XS's
`fxConcatString` charges them. A node allocation is not charged either,
because XS has no node and charging it would move every string-building
golden. Consequence, stated plainly: **the computron goldens
(`golden_computrons`, `consensus_ceiling_caps`) do not change**, and the
probe's `meter_raw` column must be identical before and after the prototype.
The guest pays what XS pays and the host does less work; a rope is purely a
representation change beneath an unchanged meter.

### Invariants the arena imposes

- **GC chunk roster.** `collect` gathers live offsets from each marked slot's
  `chunk_ref()` and the external holders, compacts, and rewrites those
  holders. A node's children are chunk-to-chunk references the roster cannot
  see and the compactor cannot rewrite. Because no rope survives a crank and
  GC runs only at a quiescent boundary, **GC never sees a rope**; the
  prototype asserts that (`debug_assert!` no `Payload::Rope` in the slot
  arena when `collect` is admitted) rather than teaching the compactor to
  walk nodes. If a later change wants ropes across cranks, `chunk_ref` grows
  to a transitive walk and `compact` rewrites child offsets inside node
  payloads, dirtying them.
- **Dirty bitmap.** Node allocation and flattening go through `place_block`,
  which dirties the header and payload extents as every allocation does;
  nodes are never written after allocation, so no other path dirties.
- **Lazy arena.** A node may live in a non-resident extent only after a
  restore, which cannot happen (no rope survives a crank). Within a crank
  the two-guard rule still binds: flatten faults every leaf with
  `ensure_payload_resident` before `bytes_mut()`, exactly as `alloc_concat`
  does, and never holds a `ChunkSlice` while faulting.
- **Determinism.** Nodes are immutable; a flatten allocates at the same
  `place_block` choice as `alloc` of the same bytes; the crank-end walk is in
  slot order. Two replicas with the same inputs produce byte-identical
  arenas at every checkpoint.
- **Side storage and the ceiling.** Node bytes count against the chunk
  ceiling like any chunk; `side_reserved` is untouched.

## Parity and consensus

The target is ECMA-262, not XS (`iron-horse-targets-ecma-262.md`), and a rope
changes no observable: `length`, every content read and every completion
value are identical after flattening. The XS oracle lane (`endot-ih`,
`--gate-meter-exact`) stays exact because the meter is unchanged (§ Metering).
test262 parity needs no new expectations; it is the detector: the
`String.prototype`, `RegExp`, `JSON` and property-key suites exercise every
read site, and a site the prototype misses fails them as a wrong result or a
`TypeError` on a long string (§ The node), which is why the new tests build
their ropes past `ROPE_MIN_UNITS` before every read they check. The
`consensus` feature build has no float or host-dependent step here. No
blocker found.

## Tests the prototype must add

In `concat_tests` style, each failing without the change:

- `+=` to 64 K and 1 M units completes with the right `length` and bytes
  (today: `HeapExhausted` at 16 K), and the probe's 64 K median is under the
  16 K median today;
- `meter_raw` of the `+=`, `template` and `join` probes is unchanged;
- a rope flattens correctly on `===`, `charCodeAt`, `o[s]`, `JSON.stringify`,
  `RegExp.prototype.exec` and `Map` keys, and `length` on a rope allocates
  nothing (decode counter stays 0);
- a rope of ropes (both operands ropes) flattens in order;
- `place_block` equivalence: flattening into a reused free block lands where
  `alloc` of the joined bytes lands (`concat_into_a_reused_free_block…`
  extended to n leaves);
- a snapshot taken after a crank that built ropes holds no node and restores
  byte-identically;
- `collect` after such a crank sees no rope (the assertion fires if the
  crank-end walk is skipped).

## Out of scope

- Collecting within a crank. Workloads that read or retain every
  intermediate string can still exhaust the arena.
- Rebalancing (§ Depth and rebalancing).

- `String.prototype.repeat`, `padStart` and `Array.prototype.join`: linear
  already.

## Decision log

- 2026-12-31 — Part 3 enabled ropes at 128 units, with a per-crank
  cache for copied slots and a deterministic walk of external holders
  after the slot walk. The GC pressure fixture now makes 600 appends
  to reach the same pressure threshold with cheaper intermediate strings.
- 2026-12-31: part 2 landed the representation off by default, so each
  commit passes the engine lane alone while the 183-site flattening audit,
  the crank-end walk and the switch-on wait for part 3; a `ROPES_ENABLED`
  constant rather than a feature so no build can carry ropes without the
  audit. `alloc_concat` became `alloc_joined(&[a, b])`, so the n-leaf
  flatten and the two-operand copy share one placement path, which the
  `concat_into_a_reused_free_block…` test now covers for n leaves.
- 2026-12-30: measured at #1719's head; the `+=` and template loops are
  quadratic and halt at 16 K units; `join` is linear. Designed
  `Payload::Rope` with crank-end flattening so GC, snapshot and the lazy
  arena never see a node. Prototype parked as the next part.
