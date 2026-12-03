---
id: native-reclamation-heap-61
kind: registry
target: rust
depends: [native-reclamation-profile-61]
affects: [RECLAIM-COMPAT-1, RECLAIM-LIVE-1, RECLAIM-DEAD-1]
---

# Heap and Allocation point census

The [typed-key table](native-reclamation-heap-61.tsv) applies to SQLite layout 3 at
`61+consumer-invoke-1`, with the Json61 profile and its exact manifest.
It enumerates 29 Heap key families, including 34 header tags for one key family, and six
Allocation frontiers.
The key family is selected by the logical space and prefix before interpreting a record byte.
The table's codec locators are relative to `src/`.
Caps, graph edges, reverse ownership, and committed-state qualifications below are additional
obligations on the selected roles.

## Key and value grammar

- Hex prefixes denote one byte. ASCII prefixes denote those literal bytes.
  Allocation keys match the entire key. Heap keys match the prefix followed by the complete tail.
  The empty key is unsupported in either space.
- Integers use unsigned big endian. `object` and `symbol` each encode a nonzero identity
  in eight bytes and inhabit independent identity domains. An issued ObjectId always uses
  the object frontier.
  `u32` and `u64` include zero unless a role further restricts them.
- `utf16` is an even byte sequence of big-endian code units, including lone surrogates and
  the empty sequence. The property key and flag limit is 65,536 code units.
- `manifest-symbol` is a UTF-8 name for a well-known symbol in the exact manifest, up to
  128 bytes, excluding `species`. The dedicated `06` key represents `species`.
  An `own-key` suffix is one of `02 + utf16`, `06`, `08 + manifest-symbol`, or
  `17 + symbol`. A dynamic Symbol name is present in both the descriptor key and its
  index encoding. These are representations of one key, with one Symbol identity edge.
- A `radix-node` is one byte of depth in `0..15` inclusive and a u64 prefix smaller
  than `16^depth`. The root node has depth and prefix zero. `mask` is a u16 bitset.
  A present mask for selected members has at least one bit and must equal the union of
  the corresponding child positions.
- A `value` is a single exact-profile Value. Tags `00` through `03` are Undefined,
  Null, false and true, `04` is Number, `05` is String, `06` is ObjectId, `07`
  is a native selector, `0b` is a well-known Symbol, `0c` is a dynamic Symbol ID,
  and `0d` is canonical BigInt. The Number and BigInt codecs supply canonical framing.
  Native selectors `01..07`, `09..0e` are singleton selectors, `0f..10` carry
  the compact Error selector, `11` carries an exact-manifest intrinsic name, and
  `08` carries an authority ObjectId followed by a u32 operation.
  A native authority value requires the enrolled identity, home and authorized operation.
  The other native and well-known Symbol references resolve against the admitted profile.
  Every ObjectId and dynamic Symbol field carries a typed dependency, subject to the
  retired generation and private handler obligations below.
  A `canonical-value` uses `encode_map_key`, which normalizes negative zero and NaN.
  See [Value encoding](../../src/heap/value.rs).
- An own `descriptor` uses either a Value with all three data attributes true, an
  `08` accessor with flags and a byte count for the getter, an `09` function metadata
  record holding a String or canonical bounded arity Number, or an `0a` data record
  with a flags byte below seven and a Value. An absent accessor uses a zero-length
  field. Present accessors require a callable target and contribute its typed reference.
  `prototype-value` uses an allowed Null or object reference in the prototype codec.
  Canonical intrinsic prototype overrides use the manifest selector.
  See [property encoding](../../src/heap/property.rs).

The ordinary header codec is the [encode/decode pair in heap.rs](../../src/heap.rs).
The `1e` and `20` variants are intentionally decoded by their respective private
handler readers.
Recognizing one of these tags never licenses use as a guest object or generic function.
Header payloads are exact:

| Tag | Bytes after tag |
| --- | --- |
| `02`, `14` | u64 size, u64 next ordinal, u64 first ordinal, with size at most next minus first |
| `03`, `06`, `09` | u32 array length, backing byte length or UTF-16 unit count, respectively |
| `05` | backing ObjectId, u32 byte offset, u32 byte length |
| `08` | compact Error selector 1 through 4 for TypeError, ReferenceError, RangeError or SyntaxError |
| `0a`, `0b` | iterator kind byte, 0 key, 1 value, 2 entry |
| `0f` | constructibility boolean byte |
| `12`, `13` | boolean byte or eight canonical Number bytes, respectively |
| `15` | Set iterator kind byte, 0 value or 1 entry |
| `1a` | generator status byte, 0 start, 1 yield or 2 completed |
| Other listed tags | empty |

An indexed Map header's body is 24 bytes after its tag. The earlier unindexed
Map body and unindexed entry/order address forms are outside this tuple.

## Ownership and reachability

| Roles | Proof required before disposing of a point |
| --- | --- |
| All object headers | Validate the full header and issuance. Exclude private handler IDs from every guest reference. An ordinary header can still have a guest-compartment, template, object-literal or other role proved by companion records. Ordinary objects and all guest-visible brands can have own properties and an overridden prototype where permitted. Trace each stored descriptor, prototype, internal slot, and applicable Execution companion under the actual brand. |
| String, well-known Symbol, species and dynamic Symbol descriptors | Require the live owner and exact key kind. Validate exotic names against String, Uint8Array, Array and callable rules. Validate forward and reverse own-key index relationships and ordering. Only string descriptors use the `16` flag. Function metadata must have the writer's name or length role. The restricted Arguments callee is the permanent nonenumerable, nonconfigurable pair of the manifest ThrowTypeError accessors. |
| Own-key count, slot, position, and Enumerable flag | Decode count/next, dense slots and inverse positions exactly and audit cardinality in both directions. A slot body contains ordinal then own-key suffix. Positions contain a slot position. Resolve each to the exact descriptor, including a matching Symbol identity when applicable. An Enumerable flag is a one-byte boolean matching its string descriptor. Missing count is the empty-index case, subject to the reverse walk. See [index encoding](../../src/heap/property_index.rs). |
| PrototypeOverride, Nonextensible, ArrayLengthNonwritable | Trace the object's prototype if it is stored as an ObjectId. Validate prototype role and cycles and the manifest or Null alternatives. Check owner kinds and singleton marker bytes. An Array length marker requires Array. String and Uint8Array exotic descriptors and Array length are synthesized where specified instead of requiring duplicate descriptor points. |
| CompartmentReceiver and CompartmentConstructor | A receiver is Ordinary and holds version 1, a nonzero guest compartment number and the distinct Ordinary global ObjectId. Validate the matching root global and reverse guest registration. The constructor marker is version 1 and requires the permitted callable brand. Validate its realm role independently of kind. See [brand codec](../../src/heap/compartment.rs) and [guest allocation](../../src/vm/compartment.rs). |
| BufferPage, Uint8Array, ArrayBuffer | A view strongly references a backing ArrayBuffer. Validate checked offset plus length, backing bounds and the profile quota. Page suffix is a u32 page number, with one full 4096-byte padded body. Require an in-range page and valid tail padding. Missing pages read as zero. Verify all owned pages, including parts outside the span of any one reachable view. See [backing and page writer](../../src/heap/bytes.rs). |
| StringData, StringCursor, StringIteratorSource | The String header owns exactly the 256-code-unit chunks implied by its length, with a short final chunk. The iterator cursor is `00` when done or `01 + u32 length + u32 offset`. Its source chunks cover the remaining range, including the writer's one-unit lookbehind when needed. Check the offset against source length, surrogate boundary and the exact chunk frontier. UTF-16 bodies carry no object references. |
| ArrayCursor, MapCursor, SetCursor | An Array cursor is `00` when done or `01 + u64 index + receiver Value`. An active cursor traces its receiver. Map and Set cursors are `00` when done or `01 + u64 next ordinal + ObjectId`. Their targets must have the matching collection brand and next must be within its issuance frontier. Validate the owner iterator brand and kind and require exactly one cursor point per iterator. |
| Map and Set entry, order and mask | Key tails include owner and generation. Entry bodies carry ordinal and Value for Map, ordinal alone for Set. Order bodies carry the canonical key. Validate every forward/reverse pair, normalized key, mask path, generation/ordinal range and count. The active generation contributes key/value dependencies. Clear advances first without deleting the retired generation. Retired points still owe ownership, structural and transfer compatibility checks, including dynamic Symbol identity and excluded-handler checks where the codec requires them. Stale object bytes in retired records do not introduce a guest strong edge. See [Map](../../src/heap/indexed_map.rs), [Set writer](../../src/heap/set.rs) and [Set transfer check](../../src/heap/set/transfer.rs). |
| RegExpHeader and RegExpSource | The exact Heap prefixes are ASCII and use an ObjectId suffix. Match the `21` header, source and first `lastIndex` descriptor/index/flag companions. Source must meet header units and exact profile validation. The state header is version 1, u32 unit count, a flag count byte and those flag bytes. The source is UTF-16 including the empty body. Check ownership in both directions and admit the native RegExp proof. See [RegExp point writer and validation](../../src/heap/regexp.rs). |
| SymbolWrapper, BooleanWrapper, NumberWrapper and BigIntWrapper | SymbolData is the matching Execution slot for the owner and may reference a dynamic Symbol. BigIntData is canonical BigInt in its matching Execution slot. Boolean and Number payloads are inline. All four wrapper kinds retain their ordinary descriptor/prototype dependencies. |
| Function and specialized callables | The general Function header also hosts distinct roles determined by companions. Resolve closure Code, home, lexical scope and captures, resolver capability/gate and promise homes, Promise aggregate handlers, realm constructors and authority through their typed Execution and Root records. Specialized constructible, method, bound, finally and combinator headers require their role-specific Code, homes, captures and agreements. See [method transfer](../../src/heap/method_transfer.rs), [bound function](../../src/heap/bound_function.rs), [class transfer](../../src/heap/class_transfer.rs), [finally](../../src/heap/promise_finally.rs) and [combinator](../../src/heap/promise_combinators.rs). |
| Promise, DerivedScope, Generator, AsyncGenerator and private handlers | Resolve Promise brand/state and reactions, derived binding and constructor/class ownership, and generator brand/status with exact continuation, activation, request and resume-site ownership. An active private handler must have its authorized scheduler association and all captured dependencies. Guest descriptors, keys, roots and saved values must respect the private handler exclusions. Completed or inactive states still require the codec's absence and ownership checks. See [generator transfer](../../src/heap/generator_transfer.rs), [async generator transfer](../../src/heap/async_generators/transfer.rs), [drain transfer](../../src/heap/async_generators/drain_transfer.rs) and [async-from-sync transfer](../../src/heap/async_from_sync/transfer.rs). |

## Allocation frontiers

Each present frontier is exactly eight bytes and nonzero as emitted by its allocator.
A missing frontier is the initial state for that allocator and needs an independent absence
proof for every identity issued through it.
Advance and retain frontiers independently of object liveness, slot liveness or the
highest identity with a remaining record.
Each counter and all applicable identity associations must be validated at the same Head.

| Exact key | Issuance domain and source |
| --- | --- |
| `object` | Ascending ObjectIds, including reserved identities and object-brand identities of Promises, closures, iterator and handler objects. [Object allocation](../../src/heap.rs) |
| `script-compartment` | **Descending** guest compartment IDs, starting at or below u64 max and skipping occupied host globals. Validate guest numbering and reciprocal brands against protected host enrollment and distinguish independent host compartment IDs. Retain the last guest allocation as a lower boundary. [Guest compartment allocation](../../src/vm/compartment.rs) |
| `script-for-in` | Ascending cursor IDs that also address the cursor's snapshot, visited and seen records. [For-in writer](../../src/heap/for_in.rs) |
| `script-promise` | Shared ascending auxiliary identity space for gates, capabilities, saved values, job-script associations and continuations. Aggregate and combinator state, async-generator activations and drain tokens also use it. Async class builder addresses inherit the ID of the owning frame. Promise object identities are ObjectIds. [Promise allocator](../../src/heap/promise.rs), [VM caller](../../src/vm/promises.rs) and [class validation](../../src/heap/class_transfer.rs) |
| `script-spread` | Ascending spread builder IDs, with owner, callee, receiver and entry companions in Execution. [Spread writer](../../src/heap/spread.rs) |
| `script-symbol` | Ascending dynamic Symbol IDs. Registered identities and their reverse registry associations must survive when the registration roots them. [Symbol writer](../../src/heap/symbol.rs) |

## Transfer cross-check and admission

The independent [transfer dispatch](../../src/store/transfer.rs) checks admitted artifacts,
private and guest roles, and specific transfer obligations.
Its per-point checks touch constructible closure, Error, String Iterator, boxed scalar and
BigInt wrapper tags directly. Its RegExp, Arguments, finally, Promise combinator,
async-from-sync, async-generator, artifact, generator, class, template, for-in, Symbol,
bound-function and Set passes touch the companion roles above.
The Symbol pass invokes checks for dynamic property index and profiled Map references.
The for-in pass checks string Enumerable companions.
Unconditional Heap coverage still requires actual writer and decoder evidence for bare
metadata, arbitrary ordinary properties, prototypes, Array cursor, StringData, ArrayBuffer
pages, own-key indexes and full Map/Set structure.
Transfer dispatch allows logical data beyond the subsets that its individual validators
inspect. Passing it supplies neither census exhaustion nor proof of a complete graph.

The physical layout routes `03`, `04`, `12`, `18`, `19` and `1a` into the
collection path for Heap. Layout 3's Set mask representatives, slots and spills must resolve
to the logical `1a` grammar before classification.
See [routing](../../src/sqlite.rs) and [pack codec](../../src/sqlite/mask_pack.rs).

If a reserved prefix matches but the tail, record tag or body is malformed, reject that
point as malformed. If the key has no assigned role, record it as unsupported.
A transfer-reserved cross-space alias is misplaced even if the bytes are well formed for
its intended space. Unknown, malformed, multiply assigned roles, incomplete forward or
reverse proof, or unproven quiescence block promotion for the entire generation.
The only repeated key pattern in the registry is the disjoint tag dispatch on `Heap/01`.
Record tags are local to their codec. An Object header tag, property tag and Value tag may
have the same byte without any overlap in typed roles.
This census describes admission and ownership obligations. It grants no deletion authority.

## Census check

Run `python3 targets/native/check-reclamation-heap-61.py` from the PigIron package.
It reconciles the source address constructors, header decoder tags, and transfer dispatch,
checks the registry for overlapping role dispatch, and checks key framing on boundary cases
and the checked-in layout 3 profile 61 checkpoint.
The retained fixture exercises 245 points across 14 roles and has no packed mask rows.
The [logical inventory qualification](native-reclamation-profile-61.md#qualification-of-the-first-slice)
covers packed routing.
Record semantics and complete graph certification remain separate proof obligations.
