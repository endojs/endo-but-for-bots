//! Persisted row schemas shared by capture and restore.
use super::*;

/// One serialized `arrays` row as [`Interp::arrays_snapshot`] hands it
/// out: `(owner slot, spec length, items ascending by index)`.
pub type ArraySnapshot = (u32, u32, Vec<(u32, Slot)>);

/// One serialized `index_props` row as [`Interp::index_props_snapshot`] hands
/// it out: `(owner slot, high-water mark, items ascending by index)`.
///
/// The middle field is NOT an array `length` — an ordinary object has none,
/// and nothing bounds the indices. It is the greatest index ever stored plus
/// one, which only rises, so a row may carry a high-water mark with no items
/// left under it: that is the tombstone `resident_indexed_limit` reads to keep
/// the array-iterator cursor domain a since-deleted index opened.
pub type IndexPropsSnapshot = (u32, u32, Vec<(u32, Slot)>);

/// One serialized `collections` row: `(owner slot, kind code,
/// table_length, entries in insertion order)`.
pub type CollectionSnapshot = (u32, u8, u32, Vec<(Slot, Slot)>);

/// One built-in iterator cursor as the snapshot carries it (the ledger
/// `Iterators` row, the `ITER` atom) — [`Interp::iterators_snapshot`]'s
/// emission and [`RestoreSession::restore_iterators`]'s input. Kinds: 0-2 array
/// values/keys/entries, 3 for-in enumerator, 4 string, 5-7 collection
/// keys/values/entries, 8 for an `Iterator.from` generic wrapper, 9 for a
/// RegExp String Iterator, and 10-14 for the five lazy Iterator helpers
/// (map, filter, take, drop, flatMap), whose `result` names an internal holder
/// array rather than a reused iteration result. The cursor publication profile
/// adds kinds 16 through 18 for successor Map keys, values and entries. These
/// carry an inclusive ordinal and a source until exhaustion. Two legacy boundary
/// normalizations make the row pure data: a collection cursor's `index` is the
/// LIVE-ENTRY ORDINAL (the
/// `COLL` row compacts tombstones, so the ordinal IS the physical index
/// in the restored dense table), and `clear()`-staleness folds into
/// `done` (the absolute clear-generation counter is unobservable; only
/// "retired" is).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IteratorRow {
    pub owner: u32,
    pub kind: u8,
    /// The iterated slot (weak). `u32::MAX` — [`crate::value::SlotIndex::NULL`]
    /// — for a string iterator, whose text lives in `str_bytes`. For a for-in
    /// enumerator (kind 3), the prototype level it is stepping.
    pub iterable: u32,
    pub index: u32,
    pub done: bool,
    /// The reused `{value, done}` result object's slot. For kind 8, an
    /// internal arena holder containing the cached `next` value.
    pub result: u32,
    /// A for-in enumerator's keys as `(id, index)` pairs (`id == 0` ⇒ an
    /// array index): the own string keys of every level listed so far, in
    /// order, where a key that was gone at its turn is `(0, u32::MAX)`.
    pub enum_keys: Vec<(u16, u32)>,
    /// A String or RegExp String Iterator's UTF-16BE input; kind 4 uses `index`
    /// as a byte offset. For M4C1 tags 16 through 18 this is instead the
    /// eight-byte ordinal payload, never text. See [`Self::map_cursor`].
    pub str_bytes: Vec<u8>,
}

impl IteratorRow {
    /// Decode a full-width inclusive bound for a successor Map iterator.
    /// Other kinds and malformed payloads have no such bound.
    pub fn map_cursor(&self) -> Option<u64> {
        if !matches!(self.kind, 16..=18) {
            return None;
        }
        Some(u64::from_be_bytes(
            self.str_bytes.as_slice().try_into().ok()?,
        ))
    }
}

/// One guest or bound function's serializable metadata.
#[derive(Clone, Debug, PartialEq)]
pub struct FunctionRow {
    pub owner: u32,
    pub segment: Option<u32>,
    pub body_start: Option<u64>,
    pub body_len: u64,
    pub closures: u32,
    pub name: String,
    pub arity: u32,
    pub name_chunk: u32,
    pub is_generator: bool,
    pub home: u32,
    pub class_derived: Option<bool>,
}

/// One `Function.prototype.bind` wrapper's internal slots.
#[derive(Clone, Debug, PartialEq)]
pub struct BoundFunctionRow {
    pub owner: u32,
    pub target: u32,
    pub this_arg: Slot,
    pub args: Vec<Slot>,
}

/// Atomic snapshot unit for guest callability.
///
/// Segment indices in `functions` refer to the compact `segments` vector.
/// Constructor links, bound data, and deleted metadata are bundled because
/// carrying any one without the function rows would restore a partial exotic.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FunctionStateSnapshot {
    /// Shared Realm profile and compartment contexts; absent for standalone heaps.
    pub shared: Option<SharedMachineSnapshot>,
    /// Boot-native name chunks move during GC even though their code and
    /// identities are rebuilt. None denotes the legacy boot-offset contract.
    /// Some carries the authoritative surviving subset; absent owners may
    /// already have been collected and their slots reused by guest objects.
    pub native_names: Option<Vec<(u32, u32)>>,
    pub segments: Vec<Vec<u8>>,
    pub functions: Vec<FunctionRow>,
    pub bound_functions: Vec<BoundFunctionRow>,
    pub ctor_prototypes: Vec<(u32, u32)>,
    pub deleted_meta: Vec<(u32, u16)>,
}

impl FunctionStateSnapshot {
    pub fn is_empty(&self) -> bool {
        self.shared.is_none()
            && self.native_names.is_none()
            && self.segments.is_empty()
            && self.functions.is_empty()
            && self.bound_functions.is_empty()
            && self.ctor_prototypes.is_empty()
            && self.deleted_meta.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProxyRow {
    pub owner: u32,
    pub target: u32,
    pub handler: u32,
    pub revoked: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProxyRevokerRow {
    pub owner: u32,
    pub proxy: u32,
    pub name_chunk: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProxyStateSnapshot {
    pub proxies: Vec<ProxyRow>,
    pub revokers: Vec<ProxyRevokerRow>,
}

impl ProxyStateSnapshot {
    pub fn is_empty(&self) -> bool {
        self.proxies.is_empty() && self.revokers.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AccessorRow {
    pub owner: u32,
    pub id: u16,
    pub get: Option<Slot>,
    pub set: Option<Slot>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IntlBoundFunctionRow {
    /// 0 = Collator compare, 1 = NumberFormat format.
    pub kind: u8,
    pub function: u32,
    pub owner: u32,
    pub name: String,
    pub name_chunk: u32,
    pub arity: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PrivateValueRow {
    pub receiver: u32,
    pub brand: u32,
    pub value: Slot,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PrivateAccessorRow {
    pub receiver: u32,
    pub brand: u32,
    pub get: Option<Slot>,
    pub set: Option<Slot>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PrivateElementSnapshot {
    pub values: Vec<PrivateValueRow>,
    pub accessors: Vec<PrivateAccessorRow>,
}

impl PrivateElementSnapshot {
    pub fn is_empty(&self) -> bool {
        self.values.is_empty() && self.accessors.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DisposalRecordRow {
    pub resource: Slot,
    pub method: Slot,
    pub pass_resource: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DisposableStackRow {
    pub owner: u32,
    pub disposed: bool,
    pub asynchronous: bool,
    pub records: Vec<DisposalRecordRow>,
}

/// A `WeakRef` instance's internal slot (`WKRF`): the owner and its
/// `[[WeakRefTarget]]`, `u32::MAX` once a collection cleared it.
#[derive(Clone, Debug, PartialEq)]
pub struct WeakRefRow {
    pub owner: u32,
    pub target: u32,
}

/// One `[[Cells]]` record of a `FinalizationRegistry`: the weakly held
/// target (`u32::MAX` once dead and awaiting cleanup), the strongly held
/// holdings, and the weakly held unregister token (`u32::MAX` when absent).
#[derive(Clone, Debug, PartialEq)]
pub struct FinalizationCellRow {
    pub target: u32,
    pub holdings: Slot,
    pub token: u32,
}

/// A `FinalizationRegistry` instance's internal state (`FNRG`): the
/// cleanup callback, whether a cell died since the last cleanup, and the
/// cells in registration order.
#[derive(Clone, Debug, PartialEq)]
pub struct FinalizationRegistryRow {
    pub owner: u32,
    pub callback: Slot,
    pub changed: bool,
    pub cells: Vec<FinalizationCellRow>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SavedJumpRow {
    pub target_pc: u64,
    /// Canonical code-segment index. Legacy rows without this field resolve
    /// through the enclosing saved frame's current function.
    pub segment: Option<u32>,
    pub stack_offset: u64,
    pub locals_len: u64,
    pub id_map: Vec<(u16, u64)>,
    pub call_depth_offset: u64,
    pub env: Slot,
    pub flag: u8,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SavedFrameRow {
    pub locals: Vec<Slot>,
    pub id_map: Vec<(u16, u64)>,
    pub args: Vec<Slot>,
    pub this_val: Slot,
    pub env: Slot,
    pub cur_func: u32,
    pub cur_target: bool,
    pub target_func: u32,
    pub strict: bool,
    pub result: Slot,
    pub stack_slice: Vec<Slot>,
    pub jumps: Vec<SavedJumpRow>,
    pub resume_pc: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GeneratorRow {
    /// 0 = SuspendedStart, 1 = SuspendedYield, 2 = Completed.
    pub state: u8,
    pub owner: u32,
    pub frame: Option<SavedFrameRow>,
}

/// A suspended async function, carried with its promise cluster. Completed
/// instances have no resumable state and are omitted.
#[derive(Clone, Debug, PartialEq)]
pub struct AsyncRow {
    pub owner: u32,
    pub frame: SavedFrameRow,
    pub result_promise: u32,
    pub resolve: Slot,
    pub reject: Slot,
}

/// One queued `next`/`return`/`throw` request on an async generator (the
/// serialized [`AsyncGeneratorRequest`]): the completion it asks for, its
/// value, and the resolving-function pair that settles the request's
/// promise (an ordinary `promise_functions` pair, carried in `PRMS`).
#[derive(Clone, Debug, PartialEq)]
pub struct AsyncGeneratorRequestRow {
    /// 0 = Next, 1 = Return, 2 = Throw.
    pub status: u8,
    pub value: Slot,
    pub resolve: Slot,
    pub reject: Slot,
}

/// One async generator instance (the serialized [`AsyncGeneratorData`]),
/// carried in `ASYN` beside the async-function activations. Unlike an
/// async function, an async generator is a guest-held object whose row
/// `.next()` consults in EVERY state — between yields it has no reaction
/// anchor at all — so every live instance travels, completed ones
/// included (a completed row is what makes a later `next()` answer
/// `{done: true}` instead of finding a plain object).
#[derive(Clone, Debug, PartialEq)]
pub struct AsyncGeneratorRow {
    pub owner: u32,
    /// 0 = SuspendedStart, 1 = SuspendedYield, 2 = Awaiting, 3 = Completed.
    /// `Executing` never reaches a persistable boundary (quiescence
    /// requires the async-generator run stack empty) and is refused.
    pub state: u8,
    /// The suspended activation: present exactly when the state is not
    /// Completed. A SuspendedStart frame is a fresh activation, with no
    /// operand stack and no handlers.
    pub frame: Option<SavedFrameRow>,
    /// Requests queued behind the active one, oldest first; empty unless a
    /// request is active.
    pub requests: Vec<AsyncGeneratorRequestRow>,
    /// The request being served: absent while suspended at start or at a
    /// yield, present while Awaiting (a body `await` or a yielded value),
    /// and present on a completed instance only while a `return` value is
    /// being awaited. Its awaited promise is usually held by one pending
    /// `AsyncGenerator*` reaction naming this instance, but need not be:
    /// an active request awaiting a promise nobody holds is stuck, not
    /// malformed, and travels unanchored.
    pub active: Option<AsyncGeneratorRequestRow>,
}

impl AsyncGeneratorRow {
    /// The frame is present exactly when the instance is not Completed.
    pub fn frame_matches_state(&self) -> bool {
        (self.state == 3) == self.frame.is_none()
    }

    /// The request being served matches the state (absent while suspended,
    /// present while Awaiting), and nothing queues behind no request.
    pub fn requests_match_state(&self) -> bool {
        let active_matches = match self.state {
            0 | 1 => self.active.is_none(),
            2 => self.active.is_some(),
            _ => true,
        };
        active_matches && (self.active.is_some() || self.requests.is_empty())
    }

    /// A SuspendedStart frame has not begun the body: no operand stack and
    /// no handlers, which is all a resume at start supplies.
    pub fn start_frame_is_fresh(&self) -> bool {
        self.state != 0
            || self
                .frame
                .as_ref()
                .is_some_and(|frame| frame.stack_slice.is_empty() && frame.jumps.is_empty())
    }
}

/// One registered reaction of a pending [`PromiseRow`] (the serialized
/// [`PromiseReaction`]). The four handler/capability slots are ordinary
/// value slots; `kind` is the reaction's drain behavior:
///
/// | byte | kind | `a` | `b` |
/// |------|------|-----|-----|
/// | 0 | `User` | — | — |
/// | 1 | `FinallyReturn` | — | — |
/// | 2 | `Combine` | combinator index | element index |
/// | 3–10 | the async-flavored kinds | | |
/// | 11 | `FinallyAwait` | original rejection boolean | — |
/// | 12 | `CombineDirect` | combinator index | element index |
///
/// Byte 3 (`AsyncAwait`) names an async-function activation in `ASYN`;
/// bytes 4–6 (`AsyncGeneratorAwait`/`Yield`/`Return`) name an async
/// generator instance carried there too, whose row must hold an active
/// request. Bytes 7–10 (the four `FromAsync*`s) name `Array.fromAsync`
/// machinery no row carries, so the persist gate refuses a machine holding
/// one ([`Interp::stored_unpersistable_row`]) and the decoder refuses the
/// byte. `FinallyAwait` is resumable from the ordinary promise cluster.
/// The encoding is total so every refusal lives at the boundary, not in a
/// lossy encoder.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct PromiseReactionRow {
    pub on_fulfilled: Slot,
    pub on_rejected: Slot,
    pub resolve: Slot,
    pub reject: Slot,
    pub kind: u8,
    pub a: u32,
    pub b: u32,
}

/// One promise instance's settlement state (the serialized
/// [`PromiseData`]): status, result, pending reactions, and the
/// handled-state flag [`Interp::has_unhandled_rejection`] reads.
#[derive(Clone, Debug, PartialEq)]
pub struct PromiseRow {
    pub owner: u32,
    /// 0 = Pending, 1 = Fulfilled, 2 = Rejected. A settled row carries
    /// no reactions (settlement drains them into the job queue, and the
    /// quiescence gate requires that queue empty).
    pub state: u8,
    pub result: Slot,
    pub ever_handled: bool,
    pub reactions: Vec<PromiseReactionRow>,
}

/// One runtime-minted Promise callable's bound data (the serialized
/// [`PromiseFnData`] plus the `FuncInfo` fields restore rebuilds — mirroring
/// [`IntlBoundFunctionRow`], the other runtime-minted native population that
/// travels outside `FUNC`).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct PromiseFnRow {
    pub function: u32,
    /// Settled promise for a resolving function; hidden record object for a
    /// capability executor or `finally` closure (reserved high guard tags).
    pub promise: u32,
    /// Resolve/reject polarity for a resolving pair, or original-completion
    /// polarity for a `finally` closure.
    pub reject: bool,
    /// Index into [`PromiseClusterSnapshot::guards`], the pair's shared
    /// `[[AlreadyResolved]]` boolean. `u32::MAX` marks a capability executor;
    /// the next two lower values mark a finally handler and value thunk.
    pub guard: u32,
    /// The callable's interned empty-name chunk. Carried (not re-interned) so
    /// restore mutates no arena.
    pub name_chunk: u32,
}

/// One `Promise.all`/`allSettled`/`race`/`any` shared accumulator (the
/// serialized [`CombinatorState`]).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct CombinatorRow {
    /// 0 = All, 1 = AllSettled, 2 = Race, 3 = Any.
    pub kind: u8,
    pub resolve: Slot,
    pub reject: Slot,
    pub remaining: u32,
    pub results: u32,
}

/// One in-flight `Array.fromAsync` accumulation, as it travels (architecture
/// finding F127).
///
/// `Array.fromAsync` is a **native** async state machine: it runs no guest
/// bytecode, so instead of a suspended frame it keeps this record in the
/// `from_async` arena and steps through it at each promise-job drain. That is
/// why it needs a row of its own rather than riding `ASYN`'s activations —
/// there is no frame to save, only the closure state the next step reads.
///
/// The arena is emitted COMPACTED, exactly as `combinators` is: the writer
/// applies the collector's liveness rule (an entry is live while a pending
/// `FromAsync*` reaction names it) and remaps the reaction payloads onto the
/// dense arena, so a continued machine and its resumed twin emit byte-identical
/// clusters.
#[derive(Clone, Debug, PartialEq)]
pub struct FromAsyncRow {
    /// The result promise's capability callbacks.
    pub resolve: Slot,
    pub reject: Slot,
    /// The accumulator object `A`.
    pub target: u32,
    /// The current index `k`, and the array-like length (`0` on the iterator
    /// path, where `iterator` is not `undefined`).
    pub k: u64,
    pub len: u64,
    /// The map function and its `thisArg`; `mapfn` is `undefined` unless the
    /// `MAPPING` flag is set.
    pub mapfn: Slot,
    pub this_arg: Slot,
    /// The iterator object and its `next` method, both `undefined` on the
    /// array-like path.
    pub iterator: Slot,
    pub next_method: Slot,
    /// The array-like input, read only when `len > 0`.
    pub array_like: Slot,
    /// The error an `AsyncIteratorClose` await is unwinding with.
    pub close_error: Slot,
    /// The four booleans, packed: [`Self::TARGET_IS_ARRAY`],
    /// [`Self::MAPPING`], [`Self::SETTLED`], [`Self::SYNC_WRAPPED`].
    ///
    /// One byte rather than four, and a named constant per bit rather than a
    /// comment, because the decoder has to refuse a byte with an unknown bit
    /// set — a boolean that is neither 0 nor 1 is the shape every other row in
    /// this cluster refuses by name.
    pub flags: u8,
}

impl FromAsyncRow {
    /// `A` is an intrinsic Array, so indices and `length` go through the dense
    /// store rather than `[[DefineOwnProperty]]`/`[[Set]]`.
    pub const TARGET_IS_ARRAY: u8 = 1 << 0;
    /// A `mapfn` was supplied.
    pub const MAPPING: u8 = 1 << 1;
    /// The result promise has settled; a late reaction is a no-op.
    pub const SETTLED: u8 = 1 << 2;
    /// A sync iterator wrapped as an async one.
    pub const SYNC_WRAPPED: u8 = 1 << 3;
    /// Every bit this row defines. A byte outside it is corrupt.
    pub const FLAGS: u8 =
        Self::TARGET_IS_ARRAY | Self::MAPPING | Self::SETTLED | Self::SYNC_WRAPPED;

    /// Whether `flag` (one of the constants above) is set.
    pub fn has(&self, flag: u8) -> bool {
        self.flags & flag != 0
    }
}

/// The atomic promise cluster: the four side tables whose rows
/// cross-reference each other (a reaction indexes `combinators`, a
/// resolving function indexes `guards` and names a `promises` row), so
/// they travel — and are validated — together, exactly as `FUNC`
/// bundles functions with their segments.
///
/// The two index arenas are emitted in COMPACTED form: the snapshot
/// verb applies the same liveness rule as the collector's
/// `compact_reaction_arenas` (a guard is live while a resolving pair
/// names it; a combinator while a pending `Combine` reaction does) and
/// remaps the holders onto the dense arenas. Indices never surface to
/// the guest, so the normalization is invisible — and it makes the
/// encoding canonical: a continued machine and its resumed twin emit
/// byte-identical clusters even before the continued one's next sweep.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PromiseClusterSnapshot {
    /// Rooted first reported rejection; its PromiseRow carries the reason.
    pub unhandled_rejection: Option<u32>,
    pub async_instances: Vec<AsyncRow>,
    pub promises: Vec<PromiseRow>,
    pub functions: Vec<PromiseFnRow>,
    pub guards: Vec<bool>,
    pub combinators: Vec<CombinatorRow>,
    /// The async generator instances, carried in `ASYN` beside the
    /// activations. Not part of [`Self::is_empty`]: a `SuspendedStart`
    /// instance with no request yet names no promise at all, so the
    /// `PRMS` payload stays absent while `ASYN` carries the row.
    pub async_generators: Vec<AsyncGeneratorRow>,
    /// The in-flight `Array.fromAsync` accumulations, carried in `ASYN` after
    /// the generators (architecture finding F127). Not part of
    /// [`Self::is_empty`], for the same reason the generators are not: the
    /// `ASYN` payload and the `PRMS` payload are emitted independently.
    ///
    /// In practice a non-empty `from_async` implies a non-empty `promises` —
    /// every live entry is anchored by a pending `FromAsync*` reaction on a
    /// live promise, and an unanchored entry is unreachable and compacted away
    /// — but that is a fact the GATE proves rather than one this type assumes.
    pub from_async: Vec<FromAsyncRow>,
}

impl PromiseClusterSnapshot {
    /// Whether the `PRMS` payload has nothing to carry.
    pub fn is_empty(&self) -> bool {
        self.unhandled_rejection.is_none()
            && self.promises.is_empty()
            && self.async_instances.is_empty()
            && self.functions.is_empty()
            && self.guards.is_empty()
            && self.combinators.is_empty()
    }

    /// Whether the `ASYN` payload has nothing to carry.
    pub fn async_section_is_empty(&self) -> bool {
        self.async_instances.is_empty()
            && self.async_generators.is_empty()
            && self.from_async.is_empty()
    }
}

/// Shared Machine state carried atomically with function metadata.
/// Host closures and binding permits are deliberately reattached by the embedder.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SharedMachineSnapshot {
    pub default_global: u32,
    pub current_global: u32,
    pub intrinsic_roots: Vec<u32>,
    pub environments: Vec<EnvironmentRow>,
    pub function_environments: Vec<(u32, u32)>,
    pub generator_environments: Vec<(u32, u32)>,
    pub async_environments: Vec<(u32, u32)>,
    pub promise_environments: Vec<(u32, u32)>,
    pub evaluators: Vec<EvaluatorRow>,
    pub host_functions: Vec<HostFunctionRow>,
    /// Exported host roots, including roots whose Compartment handle was dropped.
    pub roots: Vec<u32>,
    pub jobs: Vec<PromiseJobRow>,
    pub pending_rejections: Vec<u32>,
    pub native_children: Option<NativeChildSnapshot>,
}

/// Trial-only state. Catalog entries and grants stay with the external catalog.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeChildSnapshot {
    pub root: u32,
    pub catalog_digest: [u8; 32],
    pub next_child: u32,
    /// (Global object, creation occurrence), ascending by global object.
    pub environment_identities: Vec<(u32, u32)>,
    /// (Instance, global object, creation occurrence), ascending by instance.
    pub associations: Vec<(u32, u32, u32)>,
    /// (Global object, binding name, cell), ascending by global and name.
    pub lexicals: Vec<(u32, u16, u32)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EnvironmentRow {
    pub global: u32,
    pub binding_names: Vec<u16>,
    pub modules: ModuleGraphSnapshot,
    pub host_owned: bool,
    pub compiler_required: bool,
    pub unhandled_rejection: Option<u32>,
}

/// A clone of a primordial evaluator: 0 = eval, 1 = Function.
#[derive(Clone, Debug, PartialEq)]
pub struct EvaluatorRow {
    pub owner: u32,
    pub kind: u8,
    pub name_chunk: u32,
}

/// Ordered job payload. For reaction jobs, `reaction` holds the reaction row;
/// for thenables, its four slots hold then, thenable, resolve, reject and all
/// three reaction discriminants are zero. `value` is undefined for thenables.
#[derive(Clone, Debug, PartialEq)]
pub struct PromiseJobRow {
    pub thenable: bool,
    pub reaction: PromiseReactionRow,
    pub value: Slot,
    pub rejected: bool,
}

/// The supported static module graph, including binding cells and evaluation
/// state. Its host-modeled Slot values are arena-free primitives; heap-backed
/// values need a provenance-aware module binding API before admission.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModuleGraphSnapshot {
    pub modules: Vec<ModuleRecordRow>,
    /// 0 = TDZ, 1 = primitive value, 2 = module namespace.
    pub cells: Vec<(u8, Slot, u32)>,
    pub dfs_counter: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModuleRecordRow {
    pub specifier: String,
    /// (request, imported name or namespace, local name).
    pub imports: Vec<(String, Option<String>, String)>,
    /// (kind: local/indirect/star, exported name, local name or request, imported name).
    pub exports: Vec<(u8, String, String, String)>,
    /// Some value initializes a local; None reads it.
    pub body: Vec<(String, Option<Slot>)>,
    pub status: u8,
    pub environment: Vec<(String, u32)>,
    pub dfs_index: u32,
    pub dfs_ancestor_index: u32,
}

/// Guest function recipe referencing an explicitly reattached host service.
#[derive(Clone, Debug, PartialEq)]
pub struct HostFunctionRow {
    pub owner: u32,
    pub service: String,
    pub abi: u32,
    pub name: String,
    pub arity: u32,
    pub name_chunk: u32,
    pub captures: Vec<Slot>,
}
