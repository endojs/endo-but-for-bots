---
id: typed-array-set
kind: behaviour
target: rust
world: closed
prefix: TASET
depends: [intrinsic-manifest-v22, fuel-balance, reflect-call, object-descriptors]
sources: [upstream:ecma262-typed-array-set, upstream:ecma262-typed-array-set-from-typed-array, upstream:ecma262-typed-array-set-from-array-like, upstream:ecma262-typed-array-set-element, upstream:ecma262-typed-array-set-to-uint8, upstream:ecma262-string-slice-integer, upstream:ecma262-reflect-array-like-length, upstream:ecma262-reflect-to-length]
---

# Native Uint8Array set

## Contract

The authenticated native successor admits the locked `%TypedArray%.prototype.set`
identity on fixed Uint8Array targets of up to 104,857,600 bytes.
Normal Call supplies the actual receiver and arguments to the synchronous VM dispatch.

```rust
fn typed_array_set(&mut self, receiver: &Value, args: &[Value]) -> VmResult<Value>;
```

The declaration describes an internal entry point.
Normal completion returns JavaScript undefined, including an accepted zero-length copy.

## Requirements

- **TASET-ENTRY-1** Check the actual receiver for the Uint8Array internal brand before
  touching the offset or source. An ordinary object inheriting a typed-array prototype
  fails with TypeError. A genuine branded instance succeeds with a custom prototype or
  hardening. Perform ToIntegerOrInfinity on the second argument once, with omitted
  offset treated as undefined. Preserve conversion hooks and their throws.
  Fractions truncate toward zero, including negative fractions in (-1, 0).
  NaN and signed zero select zero. A negative integral offset or negative infinity
  throws RangeError before selecting or reading the source. Select the typed path by
  source internal brand. The supported VM admits only fixed Uint8Array instances in
  this typed domain. Extra arguments have no algorithmic use.
- **TASET-TYPED-1** Use internal target and source view metadata in that order.
  Read their byte offsets and lengths from the branded view records. A poisoned
  public length, buffer, byteOffset, constructor, species or iterator has no effect.
  Reject positive infinity and a source length greater than the target space
  remaining at the selected offset with RangeError before accessing backing pages.
  Offset equal to target length fits only an empty source. Check the full offset
  domain before any narrowing. Copy bytes as they exist after offset coercion.
  A same-buffer copy has the result of taking the entire source range before any
  write, for both overlap directions, disjoint ranges and identical ranges.
  Preserve all target bytes outside the destination interval.
- **TASET-LIVE-1** On the other branch capture internal target length, then use
  ToObject on the source, followed by one Get of length with that boxed or original
  object as receiver and ToLength of its result. Null and undefined throw TypeError.
  Use admitted primitive wrapper semantics, including String code-unit indices
  and Symbol and BigInt scalars. Under the locked graph a BigInt scalar source has
  missing length and is empty. Test positive infinity and fit only after successful
  length normalization. Even a huge length or offset must pass through this ordered
  check without truncation. A failed bound reads no indexed source property.
  For each captured index in ascending order, form its canonical decimal string and
  perform one fresh Get, including inherited accessors, with the retained source as
  receiver. An absent property supplies undefined. Convert the returned value with
  ToNumber and Uint8 reduction, then perform the direct backing byte write before the
  next Get. Symbol and BigInt elements throw TypeError. NaN, infinities and signed zero
  become zero. Negative and oversized finite numbers truncate and reduce modulo 256.
  Neither an iterator nor a presence probe participates. No source property, conversion,
  or destination page bytes may be prefetched across an observable guest call.
  Later getters and conversions see the written prefix and live source and target
  mutations. A reentrant set can alter a destination page without the outer call
  losing changes outside its own next byte. Stop immediately on abrupt completion.
- **TASET-LOCAL-1** Typed copying uses bounded scratch of at most a constant number
  of 4 KiB backing pages. Copy rightward overlap from the end and leftward overlap
  from the start, or use an equivalent bounded scheme. Keep only backing points
  intersecting the source or destination intervals in the payload read set. Stage
  only changed destination pages, preserving bytes outside the slice on boundary
  pages. Sparse source holes supply zero bytes and clear formerly nonzero destination
  bytes. Delete a destination page when its complete new contents are zero.
  Untouched zero pages stay absent. No guest buffer, temporary durable point,
  or range-sized in-memory snapshot is needed. On the array-like route retain
  a constant number of source values and indices outside inherited guest calls.
  At a fixed copied span and fixed guest hook effects, backing-point probes and
  staged payloads are independent of total backing size and unrelated heap size.
  Per intersected destination page, probe at most two source pages and one
  destination page and stage at most one destination point change.
  Existing overlay and journal storage can grow with changed points.
- **TASET-WORK-1** Inherit native Call entry, Number conversion, boxing, property
  lookup and guest hook debits. Fixed brand and fit checks are covered by native
  entry. Before offset normalization and before array-like length normalization
  debit one at each step, after its Number conversion. The ordinary length Get
  pays its inherited property debit. For a fitting typed copy debit once, before
  the first payload read or stage, one credit per started 64 bytes of source range,
  the inherited byte-range tariff. This includes identical ranges and zero-filled
  source pages and adds zero for an empty range. For each fitting array-like
  element debit one before forming its key, covering the index and direct byte
  update. Get and conversion pay their inherited costs in order. No allocation
  or constructor-initializer retention tariff applies. Budget stop points and fuel
  are independent of sparse representation, overlap direction, layout and caching.
- **TASET-REPLAY-1** Use the current delivery overlay and ordinary nested guest Call.
  A caught guest throw exposes prior writes and effects. An uncaught guest throw
  remains a guest abrupt completion and retains prior effects for publication
  under the inherited delivery rules. Fuel or resource failure discards the failed
  delivery's writes, queued jobs and outbox effects, while any earlier successfully
  staged delivery survives. Storage faults use inherited group recovery from the
  committed head. Retrying against the equivalent pre-delivery state with sufficient
  budget produces the uninterrupted result. No pending native frame or point
  survives. Persist saved callables, bound functions, closures and aliased views
  through the existing authenticated tuple and codecs.
- **TASET-QUAL-1** Qualify the native registry's identity, transfer, predecessor and
  Test262 witnesses before changing a default or enabling browser selection.

## Vectors

`set` denotes the exact inherited method and bracketed byte lists denote Uint8Array
contents. Use fresh buffers unless the setup explicitly aliases a view.

| Requirement | Input or observation | Expected |
| --- | --- | --- |
| TASET-ENTRY-1 | Borrow set on an object inheriting Uint8Array.prototype and pass an offset with logging valueOf. | TypeError, empty log. |
| TASET-ENTRY-1 | For a branded target and a logging length getter use offset -1, then -0.9 in a fresh call. | First RangeError without a length read. Second writes from index zero. |
| TASET-LIVE-1 | Use a length getter throwing a sentinel with offset +Infinity. Then use length 0 and offset +Infinity. | First throws sentinel. Second RangeError. |
| TASET-LIVE-1 | Source length 9007199254740991 and a throwing index-zero getter, against a one-byte target. | RangeError, no index-zero Get. |
| TASET-LIVE-1 | Set from string `"92"` into bytes [5, 5]. Then use source `1n`, then Symbol, then source `[1n]` or `[Symbol()]`. | String writes [9, 2]. Scalar sources leave it unchanged. Either array source throws TypeError. |
| TASET-LIVE-1 | Into [7, 7, 7, 7], set an object with length 4, inherited index 0 equal to -1, a hole at 1, and indices 2 and 3 equal to 258.9 and Infinity. | [255, 0, 2, 0]. |
| TASET-LIVE-1, TASET-REPLAY-1 | Index 0 returns 257. Index 1 reads target index 0, sets a separate aliased index 2 to 9 with nested set and throws a sentinel. Catch the throw. | Index 1 observes 1. Exact sentinel. Target kept as [1, 0, 9]. No index 2 read. |
| TASET-TYPED-1 | On [1, 2, 3, 4, 5], set its first four bytes at offset 1. Separately set a view of its last four bytes at offset 0 of a fresh original. | [1, 1, 2, 3, 4] and [2, 3, 4, 5, 5]. |
| TASET-TYPED-1, TASET-LOCAL-1 | Source length 8194 at byte offset 4095 and destination at offset 4100 in the same 100 MiB backing, with nonzero boundary bytes and a zero interior page. Repeat leftward, disjoint, and with distinct backing; retain out-of-range sentinels. | Destination equals a saved pre-write slice. Source holes clear destination bytes. Outside sentinels and source bytes outside the destination stay intact. |
| TASET-WORK-1 | Call on admitted already-allocated views with lengths 0, 1, 64, 65 and equal offset/receiver work. Repeat dense, sparse and exact same range. | Payload debit 0, 1, 1, 2. For each nonzero payload debit stop with exactly one credit less than that debit remaining at bulk debit entry, regardless of later Script work. Observe no backing payload read or write. Compare hook and key work independently before each ordinary-path debit. |
| TASET-REPLAY-1, TASET-QUAL-1 | Use a valid prior staged delivery and a later set whose conversions stage output and a Promise job before exhausting fuel. Persist the callable and both aliases, reopen or transfer and retry with adequate fuel. | Failed delivery effects are absent and prior staged effects survive. Replay matches uninterrupted bytes, outbox and fuel in the exact tuple. |

## Decisions

[Native staging convention](../decisions/typed-array-set-admission.md).

The [native tuple registry](../registries/script-typed-array-set.md) applies the
existing versioning and qualification rules to the new native identity.

## Open questions

None for the native candidate.
The native tuple registry records qualification results and browser admission criteria.
