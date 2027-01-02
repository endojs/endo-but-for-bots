//! Index-arena values and heap storage.
//!
//! `SlotIndex` replaces native pointers; slots retain stable indices until reuse.
//! `ChunkOffset` addresses byte storage and is rewritten during full compaction.
//! Guest strings are UTF-16 code units; other chunk payloads have their own codecs.
//! Rust `Slot` layout is not a stable ABI (24 bytes on the audited 64-bit build).
//! Snapshots encode fields explicitly into a separate 20-byte wire record.
//! XS's 32-byte slot accounting is not a resident-memory measurement.

/// Default execution profile: at most one million slot records and 256 MiB
/// of chunk address space. These are deterministic policy limits, not claims
/// about the host allocator's available memory. Embedders may configure each
/// arena before running, including after snapshot restore.
pub const DEFAULT_SLOT_CEILING: u32 = 1_000_000;
pub const DEFAULT_CHUNK_CEILING: usize = 256 * 1024 * 1024;

/// The largest slot ceiling a `consensus` build accepts.
///
/// A consensus build must give the same result on every target, so it
/// refuses any ceiling that some target cannot honor, whatever the arena's
/// capacity history. Rust refuses a single allocation over `isize::MAX`
/// bytes, which is `2^31 - 1` on wasm32. The slot arena keeps 24-byte
/// records in a buffer that grows by doubling, so its largest buffer can
/// reach 48 bytes per slot of ceiling, and `floor((2^31 - 1) / 48)` slots is
/// the most that wall allows.
///
/// wasm32's 4 GiB address space can bind sooner when both arenas are full,
/// so this cap and [`CONSENSUS_MAX_CHUNK_CEILING`] are a starting point
/// (`rust/engine/WASM-BLOCKERS.md`, B7 "Latent"): the B8 memory work may
/// lower them.
pub const CONSENSUS_MAX_SLOT_CEILING: u32 = 44_739_242;

/// The largest chunk ceiling a `consensus` build accepts: 2^29 bytes.
///
/// The `isize::MAX` wall alone would allow 2^30 bytes, since the chunk
/// arena also grows by doubling, but wasm32's 4 GiB address space binds
/// sooner. At a 2^30 ceiling a program that halts natively trapped on
/// wasm32 when a 1 GiB host copy could not be allocated; at 2^29 both
/// targets halted identically. As with [`CONSENSUS_MAX_SLOT_CEILING`], the
/// B8 memory work may lower this cap.
pub const CONSENSUS_MAX_CHUNK_CEILING: usize = 1 << 29;

// The default profile runs unchanged under `consensus`.
const _: () = assert!(DEFAULT_SLOT_CEILING <= CONSENSUS_MAX_SLOT_CEILING);
const _: () = assert!(DEFAULT_CHUNK_CEILING <= CONSENSUS_MAX_CHUNK_CEILING);

/// The heap budget a host grants one machine: its slot ceiling and its
/// chunk ceiling, set together.
///
/// The budget is the host's choice, per machine, and need not be the same
/// on every host: a host with more memory may grant more. What stays the
/// same on every host is the verdict **under a given budget**. A program
/// that exceeds its budget halts with `Halt::HeapExhausted` at the same
/// point on every host, because the ceilings count arena records and
/// bytes, never what the host allocator has left (that is
/// `Halt::HostAllocationFailed`). So two hosts that must agree on a result
/// (a test262 grade, a consensus chain) agree on the budget first.
/// [`HeapBudget::DEFAULT`] is the engine's default profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct HeapBudget {
    /// The slot ceiling, in slot records.
    pub slots: u32,
    /// The chunk ceiling, in bytes of chunk address space.
    pub chunk_bytes: usize,
}

impl HeapBudget {
    /// The default profile ([`DEFAULT_SLOT_CEILING`],
    /// [`DEFAULT_CHUNK_CEILING`]): what a machine gets when its host sets
    /// no budget.
    pub const DEFAULT: HeapBudget = HeapBudget {
        slots: DEFAULT_SLOT_CEILING,
        chunk_bytes: DEFAULT_CHUNK_CEILING,
    };

    /// The largest budget a `consensus` build accepts
    /// ([`CONSENSUS_MAX_SLOT_CEILING`], [`CONSENSUS_MAX_CHUNK_CEILING`]).
    pub const CONSENSUS_MAX: HeapBudget = HeapBudget {
        slots: CONSENSUS_MAX_SLOT_CEILING,
        chunk_bytes: CONSENSUS_MAX_CHUNK_CEILING,
    };

    /// Refuse this budget if this build cannot honor it: a `consensus`
    /// build refuses either ceiling above its cap. Checks both before a
    /// caller changes anything, so a refused budget leaves neither arena
    /// changed.
    pub fn check(&self) -> Result<(), CeilingRefused> {
        check_consensus_ceiling(u64::from(self.slots), u64::from(CONSENSUS_MAX_SLOT_CEILING))?;
        check_consensus_ceiling(self.chunk_bytes as u64, CONSENSUS_MAX_CHUNK_CEILING as u64)
    }
}

impl Default for HeapBudget {
    fn default() -> Self {
        HeapBudget::DEFAULT
    }
}

/// An arena ceiling a `consensus` build refuses because some target could
/// not honor it ([`CONSENSUS_MAX_SLOT_CEILING`],
/// [`CONSENSUS_MAX_CHUNK_CEILING`]). Other builds accept every ceiling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CeilingRefused {
    /// The ceiling asked for.
    pub requested: u64,
    /// The largest ceiling this build accepts.
    pub cap: u64,
}

impl std::fmt::Display for CeilingRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "ceiling {} exceeds the consensus cap {}",
            self.requested, self.cap
        )
    }
}

impl std::error::Error for CeilingRefused {}

/// Refuse `requested` above `cap` in a `consensus` build; accept it in any
/// other build.
fn check_consensus_ceiling(requested: u64, cap: u64) -> Result<(), CeilingRefused> {
    if cfg!(feature = "consensus") && requested > cap {
        return Err(CeilingRefused { requested, cap });
    }
    Ok(())
}

/// Private non-guest control transfer from infallible arena APIs to the run
/// boundary. `resume_unwind` avoids invoking the process panic hook for an
/// expected resource refusal. Other Rust panics are never converted to this.
///
/// It means the **configured ceiling** refused: a deterministic outcome of
/// the program under that ceiling, the same on every host. A host allocator
/// that refuses instead raises [`HostAllocationFailed`].
#[derive(Debug)]
pub(crate) struct HeapExhausted;

/// The slot arena's own ceiling, distinguished by opt-in delivery accounting.
#[derive(Debug)]
pub(crate) struct SlotHeapExhausted;

pub(crate) fn slot_heap_exhausted() -> ! {
    std::panic::resume_unwind(Box::new(SlotHeapExhausted))
}

pub(crate) fn heap_exhausted() -> ! {
    std::panic::resume_unwind(Box::new(HeapExhausted))
}

/// The same private control transfer as [`HeapExhausted`], for growth the
/// ceiling admitted but the **host allocator** refused: a `try_reserve`
/// that failed, whether the allocator returned no memory (a host that caps
/// memory by failing `memory.grow`, for example) or the request passed the
/// target's `isize::MAX` allocation limit. It says nothing about the
/// program, so the run boundary reports it as
/// `Halt::HostAllocationFailed`, never as `Halt::HeapExhausted`.
#[derive(Debug)]
pub(crate) struct HostAllocationFailed;

pub(crate) fn host_allocation_failed() -> ! {
    std::panic::resume_unwind(Box::new(HostAllocationFailed))
}

/// What one pre-flight asks the host allocator for (see
/// [`preflight_host_growth`]).
const PREFLIGHT_BYTES: usize = 64 * 1024;

thread_local! {
    /// Growth credit left before this thread's next pre-flight, in bytes.
    /// Per thread, so that the growth a pre-flight covers is the growth of
    /// the thread that made it. It only sets how often the allocator is
    /// probed, never what a program computes.
    static PREFLIGHT_CREDIT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Pre-flight the host allocator before growth that has no fallible form on
/// stable Rust, such as a `BTreeMap` node. Each call spends `bytes` of credit;
/// when the credit runs out, the allocator is asked for [`PREFLIGHT_BYTES`]
/// and the block is released at once. If it refuses, the run stops with
/// [`host_allocation_failed`] before the infallible growth can abort the
/// process (a trap on wasm). `bytes` must bound what one call's growth can
/// allocate, so that the growth between two pre-flights fits in the block
/// the last one found.
///
/// Best effort, not a guarantee: other infallible allocations between two
/// pre-flights can take the space it found. It never changes an outcome on
/// a host whose allocator succeeds.
#[inline]
pub(crate) fn preflight_host_growth(bytes: usize) {
    let credit = PREFLIGHT_CREDIT.get();
    if credit > bytes {
        PREFLIGHT_CREDIT.set(credit - bytes);
        return;
    }
    preflight_refill(bytes);
}

#[cold]
#[inline(never)]
fn preflight_refill(bytes: usize) {
    let mut probe: Vec<u8> = Vec::new();
    if probe.try_reserve_exact(PREFLIGHT_BYTES).is_err() {
        host_allocation_failed();
    }
    // Keep the optimizer from eliding the allocation and assuming it
    // succeeded.
    std::hint::black_box(probe.as_ptr());
    drop(probe);
    PREFLIGHT_CREDIT.set(PREFLIGHT_BYTES.saturating_sub(bytes));
}

/// XS's `XS_NO_ID` (`xs.h`): the sentinel key id meaning "no name". A
/// `constructor_function`/`function` opcode carries it as the name operand
/// for an anonymous function; a real (inferred or declared) name is any
/// other id.
pub const XS_NO_ID: u16 = 0;

/// Slot records per dirty-tracking page — the canonical page geometry
/// of the snapshot store seam (design
/// `designs/ironhorse-snapshot-store-seam.md`). The vm owns the
/// constant because the arenas' dirty bitmaps are keyed to it and the
/// snapshot crate depends on the vm, never the reverse; `ironhorse-snapshot`
/// re-exports it as the store page size. Changing it is a store-schema
/// version bump.
pub const SLOTS_PER_PAGE: u32 = 256;

/// Chunk-arena bytes per dirty-tracking extent (same ownership and
/// versioning discipline as [`SLOTS_PER_PAGE`]).
pub const CHUNK_EXTENT_BYTES: u32 = 64 * 1024;

use std::cell::{Cell, Ref, RefCell};
use std::rc::Rc;

/// A source of snapshot pages for **lazy reification** (store seam
/// design, phase 3): the arenas fault a page/extent in on first touch
/// instead of reading the whole heap at resume. Implemented outside
/// the vm (the snapshot crate adapts its `HeapStore` to this), keeping
/// the dependency direction snapshot → vm.
///
/// Reads are infallible by signature. Open does not re-check the rows
/// (the store-seam design's trust model trusts the store), so a read can
/// still fail mid-crank on a missing row or an I/O error, and an
/// implementation reports that by unwinding: the crashed-crank path,
/// exactly how a stale index or a corrupted invariant already dies
/// (design decision 7). The snapshot crate's adapter unwinds with a typed
/// payload carrying the store's error, so its host can report that error
/// and rewind; a row that does not decode dies with a named message.
pub trait PageSource {
    /// The records of slot page `page`, exactly the page's snapshot
    /// length (a partial last page returns its remainder).
    fn slot_page(&self, page: u32) -> Vec<Slot>;
    /// The raw bytes of chunk extent `ext`, exactly the extent's
    /// snapshot length.
    fn chunk_extent(&self, ext: u32) -> Vec<u8>;
}

/// Authority to acknowledge commits to one pair of lazy arenas' backing.
/// The trusted store adapter retains this capability privately. Neither a
/// runnable interpreter nor its read-only arena views can recover it.
pub struct BackingCommitAuthority {
    identity: Rc<()>,
}

impl BackingCommitAuthority {
    /// Establish a backing and its commit authority together, before the
    /// arenas enter a restore session. No page content is read here.
    pub fn lazy_arenas(
        slot_count: u32,
        free: Vec<u32>,
        live: u32,
        chunk_len: usize,
        source: Rc<dyn PageSource>,
    ) -> Result<(SlotArena, ChunkArena, Self), SlotArenaImageError> {
        let mut slots = SlotArena::try_lazy_from_parts(
            slot_count,
            free,
            live,
            source.clone(),
            chunk_len as u64,
        )?;
        let mut chunks = ChunkArena::lazy_from_parts(chunk_len, source);
        let identity = Rc::new(());
        slots
            .lazy
            .as_mut()
            .expect("fresh lazy arena")
            .commit_identity = Some(identity.clone());
        chunks.commit_identity = Some(identity.clone());
        Ok((slots, chunks, Self { identity }))
    }

    pub(crate) fn authorizes(&self, slots: &SlotArena, chunks: &ChunkArena) -> bool {
        slots
            .lazy
            .as_ref()
            .and_then(|backing| backing.commit_identity.as_ref())
            .is_some_and(|identity| Rc::ptr_eq(identity, &self.identity))
            && chunks
                .commit_identity
                .as_ref()
                .is_some_and(|identity| Rc::ptr_eq(identity, &self.identity))
    }
}

/// A store session's acknowledgement of a [`SlotArena`]'s free list, from
/// [`SlotArena::acknowledge_free_list`]: the list as it stood then is the
/// list the store holds. Only the arena that issued it honors it, and only
/// until its next acknowledgement, so neither a replaced arena nor a stray
/// acknowledgement can make a checkpoint believe the list did not change.
#[derive(Clone, Debug)]
pub struct FreeListAck {
    identity: Rc<()>,
}

/// The lazy backing of a [`SlotArena`]: the page source plus one
/// residency bit per attach-time page. `Cell` residency bits let the
/// by-value read path fault through `&self`; pages past the
/// attach-time count are locally allocated and implicitly resident.
struct SlotBacking {
    source: Rc<dyn PageSource>,
    commit_identity: Option<Rc<()>>,
    resident: Vec<Cell<bool>>,
    /// The committed record count (the attach-time count, advanced by
    /// each commit into this backing) — what the source's geometry can
    /// serve, and the exact-length bound every fault is checked
    /// against (a short row must die loudly, not install placeholder
    /// records beside real ones).
    snapshot_count: u32,
    /// The committed chunk-arena byte length (the attach-time length,
    /// advanced by each commit into this backing), so a fault can bound
    /// a slot's String/BigInt chunk offset without seeing the chunk
    /// arena itself: a row holding an out-of-arena offset must die
    /// named AT THE FAULT, not anonymously in a later chunk read or the
    /// compactor.
    chunk_bound: u64,
    /// SPARSE record storage (store seam H1): a lazily attached
    /// arena's records live here, page-by-page, materialized on
    /// first write — attaching a wide heap allocates a pages-table
    /// of `None`s instead of the measured O(slot_count) dense
    /// placeholder fill (40 ms at 4M slots). The arena's dense
    /// `slots` vec stays EMPTY on a lazy machine, so the detached
    /// hot path keeps its exact pre-H1 shape: one `lazy.is_some()`
    /// branch, then a direct index — the dispatch-bench guard.
    ///
    /// The equivalence that makes this safe: reading a
    /// never-materialized page answers `Slot::undefined()`, exactly
    /// the record the dense placeholder held before its page
    /// faulted, so every layer above observes identical values.
    /// `RefCell` because materialization happens under `&self` (the
    /// fault path installs through shared references); every borrow
    /// here drops before control leaves the method.
    pages: RefCell<Vec<Option<Box<[Cell<Slot>]>>>>,
    /// The logical record count (the dense vec's `len()` analogue —
    /// the empty dense vec cannot carry it).
    count: Cell<u32>,
}

impl SlotBacking {
    /// Check a faulted row against the arena before installing it: its
    /// exact length, and every live record's references against the
    /// committed geometry and the LIVE free map (`free_marks`). This is a
    /// guard against engine bugs, not a check on the store, which the
    /// store-seam design's trust model trusts: in a correct engine no
    /// live record references a free slot, so a stored row that does
    /// dies here, named, instead of aliasing whatever later reuses the
    /// slot. Two references pass that an honest store never holds: one
    /// to a slot free in the store that a crank has reused since, and one
    /// out of range when its row was committed that a later commit's
    /// growth has brought into range.
    fn validate_records(&self, page: u32, records: &[Slot], free_marks: &[bool]) {
        let start = page as usize * SLOTS_PER_PAGE as usize;
        // Exact length, both directions: a short row would silently
        // leave placeholder records marked resident; a long row would overrun.
        let expected = (self.snapshot_count as usize)
            .min(start + SLOTS_PER_PAGE as usize)
            .saturating_sub(start);
        assert!(
            records.len() == expected,
            "page source returned {} records for page {page}, expected {expected} (corrupt or torn store row)",
            records.len(),
        );
        // A reference out of range would send the collector out of the
        // arena (an anonymous release panic), so it is refused AT THE
        // FAULT, named. The chunk-offset bound rides the backing
        // (`chunk_bound`, the committed chunk length), mirroring the eager
        // gate's rule: a payload offset sits above its 4-byte header and
        // inside the arena.
        let capacity = self.snapshot_count;
        for (k, s) in records.iter().enumerate() {
            // A record on the free list is OPAQUE dead bytes: the sweep
            // does not scrub it and chunk compaction remaps MARKED
            // slots only, so an honest post-GC store legitimately
            // holds freed records whose stale references and chunk
            // offsets sit outside the current arenas. Nothing reads
            // them before `alloc` overwrites (and re-faults) the page,
            // so validating them here refuses honest stores. The eager
            // gate in snapshot's `check_stored_bounds` skips the same records.
            if free_marks[start + k] {
                continue;
            }
            s.each_ref_slot(|r| {
                assert!(
                    r.is_null() || r.0 < capacity,
                    "lazy heap fault: slot page {page} holds an out-of-arena                      reference ({} past {capacity}) — corrupt store",
                    r.0,
                );
                assert!(
                    r.is_null() || !free_marks[r.0 as usize],
                    "lazy heap fault: slot page {page} references a free slot ({}) — corrupt store",
                    r.0,
                );
            });
            assert!(
                s.next.is_null() || s.next.0 < capacity,
                "lazy heap fault: slot page {page} holds an out-of-arena                  next link ({} past {capacity}) — corrupt store",
                s.next.0,
            );
            if let Some(off) = s.chunk_ref() {
                let o = off.0 as u64;
                assert!(
                    off.is_null()
                        || (o >= CHUNK_HEADER as u64 && o <= self.chunk_bound),
                    "lazy heap fault: slot page {page} holds an out-of-arena chunk offset ({o} outside {}..={}) — corrupt store",
                    CHUNK_HEADER,
                    self.chunk_bound,
                );
            }
        }
    }

    #[inline]
    fn get(&self, i: usize) -> Slot {
        assert!(
            i < self.count.get() as usize,
            "slot index {i} out of bounds"
        );
        let pages = self.pages.borrow();
        match &pages[i / SLOTS_PER_PAGE as usize] {
            Some(p) => p[i % SLOTS_PER_PAGE as usize].get(),
            None => Slot::undefined(),
        }
    }

    /// Write one record through `&self`, materializing its page.
    fn set(&self, i: usize, s: Slot) {
        assert!(
            i < self.count.get() as usize,
            "slot index {i} out of bounds"
        );
        let mut pages = self.pages.borrow_mut();
        pages[i / SLOTS_PER_PAGE as usize].get_or_insert_with(materialized_page)
            [i % SLOTS_PER_PAGE as usize]
            .set(s);
    }

    fn get_mut(&mut self, i: usize) -> &mut Slot {
        assert!(
            i < self.count.get() as usize,
            "slot index {i} out of bounds"
        );
        let pages = self.pages.get_mut();
        pages[i / SLOTS_PER_PAGE as usize].get_or_insert_with(materialized_page)
            [i % SLOTS_PER_PAGE as usize]
            .get_mut()
    }

    fn push(&mut self, s: Slot) {
        let i = self.count.get() as usize;
        self.count.set(self.count.get() + 1);
        let pages = self.pages.get_mut();
        let page_no = i / SLOTS_PER_PAGE as usize;
        if page_no >= pages.len() {
            pages.push(None);
        }
        pages[page_no].get_or_insert_with(materialized_page)[i % SLOTS_PER_PAGE as usize].set(s);
    }
}

/// One freshly materialized sparse page: every record the placeholder,
/// exactly what dense storage held for a not-yet-faulted page.
fn materialized_page() -> Box<[Cell<Slot>]> {
    (0..SLOTS_PER_PAGE)
        .map(|_| Cell::new(Slot::undefined()))
        .collect()
}

/// A side table keyed by slot index, hashed with [`SlotHashState`].
pub type SlotMap<V> = std::collections::HashMap<SlotIndex, V, SlotHashState>;

/// A keyed integer mix for slot-index keys, in place of SipHash.
///
/// The full collector probes every slot-keyed side table once per marked
/// slot (`gc_slot_table!`), so hashing a `u32` sits on its hottest loop.
/// With the standard library's SipHash, each non-empty table cost several
/// nanoseconds per slot; an empty table returns before hashing, which is
/// why booting `%Boolean.prototype%`, `%Number.prototype%` and
/// `%String.prototype%` into `wrapper_data` made steady collection about a
/// fifth slower.
///
/// The key is drawn once per process from `RandomState`, as SipHash's keys
/// were, so iteration order stays per-process (nothing may depend on it;
/// see [`crate::Interp::gc_roots`]) and a program that can predict its slot
/// indices cannot choose which of them share a bucket. The mix is
/// SplitMix64's finalizer: a bijection, so distinct keys never hash alike,
/// and it spreads keys a program allocates at a power-of-two stride across
/// the low bits a table reads its bucket from, where a plain product would
/// pile them into one bucket.
#[derive(Clone, Copy, Debug)]
pub struct SlotHashState {
    key: u64,
}

impl Default for SlotHashState {
    fn default() -> Self {
        static KEY: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
        let key = *KEY.get_or_init(|| {
            use std::hash::BuildHasher;
            std::collections::hash_map::RandomState::new().hash_one(0u64)
        });
        SlotHashState { key }
    }
}

impl std::hash::BuildHasher for SlotHashState {
    type Hasher = SlotHasher;
    #[inline]
    fn build_hasher(&self) -> SlotHasher {
        SlotHasher { state: self.key }
    }
}

/// The hasher [`SlotHashState`] builds.
#[derive(Clone, Copy, Debug)]
pub struct SlotHasher {
    state: u64,
}

impl SlotHasher {
    #[inline]
    fn mix(z: u64) -> u64 {
        let z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
}

impl std::hash::Hasher for SlotHasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.state
    }
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.write_u64(u64::from(byte));
        }
    }
    #[inline]
    fn write_u32(&mut self, n: u32) {
        self.write_u64(u64::from(n));
    }
    #[inline]
    fn write_u64(&mut self, n: u64) {
        self.state = Self::mix(self.state ^ n);
    }
}

/// Handle into the slot arena. `u32::MAX` is the null sentinel
/// (XS's `C_NULL`), never a live index.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct SlotIndex(pub u32);

impl SlotIndex {
    pub const NULL: SlotIndex = SlotIndex(u32::MAX);
    #[inline]
    pub fn is_null(self) -> bool {
        self.0 == u32::MAX
    }
}

/// Handle into the chunk (byte) arena.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct ChunkOffset(pub u32);

impl ChunkOffset {
    pub const NULL: ChunkOffset = ChunkOffset(u32::MAX);
    #[inline]
    pub fn is_null(self) -> bool {
        self.0 == u32::MAX
    }
}

/// Slot kind byte. Values mirror the XS `XS_*_KIND` ordering for the
/// represented kinds; this enum does not claim every XS kind is supported.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Kind {
    Undefined = 0,
    Null = 1,
    Boolean = 2,
    Integer = 3,
    Number = 4,
    /// String data living in the chunk arena (UTF-16 big-endian code units,
    /// revised 2026-07-06 from CESU-8 — resolved question 4). Payload holds a
    /// `ChunkOffset`.
    String = 5,
    /// An object instance living in the slot arena (XS's
    /// `XS_INSTANCE_KIND`). The instance's own slot is the head of its
    /// property list: `next` points to the first property slot (a
    /// [`Kind::Property`]), or [`SlotIndex::NULL`] for a property-less
    /// object. The payload's `Reference` names the instance's prototype
    /// instance, or [`SlotIndex::NULL`] for a null prototype. This is the
    /// allocation-faithful object heap:
    /// the global object and every object literal is a real arena
    /// instance whose properties are real arena slots.
    Instance = 6,
    /// A named own property of an instance (XS's property slot in the
    /// `next`-linked property list). `id` is the property key (an
    /// interned name id), `value` the property value, and `next` the
    /// following property in the owner's list.
    Property = 7,
    /// A Symbol primitive (XS's `XS_SYMBOL_KIND`). The payload's `Reference`
    /// names a fresh descriptor slot allocated per `Symbol()` call (holding
    /// the description string or `undefined`), so two symbols are `===` iff
    /// they name the *same* descriptor slot — the identity that makes
    /// `Symbol('a') !== Symbol('a')` while a well-known `Symbol.iterator ===
    /// Symbol.iterator`. `typeof` is "symbol"; coercing one to a string
    /// throws a `TypeError` (a bare symbol completion aborts).
    Symbol = 8,
    /// Reference to a heap instance (slot arena). Payload holds a
    /// `SlotIndex`.
    Reference = 10,
    /// A not-yet-initialized binding (XS's `XS_UNINITIALIZED_KIND`, the
    /// "kind < 0" sentinel a `let`/`const`/`this` binding carries before
    /// its initializer runs; reading it is a TDZ ReferenceError).
    Uninitialized = 11,
    /// A closure scope slot (XS's `XS_CLOSURE_KIND`): a scope cell that
    /// indirects to a **shared heap cell** rather than holding the value
    /// inline. The payload's `Reference` names the cell slot (a heap slot
    /// holding the actual value); `id` is the captured binding's name. This
    /// is what makes a captured variable shared between the defining frame
    /// and the closures that captured it — reads/writes go through the one
    /// cell, so a mutation in one is visible in all (`new_closure` allocates
    /// the cell; `store` captures it into a closure environment; `retrieve`
    /// imports it into a callee frame; `get`/`set`/`var`/`pull_closure`
    /// read/write through it).
    Closure = 9,
    /// An environment/reference sentinel produced by `EVAL_REFERENCE`
    /// and friends and consumed by `GET_VARIABLE`/`SET_VARIABLE`. The
    /// payload's `Reference` is slot 0 for the global environment, or
    /// `SlotIndex::NULL` for the active frame's own scope. Computed super
    /// references instead carry the actual receiver and store the base
    /// prototype in `next` ([`Slot::super_reference`]). These forms can
    /// survive in a suspended stack.
    EnvReference = 12,
    /// A computed property key produced by `XS_CODE_AT`/`AT_2` (XS's
    /// `XS_AT_KIND`) and consumed by `GET_PROPERTY_AT`/`SET_PROPERTY_AT`/
    /// `NEW_PROPERTY_AT`/`DELETE_PROPERTY_AT`. The payload's [`Payload::At`]
    /// carries the resolved `(id, index)`: a named key sets `id` (a symbol
    /// id) with `index == 0`; an integer/number index key sets `id ==
    /// XS_NO_ID` with the array index. A stack value only, also carried in
    /// suspended activations; never stored as an ordinary guest property.
    At = 13,
    /// A BigInt primitive (XS's `XS_BIGINT_KIND`). The payload's
    /// [`Payload::BigInt`] names a chunk holding the arbitrary-precision
    /// value: one sign byte (`0` positive, `1` negative) followed by the
    /// magnitude as little-endian `u32` digits (XS's `txU4` limbs), least
    /// significant first, trailing-zero-trimmed — so the digit count (the
    /// chunk's `(len - 1) / 4`) is XS's `bigint.size`, the quantity
    /// `XS_BIGINT_METERING` charges per arithmetic step. `typeof` is
    /// `"bigint"`.
    BigInt = 14,
}

impl Kind {
    /// Decode a kind byte (the `#[repr(u8)]` discriminant), for the snapshot
    /// reader deserializing a `HEAP` slot image. Returns `None` for a byte
    /// that names no kind — a corrupt/foreign snapshot record.
    pub fn from_u8(b: u8) -> Option<Kind> {
        Some(match b {
            0 => Kind::Undefined,
            1 => Kind::Null,
            2 => Kind::Boolean,
            3 => Kind::Integer,
            4 => Kind::Number,
            5 => Kind::String,
            6 => Kind::Instance,
            7 => Kind::Property,
            8 => Kind::Symbol,
            9 => Kind::Closure,
            10 => Kind::Reference,
            11 => Kind::Uninitialized,
            12 => Kind::EnvReference,
            13 => Kind::At,
            14 => Kind::BigInt,
            _ => return None,
        })
    }
}

/// The 16-byte value payload for the represented XS value-union arms.
#[derive(Copy, Clone, Debug)]
pub enum Payload {
    None,
    Boolean(bool),
    /// `txInteger` is 32-bit in XS.
    Integer(i32),
    Number(f64),
    String(ChunkOffset),
    Reference(SlotIndex),
    /// A computed property key (`Kind::At`): `(id, index)`. `id ==
    /// XS_NO_ID` means an integer array index (`index`); a non-zero `id`
    /// names a symbol/string key (`index` unused).
    At(u16, u32),
    /// A BigInt (`Kind::BigInt`): the chunk holding `[sign: u8][LE u32
    /// digits]`. Relocated by the slide-compactor like a `String`.
    BigInt(ChunkOffset),
    /// A string (`Kind::String`) held as a rope: the chunk is a 16-byte
    /// [`RopeNode`] naming two children, not code units
    /// (designs/ironhorse-string-ropes.md § The node). A rope lives only
    /// inside one crank; every content read goes through
    /// `Interp::str_flat`, which flattens it to a `String` payload, and the
    /// crank-end walk flattens the rest before GC, checkpoint or snapshot
    /// can see one. A separate variant so that a site matching
    /// `Payload::String(off)` never takes a node offset for code units.
    Rope(ChunkOffset),
}

/// The decoded 16-byte payload of a rope node chunk
/// (designs/ironhorse-string-ropes.md § The node):
/// `[u32 left][u32 right][u32 units][u8 depth][u8 left_kind][u8 right_kind][u8 0]`,
/// little-endian words, a kind byte `0` for a string chunk and `1` for
/// another node. Nodes are never written after allocation.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct RopeNode {
    pub left: ChunkOffset,
    pub right: ChunkOffset,
    /// Total code units under this node, so `length` needs no walk.
    pub units: u32,
    /// Height of the tree, saturating at 255; diagnostic only.
    pub depth: u8,
    pub left_is_node: bool,
    pub right_is_node: bool,
}

/// The payload size of a rope node chunk.
pub const ROPE_NODE_BYTES: usize = 16;

impl RopeNode {
    pub fn to_bytes(self) -> [u8; ROPE_NODE_BYTES] {
        let mut b = [0u8; ROPE_NODE_BYTES];
        b[0..4].copy_from_slice(&self.left.0.to_le_bytes());
        b[4..8].copy_from_slice(&self.right.0.to_le_bytes());
        b[8..12].copy_from_slice(&self.units.to_le_bytes());
        b[12] = self.depth;
        b[13] = self.left_is_node as u8;
        b[14] = self.right_is_node as u8;
        b
    }

    pub fn from_bytes(b: &[u8]) -> RopeNode {
        assert_eq!(
            b.len(),
            ROPE_NODE_BYTES,
            "rope node payload size (corrupt heap)"
        );
        let word = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        RopeNode {
            left: ChunkOffset(word(0)),
            right: ChunkOffset(word(4)),
            units: word(8),
            depth: b[12],
            left_is_node: b[13] != 0,
            right_is_node: b[14] != 0,
        }
    }
}

/// Equality of representation, not of language values: a Number equals
/// another with the same bits, so a slot holding NaN (the `NaN` global's,
/// which every machine has) equals itself and a heap or snapshot image equals
/// its round trip, and `-0` differs from `+0`. The language's equalities
/// compare the numbers themselves (`same_value`, `same_value_zero`, the
/// equality operators).
impl PartialEq for Payload {
    fn eq(&self, other: &Self) -> bool {
        match (*self, *other) {
            (Payload::None, Payload::None) => true,
            (Payload::Boolean(a), Payload::Boolean(b)) => a == b,
            (Payload::Integer(a), Payload::Integer(b)) => a == b,
            (Payload::Number(a), Payload::Number(b)) => a.to_bits() == b.to_bits(),
            (Payload::String(a), Payload::String(b)) => a == b,
            (Payload::Reference(a), Payload::Reference(b)) => a == b,
            (Payload::At(a, x), Payload::At(b, y)) => a == b && x == y,
            (Payload::BigInt(a), Payload::BigInt(b)) => a == b,
            (Payload::Rope(a), Payload::Rope(b)) => a == b,
            // Each variant named, not `_`, so a new one fails to compile
            // here until it says how it compares.
            (
                Payload::None
                | Payload::Boolean(_)
                | Payload::Integer(_)
                | Payload::Number(_)
                | Payload::String(_)
                | Payload::Reference(_)
                | Payload::At(..)
                | Payload::BigInt(_)
                | Payload::Rope(_),
                _,
            ) => false,
        }
    }
}

/// One arena slot, with Rust's unspecified field layout (no `repr(C)` contract).
/// It is 24 bytes on the audited 64-bit build; the snapshot codec encodes fields
/// individually and does not copy or rely on this resident layout.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Slot {
    /// XS `next` link (property lists, frame chains): a slot index.
    pub next: SlotIndex,
    /// XS 16-bit `ID`. Doubles as the argument count on frame slots.
    pub id: u16,
    /// XS `flag` byte.
    pub flag: u8,
    pub kind: Kind,
    pub value: Payload,
}

/// Normalize Number NaNs to XS's `mxCanonicalNaN` binary64 representation.
/// Preserve every non-NaN bit, including negative zero and subnormals.
/// Raw ArrayBuffer bytes are not Numbers and must not pass through this helper.
#[inline]
pub fn canonicalize_nan(n: f64) -> f64 {
    if n.is_nan() {
        f64::from_bits(0x7ff8_0000_0000_0000)
    } else {
        n
    }
}

/// The `flag` bit of a computed super reference whose receiver is not an
/// object: the low bits hold the receiver's [`Kind`], and the payload is
/// the receiver's own.
pub const SUPER_PRIMITIVE_RECEIVER: u8 = 0x80;

/// The `flag` bit of the global [`Kind::EnvReference`] sentinel that
/// `EVAL_REFERENCE` pushes in strict code for a name no binding resolved:
/// an unresolvable reference, which `SET_VARIABLE` refuses with a
/// `ReferenceError` even if the right-hand side has since created the global
/// (ECMA-262 6.2.5.6 step 3.a).
pub const UNRESOLVABLE_REFERENCE: u8 = 0x40;

impl Slot {
    /// The computed super reference `SUPER_AT` leaves for
    /// `GET_SUPER_AT`/`SET_SUPER_AT`: an [`Kind::EnvReference`] carrying the
    /// receiver, which a strict method may have as a primitive, `undefined`
    /// or `null` (a super reference never converts `this` to an object), and
    /// the base prototype in `next`.
    pub fn super_reference(receiver: Slot, base: SlotIndex) -> Slot {
        let mut slot = Slot::of(Kind::EnvReference, receiver.value);
        if receiver.kind != Kind::Reference {
            slot.flag = SUPER_PRIMITIVE_RECEIVER | receiver.kind as u8;
        }
        slot.next = base;
        slot
    }
    /// The receiver a [`Slot::super_reference`] carries, or `None` for any
    /// other slot.
    pub fn super_receiver(self) -> Option<Slot> {
        if self.kind != Kind::EnvReference {
            return None;
        }
        if self.flag & SUPER_PRIMITIVE_RECEIVER == 0 {
            return matches!(self.value, Payload::Reference(_))
                .then(|| Slot::of(Kind::Reference, self.value));
        }
        let kind = Kind::from_u8(self.flag & !SUPER_PRIMITIVE_RECEIVER)?;
        (kind != Kind::Reference).then(|| Slot::of(kind, self.value))
    }
    #[inline]
    pub fn undefined() -> Slot {
        Slot::of(Kind::Undefined, Payload::None)
    }
    #[inline]
    pub fn null() -> Slot {
        Slot::of(Kind::Null, Payload::None)
    }
    #[inline]
    pub fn boolean(b: bool) -> Slot {
        Slot::of(Kind::Boolean, Payload::Boolean(b))
    }
    #[inline]
    pub fn integer(i: i32) -> Slot {
        Slot::of(Kind::Integer, Payload::Integer(i))
    }
    #[inline]
    pub fn number(n: f64) -> Slot {
        Slot::of(Kind::Number, Payload::Number(n))
    }
    #[inline]
    pub fn uninitialized() -> Slot {
        Slot::of(Kind::Uninitialized, Payload::None)
    }
    /// An object instance whose prototype is `prototype` (or
    /// [`SlotIndex::NULL`] for a null prototype) and whose property list
    /// starts empty (`next == NULL`). Properties are appended by linking
    /// [`Kind::Property`] slots through `next`.
    #[inline]
    pub fn instance(prototype: SlotIndex) -> Slot {
        Slot::of(Kind::Instance, Payload::Reference(prototype))
    }
    /// A named own property slot: key `id`, value `value`, no successor.
    #[inline]
    pub fn property(id: u16, value: Payload) -> Slot {
        let mut s = Slot::of(Kind::Property, value);
        s.id = id;
        s
    }
    #[inline]
    pub fn of(kind: Kind, value: Payload) -> Slot {
        let value = match value {
            Payload::Number(n) => Payload::Number(canonicalize_nan(n)),
            other => other,
        };
        Slot {
            next: SlotIndex::NULL,
            id: 0,
            flag: 0,
            kind,
            value,
        }
    }

    /// Invoke `f` with every slot index this slot references as a GC
    /// edge: its `next` link (property/frame chains) and any
    /// reference-bearing payload arm. The mark-sweep tracer
    /// ([`crate::gc`]) uses this; extend it whenever a new
    /// reference-bearing [`Payload`] arm lands.
    #[inline]
    pub fn each_ref_slot(&self, mut f: impl FnMut(SlotIndex)) {
        if !self.next.is_null() {
            f(self.next);
        }
        match self.value {
            Payload::Reference(r) => f(r),
            _ => {}
        }
    }

    /// The chunk this slot references (a heap-string payload), if any —
    /// what the slide-compactor must relocate and rewrite.
    #[inline]
    pub fn chunk_ref(&self) -> Option<ChunkOffset> {
        match self.value {
            Payload::String(o) => Some(o),
            Payload::BigInt(o) => Some(o),
            // The node chunk only: its children are chunk-to-chunk edges the
            // roster cannot see, which is why `collect_full` refuses a rope
            // (designs/ironhorse-string-ropes.md § Invariants the arena
            // imposes); the crank-end walk flattens every rope first.
            Payload::Rope(o) => Some(o),
            _ => None,
        }
    }

    /// Whether this slot holds a string as a rope (`Payload::Rope`).
    #[inline]
    pub fn is_rope(&self) -> bool {
        matches!(self.value, Payload::Rope(_))
    }

    /// The property-key **id** this slot STORES, if any — the id whose
    /// meaning has to survive a snapshot for the slot to still name the
    /// same key on the other side.
    ///
    /// The `id` field is `XS_NO_ID` (`0`) on every slot that is not
    /// keyed, and the only writes to it are a key (a property's key, a
    /// closure scope slot's captured binding name) or a reset to `0`
    /// when a property's value is copied out onto the stack. So a
    /// non-zero `id` IS a key id, except `u16::MAX`, reserved for the
    /// internal environment behavior marker. That marker carries no key.
    ///
    /// Do not look for [`Kind::Property`] here. A property slot takes
    /// the kind of the VALUE it holds (`create_global_property` and
    /// `instance_put_raw` both overwrite it), so `Kind::Property` never
    /// appears in a running heap — it survives as a decode tag and in
    /// synthetic test fixtures. Keying off it finds nothing.
    ///
    /// A [`Payload::At`] computed key carries its resolved id inline
    /// instead. Those are transient stack values, but the stack is
    /// snapshotted and an `At` can be live across a suspend
    /// (`o[k] = await f()` resolves the key before it awaits), so it
    /// counts; its `XS_NO_ID` spelling means an integer index, not a
    /// name, and is not a key id.
    ///
    /// This is deliberately the "stored" question and not the "minted"
    /// one: minting an id costs nothing that has to be persisted, while
    /// storing one puts a number in the heap whose meaning lives in a
    /// table beside it.
    #[inline]
    pub fn stored_key_id(&self) -> Option<u16> {
        let id = match self.value {
            Payload::At(at, _) => at,
            // Bit 0 is XS_INTERNAL_FLAG on property records. The id alone
            // is not enough: a crafted ordinary key at MAX must still be
            // exposed to key-table validation and refused.
            _ if self.id == u16::MAX && self.flag & 1 != 0 => return None,
            _ => self.id,
        };
        (id != 0).then_some(id)
    }

    /// Rewrite this slot's chunk reference after compaction. A no-op on
    /// a slot that holds no chunk offset.
    #[inline]
    pub fn set_chunk_ref(&mut self, off: ChunkOffset) {
        match self.value {
            Payload::String(_) => self.value = Payload::String(off),
            Payload::BigInt(_) => self.value = Payload::BigInt(off),
            Payload::Rope(_) => self.value = Payload::Rope(off),
            _ => {}
        }
    }

    #[inline]
    pub fn as_integer(&self) -> Option<i32> {
        match self.value {
            Payload::Integer(i) => Some(i),
            _ => None,
        }
    }
    #[inline]
    pub fn as_number(&self) -> Option<f64> {
        match self.value {
            Payload::Number(n) => Some(n),
            _ => None,
        }
    }
}

/// A slot arena: fixed-size Rust records with stable indices, with a
/// free list. This is XS's slot heap; the mark-sweep collector
/// ([`crate::gc`]) sweeps it to the free list (design § Value and heap
/// model). Because it is index-based it is safe code: a stale index is
/// a kind-checked logic bug, not undefined behavior.
pub struct SlotArena {
    ceiling: u32,
    pub(crate) snapshot_dirt: Rc<crate::snapshot_dirty::ArenaDirt>,
    property_index: RefCell<crate::property_index::PropertyIndex>,
    /// The DENSE record storage of an eagerly built machine. `Cell`
    /// (identical layout to `Slot`, zero runtime bookkeeping) is what
    /// lets shared-reference paths write records in
    /// `forbid(unsafe_code)` code; reads are by value (`Slot` is
    /// `Copy`), which after inlining loads only the fields a caller
    /// actually touches. On a LAZILY attached machine this vec stays
    /// EMPTY and the records live page-sparse in the backing
    /// ([`SlotBacking::pages`], store seam H1) — every accessor
    /// dispatches on `lazy`, which the detached hot path already
    /// branched on, so eager machines keep their exact pre-H1 path.
    slots: Vec<Cell<Slot>>,
    free: Vec<u32>,
    /// The free list's low-water mark: the shortest the list has been
    /// since the last [`SlotArena::acknowledge_free_list`], or since the
    /// arena was built, when it starts at the list's length. The list
    /// changes only at its end — the LIFO pop in [`SlotArena::alloc`] and
    /// the pushes in [`SlotArena::free`] and the sweep — so every entry
    /// below the mark is as it was then, and a checkpoint ships only the
    /// segments from the mark on.
    free_low: usize,
    /// The identity the current [`FreeListAck`] carries, replaced by each
    /// acknowledgement. A new arena's is carried by none.
    free_ack: Rc<()>,
    /// Twin of `free` as one bit per record, kept in exact sync by
    /// every free-list writer: `free` keeps the LIFO reuse order the
    /// snapshot serializes; this bitmap answers "is `i` free?" in O(1).
    /// Without it the sweep and the page-granular partial collector
    /// scan the free `Vec` per record — O(records x free-list length),
    /// quadratic on exactly the large-free-list heaps the segmented
    /// free list (store seam phase 9) exists to support.
    free_marks: Vec<bool>,
    /// One mark bit per slot, used by the mark-sweep collector. A slot
    /// is never both free and marked; the collector clears all marks
    /// before a collection and sweeps the unmarked-and-not-already-free
    /// slots onto the free list.
    marks: Vec<bool>,
    /// Count of live (non-free) slots, mirroring `currentHeapCount`.
    live: u32,
    /// One dirty bit per [`SLOTS_PER_PAGE`]-record page, set by the
    /// record-mutating paths ([`SlotArena::alloc`],
    /// [`SlotArena::get_mut`]) and drained by the incremental snapshot
    /// checkpoint (design `designs/ironhorse-snapshot-store-seam.md`).
    /// Host bookkeeping only — nothing observable reads it, the same
    /// determinism firewall as the cost recorder. `free`/`sweep`/`mark`
    /// do not set bits: they never change record bytes (the free list
    /// travels in its own segment rows, tracked by the low-water mark,
    /// and mark bits are transient).
    dirty: Vec<bool>,
    /// One bit per page: does this arena's lazy backing NOT hold the
    /// page's current content?
    ///
    /// Distinct from `dirty`, which asks whether the next CHECKPOINT
    /// owes the page. The two coincide only when every commit lands in
    /// the pinned backing; a commit into a twin store answers `dirty`
    /// (the twin has the bytes) without answering this one (the pinned
    /// backing, which every fault reads, still holds the old bytes).
    /// [`SlotArena::evict_page`] needs THIS question — dropping a page
    /// from RAM is safe only when a re-fault reinstalls what was
    /// dropped. Meaningless on a detached arena, which has no backing
    /// and never reaches the check.
    unbacked: Vec<bool>,
    /// Lazy-reification backing (store seam design, phase 3): `None`
    /// on every machine except one resumed lazily, so the detached hot
    /// path pays one always-false branch. Residency is **grow-only**:
    /// pages fault in and stay (design decision 3).
    lazy: Option<SlotBacking>,
}

impl Default for SlotArena {
    fn default() -> Self {
        Self::new()
    }
}

/// Invalid slot-arena image metadata, rejected before an arena is built.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotArenaImageError {
    TooManySlots,
    FreeIndexOutOfRange,
    DuplicateFreeIndex,
    LiveFreeAccounting,
}

impl std::fmt::Display for SlotArenaImageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "invalid slot arena image: {self:?}")
    }
}

impl std::error::Error for SlotArenaImageError {}

impl SlotArena {
    fn image_free_marks(
        slot_count: usize,
        free: &[u32],
        live: u32,
    ) -> Result<Vec<bool>, SlotArenaImageError> {
        let count = u32::try_from(slot_count).map_err(|_| SlotArenaImageError::TooManySlots)?;
        let mut marks = vec![false; slot_count];
        for &index in free {
            let mark = marks
                .get_mut(index as usize)
                .ok_or(SlotArenaImageError::FreeIndexOutOfRange)?;
            if *mark {
                return Err(SlotArenaImageError::DuplicateFreeIndex);
            }
            *mark = true;
        }
        if free.len() as u64 + u64::from(live) != u64::from(count) {
            return Err(SlotArenaImageError::LiveFreeAccounting);
        }
        Ok(marks)
    }

    pub fn new() -> SlotArena {
        SlotArena {
            ceiling: DEFAULT_SLOT_CEILING,
            snapshot_dirt: Rc::default(),
            property_index: RefCell::default(),
            slots: Vec::new(),
            free: Vec::new(),
            free_low: 0,
            free_ack: Rc::default(),
            free_marks: Vec::new(),
            marks: Vec::new(),
            live: 0,
            dirty: Vec::new(),
            unbacked: Vec::new(),
            lazy: None,
        }
    }

    /// Construct a lazily-backed arena over `source` (store seam
    /// design, phase 3): `slot_count` records pre-sized as
    /// placeholders, no page read yet. The free list and live count
    /// come from the checkpoint's small state; record content faults
    /// in per page on first touch. Content is identical to an eager
    /// restore by construction — a fault installs exactly the records
    /// the store holds.
    pub fn lazy_from_parts(
        slot_count: u32,
        free: Vec<u32>,
        live: u32,
        source: Rc<dyn PageSource>,
        chunk_bound: u64,
    ) -> SlotArena {
        Self::try_lazy_from_parts(slot_count, free, live, source, chunk_bound)
            .expect("valid lazy slot arena image")
    }

    /// Fallible lazy restoration. Validates metadata before reading any page.
    pub fn try_lazy_from_parts(
        slot_count: u32,
        free: Vec<u32>,
        live: u32,
        source: Rc<dyn PageSource>,
        chunk_bound: u64,
    ) -> Result<SlotArena, SlotArenaImageError> {
        let free_marks = Self::image_free_marks(slot_count as usize, &free, live)?;
        let pages = slot_count.div_ceil(SLOTS_PER_PAGE) as usize;
        Ok(SlotArena {
            ceiling: DEFAULT_SLOT_CEILING,
            snapshot_dirt: Rc::default(),
            property_index: RefCell::default(),
            slots: Vec::new(),
            free_low: free.len(),
            free,
            free_ack: Rc::default(),
            free_marks,
            marks: vec![false; slot_count as usize],
            live,
            dirty: vec![false; pages],
            // Every backed page starts holding exactly what the source
            // will serve for it.
            unbacked: vec![false; pages],
            lazy: Some(SlotBacking {
                source,
                commit_identity: None,
                resident: (0..pages).map(|_| Cell::new(false)).collect(),
                snapshot_count: slot_count,
                chunk_bound,
                pages: RefCell::new((0..pages).map(|_| None).collect()),
                count: Cell::new(slot_count),
            }),
        })
    }

    /// Fault page `page` in if a backing is attached and the page is
    /// not yet resident. `&self`: the install writes through the
    /// record `Cell`s and flips a `Cell` residency bit. Never touches
    /// dirty bits — a faulted page equals the store's copy, so the
    /// next checkpoint owes nothing for it.
    ///
    /// `#[cold]`/`#[inline(never)]`: this body must never inline into
    /// the `get` fast path (89 interpreter call sites) — the detached
    /// hot loop pays only the `lazy.is_some()` branch, not the fault
    /// machinery's code size (the phase-3 benchmark gate's measured
    /// icache concern).
    #[cold]
    #[inline(never)]
    fn ensure_page_resident(&self, page: u32) {
        let Some(backing) = &self.lazy else { return };
        let Some(bit) = backing.resident.get(page as usize) else {
            // Past the attach-time page count: locally allocated,
            // implicitly resident.
            return;
        };
        if bit.get() {
            return;
        }
        let records = backing.source.slot_page(page);
        backing.validate_records(page, &records, &self.free_marks);
        let start = page as usize * SLOTS_PER_PAGE as usize;
        for (k, s) in records.into_iter().enumerate() {
            backing.set(start + k, s);
        }
        bit.set(true);
    }

    /// **Evict** a clean, source-backed, resident page (store seam
    /// phase 8): flip its residency off so the next touch re-faults
    /// from the store. Refused (returns false) for dirty pages (their
    /// content exists nowhere else yet), pages past the backed range
    /// (locally allocated, no backing), and non-resident pages.
    /// Content-identical by construction: a re-fault installs exactly
    /// the committed bytes, so any evict schedule is observably
    /// irrelevant — the adversarial-evict metamorphic arm locks it.
    /// With the sparse backing (H1) an evict also DROPS the page's
    /// materialized records, so eviction now returns the RAM the
    /// phase-8 note promised it would once sparse storage landed.
    #[must_use = "a false return means the page was NOT evicted (dirty, unbacked, or non-resident)"]
    pub fn evict_page(&self, page: u32) -> bool {
        let Some(backing) = &self.lazy else {
            return false;
        };
        let Some(bit) = backing.resident.get(page as usize) else {
            return false;
        };
        // An absent dirty bit fails closed (refuse the evict) — the
        // same conservative default as `compact`'s `was_dirty`. The
        // bitmaps are same-length by construction, so the arm is
        // belt-and-braces, and a guard whose job is "this content
        // exists elsewhere" must not fail open.
        if !bit.get() || self.dirty.get(page as usize).copied().unwrap_or(true) {
            return false;
        }
        // Refuse a page whose CONTENT the backing does not hold. Clean
        // is not the same as backed: a checkpoint into a non-pinned twin
        // store clears the dirty bits while leaving the pinned backing —
        // the one every fault reads — on the old bytes. Absent bit fails
        // closed, as above.
        if self.unbacked.get(page as usize).copied().unwrap_or(true) {
            return false;
        }
        // Refuse a page holding records the store does NOT back. When
        // the arena has grown past `snapshot_count` (clear_dirty ran,
        // `advance_backing` did not — the twin-store commit and the
        // `into_machine`→rebind path both do that), the records in
        // `[snapshot_count, capacity)` live in NO store row, so dropping
        // the box would lose them: the re-fault installs only
        // `snapshot_count`-bounded records and the tail reads back
        // `undefined`. The eviction guard must retain those unbacked records.
        //
        // Only the boundary page can hold such records and still be
        // resident (pages wholly past the backed geometry are outside
        // the residency bitmap and were already refused above), and only
        // while the arena is actually ahead of its backing — a freshly
        // resumed or just-advanced arena has `capacity == snapshot_count`
        // and evicts everything, as before.
        let page_end = (page as usize + 1).saturating_mul(SLOTS_PER_PAGE as usize);
        if self.capacity() > backing.snapshot_count && page_end > backing.snapshot_count as usize {
            return false;
        }
        bit.set(false);
        if let Some(slot) = backing.pages.borrow_mut().get_mut(page as usize) {
            *slot = None;
        }
        true
    }

    /// Pre-touch one page (the adversarial-prefetch hook the
    /// metamorphic determinism suite drives; harmless no-op when
    /// detached or already resident).
    pub fn touch_page(&self, page: u32) {
        self.ensure_page_resident(page);
    }

    /// Advance the lazy backing to the CURRENT geometry — called by
    /// the store session after ITS OWN successful checkpoint.
    /// Records appended since attach are committed rows
    /// now, so their pages become store-backed (evictable and
    /// re-faultable, marked resident: they live in memory), and the
    /// tail page's expected fault length tracks the committed row
    /// rather than the attach-time one. No-op on a detached arena.
    ///
    /// `chunk_bound` is the committed chunk-arena length, and moves for
    /// the same reason the geometry does: a crank that allocates a string
    /// grows the chunk arena, the checkpoint commits slot rows
    /// referencing the new bytes, and those rows are clean — so they
    /// are evictable and CAN fault again. Verified against the
    /// attach-time length instead, such a re-fault reports a perfectly
    /// healthy store as corrupt.
    pub fn advance_backing(&mut self, chunk_bound: u64) {
        let count = self.capacity();
        let pages = count.div_ceil(SLOTS_PER_PAGE) as usize;
        if let Some(backing) = &mut self.lazy {
            backing.snapshot_count = count;
            backing.chunk_bound = chunk_bound;
            while backing.resident.len() < pages {
                backing.resident.push(Cell::new(true));
            }
        }
        // Keep the content bitmap covering every page the residency
        // bitmap does, so `evict_page`'s fail-closed default is reached
        // only by a page outside the geometry entirely.
        if self.unbacked.len() < pages {
            self.unbacked.resize(pages, false);
        }
    }

    /// Fault every attach-time page in. `&self` (Cell installs), so
    /// the whole-arena readers (`records`, blob export) work on a lazy
    /// arena without a `&mut` ripple through the snapshot surface.
    pub fn ensure_all_resident(&self) {
        if let Some(backing) = &self.lazy {
            for page in 0..backing.resident.len() as u32 {
                self.ensure_page_resident(page);
            }
        }
    }

    /// Stop relying on the lazy backing: fault every attach-time page in
    /// and mark every page unbacked, so no page is evicted and none
    /// faults from the backing again. No-op on a detached arena.
    pub fn abandon_backing(&mut self) {
        if self.lazy.is_some() {
            self.ensure_all_resident();
            let pages =
                (self.capacity().div_ceil(SLOTS_PER_PAGE) as usize).max(self.unbacked.len());
            self.unbacked.clear();
            self.unbacked.resize(pages, true);
        }
    }

    /// Whether every attach-time page is resident (trivially true when
    /// detached).
    pub fn is_fully_resident(&self) -> bool {
        match &self.lazy {
            None => true,
            Some(b) => b.resident.iter().all(|c| c.get()),
        }
    }

    /// How many attach-time pages are resident (all of them when
    /// detached) — the working-set observability the strengthened
    /// lazy-resume lock asserts against.
    pub fn resident_page_count(&self) -> u32 {
        match &self.lazy {
            None => self.slots.len().div_ceil(SLOTS_PER_PAGE as usize) as u32,
            Some(b) => b.resident.iter().filter(|c| c.get()).count() as u32,
        }
    }

    /// Set the dirty bit of the page holding record `i`, growing the
    /// bitmap on first touch of a new page.
    #[inline]
    fn mark_dirty_slot(&mut self, i: u32) {
        let page = (i / SLOTS_PER_PAGE) as usize;
        if page >= self.dirty.len() {
            self.dirty.resize(page + 1, false);
        }
        if page >= self.unbacked.len() {
            self.unbacked.resize(page + 1, false);
        }
        self.dirty[page] = true;
    }

    /// Configure the slot-address-space ceiling. Existing records count even
    /// when free; reusing one needs no growth. Policy is host configuration,
    /// reapplied after restore, and is not part of the serialized heap image.
    /// A `consensus` build refuses a ceiling above
    /// [`CONSENSUS_MAX_SLOT_CEILING`] and keeps the current one.
    pub fn set_ceiling(&mut self, ceiling: u32) -> Result<(), CeilingRefused> {
        check_consensus_ceiling(u64::from(ceiling), u64::from(CONSENSUS_MAX_SLOT_CEILING))?;
        self.ceiling = ceiling;
        Ok(())
    }

    pub fn ceiling(&self) -> u32 {
        self.ceiling
    }

    pub(crate) fn has_external_backing(&self) -> bool {
        self.lazy.is_some()
    }

    /// Allocate a slot, reusing the free list first (XS semantics).
    pub fn alloc(&mut self, slot: Slot) -> SlotIndex {
        if self.capacity() > self.ceiling
            || (self.free.is_empty() && self.capacity() >= self.ceiling)
        {
            slot_heap_exhausted();
        }
        // The ceiling admitted the slot; a failure to grow the record
        // vectors now is the host allocator's.
        if self.free.is_empty()
            && ((self.lazy.is_none() && self.slots.try_reserve(1).is_err())
                || self.free_marks.try_reserve(1).is_err()
                || self.marks.try_reserve(1).is_err())
        {
            host_allocation_failed();
        }
        self.snapshot_dirt.content();
        self.snapshot_dirt.liveness();
        self.live += 1;
        if let Some(i) = self.free.pop() {
            self.free_low = self.free_low.min(self.free.len());
            self.property_index.get_mut().free(SlotIndex(i));
            // Fault the page first: overwriting one record of a
            // non-resident page and then marking nothing would let a
            // later fault clobber this fresh allocation with store
            // bytes.
            self.ensure_page_resident(i / SLOTS_PER_PAGE);
            match &self.lazy {
                Some(b) => b.set(i as usize, slot),
                None => self.slots[i as usize].set(slot),
            }
            self.free_marks[i as usize] = false;
            self.marks[i as usize] = false;
            self.mark_dirty_slot(i);
            SlotIndex(i)
        } else {
            let i = self.capacity();
            // A partial attach-time tail page must be faulted before
            // records are appended beside its stored ones.
            self.ensure_page_resident(i / SLOTS_PER_PAGE);
            match &mut self.lazy {
                Some(b) => b.push(slot),
                None => self.slots.push(Cell::new(slot)),
            }
            self.free_marks.push(false);
            self.marks.push(false);
            self.mark_dirty_slot(i);
            SlotIndex(i)
        }
    }

    /// Return a slot to the free list.
    pub fn free(&mut self, index: SlotIndex) {
        assert!(
            !index.is_null() && index.0 < self.capacity(),
            "invalid slot index in free"
        );
        assert!(!self.is_free(index.0), "double free of slot");
        let live = self.live.checked_sub(1).expect("slot live count underflow");
        self.snapshot_dirt.liveness();
        self.property_index.get_mut().free(index);
        self.free.push(index.0);
        self.free_marks[index.0 as usize] = true;
        self.live = live;
    }

    /// Read a record by value (`Slot` is `Copy`; after inlining only
    /// the touched fields load). Faults the record's page in when a
    /// lazy backing is attached; detached, the backing check is one
    /// always-false branch.
    #[inline]
    pub fn get(&self, index: SlotIndex) -> Slot {
        debug_assert!(!self.is_free(index.0), "access to free slot");
        if let Some(b) = &self.lazy {
            self.ensure_page_resident(index.0 / SLOTS_PER_PAGE);
            return b.get(index.0 as usize);
        }
        self.slots[index.0 as usize].get()
    }
    #[inline]
    pub fn get_mut(&mut self, index: SlotIndex) -> &mut Slot {
        debug_assert!(!self.is_free(index.0), "access to free slot");
        self.snapshot_dirt.content();
        self.property_index.get_mut().will_mutate(index);
        // Fault before handing out `&mut`: a partial overwrite of a
        // non-resident page must not be clobbered by a later fault.
        if self.lazy.is_some() {
            self.ensure_page_resident(index.0 / SLOTS_PER_PAGE);
        }
        // A `&mut` record may be written through, so its page is
        // conservatively dirty (a read-only `get_mut` over-marks, which
        // costs a redundant page write at the next checkpoint, never a
        // missed one).
        self.mark_dirty_slot(index.0);
        match &mut self.lazy {
            Some(b) => b.get_mut(index.0 as usize),
            None => self.slots[index.0 as usize].get_mut(),
        }
    }

    pub(crate) fn find_property(&self, owner: SlotIndex, id: u16) -> Option<SlotIndex> {
        // A null owner is "no object", which has no properties — the same
        // reading the chain walk below already applies to every link after
        // the first. Without this the head read indexes the arena at
        // `u32::MAX` and panics: `Interp::cur_func` is NULL at top level, so
        // bytecode that runs a construct expecting a current function there
        // (a crafted `START_GENERATOR`, reached through `prototype_of`)
        // aborts the engine instead of falling back to its default
        // prototype. Found by the `bytecode_decoder` fuzz target.
        if owner.is_null() {
            return None;
        }
        // Most ordinary accesses hit a very short chain. Answer from the
        // authoritative records before paying for derived-index bookkeeping.
        let mut current = self.get(owner).next;
        for _ in 0..8 {
            if current.is_null() {
                return None;
            }
            let slot = self.get(current);
            if slot.id == id {
                return Some(current);
            }
            current = slot.next;
        }
        self.property_index
            .borrow_mut()
            .find(owner, id, |slot| self.get(slot))
    }

    /// Total slot records ever allocated (live + free). The collector
    /// walks this range when sweeping.
    #[inline]
    pub fn capacity(&self) -> u32 {
        match &self.lazy {
            Some(b) => b.count.get(),
            None => self.slots.len() as u32,
        }
    }

    // --- mark-sweep support (see `crate::gc`) ---

    /// Clear every mark bit. Called at the start of a collection.
    pub fn clear_marks(&mut self) {
        for m in self.marks.iter_mut() {
            *m = false;
        }
    }

    /// Mark a slot reachable. Returns `true` if it was not already
    /// marked, so the tracer can avoid re-following an already-visited
    /// slot (cycle safety).
    #[inline]
    pub fn mark(&mut self, index: SlotIndex) -> bool {
        if index.is_null() {
            return false;
        }
        assert!(index.0 < self.capacity(), "mark of out-of-arena slot");
        assert!(!self.is_free(index.0), "mark of free slot");
        let i = index.0 as usize;
        if self.marks[i] {
            false
        } else {
            self.marks[i] = true;
            true
        }
    }

    #[inline]
    pub fn is_marked(&self, index: SlotIndex) -> bool {
        !index.is_null() && self.marks[index.0 as usize]
    }

    /// Whether `idx` is on the free list — the liveness query the
    /// store-side partial collector uses for page-granular freeing.
    pub fn is_free_index(&self, idx: SlotIndex) -> bool {
        self.is_free(idx.0)
    }

    /// Whether `i` currently sits on the free list (a swept or
    /// never-live record). O(1) via the `free_marks` twin bitmap — the
    /// sweep and the partial collector ask this once per record, so a
    /// free-`Vec` scan here would be quadratic in the free-list length.
    fn is_free(&self, i: u32) -> bool {
        self.free_marks.get(i as usize).copied().unwrap_or(false)
    }

    /// Sweep: every allocated slot that is not marked and not already
    /// free returns to the free list. Returns the number of slots
    /// reclaimed. Mirrors `fxSweep` reclaiming unmarked slots.
    pub fn sweep(&mut self) -> u32 {
        self.sweep_each(&mut |_| {})
    }

    /// Sweep, reporting each reclaimed index so the machine can drop
    /// side-table entries keyed by it (the GC side-table liveness
    /// contract) — same deterministic index order as [`Self::sweep`].
    pub fn sweep_each(&mut self, swept: &mut dyn FnMut(SlotIndex)) -> u32 {
        let mut reclaimed = 0u32;
        for i in 0..self.capacity() {
            if !self.marks[i as usize] && !self.is_free(i) {
                self.property_index.get_mut().free(SlotIndex(i));
                self.snapshot_dirt.liveness();
                self.free.push(i);
                self.free_marks[i as usize] = true;
                self.live -= 1;
                reclaimed += 1;
                swept(SlotIndex(i));
            }
        }
        reclaimed
    }

    /// Live slot count. XS accounts 32 bytes per slot; this is the
    /// count `currentHeapCount` reports.
    #[inline]
    pub fn live_count(&self) -> u32 {
        self.live
    }

    /// XS-accounted capacity: 32 bytes per addressable record.
    ///
    /// This is **XS's** accounting unit, kept so a comparison against XS's
    /// own `currentHeapSize` is like-for-like. It is not this engine's
    /// record size — `size_of::<Slot>()` is 24, and `Slot` carries no
    /// `repr` attribute so even that is Rust's choice rather than a
    /// contract — and it is not resident memory: it excludes Rust layout,
    /// the per-slot bookkeeping vectors, the chunk arena and the side
    /// tables. [`SlotArena::resident_byte_size`] is the one to ask for
    /// footprint. The name says which of the two this is, because the
    /// unqualified name read as the honest measurement and was cited as
    /// one (architecture finding F121).
    #[inline]
    pub fn xs_accounted_byte_size(&self) -> usize {
        self.capacity() as usize * 32
    }

    /// The arena's **resident** footprint: what this process actually
    /// holds for the slot arena, in bytes.
    ///
    /// Counts the record storage at its real `Slot` size plus every
    /// bookkeeping vector the design's accounting argument left out: the
    /// free list, the per-slot free-mark and collector-mark bitmaps, and
    /// the per-page checkpoint-dirty and lazy-residency bitmaps.
    /// A lazily attached arena
    /// holds its records page-sparse in the backing rather than in
    /// `slots`, so the record term follows the vector that is actually
    /// populated rather than the capacity.
    ///
    /// Still not the whole machine: the chunk arena
    /// ([`ChunkArena::byte_size`]) and the side tables are separate terms,
    /// and the footprint envelope needs all three. This is the slot term,
    /// measured rather than asserted.
    pub fn resident_byte_size(&self) -> usize {
        use std::mem::size_of;
        let records = match &self.lazy {
            // Detached: the dense vec holds every record.
            None => self.slots.capacity() * size_of::<Cell<Slot>>(),
            // Lazily attached: `slots` is EMPTY and the records live
            // page-sparse in the backing, materialized on first fault and
            // grow-only thereafter. Reading `slots.capacity()` here reported
            // zero record bytes for an arena holding millions, and reported
            // the SAME number before and after faulting every page — the one
            // number that should move was the only one that did not.
            Some(backing) => {
                let pages = backing.pages.borrow();
                let materialized: usize = pages
                    .iter()
                    .map(|page| page.as_ref().map_or(0, |records| records.len()))
                    .sum();
                materialized * size_of::<Cell<Slot>>()
                    // The pages table itself: one `Option<Box<..>>` per page,
                    // held whether or not the page has faulted.
                    + pages.capacity() * size_of::<Option<Box<[Cell<Slot>]>>>()
                    // The backing's own per-slot bookkeeping, the same kind
                    // of vector the detached arena's bitmaps are.
                    + backing.resident.capacity()
            }
        };
        records
            + self.free.capacity() * size_of::<u32>()
            + self.free_marks.capacity()
            + self.marks.capacity()
            + self.dirty.capacity()
            + self.unbacked.capacity()
    }

    // --- snapshot support (see `ironhorse-snapshot`) ---
    //
    // The snapshot writer is a *serializer*, not a relocator (design §
    // Snapshots): because slots never move and are addressed by index, the
    // HEAP atom is just the flat record array plus the free list, and a
    // read reconstructs an identical arena. These accessors expose exactly
    // the state a faithful `HEAP` round-trip needs and nothing more.

    /// Every slot record ever allocated (live and freed alike), in index
    /// order — the flat image the `HEAP` atom serializes. Freed records are
    /// serialized as-is so slot indices are preserved across a round-trip
    /// (an index-arena snapshot never renumbers). On a lazy arena this
    /// faults everything in first (a whole-heap serialization needs the
    /// whole heap — freed records included, byte-exact, for export
    /// identity). Returns an owned copy; the whole-image consumers all
    /// copied anyway, and the incremental checkpoint uses
    /// [`SlotArena::page_records`] instead.
    pub fn records(&self) -> Vec<Slot> {
        self.ensure_all_resident();
        (0..self.capacity() as usize)
            .map(|i| self.read(i))
            .collect()
    }

    /// Every record in index order, read in place: the `HEAP` atom's record
    /// loop for the streaming whole-heap writer, which must not hold the
    /// owned copy [`SlotArena::records`] makes (WASM-BLOCKERS.md B7,
    /// "Checkpointing needs several copies of the heap"). Faults everything
    /// in first on a lazy arena, exactly as `records` does, so the two read
    /// the same bytes.
    pub fn records_iter(&self) -> impl ExactSizeIterator<Item = Slot> + '_ {
        self.ensure_all_resident();
        (0..self.capacity() as usize).map(move |i| self.read(i))
    }

    /// Read one record WITHOUT faulting (both storages answer the
    /// placeholder for never-touched lazy records) — the whole-arena
    /// readers' inner loop after their own residency step.
    #[inline]
    fn read(&self, i: usize) -> Slot {
        match &self.lazy {
            Some(b) => b.get(i),
            None => self.slots[i].get(),
        }
    }

    /// The records of one page (the incremental checkpoint's unit).
    /// Dirty pages are resident by construction (every dirtying path
    /// faults first), so this never reads the source for them; it
    /// still faults defensively for arbitrary callers.
    pub fn page_records(&self, page: u32) -> Vec<Slot> {
        // A page past the arena's geometry is a caller bug, not an empty
        // page. Returning `[]` would let a checkpoint write a zero-length
        // row. Assert rather than let the geometry error travel.
        let start = (page as usize) * SLOTS_PER_PAGE as usize;
        assert!(
            start < self.capacity() as usize || self.capacity() == 0,
            "page_records({page}) past the arena geometry ({} records)",
            self.capacity(),
        );
        self.ensure_page_resident(page);
        let end = (start + SLOTS_PER_PAGE as usize).min(self.capacity() as usize);
        (start..end).map(|i| self.read(i)).collect()
    }

    /// The free list (indices returned to the arena, LIFO reuse order), so a
    /// restored arena reuses the same records in the same order as the
    /// original would have — keeping post-restore allocation deterministic.
    #[inline]
    pub fn free_list(&self) -> &[u32] {
        &self.free
    }

    /// Acknowledge the free list as the store now holds it, after a
    /// successful commit, and restart the low-water mark at the list's
    /// length. Earlier acknowledgements stop being honored. An arena just
    /// restored from the store is adopted with
    /// [`SlotArena::free_list_baseline`] instead.
    pub fn acknowledge_free_list(&mut self) -> FreeListAck {
        self.free_low = self.free.len();
        self.free_ack = Rc::new(());
        FreeListAck {
            identity: self.free_ack.clone(),
        }
    }

    /// An acknowledgement of the list as the arena was built, for a session
    /// adopting an arena just restored from the store: unlike
    /// [`SlotArena::acknowledge_free_list`], it keeps the low-water mark, so
    /// whatever restore itself popped (a layout migration that allocates)
    /// still reaches the next checkpoint. Only sound on an arena whose list
    /// was built from the stored one and has not been acknowledged since.
    pub fn free_list_baseline(&self) -> FreeListAck {
        FreeListAck {
            identity: self.free_ack.clone(),
        }
    }

    /// How many leading free-list entries are unchanged since `ack`: the
    /// low-water mark. `None` when this arena did not issue `ack`, or has
    /// acknowledged again since, and the caller must treat the whole list
    /// as changed.
    pub fn free_list_unchanged_prefix(&self, ack: &FreeListAck) -> Option<usize> {
        Rc::ptr_eq(&ack.identity, &self.free_ack).then_some(self.free_low)
    }

    /// Rebuild an arena from a serialized image: the flat record array, the
    /// free list, and the live count. Marks are reset (a snapshot is taken
    /// on a quiescent machine, outside any collection — design § Snapshots
    /// constraint 1), so no mark state needs to survive. The dirty bitmap
    /// starts clean: a just-restored arena is byte-identical to its store,
    /// so the next incremental checkpoint owes nothing.
    pub fn from_image(slots: Vec<Slot>, free: Vec<u32>, live: u32) -> SlotArena {
        Self::try_from_image(slots, free, live).expect("valid slot arena image")
    }

    /// Fallible restoration for callers supplying untrusted image metadata.
    /// Rejects out-of-range and duplicate free entries and inconsistent counts.
    pub fn try_from_image(
        slots: Vec<Slot>,
        free: Vec<u32>,
        live: u32,
    ) -> Result<SlotArena, SlotArenaImageError> {
        let free_marks = Self::image_free_marks(slots.len(), &free, live)?;
        let marks = vec![false; slots.len()];
        let dirty = vec![false; slots.len().div_ceil(SLOTS_PER_PAGE as usize)];
        let unbacked = vec![false; dirty.len()];
        Ok(SlotArena {
            ceiling: DEFAULT_SLOT_CEILING,
            snapshot_dirt: Rc::default(),
            property_index: RefCell::default(),
            slots: slots.into_iter().map(Cell::new).collect(),
            free_low: free.len(),
            free,
            free_ack: Rc::default(),
            free_marks,
            marks,
            live,
            dirty,
            unbacked,
            lazy: None,
        })
    }

    // --- incremental-checkpoint dirty tracking (store seam design) ---

    /// The pages whose records changed since the last
    /// [`SlotArena::clear_dirty`], ascending. Peek-only: the checkpoint
    /// clears the bits only after its store commit succeeds, so a failed
    /// commit forgets nothing.
    pub fn dirty_pages(&self) -> Vec<u32> {
        self.dirty
            .iter()
            .enumerate()
            .filter_map(|(p, &d)| if d { Some(p as u32) } else { None })
            .collect()
    }

    /// Reset the dirty bitmap after a successful checkpoint commit
    /// that did NOT write into this arena's own lazy backing — the
    /// conservative reading, which leaves every cleared page unevictable
    /// (see [`Self::clear_dirty_after_commit`]). Detached arenas, which
    /// have no backing to be stale against, are unaffected.
    pub fn clear_dirty(&mut self) {
        self.clear_dirty_after_commit(false);
    }

    /// Reset the dirty bitmap after a successful checkpoint commit,
    /// recording whether that commit's bytes landed in THIS arena's
    /// lazy backing.
    ///
    /// The two bitmaps answer different questions and only coincide
    /// when every commit is pinned. `dirty` asks "must the next
    /// checkpoint ship this page?"; `unbacked` asks "would dropping
    /// this page from RAM lose its content?" — the question
    /// [`Self::evict_page`] needs. A commit into a NON-pinned twin
    /// store answers the first (the twin has the bytes) but not the
    /// second (the pinned backing, which every fault reads, still holds
    /// the old ones). Clearing dirty alone therefore made a modified
    /// page look evictable, and the re-fault silently reverted it.
    /// Both appended records and modified backed records must remain resident
    /// until their current content is present in the pinned backing.
    ///
    /// A page left unbacked stays that way until something rewrites it,
    /// which is correct rather than pessimistic: a later PINNED commit
    /// ships only its own dirty pages, so the backing is genuinely
    /// still behind on this one.
    pub fn clear_dirty_after_commit(&mut self, landed_in_backing: bool) {
        if self.unbacked.len() < self.dirty.len() {
            self.unbacked.resize(self.dirty.len(), false);
        }
        for (page, d) in self.dirty.iter_mut().enumerate() {
            if *d {
                self.unbacked[page] = !landed_in_backing;
                *d = false;
            }
        }
    }
}

/// The size of an allocated chunk's length header, in bytes. Allocated blocks
/// are laid out `[u32 length][payload...]`, mirroring XS's
/// `txChunk` header discipline (a size field precedes each chunk) so
/// the slide-compactor can walk and relocate blocks without external
/// bookkeeping. Format 17 also permits reusable blocks; see `FREE_CHUNK`.
pub(crate) const CHUNK_HEADER: usize = 4;

// An allocated payload cannot have this length: its header would exceed the
// u32 chunk address space. Format 17 reserves it for a reusable block, followed
// by a little-endian u32 TOTAL span (including both words), at least 8 bytes.
const FREE_CHUNK: usize = u32::MAX as usize;
const FREE_CHUNK_HEADER: usize = 8;

// Best fit, then lowest address. Only encoded free blocks enter this derived
// index, so rebuilding it after resume produces exactly the same choices.
type FreeChunks = std::collections::BTreeMap<usize, std::collections::BTreeSet<usize>>;

/// The chunk arena: variable-size data (strings as UTF-16 big-endian code
/// units, ArrayBuffers, BigInt digits, bytecode). Each block carries a length
/// header so [`ChunkArena::compact`] can slide-compact during GC,
/// rewriting `ChunkOffset`s exactly where XS rewrites chunk pointers.
/// The chunk byte storage: plain and fully resident (every machine
/// except a lazily resumed one), or lazily backed by a [`PageSource`].
/// An enum rather than an always-on `RefCell` so the detached read
/// path is a plain slice borrow behind one discriminant branch, with
/// zero borrow bookkeeping.
enum ChunkBytes {
    Plain(Vec<u8>),
    Lazy {
        /// The byte space, pre-sized to the snapshot length with
        /// placeholder zeros; extents fault in on demand. `RefCell`
        /// because reads (`payload`/`len_of`/`slice`) are `&self` deep
        /// under the interpreter's borrow chains — a fault takes a
        /// short `borrow_mut`, installs, drops it, and the read then
        /// hands out a shared [`Ref`] guard.
        cell: RefCell<Vec<u8>>,
        /// One residency bit per attach-time extent; bytes past
        /// `snapshot_len` are locally allocated and implicitly
        /// resident.
        resident: Vec<Cell<bool>>,
        source: Rc<dyn PageSource>,
        /// The chunk length at attach — the byte range the source can
        /// serve; a fault never writes past it (locally appended bytes
        /// are not the store's to overwrite).
        snapshot_len: usize,
    },
}

impl Default for ChunkBytes {
    fn default() -> ChunkBytes {
        ChunkBytes::Plain(Vec::new())
    }
}

/// Read compaction input without changing arena residency. At most one cold
/// source extent is retained in scratch; dirty/local extents come from memory.
struct ChunkReader<'a> {
    bytes: &'a ChunkBytes,
    cached: Option<(usize, Vec<u8>)>,
}

impl ChunkReader<'_> {
    fn copy_into(&mut self, mut start: usize, mut out: &mut [u8]) {
        match self.bytes {
            ChunkBytes::Plain(bytes) => out.copy_from_slice(&bytes[start..start + out.len()]),
            ChunkBytes::Lazy {
                cell,
                resident,
                source,
                snapshot_len,
            } => {
                let per = CHUNK_EXTENT_BYTES as usize;
                while !out.is_empty() {
                    let ext = start / per;
                    let within = start % per;
                    let count = out.len().min(per - within);
                    if resident.get(ext).is_none_or(|bit| bit.get()) {
                        out[..count].copy_from_slice(&cell.borrow()[start..start + count]);
                    } else {
                        if self
                            .cached
                            .as_ref()
                            .is_none_or(|(cached, _)| *cached != ext)
                        {
                            let bytes = source.chunk_extent(ext as u32);
                            let expected = (*snapshot_len).min(ext * per + per) - ext * per;
                            assert_eq!(bytes.len(), expected,
                                "compaction source returned wrong extent length (corrupt or torn store row)");
                            self.cached = Some((ext, bytes));
                        }
                        let bytes = &self.cached.as_ref().unwrap().1;
                        out[..count].copy_from_slice(&bytes[within..within + count]);
                    }
                    start += count;
                    out = &mut out[count..];
                }
            }
        }
    }

    fn length_at(&mut self, header: usize) -> usize {
        let mut bytes = [0; CHUNK_HEADER];
        self.copy_into(header, &mut bytes);
        u32::from_le_bytes(bytes) as usize
    }

    /// Validate a whole chain block before using either its end or free tag.
    fn block_at(&mut self, header: usize, total: usize) -> (usize, bool) {
        self.checked_block_at(header, total)
            .unwrap_or_else(|error| panic!("{error}"))
    }

    fn checked_block_at(
        &mut self,
        header: usize,
        total: usize,
    ) -> Result<(usize, bool), &'static str> {
        let payload = header
            .checked_add(CHUNK_HEADER)
            .filter(|&end| end <= total)
            .ok_or("chunk chain header out of range (corrupt heap)")?;
        let length = self.length_at(header);
        if length == FREE_CHUNK {
            if total - header < FREE_CHUNK_HEADER {
                return Err("free chunk header out of range (corrupt heap)");
            }
            let span = self.length_at(payload);
            if span < FREE_CHUNK_HEADER {
                return Err("free chunk span too short (corrupt heap)");
            }
            let end = header
                .checked_add(span)
                .filter(|&end| end <= total)
                .ok_or("free chunk span out of range (corrupt heap)")?;
            Ok((end, true))
        } else {
            let end = payload
                .checked_add(length)
                .filter(|&end| end <= total)
                .ok_or("chunk chain payload out of range (corrupt heap)")?;
            Ok((end, false))
        }
    }

    /// Reconcile roots with actual block boundaries, including dead blocks.
    /// Visitors may prepare relocation plans, but must not mutate the arena
    /// until this complete traversal returns successfully.
    fn visit_blocks(
        &mut self,
        total: usize,
        live: &[ChunkOffset],
        visit: impl FnMut(usize, usize, bool),
    ) {
        self.checked_visit_blocks(total, live, true, visit)
            .unwrap_or_else(|error| panic!("{error}"));
    }

    fn checked_visit_blocks(
        &mut self,
        total: usize,
        live: &[ChunkOffset],
        check_tail: bool,
        mut visit: impl FnMut(usize, usize, bool),
    ) -> Result<(), &'static str> {
        let mut roots: Vec<_> = live.iter().copied().filter(|off| !off.is_null()).collect();
        roots.sort_unstable_by_key(|off| off.0);
        roots.dedup();
        let mut matched = 0;
        let mut header = 0;
        while header < total {
            if !check_tail && matched == roots.len() {
                return Ok(());
            }
            let (end, reusable) = self.checked_block_at(header, total)?;
            // block_at proved that the complete header fits.
            let payload = header + CHUNK_HEADER;
            if let Some(off) = roots.get(matched) {
                if (off.0 as usize) < payload {
                    return Err("chunk offset is not a payload boundary (corrupt heap)");
                }
            }
            let marked = roots
                .get(matched)
                .is_some_and(|off| off.0 as usize == payload);
            if marked {
                if reusable {
                    return Err("chunk offset references a free block (corrupt heap)");
                }
                matched += 1;
            }
            visit(header, end, marked);
            header = end;
        }
        if matched != roots.len() {
            return Err("chunk offset is not a payload boundary (corrupt heap)");
        }
        Ok(())
    }

    fn prepare_write(
        &mut self,
        prepared: &mut std::collections::BTreeMap<usize, Vec<u8>>,
        total: usize,
        mut destination: usize,
        mut bytes: &[u8],
    ) {
        let per = CHUNK_EXTENT_BYTES as usize;
        while !bytes.is_empty() {
            let ext = destination / per;
            let original = prepared.entry(ext).or_insert_with(|| {
                let start = ext * per;
                let mut original = vec![0; total.min(start + per) - start];
                self.copy_into(start, &mut original);
                original
            });
            let within = destination % per;
            let count = bytes.len().min(original.len() - within);
            original[within..within + count].copy_from_slice(&bytes[..count]);
            destination += count;
            bytes = &bytes[count..];
        }
    }
}

enum ChunkEdit {
    Copy {
        destination: usize,
        source: usize,
        size: usize,
    },
    Free {
        header: usize,
        span: usize,
    },
}

/// A chain-aligned region contained in one extent. Crossing live blocks are
/// immovable anchors outside these regions, so relocation never dirties an
/// otherwise unrelated extent.
#[derive(Default)]
struct ChunkRegion {
    start: usize,
    end: usize,
    live: Vec<(usize, usize)>,
    live_bytes: usize,
}

impl ChunkRegion {
    fn finish(
        &mut self,
        edits: &mut Vec<ChunkEdit>,
        remap: &mut std::collections::HashMap<ChunkOffset, ChunkOffset>,
        live_end: &mut usize,
    ) {
        let span = self.end - self.start;
        if span == 0 {
            return;
        }
        let dead = span - self.live_bytes;
        // Compact when at least one quarter of THIS region is dead. ceil(span
        // / 4) is exact without overflowing a product on 32-bit hosts. This is
        // relocation policy inside an explicit GC, not automatic GC scheduling.
        if dead >= span.div_ceil(4) {
            let mut destination = self.start;
            for &(source, size) in &self.live {
                if destination != source {
                    edits.push(ChunkEdit::Copy {
                        destination,
                        source,
                        size,
                    });
                    remap.insert(
                        ChunkOffset((source + CHUNK_HEADER) as u32),
                        ChunkOffset((destination + CHUNK_HEADER) as u32),
                    );
                }
                destination += size;
                *live_end = destination;
            }
            if destination < self.end {
                edits.push(ChunkEdit::Free {
                    header: destination,
                    span: self.end - destination,
                });
            }
        } else if let Some(&(source, size)) = self.live.last() {
            *live_end = source + size;
        }
        self.live.clear();
        self.live_bytes = 0;
        self.start = self.end;
    }
}

/// A read guard over chunk bytes: a plain borrow on a resident arena,
/// a [`Ref`] on a lazy one. Derefs to `[u8]`, so existing byte-slice
/// consumers keep working; the discriminant branch is the whole
/// detached cost.
pub enum ChunkSlice<'a> {
    Plain(&'a [u8]),
    Guard(Ref<'a, [u8]>),
}

impl std::ops::Deref for ChunkSlice<'_> {
    type Target = [u8];
    #[inline]
    fn deref(&self) -> &[u8] {
        match self {
            ChunkSlice::Plain(s) => s,
            ChunkSlice::Guard(r) => r,
        }
    }
}

impl std::fmt::Debug for ChunkSlice<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        (**self).fmt(f)
    }
}

// Byte-lexicographic comparison over the viewed bytes, so the string
// relational/equality opcodes keep comparing stored UTF-16BE payloads
// directly (byte order equals code-unit order — the property the
// encoding was chosen for).
impl PartialEq for ChunkSlice<'_> {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        **self == **other
    }
}
impl Eq for ChunkSlice<'_> {}
impl PartialOrd for ChunkSlice<'_> {
    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ChunkSlice<'_> {
    #[inline]
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (**self).cmp(&**other)
    }
}

/// Validate the complete block before either narrowing cast or arena mutation.
/// The exclusive end must remain below the reserved NULL offset, including for
/// an empty payload whose returned offset equals that end.
fn chunk_allocation_fits(header: usize, payload: usize, ceiling: usize) -> bool {
    header
        .checked_add(CHUNK_HEADER)
        .and_then(|off| off.checked_add(payload))
        .is_some_and(|end| end < ceiling)
}

/// Where [`ChunkArena::place_block`] put a block, which says how its caller
/// fills the payload.
enum BlockPlacement {
    /// In a reused free block: the payload bytes exist and are overwritten.
    Reused,
    /// At the tail, behind its header: the payload bytes are appended.
    Appended,
}

pub struct ChunkArena {
    /// Present from the first node until all holders are flat. Offset
    /// copies of one immutable node share its flat chunk. No entry for
    /// intermediate nodes that are only ever concatenated.
    rope_flats: Option<std::collections::BTreeMap<u32, ChunkOffset>>,
    ceiling: usize,
    commit_identity: Option<Rc<()>>,
    bytes: ChunkBytes,
    /// One dirty bit per [`CHUNK_EXTENT_BYTES`]-byte extent of the byte
    /// space, set by the byte-mutating paths ([`ChunkArena::alloc`],
    /// [`ChunkArena::slice_mut`], [`ChunkArena::compact`]) and drained
    /// by the incremental snapshot checkpoint. Host bookkeeping only;
    /// see the twin bitmap on [`SlotArena`]. Dirty extents are resident
    /// by construction: every dirtying path faults first.
    dirty: Vec<bool>,
    /// Per-extent twin of [`SlotArena`]'s `unbacked`; see its doc.
    unbacked: Vec<bool>,
    /// Rebuilt from encoded free markers once on the first allocation or
    /// capacity query after restore. Scanning headers uses bounded scratch and
    /// preserves residency.
    /// None is unknown, not empty; publish only a fully validated index.
    free_chunks: RefCell<Option<FreeChunks>>,
    /// Bytes of retained host side storage (array items, collection
    /// entries, `Intl.Segmenter` segments) charged against this arena's
    /// ceiling at declared widths (`crate::side_storage`). An append fits
    /// only when the byte length, this charge, the header and the payload
    /// together stay within the ceiling, so the ceiling bounds both.
    ///
    /// Not persisted: the interpreter derives it from its tables after a
    /// restore and after collection, so a restored machine charges exactly
    /// what the machine that built the same heap charges.
    side_reserved: u64,
}

impl Default for ChunkArena {
    fn default() -> Self {
        Self::new()
    }
}

impl ChunkArena {
    pub fn new() -> ChunkArena {
        ChunkArena {
            ceiling: DEFAULT_CHUNK_CEILING,
            commit_identity: None,
            bytes: ChunkBytes::Plain(Vec::new()),
            dirty: Vec::new(),
            unbacked: Vec::new(),
            free_chunks: RefCell::new(Some(FreeChunks::new())),
            rope_flats: None,
            side_reserved: 0,
        }
    }

    /// Construct a lazily-backed arena over `source` (store seam
    /// design, phase 3): `snapshot_len` placeholder bytes, extents
    /// faulting in on first touch.
    pub fn lazy_from_parts(snapshot_len: usize, source: Rc<dyn PageSource>) -> ChunkArena {
        let exts = snapshot_len.div_ceil(CHUNK_EXTENT_BYTES as usize);
        ChunkArena {
            ceiling: DEFAULT_CHUNK_CEILING,
            commit_identity: None,
            bytes: ChunkBytes::Lazy {
                cell: RefCell::new(vec![0u8; snapshot_len]),
                resident: (0..exts).map(|_| Cell::new(false)).collect(),
                source,
                snapshot_len,
            },
            dirty: vec![false; exts],
            unbacked: vec![false; exts],
            free_chunks: RefCell::new(None),
            rope_flats: None,
            side_reserved: 0,
        }
    }

    /// Fault every extent covering byte range `[start, end)` in.
    /// `&self`: takes a short `borrow_mut` per missing extent. Callers
    /// holding a [`ChunkSlice`] guard must not call this (single-
    /// threaded `RefCell` discipline; the read paths fault **before**
    /// taking their guard). `#[cold]`/`#[inline(never)]` for the same
    /// icache reason as `SlotArena::ensure_page_resident` — though the
    /// chunk read path only reaches here through the `Lazy` enum arm,
    /// so the detached path never even branches to it.
    #[cold]
    #[inline(never)]
    fn ensure_range_resident(&self, start: usize, end: usize) {
        let ChunkBytes::Lazy {
            cell,
            resident,
            source,
            snapshot_len,
        } = &self.bytes
        else {
            return;
        };
        if start >= *snapshot_len || end <= start {
            return;
        }
        let per = CHUNK_EXTENT_BYTES as usize;
        let first = start / per;
        let last = (end.min(*snapshot_len) - 1) / per;
        for ext in first..=last {
            let Some(bit) = resident.get(ext) else {
                continue;
            };
            if bit.get() {
                continue;
            }
            let bytes = source.chunk_extent(ext as u32);
            let ext_start = ext * per;
            let expected = (*snapshot_len).min(ext_start + per) - ext_start;
            assert!(
                bytes.len() == expected,
                "extent source returned {} bytes for extent {ext}, expected {expected} (corrupt or torn store row)",
                bytes.len(),
            );
            let mut v = cell.borrow_mut();
            v[ext_start..ext_start + bytes.len()].copy_from_slice(&bytes);
            drop(v);
            bit.set(true);
        }
    }

    /// **Evict** a clean, source-backed, resident extent (store seam
    /// phase 8) — same contract as [`SlotArena::evict_page`], plus:
    /// refused while any chunk guard is live (the bytes must not
    /// vanish under a reader).
    #[must_use = "a false return means the extent was NOT evicted (dirty, unbacked, non-resident, or guarded)"]
    pub fn evict_extent(&self, ext: u32) -> bool {
        let ChunkBytes::Lazy { cell, resident, .. } = &self.bytes else {
            return false;
        };
        let Some(bit) = resident.get(ext as usize) else {
            return false;
        };
        // Absent dirty bit fails closed, as on `evict_page`.
        if !bit.get() || self.dirty.get(ext as usize).copied().unwrap_or(true) {
            return false;
        }
        // Clean is not the same as backed — see `SlotArena::evict_page`.
        if self.unbacked.get(ext as usize).copied().unwrap_or(true) {
            return false;
        }
        // A live ChunkSlice guard borrows the cell; never evict under
        // a reader.
        if cell.try_borrow_mut().is_err() {
            return false;
        }
        bit.set(false);
        true
    }

    pub(crate) fn has_external_backing(&self) -> bool {
        matches!(self.bytes, ChunkBytes::Lazy { .. })
    }

    /// Advance the lazy backing to the CURRENT geometry after the
    /// session's own checkpoint — the extent-space twin of
    /// [`SlotArena::advance_backing`]. No-op when detached.
    pub fn advance_backing(&mut self) {
        let len = self.len();
        if let ChunkBytes::Lazy {
            resident,
            snapshot_len,
            ..
        } = &mut self.bytes
        {
            *snapshot_len = len;
            let exts = len.div_ceil(CHUNK_EXTENT_BYTES as usize);
            resident.truncate(exts);
            while resident.len() < exts {
                resident.push(Cell::new(true));
            }
        }
    }

    /// Pre-touch one extent (the adversarial-prefetch hook; no-op when
    /// detached or already resident).
    pub fn touch_extent(&self, ext: u32) {
        let per = CHUNK_EXTENT_BYTES as usize;
        self.ensure_range_resident(ext as usize * per, (ext as usize + 1) * per);
    }

    /// Compare two chunk payloads — the ONLY sanctioned way to read
    /// two chunks at once. Pre-faults BOTH before taking the two
    /// guards: on a lazy heap, constructing the second guard over a
    /// non-resident extent would `borrow_mut` under the first guard's
    /// live `Ref` and panic. New two-chunk comparisons go through here, never
    /// through two bare [`Self::payload`] calls.
    pub fn compare_payloads(&self, a: ChunkOffset, b: ChunkOffset) -> std::cmp::Ordering {
        self.ensure_payload_resident(a);
        self.ensure_payload_resident(b);
        self.payload(a).cmp(&self.payload(b))
    }

    /// Fault the header and payload extents of the block at `off` in,
    /// WITHOUT taking a read guard. Callers that hold two
    /// [`ChunkSlice`] guards at once (the string comparison opcodes)
    /// MUST pre-fault every operand through this before taking the
    /// first guard: constructing a second guard whose extents are
    /// non-resident would otherwise `borrow_mut` under the first
    /// guard's live `Ref`, crashing a lazily resumed machine on
    /// `a === b` across extents. [`Self::compare_payloads`] enforces this order.
    pub fn ensure_payload_resident(&self, off: ChunkOffset) {
        if matches!(self.bytes, ChunkBytes::Plain(_)) || off.is_null() {
            return;
        }
        let h = (off.0 as usize)
            .checked_sub(CHUNK_HEADER)
            .expect("chunk offset below header (corrupt heap)");
        self.ensure_range_resident(h, h + CHUNK_HEADER);
        let len = self.len_of(off);
        let start = off.0 as usize;
        self.ensure_range_resident(start, start + len);
    }

    /// Fault every attach-time extent in (`&self`).
    pub fn ensure_all_resident(&self) {
        if let ChunkBytes::Lazy { snapshot_len, .. } = &self.bytes {
            self.ensure_range_resident(0, *snapshot_len);
        }
    }

    /// The extent-space twin of [`SlotArena::abandon_backing`]: fault
    /// every attach-time extent in and mark every extent unbacked. No-op
    /// on a detached arena.
    pub fn abandon_backing(&mut self) {
        if matches!(self.bytes, ChunkBytes::Lazy { .. }) {
            self.ensure_all_resident();
            let exts = self
                .len()
                .div_ceil(CHUNK_EXTENT_BYTES as usize)
                .max(self.unbacked.len());
            self.unbacked.clear();
            self.unbacked.resize(exts, true);
        }
    }

    /// Whether every attach-time extent is resident (trivially true
    /// when detached).
    pub fn is_fully_resident(&self) -> bool {
        match &self.bytes {
            ChunkBytes::Plain(_) => true,
            ChunkBytes::Lazy { resident, .. } => resident.iter().all(|c| c.get()),
        }
    }

    /// How many attach-time extents are resident (all of them when
    /// detached).
    pub fn resident_extent_count(&self) -> u32 {
        match &self.bytes {
            ChunkBytes::Plain(v) => v.len().div_ceil(CHUNK_EXTENT_BYTES as usize) as u32,
            ChunkBytes::Lazy { resident, .. } => resident.iter().filter(|c| c.get()).count() as u32,
        }
    }

    /// A shared view of byte range `[start, end)`, faulting it in
    /// first on a lazy arena.
    #[inline]
    fn view(&self, start: usize, end: usize) -> ChunkSlice<'_> {
        #[cfg(test)]
        {
            crate::interp::view_work::backing_read(start, end);
        }
        match &self.bytes {
            ChunkBytes::Plain(v) => ChunkSlice::Plain(&v[start..end]),
            ChunkBytes::Lazy { cell, .. } => {
                self.ensure_range_resident(start, end);
                ChunkSlice::Guard(Ref::map(cell.borrow(), |v| &v[start..end]))
            }
        }
    }

    /// The current logical byte length.
    #[inline]
    fn len(&self) -> usize {
        match &self.bytes {
            ChunkBytes::Plain(v) => v.len(),
            ChunkBytes::Lazy { cell, .. } => cell.borrow().len(),
        }
    }

    /// The byte vector, for the `&mut` mutation paths (no runtime
    /// borrow cost: `RefCell::get_mut` is compile-time exclusive).
    #[inline]
    fn bytes_mut(&mut self) -> &mut Vec<u8> {
        match &mut self.bytes {
            ChunkBytes::Plain(v) => v,
            ChunkBytes::Lazy { cell, .. } => cell.get_mut(),
        }
    }

    /// Mark every extent covering byte range `[start, end)` dirty,
    /// growing the bitmap as the byte space grows.
    #[inline]
    fn mark_dirty_range(&mut self, start: usize, end: usize) {
        if end <= start {
            return;
        }
        let per = CHUNK_EXTENT_BYTES as usize;
        let first = start / per;
        let last = (end - 1) / per;
        if last >= self.dirty.len() {
            self.dirty.resize(last + 1, false);
        }
        if last >= self.unbacked.len() {
            self.unbacked.resize(last + 1, false);
        }
        for e in first..=last {
            self.dirty[e] = true;
        }
    }

    /// Configure the chunk-address-space ceiling, capped by its u32 format.
    /// Reapply this host policy after snapshot restore. A `consensus` build
    /// refuses a ceiling above [`CONSENSUS_MAX_CHUNK_CEILING`] and keeps the
    /// current one.
    pub fn set_ceiling(&mut self, ceiling: usize) -> Result<(), CeilingRefused> {
        check_consensus_ceiling(ceiling as u64, CONSENSUS_MAX_CHUNK_CEILING as u64)?;
        self.ceiling = ceiling.min(ChunkOffset::NULL.0 as usize);
        Ok(())
    }

    pub fn ceiling(&self) -> usize {
        self.ceiling
    }

    /// Whether a new payload fits, including its length header.
    pub fn can_allocate(&self, payload_bytes: usize) -> bool {
        if !chunk_allocation_fits(0, payload_bytes, ChunkOffset::NULL.0 as usize)
            || payload_bytes
                .checked_add(CHUNK_HEADER)
                .is_none_or(|n| n > self.ceiling)
        {
            return false;
        }
        self.free_chunk_for(payload_bytes, ChunkOffset::NULL.0 as usize)
            .is_some()
            || (self.footprint_fits(CHUNK_HEADER as u64 + payload_bytes as u64)
                && chunk_allocation_fits(self.len(), payload_bytes, ChunkOffset::NULL.0 as usize))
    }

    /// Whether `extra` more bytes, on top of the byte length and the side
    /// storage already charged, stay within the ceiling. Computed in `u64`
    /// so the answer does not depend on the host's `usize`.
    #[inline]
    fn footprint_fits(&self, extra: u64) -> bool {
        (self.len() as u64)
            .checked_add(self.side_reserved)
            .and_then(|used| used.checked_add(extra))
            .is_some_and(|end| end <= self.ceiling as u64)
    }

    /// Whether the byte length and the side storage charged against the
    /// ceiling still fit under it (a host may lower the ceiling below them).
    pub fn within_ceiling(&self) -> bool {
        self.footprint_fits(0)
    }

    /// The side-storage bytes currently charged against the ceiling.
    pub fn side_reserved(&self) -> u64 {
        self.side_reserved
    }

    /// Charge `bytes` of retained side storage against the ceiling, or
    /// refuse without changing anything. Side storage reuses no free
    /// chunk, so only the appendable footprint is consulted.
    #[must_use]
    pub(crate) fn try_reserve_side(&mut self, bytes: u64) -> bool {
        if bytes == 0 {
            return true;
        }
        if !self.footprint_fits(bytes) {
            return false;
        }
        self.side_reserved += bytes;
        true
    }

    /// Charge `bytes` of side storage or halt the crank with
    /// [`HeapExhausted`], before the caller mutates anything.
    #[inline]
    pub(crate) fn reserve_side(&mut self, bytes: u64) {
        if !self.try_reserve_side(bytes) {
            heap_exhausted();
        }
    }

    /// Return `bytes` of side storage released by a shrinking table.
    #[inline]
    pub(crate) fn release_side(&mut self, bytes: u64) {
        debug_assert!(
            bytes <= self.side_reserved,
            "side storage release {bytes} exceeds the charge {}",
            self.side_reserved
        );
        self.side_reserved = self.side_reserved.saturating_sub(bytes);
    }

    /// Install a charge derived from the tables (after a restore or a
    /// collection), replacing whatever the incremental ledger held.
    pub(crate) fn set_side_reserved(&mut self, bytes: u64) {
        self.side_reserved = bytes;
    }

    fn free_chunk_for(&self, payload: usize, address_ceiling: usize) -> Option<(usize, usize)> {
        let size = payload.checked_add(CHUNK_HEADER)?;
        if self.free_chunks.borrow().is_none() {
            let mut reader = ChunkReader {
                bytes: &self.bytes,
                cached: None,
            };
            let mut free = FreeChunks::new();
            let mut header = 0;
            while header < self.len() {
                let (end, reusable) = reader.block_at(header, self.len());
                if reusable {
                    free.entry(end - header).or_default().insert(header);
                }
                header = end;
            }
            *self.free_chunks.borrow_mut() = Some(free);
        }
        let free = self.free_chunks.borrow();
        free.as_ref()
            .unwrap()
            .range(size..)
            .find_map(|(&span, addresses)| {
                // A 1–3 byte remainder cannot hold even an ordinary block header.
                if span != size && span - size < CHUNK_HEADER {
                    return None;
                }
                let &header = addresses.first()?;
                (chunk_allocation_fits(header, payload, address_ceiling)
                    && header
                        .checked_add(size)
                        .is_some_and(|end| end <= self.ceiling))
                .then_some((header, span))
            })
    }

    /// Reuse the smallest fitting encoded free block (lowest address breaks
    /// ties), or append bytes behind a length header, returning the offset of the
    /// payload (not the header). Strings are stored as UTF-16 big-endian code
    /// units (revised 2026-07-06 from CESU-8; resolved question 4), so a byte-
    /// lexicographic compare of two string payloads equals their code-unit
    /// (ECMAScript string) ordering.
    ///
    /// Exhausting u32 addressability terminates with the named fatal panic
    /// `chunk:address-space-exhausted` before any mutation. Like a corrupt
    /// chunk header, this requires discarding the interrupted interpreter or
    /// restoring a known-good checkpoint. It is not a catchable guest error
    /// or a configurable memory policy.
    pub fn alloc(&mut self, data: &[u8]) -> ChunkOffset {
        self.alloc_with_address_ceiling(data, ChunkOffset::NULL.0 as usize)
    }

    // Private seam for exercising the allocation boundary without a 4 GiB
    // arena. The public allocator always supplies the representation limit.
    fn alloc_with_address_ceiling(&mut self, data: &[u8], ceiling: usize) -> ChunkOffset {
        let (off, placement) = self.place_block(data.len(), ceiling);
        let start = off.0 as usize;
        let bytes = self.bytes_mut();
        match placement {
            BlockPlacement::Reused => bytes[start..start + data.len()].copy_from_slice(data),
            BlockPlacement::Appended => bytes.extend_from_slice(data),
        }
        off
    }

    /// Allocate the concatenation of the payloads at `a` and `b` as one new
    /// block, copying arena bytes to arena bytes with no intermediate buffer.
    /// The block lands exactly where [`Self::alloc`] of the joined bytes would
    /// put it (same free-block choice, same remainder markers), so the arena a
    /// checkpoint sees does not depend on which of the two built it. For two
    /// string payloads (UTF-16BE) the result is the string concatenation.
    pub fn alloc_concat(&mut self, a: ChunkOffset, b: ChunkOffset) -> ChunkOffset {
        self.alloc_joined(&[a, b])
    }

    /// Allocate the concatenation of the payloads at `leaves`, in order, as
    /// one new block: [`Self::alloc_concat`] for n sources. Every source is
    /// faulted resident before the copies, which run under `bytes_mut()` and
    /// fault nothing.
    pub fn alloc_joined(&mut self, leaves: &[ChunkOffset]) -> ChunkOffset {
        let mut total = 0usize;
        for &leaf in leaves {
            let len = self.len_of(leaf);
            self.ensure_payload_resident(leaf);
            total = total
                .checked_add(len)
                .expect("chunk:address-space-exhausted");
        }
        let (off, placement) = self.place_block(total, ChunkOffset::NULL.0 as usize);
        // Re-read the now resident headers instead of keeping a second
        // array of (start, length) pairs for a million one-unit leaves.
        // The destination was free or appended, disjoint from every leaf.
        let mut at = off.0 as usize;
        for &source in leaves {
            let len = self.len_of(source);
            let leaf = source.0 as usize;
            let bytes = self.bytes_mut();
            match placement {
                BlockPlacement::Reused => bytes.copy_within(leaf..leaf + len, at),
                BlockPlacement::Appended => bytes.extend_from_within(leaf..leaf + len),
            }
            at += len;
        }
        off
    }

    /// Allocate a rope node chunk (designs/ironhorse-string-ropes.md § The
    /// node). Unmetered: the guest pays for the code units at each `+`, as
    /// XS charges `fxConcatString`, and a node is a representation the meter
    /// does not see.
    pub fn alloc_rope_node(&mut self, node: RopeNode) -> ChunkOffset {
        self.rope_flats.get_or_insert_default();
        self.alloc(&node.to_bytes())
    }

    pub(crate) fn ropes_pending(&self) -> bool {
        self.rope_flats.is_some()
    }

    pub(crate) fn finish_ropes(&mut self) {
        self.rope_flats = None;
    }

    /// The arena half of Interp::str_flat. It can also be called while
    /// borrowing the array whose elements are being read.
    pub(crate) fn str_flat(&mut self, slot: &mut Slot) -> ChunkOffset {
        match slot.value {
            Payload::String(off) => off,
            Payload::Rope(node) => {
                let cached = self.rope_flats.as_ref().and_then(|map| map.get(&node.0));
                let off = match cached {
                    Some(&off) => off,
                    None => {
                        let off = self.flatten_rope(node);
                        // Allow a BTreeMap node split as for bulk item storage.
                        preflight_host_growth(512);
                        self.rope_flats.get_or_insert_default().insert(node.0, off);
                        off
                    }
                };
                slot.value = Payload::String(off);
                off
            }
            _ => unreachable!("str_flat on a non-string slot"),
        }
    }

    /// Decode the rope node whose payload begins at `off`.
    pub fn rope_node(&self, off: ChunkOffset) -> RopeNode {
        RopeNode::from_bytes(&self.payload(off))
    }

    /// The ordered leaf (string chunk) offsets under the rope node at `off`:
    /// an iterative walk with an explicit stack, right child pushed first, so
    /// a left-deep chain of any depth costs stack bytes, not frames.
    pub fn rope_leaves(&self, off: ChunkOffset) -> Vec<ChunkOffset> {
        let mut leaves = Vec::new();
        let mut stack = Vec::new();
        stack.push((off, true));
        while let Some((at, is_node)) = stack.pop() {
            if !is_node {
                if leaves.try_reserve(1).is_err() {
                    host_allocation_failed();
                }
                leaves.push(at);
                continue;
            }
            let node = self.rope_node(at);
            if stack.try_reserve(2).is_err() {
                host_allocation_failed();
            }
            stack.push((node.right, node.right_is_node));
            stack.push((node.left, node.left_is_node));
        }
        leaves
    }

    /// Flatten the rope at `off` into one new string chunk holding its
    /// leaves' code units in order. The block lands exactly where
    /// [`Self::alloc`] of the joined bytes would (§ Flattening), so a
    /// checkpoint does not depend on whether a string was built flat or as a
    /// rope flattened at the same point. The node chunks are left for GC.
    pub fn flatten_rope(&mut self, off: ChunkOffset) -> ChunkOffset {
        // Repeated self-concatenation can name exponentially many leaves
        // with a few nodes. Refuse before expanding a tree that cannot fit.
        let units = self.rope_node(off).units as usize;
        if !self.can_allocate(units.saturating_mul(2)) {
            heap_exhausted();
        }
        let leaves = self.rope_leaves(off);
        self.alloc_joined(&leaves)
    }

    /// The bookkeeping shared by every allocation: choose a block for a
    /// `payload`-byte allocation, write its length header (and, when it
    /// splits a free block, the remainder's marker), update the free index
    /// and the dirty bitmap, and return the payload offset. The caller then
    /// fills the payload: in place for [`BlockPlacement::Reused`], by
    /// appending exactly `payload` bytes for [`BlockPlacement::Appended`].
    ///
    /// Inlined into both callers: as a frame of its own it sat between
    /// `alloc` and `free_chunk_for` at the bottom of every allocation, and
    /// the 64 B it added put `flat-256.run` over its native stack ceiling.
    #[inline(always)]
    fn place_block(&mut self, payload: usize, ceiling: usize) -> (ChunkOffset, BlockPlacement) {
        let ceiling = ceiling.min(ChunkOffset::NULL.0 as usize);
        // Impossible at ANY address: refuse before consulting lazy storage.
        assert!(
            chunk_allocation_fits(0, payload, ceiling),
            "chunk:address-space-exhausted"
        );
        if let Some((header, span)) = self.free_chunk_for(payload, ceiling) {
            let size = CHUNK_HEADER + payload;
            let rest = span - size;
            let marker_width = if rest >= FREE_CHUNK_HEADER {
                FREE_CHUNK_HEADER
            } else if rest >= CHUNK_HEADER {
                CHUNK_HEADER
            } else {
                0
            };
            let changed_end = header + size + marker_width;
            // Fault every byte before mutation: splitting may write a header in
            // another extent, whose untouched bytes must survive checkpoint.
            self.ensure_range_resident(header, changed_end);
            let bytes = self.bytes_mut();
            bytes[header..header + CHUNK_HEADER].copy_from_slice(&(payload as u32).to_le_bytes());
            if rest >= FREE_CHUNK_HEADER {
                bytes[header + size..header + size + CHUNK_HEADER]
                    .copy_from_slice(&u32::MAX.to_le_bytes());
                bytes[header + size + CHUNK_HEADER..header + size + FREE_CHUNK_HEADER]
                    .copy_from_slice(&(rest as u32).to_le_bytes());
            } else if rest >= CHUNK_HEADER {
                // Tiny remnants have an ordinary dead-block header and are NOT
                // indexed, either now or after restore. A later GC may merge them.
                bytes[header + size..header + size + CHUNK_HEADER]
                    .copy_from_slice(&((rest - CHUNK_HEADER) as u32).to_le_bytes());
            }
            let free = self.free_chunks.get_mut().as_mut().unwrap();
            let addresses = free.get_mut(&span).unwrap();
            addresses.remove(&header);
            if addresses.is_empty() {
                free.remove(&span);
            }
            if rest >= FREE_CHUNK_HEADER {
                free.entry(rest).or_default().insert(header + size);
            }
            self.mark_dirty_range(header, changed_end);
            return (
                ChunkOffset((header + CHUNK_HEADER) as u32),
                BlockPlacement::Reused,
            );
        }
        let header = self.len();
        assert!(
            chunk_allocation_fits(header, payload, ceiling),
            "chunk:address-space-exhausted"
        );
        if !self.can_allocate(payload) {
            heap_exhausted();
        }
        // Fault the stored tail extent before appending beside its bytes:
        // an append can land mid-extent, so its stored prefix must be real.
        // The addressability guard above must precede even this read.
        if header > 0 {
            self.ensure_range_resident(header - 1, header);
        }
        let v = self.bytes_mut();
        // `can_allocate` admitted the bytes; a failure to grow the arena
        // now is the host allocator's.
        if v.try_reserve(CHUNK_HEADER + payload).is_err() {
            host_allocation_failed();
        }
        v.extend_from_slice(&(payload as u32).to_le_bytes());
        let off = v.len() as u32;
        debug_assert_eq!(off as usize, header + CHUNK_HEADER);
        self.mark_dirty_range(header, header + CHUNK_HEADER + payload);
        (ChunkOffset(off), BlockPlacement::Appended)
    }

    /// The stored length of the block whose payload begins at `off`.
    /// An offset below the header width can only come from a corrupt
    /// heap (record-content corruption is not validated at open —
    /// design's named limitation); it dies as a uniformly named
    /// deterministic panic in every build profile rather than a
    /// debug-only underflow.
    #[inline]
    pub fn len_of(&self, off: ChunkOffset) -> usize {
        let h = (off.0 as usize)
            .checked_sub(CHUNK_HEADER)
            .expect("chunk offset below header (corrupt heap)");
        let hdr = self.view(h, h + CHUNK_HEADER);
        let length = u32::from_le_bytes([hdr[0], hdr[1], hdr[2], hdr[3]]) as usize;
        assert_ne!(
            length, FREE_CHUNK,
            "chunk offset references a free block (corrupt heap)"
        );
        length
    }

    /// Check one restored payload's header and bounds without walking the
    /// arena's entire allocation chain. This does not prove that an arbitrary
    /// in-bounds offset is an allocation boundary; full chain validation uses
    /// `validate_references`. Backing-source failures still fault normally.
    pub(crate) fn restored_payload_len(&self, off: ChunkOffset) -> Result<usize, &'static str> {
        let start = off.0 as usize;
        let header = start
            .checked_sub(CHUNK_HEADER)
            .ok_or("chunk offset below header")?;
        if off.is_null() || start > self.byte_size() {
            return Err("chunk offset outside arena");
        }
        let bytes = self.view(header, start);
        let length = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
        if length == FREE_CHUNK {
            return Err("chunk offset references a free block");
        }
        if length > self.byte_size() - start {
            return Err("chunk payload outside arena");
        }
        Ok(length)
    }

    /// A shared view of `len` bytes of the block whose payload begins
    /// at `off`, faulting the covering extents in on a lazy arena. The
    /// guard derefs to `[u8]`; callers must not hold it across a
    /// mutation of this arena (the compiler enforces that for the
    /// plain arm, and the `RefCell` enforces it deterministically for
    /// the lazy arm).
    #[inline]
    pub fn slice(&self, off: ChunkOffset, len: usize) -> ChunkSlice<'_> {
        assert!(len <= self.len_of(off), "chunk slice exceeds allocation");
        let start = off.0 as usize;
        self.view(start, start + len)
    }

    /// A bounded subrange of one payload. Validate against the block header,
    /// then visit only the requested extents (not the intervening payload).
    /// This is the indexed-string read path on attached heaps.
    #[inline]
    pub(crate) fn payload_range(
        &self,
        off: ChunkOffset,
        range: std::ops::Range<usize>,
    ) -> Option<ChunkSlice<'_>> {
        if range.start > range.end || range.end > self.len_of(off) {
            return None;
        }
        let start = (off.0 as usize).checked_add(range.start)?;
        let end = (off.0 as usize).checked_add(range.end)?;
        Some(self.view(start, end))
    }

    /// The whole payload of the block at `off`, using its stored length.
    #[inline]
    pub fn payload(&self, off: ChunkOffset) -> ChunkSlice<'_> {
        let len = self.len_of(off);
        let start = off.0 as usize;
        self.view(start, start + len)
    }

    /// A mutable view of `len` bytes of the block whose payload begins at
    /// `off` — for in-place mutation of an ArrayBuffer backing store
    /// (TypedArray/DataView element writes), which XS does by writing
    /// directly through `arrayBuffer.address`. Faults the covering
    /// extents first: a partial overwrite of a non-resident extent must
    /// not leave placeholder bytes beside fresh ones.
    #[inline]
    pub fn slice_mut(&mut self, off: ChunkOffset, len: usize) -> &mut [u8] {
        self.payload_range_mut(off, 0..len)
    }

    /// A mutable subrange of one payload. Preserve the untouched bytes of
    /// each covering extent by faulting it in before permitting mutation.
    // req: IH-NATIVE-CHECKPOINT-1
    // req: IH-RECOVERY-HEAP-1
    #[inline]
    pub(crate) fn payload_range_mut(
        &mut self,
        off: ChunkOffset,
        range: std::ops::Range<usize>,
    ) -> &mut [u8] {
        assert!(
            range.start <= range.end && range.end <= self.len_of(off),
            "mutable chunk slice exceeds allocation"
        );
        let start = off.0 as usize + range.start;
        let end = off.0 as usize + range.end;
        self.ensure_range_resident(start, end);
        self.mark_dirty_range(start, end);
        &mut self.bytes_mut()[start..end]
    }

    /// Copy within one payload in ascending byte order, so an overlapping
    /// copy may read bytes the copy has already written.
    pub(crate) fn copy_payload_forward(
        &mut self,
        off: ChunkOffset,
        source: std::ops::Range<usize>,
        target: usize,
    ) {
        let count = source
            .end
            .checked_sub(source.start)
            .expect("reversed chunk range");
        let target_end = target.checked_add(count).expect("chunk range overflow");
        assert!(
            source.end.max(target_end) <= self.len_of(off),
            "chunk copy exceeds allocation"
        );
        let start = off.0 as usize;
        let from = start + source.start;
        let to = start + target;
        self.ensure_range_resident(from, from + count);
        self.ensure_range_resident(to, to + count);
        self.mark_dirty_range(to, to + count);
        let bytes = self.bytes_mut();
        for index in 0..count {
            bytes[to + index] = bytes[from + index];
        }
    }

    /// Check that non-null references name allocated payload boundaries with
    /// complete blocks. Walk only through the last referenced block; lazy
    /// headers are read without changing residency, backing, or dirty state.
    /// Malformed bytes return an error; backing-source failures still propagate.
    pub fn validate_references(&self, live: &[ChunkOffset]) -> Result<(), &'static str> {
        let mut reader = ChunkReader {
            bytes: &self.bytes,
            cached: None,
        };
        reader.checked_visit_blocks(self.len(), live, false, |_, _, _| {})
    }

    /// Reclaim chunks without relocating across extent boundaries. Complete
    /// blocks within one extent are packed when at least one quarter of their
    /// chain-aligned region is dead; live crossing blocks remain fixed anchors.
    /// Dead crossing blocks become reusable markers. Trailing garbage is always
    /// truncated. Interior holes are reusable even though `byte_size` includes
    /// them; below-threshold ordinary dead blocks wait for a later collection.
    ///
    /// Returns entries only for moved payload offsets. Root and block-chain
    /// validation matches [`Self::compact`]. All reads finish before mutation;
    /// clean unaffected extents retain their backing and residency. This does
    /// not schedule GC: the caller must already have chosen to collect.
    pub fn compact_local(
        &mut self,
        live: &[ChunkOffset],
    ) -> std::collections::HashMap<ChunkOffset, ChunkOffset> {
        let total = self.len();
        let per = CHUNK_EXTENT_BYTES as usize;
        let mut reader = ChunkReader {
            bytes: &self.bytes,
            cached: None,
        };
        let mut edits = Vec::new();
        let mut remap = std::collections::HashMap::new();
        let mut region = ChunkRegion::default();
        let mut new_len = 0;
        reader.visit_blocks(total, live, |header, end, marked| {
            let contained = header / per == (end - 1) / per;
            if !contained || (region.end > region.start && header / per != region.start / per) {
                region.finish(&mut edits, &mut remap, &mut new_len);
            }
            if contained {
                if region.start == region.end {
                    region.start = header;
                }
                region.end = end;
                if marked {
                    region.live.push((header, end - header));
                    region.live_bytes += end - header;
                }
            } else {
                if marked {
                    new_len = end;
                } else {
                    edits.push(ChunkEdit::Free {
                        header,
                        span: end - header,
                    });
                }
                region.start = end;
                region.end = end;
            }
        });
        region.finish(&mut edits, &mut remap, &mut new_len);

        let mut prepared = std::collections::BTreeMap::new();
        let mut scratch = vec![0; per];
        for edit in edits {
            match edit {
                ChunkEdit::Copy {
                    destination,
                    source,
                    size,
                } => {
                    reader.copy_into(source, &mut scratch[..size]);
                    reader.prepare_write(&mut prepared, total, destination, &scratch[..size]);
                }
                ChunkEdit::Free { header, span } if header < new_len => {
                    // Every discarded block has at least a four-byte header.
                    // Tiny holes stay ordinary unreferenced blocks, matching
                    // the allocator's split encoding and rebuilt index.
                    let mut marker = [0; FREE_CHUNK_HEADER];
                    let width = if span >= FREE_CHUNK_HEADER {
                        marker[..CHUNK_HEADER].copy_from_slice(&u32::MAX.to_le_bytes());
                        marker[CHUNK_HEADER..].copy_from_slice(
                            &u32::try_from(span)
                                .expect("free chunk span exceeds address space (corrupt heap)")
                                .to_le_bytes(),
                        );
                        FREE_CHUNK_HEADER
                    } else {
                        marker[..CHUNK_HEADER]
                            .copy_from_slice(&((span - CHUNK_HEADER) as u32).to_le_bytes());
                        CHUNK_HEADER
                    };
                    reader.prepare_write(&mut prepared, total, header, &marker[..width]);
                }
                ChunkEdit::Free { .. } => {} // Truncated trailing garbage.
            }
        }
        let shortened_tail = (new_len < total && new_len % per != 0).then_some(new_len / per);
        if let Some(ext) = shortened_tail {
            // Even unchanged prefix bytes need a shorter committed row.
            // Read before truncation so a failed fault cannot lose the tail.
            prepared.entry(ext).or_insert_with(|| {
                let start = ext * per;
                let mut bytes = vec![0; total.min(start + per) - start];
                reader.copy_into(start, &mut bytes);
                bytes
            });
        }
        prepared.retain(|&ext, bytes| {
            let start = ext * per;
            bytes.truncate(new_len.min(start + per) - start);
            reader.copy_into(start, &mut scratch[..bytes.len()]);
            Some(ext) == shortened_tail || bytes.as_slice() != &scratch[..bytes.len()]
        });
        drop(reader);
        if prepared.is_empty() && new_len == total {
            return remap;
        }

        // No fallible source access remains. Preserve untouched bytes, dirty
        // bits and unbacked ownership; changed extents become resident before
        // the next read can consult the older source snapshot.
        for (&ext, bytes) in &prepared {
            let start = ext * per;
            self.bytes_mut()[start..start + bytes.len()].copy_from_slice(bytes);
        }
        self.bytes_mut().truncate(new_len);
        let exts = new_len.div_ceil(per);
        self.dirty.truncate(exts);
        self.unbacked.truncate(exts);
        if let ChunkBytes::Lazy { resident, .. } = &mut self.bytes {
            resident.truncate(exts);
            for &ext in prepared.keys() {
                if let Some(bit) = resident.get(ext) {
                    bit.set(true);
                }
            }
        }
        for &ext in prepared.keys() {
            self.dirty[ext] = true;
        }
        *self.free_chunks.get_mut() = None;
        remap
    }

    /// Slide-compact: keep only the blocks whose payload offsets are in
    /// `live`, packing them to the front of the arena in ascending
    /// offset order, and return the old→new payload-offset remap for blocks
    /// that moved. An absent entry means the offset is unchanged. The
    /// caller applies these entries to every live `ChunkOffset` (design § Value and
    /// heap model: "offsets are rewritten exactly where XS rewrites
    /// pointers"). Duplicate and null offsets in `live` are ignored.
    /// Every other offset must name an actual payload boundary; invalid
    /// offsets or malformed block chains panic before any bytes are moved.
    pub fn compact(
        &mut self,
        live: &[ChunkOffset],
    ) -> std::collections::HashMap<ChunkOffset, ChunkOffset> {
        let mut reader = ChunkReader {
            bytes: &self.bytes,
            cached: None,
        };
        let total = self.len();
        let mut runs = Vec::new();
        let mut new_len = 0usize;
        let mut remap = std::collections::HashMap::new();
        reader.visit_blocks(total, live, |header, end, marked| {
            if marked {
                let old = ChunkOffset((header + CHUNK_HEADER) as u32);
                let new = ChunkOffset(
                    u32::try_from(new_len + CHUNK_HEADER)
                        .expect("compacted chunk offset exceeds address space"),
                );
                if old != new {
                    remap.insert(old, new);
                }
                runs.push((new_len, header, end - header));
                new_len += end - header;
            }
        });

        // Nothing moved or shrank: keep bytes, backing, dirt and residency
        // exactly as they were. Only headers were read during validation.
        if new_len == total {
            return remap;
        }
        let per = CHUNK_EXTENT_BYTES as usize;
        let exts = new_len.div_ceil(per);
        let mut fresh = vec![0; new_len];
        let mut dirty = Vec::with_capacity(exts);
        let mut unbacked = Vec::with_capacity(exts);
        let mut residency = Vec::with_capacity(exts);
        let mut run_index = 0;
        let mut next = vec![0; per];
        let mut previous = vec![0; per];
        for ext in 0..exts {
            let start = ext * per;
            let end = new_len.min(start + per);
            let count = end - start;
            let mut position = start;
            while position < end {
                let (destination, source, size) = runs[run_index];
                let within = position - destination;
                let take = (size - within).min(end - position);
                reader.copy_into(
                    source + within,
                    &mut next[position - start..position - start + take],
                );
                position += take;
                if within + take == size {
                    run_index += 1;
                }
            }
            reader.copy_into(start, &mut previous[..count]);
            let changed = next[..count] != previous[..count];
            let was_dirty = self.dirty.get(ext).copied().unwrap_or(true);
            let was_unbacked = self.unbacked.get(ext).copied().unwrap_or(true);
            let tail_shrunk = ext == exts - 1 && total.min(start + per) > new_len;
            let is_dirty = changed || was_dirty || tail_shrunk;
            let was_resident = match &self.bytes {
                ChunkBytes::Plain(_) => true,
                ChunkBytes::Lazy { resident, .. } => resident.get(ext).is_none_or(|bit| bit.get()),
            };
            let keep = was_resident || is_dirty || was_unbacked;
            if keep {
                fresh[start..end].copy_from_slice(&next[..count]);
            }
            dirty.push(is_dirty);
            unbacked.push(was_unbacked);
            residency.push(Cell::new(keep));
        }
        // All source reads and validation finish before replacing storage.
        // A source failure cannot empty or partially relocate the arena.
        drop(reader);
        self.bytes = match std::mem::take(&mut self.bytes) {
            ChunkBytes::Plain(_) => ChunkBytes::Plain(fresh),
            ChunkBytes::Lazy {
                source,
                snapshot_len,
                ..
            } => ChunkBytes::Lazy {
                cell: RefCell::new(fresh),
                resident: residency,
                source,
                snapshot_len,
            },
        };
        self.unbacked = unbacked;
        self.dirty = dirty;
        *self.free_chunks.get_mut() = Some(FreeChunks::new());
        remap
    }

    #[inline]
    pub fn byte_size(&self) -> usize {
        self.len()
    }

    // --- snapshot support (see `ironhorse-snapshot`) ---

    /// The whole backing byte vector, header discipline included — the
    /// `BLOC` atom payload. Because `ChunkOffset`s are byte offsets into
    /// exactly these bytes, serializing them verbatim keeps every offset
    /// valid across a round-trip with no relocation (design § Snapshots:
    /// the writer is a serializer, not a relocator). On a lazy arena
    /// this faults everything in first (a whole-heap serialization
    /// needs the whole byte space); the incremental checkpoint uses
    /// [`ChunkArena::extent_bytes`] instead.
    pub fn raw_vec(&self) -> Vec<u8> {
        self.ensure_all_resident();
        match &self.bytes {
            ChunkBytes::Plain(v) => v.clone(),
            ChunkBytes::Lazy { cell, .. } => cell.borrow().clone(),
        }
    }

    /// The whole backing byte vector as a shared view, header discipline
    /// included: [`ChunkArena::raw_vec`] without the copy, for the streaming
    /// `BLOC` writer. Faults everything in first on a lazy arena. The guard
    /// borrows the arena, so nothing can mutate the bytes while it lives.
    pub fn raw_bytes(&self) -> ChunkSlice<'_> {
        self.ensure_all_resident();
        self.view(0, self.len())
    }

    /// The bytes of one extent under the current logical length (the
    /// incremental checkpoint's unit). Dirty extents are resident by
    /// construction; this still faults defensively for arbitrary
    /// callers.
    pub fn extent_bytes(&self, ext: u32) -> Vec<u8> {
        let per = CHUNK_EXTENT_BYTES as usize;
        let start = ext as usize * per;
        let end = (start + per).min(self.len());
        self.view(start, end).to_vec()
    }

    /// Rebuild a chunk arena from a serialized `BLOC` image. The dirty
    /// bitmap starts clean, as on [`SlotArena::from_image`].
    pub fn from_image(bytes: Vec<u8>) -> ChunkArena {
        let exts = bytes.len().div_ceil(CHUNK_EXTENT_BYTES as usize);
        ChunkArena {
            ceiling: DEFAULT_CHUNK_CEILING,
            commit_identity: None,
            bytes: ChunkBytes::Plain(bytes),
            dirty: vec![false; exts],
            unbacked: vec![false; exts],
            free_chunks: RefCell::new(None),
            rope_flats: None,
            side_reserved: 0,
        }
    }

    // --- incremental-checkpoint dirty tracking (store seam design) ---

    /// The extents whose bytes changed since the last
    /// [`ChunkArena::clear_dirty`], ascending. Peek-only, like
    /// [`SlotArena::dirty_pages`].
    pub fn dirty_extents(&self) -> Vec<u32> {
        self.dirty
            .iter()
            .enumerate()
            .filter_map(|(e, &d)| if d { Some(e as u32) } else { None })
            .collect()
    }

    /// Reset the dirty bitmap after a commit that did NOT write into
    /// this arena's lazy backing — see [`SlotArena::clear_dirty`].
    pub fn clear_dirty(&mut self) {
        self.clear_dirty_after_commit(false);
    }

    /// Reset the dirty bitmap after a successful checkpoint commit,
    /// recording whether its bytes landed in THIS arena's lazy backing.
    /// The slot-side [`SlotArena::clear_dirty_after_commit`] carries the
    /// reasoning; this is the same property one extent at a time.
    pub fn clear_dirty_after_commit(&mut self, landed_in_backing: bool) {
        if self.unbacked.len() < self.dirty.len() {
            self.unbacked.resize(self.dirty.len(), false);
        }
        for (ext, d) in self.dirty.iter_mut().enumerate() {
            if *d {
                self.unbacked[ext] = !landed_in_backing;
                *d = false;
            }
        }
    }
}

/// ToInt32 (ECMAScript 7.1.5 / XS `fxNumberToInteger`): fold a number
/// into the signed 32-bit range used by the bitwise opcodes.
#[inline]
pub fn to_int32(n: f64) -> i32 {
    if !n.is_finite() {
        return 0;
    }
    // Truncate toward zero, then reduce modulo 2^32 into i32 range.
    let m = n.trunc();
    let m = m.rem_euclid(4294967296.0); // 2^32
    let u = m as u32; // exact: m in [0, 2^32)
    u as i32
}

/// The ECMAScript Number::toString(10) rendering (spec 6.1.6.1.20,
/// `Number::toString`) — XS's `fxNumberToString` / dtoa. Reproduces the
/// standard's exact fixed-vs-exponential threshold from the shortest
/// round-tripping decimal: exponential when the point position `n ≤ -6` or
/// `n > 21`, fixed otherwise, with the JS spellings for the non-finite and
/// signed-zero corners. Rust's default `{}` diverges from this in the
/// extremes (it never switches to `e` notation for small/large magnitudes,
/// so `(1e-7)` prints as `0.0000001` instead of `1e-7`), which is why the
/// shortest digits are re-formatted here.
pub fn number_to_ecma_string(n: f64) -> String {
    if n.is_nan() {
        return "NaN".to_string();
    }
    if n.is_infinite() {
        return if n < 0.0 { "-Infinity" } else { "Infinity" }.to_string();
    }
    if n == 0.0 {
        // Covers +0 and -0; JS String(-0) === "0".
        return "0".to_string();
    }
    let sign = if n < 0.0 { "-" } else { "" };
    let abs = n.abs();
    // Rust's `{:e}` gives the shortest round-tripping mantissa (one digit
    // before the point, trailing zeros stripped) and its base-10 exponent —
    // the `(s, k, e)` the spec's algorithm needs.
    let exp = format!("{:e}", abs);
    let (mantissa, exp10) = match exp.split_once('e') {
        Some((m, e)) => (m, e.parse::<i32>().unwrap_or(0)),
        None => return format!("{}{}", sign, abs), // unreachable for finite non-zero
    };
    // `s` = the significant digits (k of them); `point` = the spec's `n`,
    // the position of the decimal point relative to the first digit (so the
    // value is `0.s × 10^point`).
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    let s = digits.trim_end_matches('0');
    let s = if s.is_empty() { "0" } else { s };
    let k = s.len() as i32;
    let point = exp10 + 1;
    let body = if k <= point && point <= 21 {
        // Digits followed by `point - k` trailing zeros (an integer).
        let mut out = String::from(s);
        out.push_str(&"0".repeat((point - k) as usize));
        out
    } else if 0 < point && point <= 21 {
        // `point` digits, a decimal point, then the remaining `k - point`.
        format!("{}.{}", &s[..point as usize], &s[point as usize..])
    } else if -6 < point && point <= 0 {
        // "0." then `-point` leading zeros then the digits.
        format!("0.{}{}", "0".repeat((-point) as usize), s)
    } else {
        // Exponential: one leading digit, the rest after a point, then
        // `e`, the sign of `point - 1`, and its magnitude.
        let e = point - 1;
        let esign = if e >= 0 { "+" } else { "-" };
        let head = if k == 1 {
            s.to_string()
        } else {
            format!("{}.{}", &s[..1], &s[1..])
        };
        format!("{}e{}{}", head, esign, e.abs())
    };
    format!("{}{}", sign, body)
}

#[cfg(test)]
mod dirty_tests {
    //! The dirty-tracking contract the incremental snapshot checkpoint
    //! relies on (store seam design): record/byte mutations mark their
    //! page/extent; free-list and mark-bit churn does not (those travel
    //! in the checkpoint's small state or are transient); restores
    //! start clean; a chunk compaction dirties exactly the new,
    //! possibly smaller, extent range.

    use super::*;

    /// A fault checks a row's references against the LIVE free map. While
    /// the target is free, a live record referencing it is refused; once a
    /// crank reuses the slot, the stored reference names a live record
    /// again and passes. The store-seam design's trust model gives that
    /// second case up: an honest store never holds a reference to a free
    /// slot, and the explicit validator checks the stored bytes.
    #[test]
    fn lazy_fault_checks_references_against_the_live_free_map() {
        struct CrossPage;
        impl PageSource for CrossPage {
            fn slot_page(&self, page: u32) -> Vec<Slot> {
                if page == 0 {
                    let mut slots = vec![Slot::undefined(); SLOTS_PER_PAGE as usize];
                    slots[1] = Slot::of(
                        Kind::Reference,
                        Payload::Reference(SlotIndex(SLOTS_PER_PAGE)),
                    );
                    slots
                } else {
                    vec![Slot::of(
                        Kind::Reference,
                        Payload::Reference(SlotIndex(900_000)),
                    )]
                }
            }
            fn chunk_extent(&self, _: u32) -> Vec<u8> {
                unreachable!()
            }
        }
        let arena = || {
            SlotArena::lazy_from_parts(
                SLOTS_PER_PAGE + 1,
                vec![SLOTS_PER_PAGE],
                SLOTS_PER_PAGE,
                Rc::new(CrossPage),
                64,
            )
        };
        let free = arena();
        let panic =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| free.get(SlotIndex(1))))
                .expect_err("a live-to-free edge dies at its fault");
        let message = panic.downcast_ref::<String>().expect("named fault");
        assert!(message.contains("references a free slot"), "{message}");
        let mut reused = arena();
        assert_eq!(reused.alloc(Slot::undefined()), SlotIndex(SLOTS_PER_PAGE));
        assert_eq!(
            reused.get(SlotIndex(1)).value,
            Payload::Reference(SlotIndex(SLOTS_PER_PAGE))
        );
    }

    #[test]
    fn lazy_fault_rejects_live_edges_into_free_records() {
        struct PoisonedPage(Slot);
        impl PageSource for PoisonedPage {
            fn slot_page(&self, _: u32) -> Vec<Slot> {
                vec![
                    Slot::undefined(),
                    self.0,
                    Slot::of(Kind::Reference, Payload::Reference(SlotIndex(900_000))),
                ]
            }
            fn chunk_extent(&self, _: u32) -> Vec<u8> {
                unreachable!()
            }
        }
        let reference = Slot::of(Kind::Reference, Payload::Reference(SlotIndex(2)));
        let mut next = Slot::undefined();
        next.next = SlotIndex(2);
        for edge in [reference, next] {
            let arena = SlotArena::lazy_from_parts(3, vec![2], 2, Rc::new(PoisonedPage(edge)), 64);
            let panic =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| arena.get(SlotIndex(1))))
                    .expect_err("the first fault must reject a live-to-free edge");
            let message = panic.downcast_ref::<String>().expect("named fault");
            assert!(message.contains("references a free slot"), "{message}");
        }
    }

    #[test]
    fn chunk_addressability_boundaries_do_not_need_gigabyte_allocations() {
        let max = u32::MAX as usize;
        assert!(chunk_allocation_fits(0, 0, max));
        assert!(chunk_allocation_fits(max - CHUNK_HEADER - 1, 0, max));
        assert!(!chunk_allocation_fits(max - CHUNK_HEADER, 0, max));
        assert!(chunk_allocation_fits(0, max - CHUNK_HEADER - 1, max));
        assert!(!chunk_allocation_fits(0, max - CHUNK_HEADER, max));
        assert!(!chunk_allocation_fits(0, max, max));
        assert!(!chunk_allocation_fits(usize::MAX, 0, max));
        assert!(!chunk_allocation_fits(0, usize::MAX, max));
        assert!(!chunk_allocation_fits(max, max, max));
    }

    #[test]
    fn chunk_addressability_refusal_leaves_arena_untouched() {
        let mut arena = ChunkArena::new();
        let first = arena.alloc(b"abc");
        arena.clear_dirty();
        // The empty block at offset 11 still fits; offset 12 is reserved by
        // the simulated representation and must fail before writing a header.
        let empty = arena.alloc_with_address_ceiling(b"", 12);
        assert_eq!(empty.0, 11);
        arena.clear_dirty();
        let before = arena.bytes_mut().clone();
        let unbacked = arena.unbacked.clone();
        let refusal = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            arena.alloc_with_address_ceiling(b"x", 12)
        }))
        .unwrap_err();
        assert_eq!(
            refusal.downcast_ref::<&str>(),
            Some(&"chunk:address-space-exhausted")
        );
        assert_eq!(arena.bytes_mut(), &before);
        assert!(arena.dirty_extents().is_empty());
        assert_eq!(arena.unbacked, unbacked);
        assert_eq!(&*arena.payload(first), b"abc");
        assert!(arena.payload(empty).is_empty());
    }

    #[test]
    fn chunk_addressability_failure_precedes_lazy_tail_fault() {
        struct MustNotRead;
        impl PageSource for MustNotRead {
            fn slot_page(&self, _: u32) -> Vec<Slot> {
                panic!("unexpected slot fault")
            }
            fn chunk_extent(&self, _: u32) -> Vec<u8> {
                panic!("unexpected chunk fault")
            }
        }
        let mut arena = ChunkArena::lazy_from_parts(7, Rc::new(MustNotRead));
        let failure = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            arena.alloc_with_address_ceiling(b"", 4)
        }))
        .unwrap_err();
        assert_eq!(
            failure.downcast_ref::<&str>(),
            Some(&"chunk:address-space-exhausted")
        );
        assert_eq!(arena.len(), 7);
        assert_eq!(arena.resident_extent_count(), 0);
        assert!(arena.dirty_extents().is_empty());
        assert!(arena.unbacked.iter().all(|flag| !flag));
    }

    /// The free-list low-water mark: pops lower it, pushes (a free, a
    /// sweep) leave it, and an acknowledgement restarts it at the list's
    /// length. The acknowledgement is honored only by the arena that issued
    /// it and only until the next one.
    #[test]
    fn free_list_low_water_mark_tracks_the_unchanged_prefix() {
        let mut a = SlotArena::new();
        let slots: Vec<SlotIndex> = (0..6).map(|i| a.alloc(Slot::integer(i))).collect();
        for &slot in &slots[..4] {
            a.free(slot);
        }
        let ack = a.acknowledge_free_list();
        assert_eq!(a.free_list_unchanged_prefix(&ack), Some(4));

        // Pushes leave the prefix alone.
        a.free(slots[4]);
        assert_eq!(a.free_list_unchanged_prefix(&ack), Some(4));
        // Pops lower it, even when a push restores the length.
        a.alloc(Slot::integer(7));
        a.alloc(Slot::integer(8));
        assert_eq!(a.free_list_unchanged_prefix(&ack), Some(3));
        a.free(slots[5]);
        assert_eq!(a.free_list_unchanged_prefix(&ack), Some(3));
        assert_eq!(a.free_list().len(), 4);
        // A sweep's pushes leave it too.
        a.clear_marks();
        assert!(a.sweep() > 0);
        assert_eq!(a.free_list_unchanged_prefix(&ack), Some(3));

        // A second acknowledgement restarts the mark and retires the first.
        let next = a.acknowledge_free_list();
        assert_eq!(a.free_list_unchanged_prefix(&ack), None);
        assert_eq!(
            a.free_list_unchanged_prefix(&next),
            Some(a.free_list().len())
        );

        // Another arena, even one with the same list, honors neither.
        let twin = SlotArena::from_image(a.records(), a.free_list().to_vec(), a.live_count());
        assert_eq!(twin.free_list_unchanged_prefix(&next), None);
        assert_eq!(twin.free_list_unchanged_prefix(&ack), None);
    }

    /// An arena adopted as restored keeps the mark it was built with, so
    /// what restore itself pops still counts as changed even when a push
    /// restores the length; an acknowledgement would restart the mark.
    #[test]
    fn a_free_list_baseline_keeps_the_build_time_mark() {
        let mut a = SlotArena::new();
        let slots: Vec<SlotIndex> = (0..5).map(|i| a.alloc(Slot::integer(i))).collect();
        for &slot in &slots[..3] {
            a.free(slot);
        }
        let mut restored =
            SlotArena::from_image(a.records(), a.free_list().to_vec(), a.live_count());
        restored.alloc(Slot::integer(9));
        restored.free(slots[3]);
        assert_eq!(restored.free_list().len(), 3);
        let baseline = restored.free_list_baseline();
        assert_eq!(restored.free_list_unchanged_prefix(&baseline), Some(2));
        let ack = restored.acknowledge_free_list();
        assert_eq!(restored.free_list_unchanged_prefix(&ack), Some(3));
        assert_eq!(restored.free_list_unchanged_prefix(&baseline), None);
    }

    #[test]
    fn slot_alloc_and_get_mut_mark_their_pages() {
        let mut a = SlotArena::new();
        let first = a.alloc(Slot::integer(1));
        assert_eq!(a.dirty_pages(), vec![0]);
        a.clear_dirty();
        assert!(a.dirty_pages().is_empty());

        // Fill past one page so the next alloc lands on page 1.
        for _ in 1..SLOTS_PER_PAGE {
            a.alloc(Slot::integer(0));
        }
        a.clear_dirty();
        a.alloc(Slot::integer(2));
        assert_eq!(a.dirty_pages(), vec![1]);

        a.clear_dirty();
        a.get_mut(first).value = Payload::Integer(9);
        assert_eq!(a.dirty_pages(), vec![0]);
    }

    #[test]
    fn slot_free_sweep_and_marks_do_not_dirty() {
        let mut a = SlotArena::new();
        let root = a.alloc(Slot::integer(1));
        let dead = a.alloc(Slot::integer(2));
        a.clear_dirty();

        // free: the record bytes are untouched; the free list travels
        // in small state.
        a.free(dead);
        assert!(a.dirty_pages().is_empty(), "free must not dirty");

        // mark bits are transient collector state.
        a.clear_marks();
        a.mark(root);
        assert!(a.dirty_pages().is_empty(), "marking must not dirty");
        a.sweep();
        assert!(a.dirty_pages().is_empty(), "sweep must not dirty");
    }

    #[test]
    fn slot_alloc_reusing_the_free_list_dirties_the_reused_page() {
        let mut a = SlotArena::new();
        let x = a.alloc(Slot::integer(1));
        a.free(x);
        a.clear_dirty();
        let y = a.alloc(Slot::integer(2));
        assert_eq!(y, x, "free-list reuse");
        assert_eq!(a.dirty_pages(), vec![0]);
    }

    #[test]
    fn slot_from_image_starts_clean() {
        let a = SlotArena::from_image(vec![Slot::integer(7); 300], vec![], 300);
        assert!(a.dirty_pages().is_empty());
    }

    #[test]
    fn chunk_alloc_marks_covered_extents() {
        let mut c = ChunkArena::new();
        c.alloc(b"hi");
        assert_eq!(c.dirty_extents(), vec![0]);
        c.clear_dirty();

        // An allocation spanning the extent boundary marks both sides.
        let big = vec![7u8; CHUNK_EXTENT_BYTES as usize];
        c.alloc(&big);
        assert_eq!(c.dirty_extents(), vec![0, 1]);
    }

    #[test]
    fn chunk_slice_mut_marks_only_the_touched_extents() {
        let mut c = ChunkArena::new();
        let pad = vec![0u8; CHUNK_EXTENT_BYTES as usize];
        c.alloc(&pad); // spans extents 0..=1
        let off = c.alloc(b"abcd"); // extent 1
        c.clear_dirty();
        c.slice_mut(off, 4)[0] = b'z';
        assert_eq!(c.dirty_extents(), vec![1]);
    }

    #[test]
    fn chunk_compact_dirties_exactly_the_new_extent_range() {
        let mut c = ChunkArena::new();
        let _dead = c.alloc(&vec![1u8; CHUNK_EXTENT_BYTES as usize]);
        let keep = c.alloc(b"keep me");
        c.clear_dirty();

        let remap = c.compact(&[keep]);
        let new_off = remap[&keep];
        assert_eq!(&*c.payload(new_off), b"keep me");
        // The compacted space fits in one extent, all of it dirty; the
        // stale second extent is gone from the bitmap entirely.
        assert_eq!(c.dirty_extents(), vec![0]);
    }

    #[test]
    fn chunk_from_image_starts_clean() {
        let c = ChunkArena::from_image(vec![9u8; (CHUNK_EXTENT_BYTES + 1) as usize]);
        assert!(c.dirty_extents().is_empty());
    }

    #[test]
    fn backing_authority_is_bound_to_both_original_arenas() {
        struct Unread;
        impl PageSource for Unread {
            fn slot_page(&self, _: u32) -> Vec<Slot> {
                panic!("no page read")
            }
            fn chunk_extent(&self, _: u32) -> Vec<u8> {
                panic!("no extent read")
            }
        }
        let source: Rc<dyn PageSource> = Rc::new(Unread);
        let (slots, chunks, authority) =
            BackingCommitAuthority::lazy_arenas(0, vec![], 0, 0, source.clone()).unwrap();
        let (other_slots, other_chunks, other) =
            BackingCommitAuthority::lazy_arenas(0, vec![], 0, 0, source).unwrap();
        assert!(authority.authorizes(&slots, &chunks));
        assert!(!authority.authorizes(&slots, &other_chunks));
        assert!(!authority.authorizes(&other_slots, &chunks));
        assert!(!other.authorizes(&slots, &chunks));
        assert!(!authority.authorizes(&SlotArena::new(), &ChunkArena::new()));
    }
}

#[cfg(test)]
mod slot_hash_tests {
    use super::*;
    use std::hash::BuildHasher;

    /// A table takes its bucket from the low bits of the hash. Slot indices
    /// a program allocates at a power-of-two stride share their low bits, so
    /// a hash that kept them would put them all in one bucket and make every
    /// probe linear. 4096 random hashes fill about 2590 of 4096 buckets.
    #[test]
    fn strided_slot_indices_spread_over_buckets() {
        let state = SlotHashState::default();
        for shift in [0u32, 8, 12, 16, 20] {
            let mut buckets = std::collections::HashSet::new();
            for i in 0..4096u32 {
                let key = SlotIndex(i.wrapping_shl(shift));
                buckets.insert(state.hash_one(key) & 4095);
            }
            assert!(
                buckets.len() > 2048,
                "stride 1 << {shift}: {} of 4096 buckets",
                buckets.len()
            );
        }
    }

    /// Every table in a process shares one key, so two maps agree on a key's
    /// hash, and the mix is a bijection, so distinct keys hash apart.
    #[test]
    fn slot_hash_is_per_process_and_injective() {
        let (a, b) = (SlotHashState::default(), SlotHashState::default());
        let mut seen = std::collections::HashSet::new();
        for i in 0..10_000u32 {
            assert_eq!(a.hash_one(SlotIndex(i)), b.hash_one(SlotIndex(i)));
            assert!(seen.insert(a.hash_one(SlotIndex(i))));
        }
    }
}
