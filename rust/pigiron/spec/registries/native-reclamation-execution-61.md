---
id: native-reclamation-execution-61
kind: registry
target: rust
depends: [native-reclamation-profile-61, native-reclamation-heap-61]
affects: [RECLAIM-COMPAT-1, RECLAIM-BOUNDS-1, RECLAIM-LIVE-1, RECLAIM-DEAD-1]
---

# Execution point census

The [key registry](native-reclamation-execution-61.tsv) enumerates 100 address patterns in
Execution for layout 3 and `61+consumer-invoke-1` with the Json61 profile.
The registry includes both grant namespaces, five Promise codec selectors, three suspension
layouts, and four selector branches within the bound-function namespace.
The source column locates constructors or prefix constants relative to `src/`.
The record codec column identifies the corresponding runtime format.
All Value fields use the [exact profile's Value rules](native-reclamation-heap-61.md#key-and-value-grammar)
and each field's narrower decoder and brand checks.

## Address grammar

Each prefix is literal ASCII except `promise/+0N`, which means the eight bytes
`promise/` followed by one selector byte.
`-` is an empty tail.
Integers are unsigned big endian. `object` is a nonzero ObjectId.
`id` is a nonzero eight-byte identity in the domain selected by the prefix.
`host` and `compartment` are u64 values checked against the applicable enrolled
host or guest registration. Guest admission uses a nonzero guest identity.
`digest` is exactly 32 bytes.
`name` is the remaining UTF-8 byte string of the lexical or declaration name.
Validate the name's role in the defining scope and retained artifact where appropriate.
`utf16` is an even sequence of at most 65,536 big-endian units, including the empty sequence
and lone surrogates. `encoded-name` adds the String tag `05`.
Suffixes `00` through `03` are literal single bytes.

A reaction index is a u64 below 1,024 and strictly below the owning Promise's pending count.
A job index is u64 and requires membership in the exact queue window.
A request `ordinal` is a nonzero u64 and requires membership in the generator FIFO.
An `entry` is a u32 below 65,536, subject to the decoded owner's tighter count.
Spread entry indices use u32 and require a separate `next` bound. A sparse Array spread
builder can advance `next` over holes without advancing its stored entry count.
A for-in snapshot level is a u32 in `1..=256`.
A frame's `scope` index is below 513 and a `value-slot` index is below 2,050.
Loop, pattern, reference, spread and literal slot indices are u32 below 256.
Pending completion slots use the same index ceiling. The selected layout and joint
header count checks narrow every slot further.
A `builder` key is a selector byte (0 Await, 1 Generator, 2 AsyncGenerator),
then a nonzero eight-byte owner identity in the selected domain, then a u32 slot below 256.
A `private` tail has a u16 width, exactly that many bytes of canonical object or permitted
native receiver (at most 130), then an ObjectId for the private scope and a u32 ordinal.
Require the defining class's private element plan.

Resolve every object or auxiliary identity against its typed allocation frontier.
The [Allocation census](native-reclamation-heap-61.md#allocation-frontiers) distinguishes
the Promise auxiliary, object, Symbol, for-in and spread domains.
The same numeric identity can occur in several domains or roles.
Documented limits and arithmetic checks apply to address framing; exact ownership and
canonical bodies still require the named codecs and cross-point proofs.

## Roots, authorities and callable companions

| Families | Ownership and forward dependencies |
| --- | --- |
| Host and guest admission | Each valid independent grant roots its 32-byte Code record. Verify the exact artifact hash, source digest, compatible profile, compartment namespace and home registration. A grant may exist before evaluation. [Install and resolve](../../src/program_wire.rs) |
| Global lexical and function name | The enrolled compartment owns cells and global-function name markers. Cell flags `00` and `01` have no Value. Flags `02` and `03` carry one Value. The global name marker is `01` and participates in binding checks. Follow the global object's current property contents through its descriptor; a name marker alone does not encode a callable. [Binding writer](../../src/vm/bindings.rs), [Cell codec](../../src/vm.rs), [function declarations](../../src/vm/closures.rs) |
| Scoped cells and closures | A live lexical scope retains its cells and their Values. A closure owns a digest, nonzero u32 function index, u64 home, global ObjectId and up to 256 captured ObjectIds, with a 52-byte fixed prefix and eight bytes per capture. Resolve the function layout, retained grant, home/global and actual scope roles. Captured `this` is a Value. The arrow new-target codec accepts Undefined, a constructor object, or an admitted manifest constructor. A method-home companion holds an ObjectId for the verified home. [Closure runtime](../../src/vm/closures.rs), [closure codec](../../gen/closure-record/src/lib.rs), [method transfer](../../src/heap/method_transfer.rs), [new-target codec](../../src/heap/arrow_new_target.rs) |
| Endowment home | Owner is a host-enrolled authority ObjectId plus a u32 operation. Its eight-byte home must agree with the host authority and realm. Any carried ByteOut Value must resolve the exact operation and home, including Values stored in Execution companions. [Home codec and lookup](../../src/heap/promise.rs) |
| Bound callable | The owner brand is the exact bound Function. Selectors `00`, `01`, `02`, `03` denote an eight-byte count/bytes header, the target, the receiver and each argument, respectively. Validate the constructibility relation, canonical captures, count up to 65,536, total argument bytes up to 8 MiB, and exact dense argument membership. The target must be callable. [Bound writer and transfer](../../src/heap/bound_function.rs) |
| Registered and fresh Symbols, wrapper slots | Registry spelling is a root for the corresponding registered Symbol. Validate reciprocal metadata kind `02` and UTF-16 text, even for the empty spelling. Metadata kinds `00` and `01` denote fresh absence and presence. Their first byte is followed by the u32 unit count. Each Symbol owns its metadata and applicable text. The Symbol wrapper's checked Value may name a dynamic Symbol; its Heap brand owns the slot. The BigInt wrapper owns one canonical tagged BigInt with no graph reference. [Symbol writer and transfer](../../src/heap/symbol.rs), [BigInt wrapper codec](../../src/heap/bigint_wrapper.rs) |
| Template site | The Code identity and function/byte offset select a verified template instruction. The site owns its cooked Array identity and its exact cooked/raw frozen structure. Check the complete site key and artifact binding; retaining Code retains a previously installed site cache so reevaluation preserves identity. [Template writer and transfer](../../src/heap/template_literals.rs) |

## Promise state and scheduler

- A Promise's Heap brand owns its state (`00` pending with count, `01` fulfilled or `02`
  rejected with a nonzero Value identity). Each pending reaction is owned by its Promise
  at an exact slot. Require both branches, their homes and their `Then` or `Resume`
  associations. `Then` carries an optional CallableId and a result capability; `Resume`
  carries a continuation identity. Validate the same reaction from the frame or private
  handler side where that role requires a reverse.
- The queue singleton has two u64 words, head and count. Job codec selectors 0 and 1
  select reaction jobs and thenable assimilation. Reaction jobs carry home, action,
  completion Value identity and optional script association. Thenable jobs carry the
  receiver Value identity, CallableId, Promise identity and optional script association in the
  generated layout. Decode both job variants before any disposition, including index and
  width checks. The ordinary [VM drain](../../src/vm/promises.rs) returns a publishable
  result with an empty queue and the [consumer entry
  point](../../src/vm/consumer_delivery.rs) requires quiescence. A transferred image
  still owes the queue check and a reverse range audit for orphan jobs. A runnable variant
  admitted by an explicit transfer reader needs a separate certified publication policy
  before being treated as an ordinary committed role.
- Resolvers have the [25-byte resolver format](../../src/heap/promise.rs), with Promise,
  gate, kind/deleted-metadata bits and home. A capability is either the intrinsic
  24-byte Promise/resolve/reject triple or the 25-byte general reaction capability
  `01` followed by result, resolve and reject Value identities. Validate callable
  brands and home, shared gate state (0 open or 1 used), role reciprocity and enrolled
  pin constraints. Gates, capabilities, Value/Callable records and the 40-byte job-script
  association are retained by all verified users. Their presence alone supplies no root.
  Resolve job-script references to the exact Code and compartment grant.
- [Promise.all executor and element codecs](../../src/heap/promise_aggregate.rs) persist
  home plus optional resolve and reject Value identities, and home plus aggregate identity
  and element index, respectively. A live element refers to its aggregate and verified
  callback slot. The aggregate's 25-byte body carries home, resolve identity, count,
  remaining count and open bit. Each 16-byte slot holds callback ObjectId and optional
  filled Value identity. Validate the sentinel and dimensions, callback identity and role,
  and ownership in both directions.
- [AllSettled and Any](../../src/heap/promise_combinators.rs) have distinct aggregate kinds
  0 and 1, with 46-byte aggregate, 21-byte element and 24-byte slot codecs. An aggregate
  carries result/resolve/reject Value identities, home, dimensions and phase. Element roles
  are fulfill, reject and Any-reject. Slots carry optional callback ObjectIds and a filled
  Value identity. Validate phase and sentinel, counts, exact slot range, all role-dependent
  payloads and reverse links. Retain an aggregate through its proved active users.
- [Finally](../../src/heap/promise_finally.rs) tags 0 and 1 are wrapper branches with home,
  callback and constructor Value identities. Tags 2 and 3 are continuation branches with
  home and original Value identity. Require the matching function brand, captured
  callable or constructor where prescribed and typed Value reachability.
- [Async-from-sync handlers](../../src/heap/async_from_sync.rs) require Heap tag `1e`
  and the reserved CallableId bit. Their 34-byte prefix selects result or close role,
  home, result capability and exact PendingReaction or RunnableJob owner. The result
  payload is a boolean and the close payload is a canonical iterator reference.
  An authorized scheduler owner retains the handler, the result capability and any
  iterator through it. Check the reverse owner, branch and role constraints and exclude
  the private object from ordinary guest references.

The [generated Promise codec](../../gen/promise-codec/src/lib.rs) is the authority for
exact branch encodings, optional fields and end-of-record checks.
The runtime [Promise reader](../../src/heap/promise.rs) supplies profile, bounded width,
kind and identity checks around those records.

## Frames, cursors and in-flight builders

| Families | Ownership and forward dependencies |
| --- | --- |
| Await frame and iterator close | The Root marker owns the Await frame. Validate reciprocal awaited Promise state, scheduler branch, result capability, actual admitted Code, home/global and callee. Select the full header layout, including its final class count and admitted predecessor widths, through the profile decoder. The high offset bit selects async iterator close and requires its exact auxiliary completion; an ordinary Await excludes it. Verify the compiler's suspension and close layout. [Continuation writer and reader](../../src/heap/continuation.rs), [async VM](../../src/vm/async_functions.rs) |
| Ordinary Generator | The generator Heap brand and status own any required 104-byte frame and eligible delegate. Start/yield states validate their exact resume site and slots. A completed generator owes the matching absence checks. The delegate is a length-prefixed iterator Value followed by a next Value. Check that both are admitted, with the iterator object and next method roles. [Generator transfer](../../src/heap/generator_transfer.rs), [frame and delegate writer](../../src/heap/continuation.rs) |
| AsyncGenerator headers and FIFO | The Heap object owns a 41-byte header (states 0 start, 1 yield, 2 executing, 3 draining, 4 completed) and at most 1,024 requests in `[head, tail)`. Each request has a Normal/Return/Throw tag, a capability ID and a canonical Value. Its 16-byte reverse record is generator ObjectId plus ordinal. Match request capabilities, each distinct Promise and its resolvers, activation vs drain exclusivity and absence in completed states. [Header and writers](../../src/heap/async_generators.rs), [ownership walk](../../src/heap/async_generators/transfer.rs) |
| AsyncGenerator frame and drain | A 121-byte frame contains the target generator, head ordinal, exact mode and Generator layout. Executing state requires the reverse Await-owner record and pending/runnable scheduler reciprocity. LoopClose and delegated modes select the close or delegate auxiliary slot. The 57-byte drain record names two private Heap `20` handlers in pending reaction state and one in runnable job state. Each 42-byte handler companion must agree with token, request head, branch, home and scheduler owner. The reverse Await-owner codec is 17 bytes, with awaited Promise, owner tag and ordinal. Check each specialized branch and reject guest aliases. [VM resume](../../src/vm/async_generators/resume.rs), [drain validator](../../src/heap/async_generators/drain_transfer.rs) |
| Scope, Value and pending slots | All three layouts use the same nine table suffixes with different frame identity semantics. Scope is `00` absent or `01` plus ObjectId. Value slots use the frame layout to distinguish bare operands from tagged optional receiver/new-target/saved completions. Pending completion slots carry region, kind (Normal, Return, Throw, Break or Continue), target/sentinel and optional Value. Verify region, target and operands against the selected bytecode suspension proof. [Slot assembly and decoding](../../src/heap/continuation.rs) |
| Iterator, binding and literal slots | For-of carries acquire offset, adaptation bit and two bounded Values (iterator and next). Binding iterator distinguishes open and done. Binding reference carries site offset and a Scope, Global, Unresolvable or ScriptLexical selector. For-in or spread slots carry acquire/begin offset and typed cursor/builder identity. An object-literal slot carries begin offset, operand index and target ObjectId, with a 12-byte Await reverse owner or a 13-byte tagged Generator/AsyncGenerator reverse owner. Validate all sites, exact counts and reverse ownership. An owned reverse record alone does not make its associated frame reachable. [Slot codecs](../../src/heap/continuation.rs), [expression transfer](../../src/heap/expression_transfer.rs) |
| For-in | A live frame owns its cursor with current object/native reference, snapshot dimensions, visitation and reverse indexes. Snapshot and visit records carry encoded names. The seen record maps name to visit ordinal. Validate units, limits, hidden/nonenumerable names, exact membership and history, up to 256 levels, 65,536 names and 16 MiB of activation name bytes. The Active owner is a construction state that requires publication-path proof or an explicitly admitted owner interpretation. [Cursor writer and transfer](../../src/heap/for_in.rs) |
| Spread | A live frame owns its builder with a 30-byte header and the exact entries and callee/receiver companions selected by kind. Retain the typed dependencies of every applicable Value. Validate entry count, bytes, dense call lists or sparse Array positions, and reverse frame owner. The writer allows 65,536 stored entries and 8 MiB per builder and 131,072 entries and 16 MiB across the activation. [Spread writer](../../src/heap/spread.rs), [transfer audit](../../src/heap/expression_transfer.rs) |
| Class builder, derived heritage and reverse owners | An active suspension owns each class builder or heritage slot. Builder body contains constructor, opener and next member; heritage holds its saved scope and opener. Check exact compiler plan and suspension slot, constructor/prototype/scope and corresponding reverse owner. Validate abandoned and complete class transitions separately so their ordinary objects and already published metadata remain usable. [Class writer and validation](../../src/heap/classes.rs), [derived writer](../../src/heap/derived.rs), [transfer](../../src/heap/class_transfer.rs) |
| Class objects, derived binding and private elements | Constructor companion is 25 bytes with function/opener, prototype, scope and lifecycle. Member companion is 12 bytes with constructor/offset. Computed key values can contain dynamic Symbol references; class-element arrow holds the owning constructor identity selected by the member plan. Derived binding includes this state and checked new-target/super-constructor references; a derived arrow carries the captured derived scope. Private scope carries constructor and abandonment information; private method records select callable identities by class plan. Private element ownership starts with the validated receiver, including manifest/authority receivers of their appropriate lifetime, and the private scope/ordinal determines the field or method role. Tags 0, 1, 2 select canonical field Value, method marker and accessor marker. A class scope must not create a strong edge to every instance carrying its private brand. Validate key canonicalization, home and association in both directions. [Class and derived VM writers](../../src/vm/classes.rs), [private encodings](../../src/heap/private_classes.rs), [private transfer](../../src/heap/class_transfer/private.rs) |

JSON and Reflect list work arrays, the active dispatch cursor, parser/compiler
structures and native call-local accumulators live in the VM or a function activation.
Normal committed suspension serializes only the point families above.
The collector still needs a checked proof of the exact publishable writer paths and the
classification of transient forms that transfer can read. A rejected or rolled-back
delivery supplies no evidence that an arbitrary regular-table row is removable.

## Verification and remaining proof

Run `python3 targets/native/check-reclamation-execution-61.py` from the PigIron package.
The check reconciles the registry with Rust address constructors, generated Promise key
selectors, the three frame table dispatches and the independent transfer entry points.
Boundary cases test malformed tails and unknown prefixes.
The checker checks address framing; profile codecs establish canonical receiver Values
and record semantics.
It reads the retained layout 3 SQLite fixture in immutable mode and classifies its 37
Execution points across 16 roles.
It independently checks that the retained grants match the exact profile's Code and that
the active Await references its root, Code, result capability, pending Promise and Resume
reaction. The existing `consumer_json_state_reopens_with_live_pin_and_retires_once`
[checkpoint test](../../tests/json61_checkpoint.rs) exercises the real transfer export
and normal replay at the same tuple.

This census grants no removal authority. General point body and ownership verification,
exact forward/reverse range checks, protected enrollment and publication binding,
a metered successor for all fanout, and complete mark and deletion proofs remain
collector implementation work. Transfer dispatch validates selected families, and
some roles require writer/reader audits beyond its checks. A malformed, misplaced or
unsupported record anywhere in a generation prevents promotion.
