## Iron Horse — Ropes for String Concatenation

| | |
|---|---|
| **Created** | 2026-12-30 |
| **Updated** | 2026-12-31 |
| **Author** | Kris Kowal (prompted) |
| **Status** | **Designed, measured; prototype part 2 landed (representation off); flattening sites and switch-on pending** |

## Status

Stage 1 of the shepherd regimen: measured and designed on the head of
https://github.com/endojs/endo-but-for-bots/pull/1719 (`47907ccae671`, which
is `llm` `8fdf259a52` plus the arena-to-arena `alloc_concat`), with no
prototype yet. The measurements say a rope is worth building (§ Measurements);
the design finds no parity or consensus blocker (§ Parity and consensus), so
the prototype is the next part. Kris asked for this with the press to merge
#1719: "give the mentat discretion to implement ropes."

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
because each iteration's result (2 MiB, 2 KiB) stays until the crank ends: a
rope defers that copy but does not remove it, so those two shapes are fixed by
collecting within a crank, not by this design (§ Out of scope).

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
prove. Switching ropes on (part 3) owes this table again.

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
`str_flat(&mut self, &mut Slot) -> ChunkOffset`, which flattens a rope and is
the only place `Payload::Rope` is unwrapped outside `concat_add`, `length`
and GC's assertion. The parity lanes are the net for a missed site (§ Parity
and consensus). `Kind::String` is unchanged, so `typeof`, kind checks,
`ToPrimitive` and property-key coercion see a string.

### When `concat_add` makes a node

Both operands strings (after today's `ToString` of a non-string, which
renders a fresh flat string first), and `a_units + b_units >= ROPE_MIN_UNITS`.
Below the threshold it copies as #1719 does; the `alloc_concat` fast path
stays as the small case. Start at `ROPE_MIN_UNITS = 128`: a node is 20 bytes
plus a later copy, so a result under about 64 units is cheaper to copy at
once; measure 64, 128 and 256 with the probe before fixing it. The empty
string operand returns the other operand unchanged (XS returns the
non-empty one too). Either operand may itself be a rope; the node points at
it without flattening, and `units` and `depth` are read from it.

### Flattening

`flatten(&mut self, slot: &mut Slot) -> ChunkOffset`: if the slot is a rope,
walk the tree iteratively (explicit stack, right child pushed first) to the
ordered leaf offsets, fault every leaf resident, then allocate one block of
`2 * units` bytes with `place_block` and copy each leaf in with `copy_within`
or `extend_from_within`, generalizing `alloc_concat` to n sources. The
result lands exactly where `alloc` of the joined bytes would, so a checkpoint
does not depend on whether a string was built flat or as a rope and then
flattened at the same point. The slot is rewritten to `Payload::String(flat)`
so the caller's copy reads flat from then on; nodes are never mutated
(§ Determinism), so another slot holding the same rope flattens again. A
memoizing forward pointer inside the node is a later optimization, taken only
if a measurement shows repeated flattening of shared ropes.

**Flattening points.** Everything that reads content flattens first; only
`length` and `concat` do not:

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
- `str_text_lossy`, host completion rendering (`render.rs`, `host.rs`), host
  transfers and `shared_persist.rs`;
- **crank end**: before the quiescent boundary where GC, checkpoint and
  snapshot run, a slot-arena walk flattens every rope slot. No rope survives
  a crank, so the snapshot image, the dirty bitmap's checkpoint, GC
  compaction and the format (`IRONHORSE_FORMAT_VERSION`, 26) see only flat
  strings and need no change.

The rope therefore lives only inside one crank, which is exactly where the
`+=` loop lives. A rope kept in a heap property is copied once at crank end,
linear, which is what XS would have paid at the last `+`.

### Depth and rebalancing

No walk is recursive (flatten, the GC fallback below, and `units` are
iterative or O(1)), so depth is not a safety bound. A left-deep `+=` loop of
n iterations makes a chain of depth n; with iterative walks that costs n
node reads at the one flatten, which is linear and acceptable. Boehm-style
rebalancing is therefore **not** in the prototype; `depth` is stored so a
later change can trigger it, and so a test can assert the shape. The one
bound that matters is the arena ceiling: a flatten that does not fit halts
with `HeapExhausted` where today the last `+` would, no earlier.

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

- Collecting within a crank, which is what would fix `tpl3`, `concat_const`
  and every other shape that merely allocates a lot; that is a GC admission
  change, separate from this design.
- Rebalancing and memoized flattening (§ Depth, § Flattening): follow-ons on
  measurement.
- `String.prototype.repeat`, `padStart` and `Array.prototype.join`: linear
  already.

## Decision log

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
