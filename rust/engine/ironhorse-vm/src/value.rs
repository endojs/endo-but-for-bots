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

/// Upper bound on a restore-time batch of independent slot record faults.
pub const RESTORE_SLOT_BATCH: usize = 64;

/// Ordered free slot IDs per packed snapshot segment.
pub const FREE_SLOTS_PER_SEGMENT: usize = 4096;

/// Chunk-arena bytes per dirty-tracking extent (same ownership and
/// versioning discipline as [`SLOTS_PER_PAGE`]).
pub const CHUNK_EXTENT_BYTES: u32 = 64 * 1024;

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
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

    /// Opt in to independent record faults. Queried once at attachment.
    fn supports_slot_records(&self) -> bool {
        false
    }

    /// Read one committed slot without inspecting its neighbors.
    /// A missing or invalid row must fail through the source's fault path.
    fn slot_record(&self, index: u32) -> Slot {
        panic!("page source does not support slot record {index}")
    }

    /// Read a strictly ascending batch of at most [`RESTORE_SLOT_BATCH`]
    /// requested records in order. Default to independent point reads.
    fn slot_records(&self, indices: &[u32]) -> Vec<Slot> {
        indices
            .iter()
            .map(|&index| self.slot_record(index))
            .collect()
    }

    /// Report a malformed live edge before the record becomes resident.
    /// Snapshot adapters can translate the fault into a typed store error.
    fn invalid_slot_record(&self, index: u32, reason: &'static str) -> ! {
        panic!("lazy heap fault: slot record {index} {reason}")
    }

    /// Read a segment from the generation that owns the committed free
    /// inventory. The source must establish that its packed order and
    /// membership projection describe the same inventory.
    fn free_slot_segment(&self, segment: u32, _entries: usize) -> Vec<u32> {
        panic!("page source does not support free slot segment {segment}")
    }

    /// Query that same generation's free membership, independently of order.
    fn is_committed_slot_free(&self, index: u32) -> bool {
        panic!("page source does not support free slot membership for {index}")
    }

    /// Report malformed allocator data on the source's ordinary fault path.
    fn invalid_free_slot_segment(&self, segment: u32, reason: &'static str) -> ! {
        panic!("lazy heap fault: free slot segment {segment} {reason}")
    }

    /// Whether this pinned backing certifies a complete, empty chunk free list.
    /// An unknown or unindexed layout retains ordinary header discovery.
    fn has_no_reusable_chunks(&self) -> bool {
        false
    }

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
        let slots = SlotArena::try_lazy_from_parts(
            slot_count,
            free,
            live,
            source.clone(),
            chunk_len as u64,
        )?;
        Ok(Self::pair_arenas(slots, chunk_len, source))
    }

    /// Establish an indexed backing whose source certifies the packed free
    /// order and membership for its current generation. The source must keep
    /// answering for that generation until this authority acknowledges the
    /// next paired commit. No allocator data is read during construction.
    pub fn lazy_arenas_with_ordered_free(
        slot_count: u32,
        free_len: usize,
        live: u32,
        chunk_len: usize,
        source: Rc<dyn PageSource>,
    ) -> Result<(SlotArena, ChunkArena, Self), SlotArenaImageError> {
        if !source.supports_slot_records() {
            return Err(SlotArenaImageError::OrderedFreeRequiresSlotRecords);
        }
        if slot_count.checked_sub(live).map(|count| count as usize) != Some(free_len) {
            return Err(SlotArenaImageError::LiveFreeAccounting);
        }
        let slots = SlotArena::build_lazy(
            slot_count,
            Vec::new(),
            Some(OrderedFree::new(free_len)),
            SlotMarks::new(0, true),
            live,
            source.clone(),
            chunk_len as u64,
        );
        Ok(Self::pair_arenas(slots, chunk_len, source))
    }

    fn pair_arenas(
        mut slots: SlotArena,
        chunk_len: usize,
        source: Rc<dyn PageSource>,
    ) -> (SlotArena, ChunkArena, Self) {
        let mut chunks = ChunkArena::lazy_from_parts(chunk_len, source);
        let identity = Rc::new(());
        slots
            .lazy
            .as_mut()
            .expect("fresh lazy arena")
            .commit_identity = Some(identity.clone());
        chunks.commit_identity = Some(identity.clone());
        (slots, chunks, Self { identity })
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

/// Measurements for a slot source with independent records.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SlotRecordResidency {
    pub source_read_attempts: u64,
    pub cache_reads: u64,
    pub resident_records: usize,
    pub dirty_records: usize,
    /// Allocated vector storage, including the ordered free list.
    pub dense_bookkeeping_bytes: usize,
    /// Key and value storage occupied by live sparse entries. Tree nodes,
    /// spare capacity and allocator overhead are excluded from this count.
    pub sparse_entry_bytes: usize,
}

#[derive(Default)]
struct SlotRecordBacking {
    records: RefCell<BTreeMap<u32, Slot>>,
    dirty: BTreeSet<u32>,
    unbacked: BTreeSet<u32>,
    abandoned: bool,
    source_read_attempts: Cell<u64>,
    cache_reads: Cell<u64>,
}

impl SlotRecordBacking {
    fn entry_bytes(&self) -> usize {
        self.records.borrow().len() * std::mem::size_of::<(u32, Slot)>()
            + (self.dirty.len() + self.unbacked.len()) * std::mem::size_of::<u32>()
    }
}

enum SlotMarks {
    Dense(Vec<bool>),
    Sparse(BTreeSet<u32>),
}

impl SlotMarks {
    fn new(count: usize, sparse: bool) -> Self {
        if sparse {
            Self::Sparse(BTreeSet::new())
        } else {
            Self::Dense(vec![false; count])
        }
    }

    fn contains(&self, index: u32) -> bool {
        match self {
            Self::Dense(bits) => bits.get(index as usize).copied().unwrap_or(false),
            Self::Sparse(indices) => indices.contains(&index),
        }
    }

    fn insert(&mut self, index: u32) -> bool {
        match self {
            Self::Dense(bits) => !std::mem::replace(&mut bits[index as usize], true),
            Self::Sparse(indices) => indices.insert(index),
        }
    }

    fn remove(&mut self, index: u32) {
        match self {
            Self::Dense(bits) => bits[index as usize] = false,
            Self::Sparse(indices) => {
                indices.remove(&index);
            }
        }
    }

    fn clear(&mut self) {
        match self {
            Self::Dense(bits) => bits.fill(false),
            Self::Sparse(indices) => indices.clear(),
        }
    }

    fn try_grow(&mut self) -> bool {
        match self {
            Self::Dense(bits) => bits.try_reserve(1).is_ok(),
            Self::Sparse(_) => true,
        }
    }

    fn grow(&mut self) {
        if let Self::Dense(bits) = self {
            bits.push(false);
        }
    }

    fn dense_bytes(&self) -> usize {
        match self {
            Self::Dense(bits) => bits.capacity() * std::mem::size_of::<bool>(),
            Self::Sparse(_) => 0,
        }
    }

    fn sparse_entry_bytes(&self) -> usize {
        match self {
            Self::Dense(_) => 0,
            Self::Sparse(indices) => indices.len() * std::mem::size_of::<u32>(),
        }
    }
}

/// The lazy backing of a [`SlotArena`]: the page source plus one
/// residency bit per attach-time page. `Cell` residency bits let the
/// by-value read path fault through `&self`; pages past the
/// attach-time count are locally allocated and implicitly resident.
struct SlotBacking {
    source: Rc<dyn PageSource>,
    point: Option<SlotRecordBacking>,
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
    /// committed geometry and the LIVE free membership. This is a
    /// guard against engine bugs, not a check on the store, which the
    /// store-seam design's trust model trusts: in a correct engine no
    /// live record references a free slot, so a stored row that does
    /// dies here, named, instead of aliasing whatever later reuses the
    /// slot. Two references pass that an honest store never holds: one
    /// to a slot free in the store that a crank has reused since, and one
    /// out of range when its row was committed that a later commit's
    /// growth has brought into range.
    fn validate_records(&self, page: u32, records: &[Slot], is_free: impl Fn(u32) -> bool + Copy) {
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
        for (k, slot) in records.iter().enumerate() {
            self.validate_record((start + k) as u32, slot, is_free);
        }
    }

    fn validate_record(&self, index: u32, s: &Slot, is_free: impl Fn(u32) -> bool + Copy) {
        // Freed records keep stale edges and offsets after compaction. Their
        // bytes are preserved for exact export and never interpreted.
        if is_free(index) {
            return;
        }
        s.each_ref_slot(|r| {
            if !r.is_null() {
                if r.0 >= self.snapshot_count {
                    self.source
                        .invalid_slot_record(index, "holds an out-of-arena reference");
                }
                if is_free(r.0) {
                    self.source
                        .invalid_slot_record(index, "references a free slot");
                }
            }
        });
        if let Some(off) = s.chunk_ref() {
            let offset = u64::from(off.0);
            if !off.is_null() && !(CHUNK_HEADER as u64..=self.chunk_bound).contains(&offset) {
                self.source
                    .invalid_slot_record(index, "holds an out-of-arena chunk offset");
            }
        }
    }

    fn get_record(
        &self,
        point: &SlotRecordBacking,
        index: u32,
        is_free: impl Fn(u32) -> bool + Copy,
    ) -> Slot {
        if let Some(slot) = point.records.borrow().get(&index).copied() {
            point.cache_reads.set(point.cache_reads.get() + 1);
            return slot;
        }
        assert!(index < self.snapshot_count, "unbacked slot record {index}");
        point
            .source_read_attempts
            .set(point.source_read_attempts.get() + 1);
        let slot = self.source.slot_record(index);
        self.validate_record(index, &slot, is_free);
        point.records.borrow_mut().insert(index, slot);
        slot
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
        if let Some(point) = &mut self.point {
            return point
                .records
                .get_mut()
                .get_mut(&(i as u32))
                .expect("resident record");
        }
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

/// Handle into the slot arena. `u32::MAX` is the null sentinel
/// (XS's `C_NULL`), never a live index.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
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
                | Payload::BigInt(_),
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
            _ => None,
        }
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
    /// Entire free list for eager arenas, or the local suffix of an ordered
    /// backed inventory.
    free: Vec<u32>,
    ordered_free: Option<OrderedFree>,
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
    /// Whole-list membership for eager arenas and hydrated collections.
    /// An ordered backed inventory consults its overlay and source instead.
    free_marks: SlotMarks,
    /// One mark bit per slot, used by the mark-sweep collector. A slot
    /// is never both free and marked; the collector clears all marks
    /// before a collection and sweeps the unmarked-and-not-already-free
    /// slots onto the free list.
    marks: SlotMarks,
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

struct OrderedFree {
    /// The length in the paired committed generation, needed for the exact
    /// width of its last segment even after local changes.
    committed: usize,
    /// The leading entries still served by the source. Either the original
    /// length or segment aligned. The arena's vector holds the rest.
    prefix: usize,
    /// Membership after local pops and pushes. Both states must shadow the
    /// committed projection, including a live slot reused from the prefix.
    overrides: BTreeMap<u32, bool>,
    /// Collection moves the full inventory into the arena's vector and marks.
    hydrated: bool,
    /// Whole-image readers borrow the list without changing checkpoint dirt.
    full: OnceCell<(Vec<u32>, SlotMarks)>,
}

impl OrderedFree {
    fn new(len: usize) -> Self {
        Self {
            committed: len,
            prefix: len,
            overrides: BTreeMap::new(),
            hydrated: false,
            full: OnceCell::new(),
        }
    }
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
    OrderedFreeRequiresSlotRecords,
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
        sparse: bool,
    ) -> Result<SlotMarks, SlotArenaImageError> {
        let count = u32::try_from(slot_count).map_err(|_| SlotArenaImageError::TooManySlots)?;
        let mut marks = SlotMarks::new(slot_count, sparse);
        for &index in free {
            if index >= count {
                return Err(SlotArenaImageError::FreeIndexOutOfRange);
            }
            if !marks.insert(index) {
                return Err(SlotArenaImageError::DuplicateFreeIndex);
            }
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
            ordered_free: None,
            free_low: 0,
            free_ack: Rc::default(),
            free_marks: SlotMarks::new(0, false),
            marks: SlotMarks::new(0, false),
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
        let sparse = source.supports_slot_records();
        let free_marks = Self::image_free_marks(slot_count as usize, &free, live, sparse)?;
        Ok(Self::build_lazy(
            slot_count,
            free,
            None,
            free_marks,
            live,
            source,
            chunk_bound,
        ))
    }

    fn build_lazy(
        slot_count: u32,
        free: Vec<u32>,
        ordered_free: Option<OrderedFree>,
        free_marks: SlotMarks,
        live: u32,
        source: Rc<dyn PageSource>,
        chunk_bound: u64,
    ) -> SlotArena {
        let sparse = matches!(free_marks, SlotMarks::Sparse(_));
        let point = sparse.then(SlotRecordBacking::default);
        let pages = if point.is_some() {
            0
        } else {
            slot_count.div_ceil(SLOTS_PER_PAGE) as usize
        };
        SlotArena {
            ceiling: DEFAULT_SLOT_CEILING,
            snapshot_dirt: Rc::default(),
            property_index: RefCell::default(),
            slots: Vec::new(),
            free_low: ordered_free
                .as_ref()
                .map_or(free.len(), |order| order.prefix),
            free,
            ordered_free,
            free_ack: Rc::default(),
            free_marks,
            marks: SlotMarks::new(slot_count as usize, sparse),
            live,
            dirty: vec![false; pages],
            // Every backed page starts holding exactly what the source
            // will serve for it.
            unbacked: vec![false; pages],
            lazy: Some(SlotBacking {
                source,
                point,
                commit_identity: None,
                resident: (0..pages).map(|_| Cell::new(false)).collect(),
                snapshot_count: slot_count,
                chunk_bound,
                pages: RefCell::new((0..pages).map(|_| None).collect()),
                count: Cell::new(slot_count),
            }),
        }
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
        if let Some(point) = &backing.point {
            let start = page.saturating_mul(SLOTS_PER_PAGE);
            let end = start.saturating_add(SLOTS_PER_PAGE).min(self.capacity());
            for index in start..end {
                if !point.records.borrow().contains_key(&index) {
                    backing.get_record(point, index, |i| self.is_free(i));
                }
            }
            return;
        }
        let Some(bit) = backing.resident.get(page as usize) else {
            // Past the attach-time page count: locally allocated,
            // implicitly resident.
            return;
        };
        if bit.get() {
            return;
        }
        let records = backing.source.slot_page(page);
        backing.validate_records(page, &records, |i| self.is_free(i));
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
    /// An independent-record source can also evict a partially resident page.
    #[must_use = "a false return means the page was NOT evicted (dirty, unbacked, or non-resident)"]
    pub fn evict_page(&self, page: u32) -> bool {
        let Some(backing) = &self.lazy else {
            return false;
        };
        if let Some(point) = &backing.point {
            let start = page.saturating_mul(SLOTS_PER_PAGE);
            let end = start
                .saturating_add(SLOTS_PER_PAGE)
                .min(backing.snapshot_count);
            if start >= end
                || point.abandoned
                || point.dirty.range(start..end).next().is_some()
                || point.unbacked.range(start..end).next().is_some()
            {
                return false;
            }
            let mut records = point.records.borrow_mut();
            let mut evicted = false;
            while let Some((&index, _)) = records.range(start..end).next() {
                records.remove(&index);
                evicted = true;
            }
            return evicted;
        }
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
            if backing.point.is_some() {
                return;
            }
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
            if self
                .ordered_free
                .as_ref()
                .is_some_and(|order| !order.hydrated)
            {
                self.free_list();
            }
            let pages = if backing.point.is_some() {
                self.capacity().div_ceil(SLOTS_PER_PAGE)
            } else {
                backing.resident.len() as u32
            };
            for page in 0..pages {
                self.ensure_page_resident(page);
            }
        }
    }

    /// Stop relying on the lazy backing: fault every attach-time page in
    /// and mark every page unbacked, so no page is evicted and none
    /// faults from the backing again. No-op on a detached arena.
    pub fn abandon_backing(&mut self) {
        if self.lazy.is_some() {
            self.hydrate_free_list();
            self.ensure_all_resident();
            if let Some(point) = self.lazy.as_mut().and_then(|b| b.point.as_mut()) {
                point.abandoned = true;
                return;
            }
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
            Some(b) => match &b.point {
                Some(point) => point.records.borrow().len() == self.capacity() as usize,
                None => b.resident.iter().all(|c| c.get()),
            },
        }
    }

    /// How many attach-time pages are resident (all of them when
    /// detached) — the working-set observability the strengthened
    /// lazy-resume lock asserts against.
    pub fn resident_page_count(&self) -> u32 {
        match &self.lazy {
            None => self.slots.len().div_ceil(SLOTS_PER_PAGE as usize) as u32,
            Some(b) => match &b.point {
                Some(point) => {
                    point
                        .records
                        .borrow()
                        .keys()
                        .fold((0, 0, 0), |(current, mut count, mut pages), index| {
                            let page = index / SLOTS_PER_PAGE;
                            count = if page == current { count + 1 } else { 1 };
                            let slots =
                                (self.capacity() - page * SLOTS_PER_PAGE).min(SLOTS_PER_PAGE);
                            if count == slots {
                                pages += 1;
                            }
                            (page, count, pages)
                        })
                        .2
                }
                None => b.resident.iter().filter(|c| c.get()).count() as u32,
            },
        }
    }

    /// Set the dirty bit of the page holding record `i`, growing the
    /// bitmap on first touch of a new page.
    #[inline]
    fn mark_dirty_slot(&mut self, i: u32) {
        if let Some(point) = self.lazy.as_mut().and_then(|b| b.point.as_mut()) {
            point.dirty.insert(i);
            return;
        }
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
        let reuse = self.free_list_len() != 0;
        if self.capacity() > self.ceiling || (!reuse && self.capacity() >= self.ceiling) {
            slot_heap_exhausted();
        }
        // The ceiling admitted the slot; a failure to grow the record
        // vectors now is the host allocator's.
        if !reuse
            && ((self.lazy.is_none() && self.slots.try_reserve(1).is_err())
                || !self.free_marks.try_grow()
                || !self.marks.try_grow())
        {
            host_allocation_failed();
        }
        if reuse && self.free.is_empty() {
            self.load_free_tail();
        }
        self.snapshot_dirt.content();
        self.snapshot_dirt.liveness();
        self.live += 1;
        if let Some(i) = self.free.pop() {
            self.free_low = self.free_low.min(self.free_list_len());
            self.property_index.get_mut().free(SlotIndex(i));
            // Fault the page first: overwriting one record of a
            // non-resident page and then marking nothing would let a
            // later fault clobber this fresh allocation with store
            // bytes.
            match &self.lazy {
                Some(b) => match &b.point {
                    Some(point) => {
                        point.records.borrow_mut().insert(i, slot);
                    }
                    None => {
                        self.ensure_page_resident(i / SLOTS_PER_PAGE);
                        b.set(i as usize, slot);
                    }
                },
                None => self.slots[i as usize].set(slot),
            }
            self.set_free(i, false);
            self.marks.remove(i);
            self.mark_dirty_slot(i);
            SlotIndex(i)
        } else {
            let i = self.capacity();
            // A partial attach-time tail page must be faulted before
            // records are appended beside its stored ones.
            if self.lazy.as_ref().is_some_and(|b| b.point.is_none()) {
                self.ensure_page_resident(i / SLOTS_PER_PAGE);
            }
            match &mut self.lazy {
                Some(b) => match &mut b.point {
                    Some(point) => {
                        point.records.get_mut().insert(i, slot);
                        b.count.set(i + 1);
                    }
                    None => b.push(slot),
                },
                None => self.slots.push(Cell::new(slot)),
            }
            self.free_marks.grow();
            self.marks.grow();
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
        if self
            .ordered_free
            .as_ref()
            .is_some_and(|order| order.prefix % FREE_SLOTS_PER_SEGMENT != 0)
        {
            self.load_free_tail();
        }
        self.snapshot_dirt.liveness();
        self.property_index.get_mut().free(index);
        self.free.push(index.0);
        self.set_free(index.0, true);
        self.live = live;
    }

    /// Read a record by value. A lazy source faults either the record
    /// alone or its page, according to its attachment mode.
    #[inline]
    pub fn get(&self, index: SlotIndex) -> Slot {
        debug_assert!(!self.is_free(index.0), "access to free slot");
        if let Some(b) = &self.lazy {
            if let Some(point) = &b.point {
                return b.get_record(point, index.0, |i| self.is_free(i));
            }
            self.ensure_page_resident(index.0 / SLOTS_PER_PAGE);
            return b.get(index.0 as usize);
        }
        self.slots[index.0 as usize].get()
    }
    /// Validate and cache an exact batch of restore owners. The caller has
    /// already checked liveness and that the indices are strictly ascending.
    pub(crate) fn restore_records(&self, indices: &[SlotIndex]) -> Vec<Slot> {
        assert!(indices.len() <= RESTORE_SLOT_BATCH);
        let Some(backing) = &self.lazy else {
            return indices.iter().map(|&index| self.get(index)).collect();
        };
        let Some(point) = &backing.point else {
            return indices.iter().map(|&index| self.get(index)).collect();
        };

        let missing: Vec<u32> = {
            let cache = point.records.borrow();
            indices
                .iter()
                .map(|index| index.0)
                .filter(|index| !cache.contains_key(index))
                .collect()
        };
        let cached = (indices.len() - missing.len()) as u64;
        point.cache_reads.set(point.cache_reads.get() + cached);
        if !missing.is_empty() {
            assert!(missing.iter().all(|&index| index < backing.snapshot_count));
            point
                .source_read_attempts
                .set(point.source_read_attempts.get() + missing.len() as u64);
            let records = backing.source.slot_records(&missing);
            if records.len() != missing.len() {
                backing
                    .source
                    .invalid_slot_record(missing[0], "stale restore record batch");
            }
            for (index, slot) in missing.into_iter().zip(records) {
                backing.validate_record(index, &slot, |i| self.is_free(i));
                point.records.borrow_mut().insert(index, slot);
            }
        }

        let cache = point.records.borrow();
        indices.iter().map(|index| cache[&index.0]).collect()
    }

    #[inline]
    pub fn get_mut(&mut self, index: SlotIndex) -> &mut Slot {
        debug_assert!(!self.is_free(index.0), "access to free slot");
        self.snapshot_dirt.content();
        self.property_index.get_mut().will_mutate(index);
        // Fault before handing out `&mut`: a partial overwrite of a
        // non-resident page must not be clobbered by a later fault.
        if let Some(b) = &self.lazy {
            match &b.point {
                Some(point) => {
                    if point.records.borrow().contains_key(&index.0) {
                        point.cache_reads.set(point.cache_reads.get() + 1);
                    } else {
                        b.get_record(point, index.0, |i| self.is_free(i));
                    }
                }
                None => self.ensure_page_resident(index.0 / SLOTS_PER_PAGE),
            }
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
        self.marks.clear();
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
        self.marks.insert(index.0)
    }

    #[inline]
    pub fn is_marked(&self, index: SlotIndex) -> bool {
        if index.is_null() {
            return false;
        }
        assert!(index.0 < self.capacity(), "mark check of out-of-arena slot");
        self.marks.contains(index.0)
    }

    /// Whether `idx` is on the free list — the liveness query the
    /// store-side partial collector uses for page-granular freeing.
    pub fn is_free_index(&self, idx: SlotIndex) -> bool {
        self.is_free(idx.0)
    }

    /// Whether `i` currently sits on the free list (a swept or
    /// never-live record). The separate membership index avoids walking
    /// the ordered free list, which the collector queries once per record.
    fn is_free(&self, i: u32) -> bool {
        self.is_free_with(i, None)
    }

    /// Checkpoint serializers can already hold the paired writer borrow.
    /// In that case read committed membership through that writer, while
    /// still honoring this arena's local allocation and sweep changes.
    pub(crate) fn is_free_with(
        &self,
        i: u32,
        committed_is_free: Option<&dyn Fn(u32) -> bool>,
    ) -> bool {
        if let Some(order) = &self.ordered_free {
            if !order.hydrated {
                if let Some((_, marks)) = order.full.get() {
                    return marks.contains(i);
                }
                if let Some(&free) = order.overrides.get(&i) {
                    return free;
                }
                if order.committed == 0 {
                    return false;
                }
                let backing = self.lazy.as_ref().expect("ordered free backing");
                return i < backing.snapshot_count
                    && match committed_is_free {
                        Some(lookup) => lookup(i),
                        None => backing.source.is_committed_slot_free(i),
                    };
            }
        }
        self.free_marks.contains(i)
    }

    fn set_free(&mut self, index: u32, free: bool) {
        if let Some(order) = &mut self.ordered_free {
            order.full.take();
            if !order.hydrated {
                order.overrides.insert(index, free);
                return;
            }
        }
        if free {
            self.free_marks.insert(index);
        } else {
            self.free_marks.remove(index);
        }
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
        self.hydrate_free_list();
        let mut reclaimed = 0u32;
        for i in 0..self.capacity() {
            if !self.marks.contains(i) && !self.is_free(i) {
                self.property_index.get_mut().free(SlotIndex(i));
                self.snapshot_dirt.liveness();
                self.free.push(i);
                self.free_marks.insert(i);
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
    /// populated rather than the capacity. For an independent-record
    /// source, this reports the sum of dense buffer bytes and sparse
    /// entry bytes, as defined by [`SlotRecordResidency`].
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
                if let Some(point) = &backing.point {
                    return self.sparse_slot_bytes(point) + self.slot_bookkeeping_bytes();
                }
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
        records + self.slot_bookkeeping_bytes()
    }

    fn slot_bookkeeping_bytes(&self) -> usize {
        let inspection = self
            .ordered_free
            .as_ref()
            .and_then(|order| order.full.get())
            .map_or(0, |(free, marks)| {
                free.capacity() * std::mem::size_of::<u32>() + marks.dense_bytes()
            });
        inspection
            + self.free.capacity() * std::mem::size_of::<u32>()
            + self.free_marks.dense_bytes()
            + self.marks.dense_bytes()
            + self.dirty.capacity()
            + self.unbacked.capacity()
    }

    fn sparse_slot_bytes(&self, point: &SlotRecordBacking) -> usize {
        let overrides = self
            .ordered_free
            .as_ref()
            .map_or(0, |order| order.overrides.len());
        point.entry_bytes()
            + self.free_marks.sparse_entry_bytes()
            + self.marks.sparse_entry_bytes()
            + overrides * std::mem::size_of::<(u32, bool)>()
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
            Some(b) => match &b.point {
                Some(point) => b.get_record(point, i as u32, |i| self.is_free(i)),
                None => b.get(i),
            },
            None => self.slots[i].get(),
        }
    }

    /// The records of one page (the incremental checkpoint's unit).
    /// Legacy dirty pages are already resident. On a point source
    /// this bulk operation fills any missing siblings individually.
    /// Use `dirty_record_indices` for an independent-record checkpoint.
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

    /// Independent slot records changed by the current crank, in index order.
    /// The inherited checkpoint path reports changes by page instead.
    pub fn dirty_record_indices(&self) -> Option<Vec<u32>> {
        let point = self.lazy.as_ref()?.point.as_ref()?;
        Some(point.dirty.iter().copied().collect())
    }

    /// Read a resident checkpoint record, including opaque free-list records.
    /// Dirty independent records are always resident. Never fault here: the
    /// checkpoint may already hold an exclusive borrow of the backing store.
    pub fn slot_record_for_checkpoint(&self, index: u32) -> Option<Slot> {
        let point = self.lazy.as_ref()?.point.as_ref()?;
        let record = point.records.borrow().get(&index).copied();
        if record.is_some() {
            point.cache_reads.set(point.cache_reads.get() + 1);
        }
        record
    }

    /// Report point-fault and residency counts without scanning the heap.
    pub fn slot_record_residency(&self) -> Option<SlotRecordResidency> {
        let point = self.lazy.as_ref()?.point.as_ref()?;
        Some(SlotRecordResidency {
            source_read_attempts: point.source_read_attempts.get(),
            cache_reads: point.cache_reads.get(),
            resident_records: point.records.borrow().len(),
            dirty_records: point.dirty.len(),
            dense_bookkeeping_bytes: self.slot_bookkeeping_bytes(),
            sparse_entry_bytes: self.sparse_slot_bytes(point),
        })
    }

    /// The free list (indices returned to the arena, LIFO reuse order), so a
    /// restored arena reuses the same records in the same order as the
    /// original would have — keeping post-restore allocation deterministic.
    #[inline]
    pub fn free_list(&self) -> &[u32] {
        match &self.ordered_free {
            Some(order) if !order.hydrated => &self.full_ordered_free(order).0,
            _ => &self.free,
        }
    }

    /// Length of the ordered inventory without loading any segment.
    #[inline]
    pub fn free_list_len(&self) -> usize {
        self.free.len() + self.ordered_free.as_ref().map_or(0, |order| order.prefix)
    }

    /// Copy one logical segment of the free list. Surviving segments
    /// affected by a pop or push are already local, so a paired checkpoint
    /// can serialize those segments while it holds the store borrow.
    pub fn free_list_segment(&self, segment: u32) -> Vec<u32> {
        let Some(start) = (segment as usize).checked_mul(FREE_SLOTS_PER_SEGMENT) else {
            return Vec::new();
        };
        let end = start
            .saturating_add(FREE_SLOTS_PER_SEGMENT)
            .min(self.free_list_len());
        if start >= end {
            return Vec::new();
        }
        if let Some(order) = &self.ordered_free {
            if start < order.prefix {
                if let Some((free, _)) = order.full.get() {
                    return free[start..end].to_vec();
                }
                return self.committed_free_segment(order, segment);
            }
            return self.free[start - order.prefix..end - order.prefix].to_vec();
        }
        self.free[start..end].to_vec()
    }

    fn committed_free_segment(&self, order: &OrderedFree, segment: u32) -> Vec<u32> {
        let start = segment as usize * FREE_SLOTS_PER_SEGMENT;
        let expected = (order.committed - start).min(FREE_SLOTS_PER_SEGMENT);
        let backing = self.lazy.as_ref().expect("ordered free backing");
        let source = &backing.source;
        let free = source.free_slot_segment(segment, expected);
        if free.len() != expected {
            source.invalid_free_slot_segment(segment, "has the wrong number of entries");
        }
        if free.iter().any(|&i| i >= backing.snapshot_count) {
            source.invalid_free_slot_segment(segment, "contains an out-of-arena index");
        }
        free
    }

    /// Move the last committed segment to the front of the local tail.
    /// Called with an empty tail, either to pop or to extend a partial
    /// segment. A failed fault leaves the prefix and tail untouched.
    fn load_free_tail(&mut self) {
        let order = self.ordered_free.as_ref().expect("ordered free backing");
        debug_assert!(self.free.is_empty());
        let segment = (order.prefix - 1) / FREE_SLOTS_PER_SEGMENT;
        self.free = self.free_list_segment(segment as u32);
        self.ordered_free
            .as_mut()
            .expect("ordered free backing")
            .prefix = segment * FREE_SLOTS_PER_SEGMENT;
    }

    fn full_ordered_free<'a>(&self, order: &'a OrderedFree) -> &'a (Vec<u32>, SlotMarks) {
        order.full.get_or_init(|| {
            let mut free = Vec::with_capacity(self.free_list_len());
            for segment in 0..order.prefix.div_ceil(FREE_SLOTS_PER_SEGMENT) {
                free.extend(self.committed_free_segment(order, segment as u32));
            }
            free.extend_from_slice(&self.free);
            let marks = Self::image_free_marks(self.capacity() as usize, &free, self.live, false)
                .unwrap_or_else(|_| {
                    self.lazy
                        .as_ref()
                        .expect("ordered free backing")
                        .source
                        .invalid_free_slot_segment(0, "does not form a valid inventory")
                });
            (free, marks)
        })
    }

    /// Establish full liveness before a capacity-wide walk. The native
    /// collection calls this only after its admission checks.
    pub(crate) fn hydrate_free_list(&mut self) {
        if self
            .ordered_free
            .as_ref()
            .is_none_or(|order| order.hydrated)
        {
            return;
        }
        self.free_list();
        let order = self.ordered_free.as_mut().expect("ordered free backing");
        (self.free, self.free_marks) = order.full.take().expect("inspected ordered free list");
        order.prefix = 0;
        order.overrides.clear();
        order.hydrated = true;
    }

    pub(crate) fn advance_ordered_free(&mut self) {
        let len = self.free_list_len();
        if let Some(order) = &mut self.ordered_free {
            *order = OrderedFree::new(len);
            self.free = Vec::new();
            self.free_marks = SlotMarks::new(0, true);
        }
    }

    /// Acknowledge the free list as the store now holds it, after a
    /// successful commit, and restart the low-water mark at the list's
    /// length. Earlier acknowledgements stop being honored. An arena just
    /// restored from the store is adopted with
    /// [`SlotArena::free_list_baseline`] instead.
    pub fn acknowledge_free_list(&mut self) -> FreeListAck {
        self.free_low = self.free_list_len();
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
        let free_marks = Self::image_free_marks(slots.len(), &free, live, false)?;
        let marks = SlotMarks::new(slots.len(), false);
        let dirty = vec![false; slots.len().div_ceil(SLOTS_PER_PAGE as usize)];
        let unbacked = vec![false; dirty.len()];
        Ok(SlotArena {
            ceiling: DEFAULT_SLOT_CEILING,
            snapshot_dirt: Rc::default(),
            property_index: RefCell::default(),
            slots: slots.into_iter().map(Cell::new).collect(),
            free_low: free.len(),
            free,
            ordered_free: None,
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
        if let Some(point) = self.lazy.as_ref().and_then(|b| b.point.as_ref()) {
            let mut pages = Vec::new();
            for index in &point.dirty {
                let page = index / SLOTS_PER_PAGE;
                if pages.last() != Some(&page) {
                    pages.push(page);
                }
            }
            return pages;
        }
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
        if let Some(point) = self.lazy.as_mut().and_then(|b| b.point.as_mut()) {
            for index in std::mem::take(&mut point.dirty) {
                if landed_in_backing {
                    point.unbacked.remove(&index);
                } else {
                    point.unbacked.insert(index);
                }
            }
            return;
        }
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
mod sparse_chunks;
pub use sparse_chunks::SparseChunkSlice;
use sparse_chunks::SparseChunks;

enum ChunkBytes {
    Plain(Vec<u8>),
    Lazy(SparseChunks),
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
            ChunkBytes::Lazy(sparse) => {
                let per = CHUNK_EXTENT_BYTES as usize;
                while !out.is_empty() {
                    let ext = start / per;
                    let within = start % per;
                    let count = out.len().min(per - within);
                    if !sparse.copy_resident(start, &mut out[..count]) {
                        if self
                            .cached
                            .as_ref()
                            .is_none_or(|(cached, _)| *cached != ext)
                        {
                            self.cached = Some((ext, sparse.read_backing(ext)));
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
                let mut original = vec![0; total.min(start.saturating_add(per)) - start];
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

/// A read guard over chunk bytes. Lazy ranges pin resident spans or own
/// their contiguous projection, leaving unrelated extents free to fault.
pub enum ChunkSlice<'a> {
    Plain(&'a [u8]),
    Guard(SparseChunkSlice<'a>),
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

pub struct ChunkArena {
    ceiling: usize,
    commit_identity: Option<Rc<()>>,
    bytes: ChunkBytes,
    /// Dirty [`CHUNK_EXTENT_BYTES`]-byte extents, recorded by the byte-mutating
    /// paths and drained by the incremental snapshot checkpoint. Enumeration
    /// and commit acknowledgment visit only dirty extents. Dirty extents are
    /// resident by construction: every dirtying path faults first.
    dirty: BTreeSet<usize>,
    /// Per-extent twin of [`SlotArena`]'s `unbacked`; see its doc.
    unbacked: BTreeSet<usize>,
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
            dirty: BTreeSet::new(),
            unbacked: BTreeSet::new(),
            free_chunks: RefCell::new(Some(FreeChunks::new())),
            side_reserved: 0,
        }
    }

    /// Construct a lazily-backed arena. The logical length is independent
    /// of storage for extents, which the arena acquires on demand.
    pub fn lazy_from_parts(snapshot_len: usize, source: Rc<dyn PageSource>) -> ChunkArena {
        let free_chunks = source.has_no_reusable_chunks().then(FreeChunks::new);
        ChunkArena {
            ceiling: DEFAULT_CHUNK_CEILING,
            commit_identity: None,
            bytes: ChunkBytes::Lazy(SparseChunks::new(snapshot_len, source)),
            dirty: BTreeSet::new(),
            unbacked: BTreeSet::new(),
            free_chunks: RefCell::new(free_chunks),
            side_reserved: 0,
        }
    }

    /// Fault every extent covering byte range `[start, end)` in.
    #[cold]
    #[inline(never)]
    fn ensure_range_resident(&self, start: usize, end: usize) {
        if let ChunkBytes::Lazy(sparse) = &self.bytes {
            sparse.ensure_range(start, end);
        }
    }

    /// Evict a clean source-backed extent that has no active read guard.
    #[must_use = "a false return means the extent was NOT evicted (dirty, unbacked, non-resident, or guarded)"]
    pub fn evict_extent(&self, ext: u32) -> bool {
        let ChunkBytes::Lazy(sparse) = &self.bytes else {
            return false;
        };
        let ext = ext as usize;
        ext < sparse.snapshot_len.div_ceil(CHUNK_EXTENT_BYTES as usize)
            && !self.dirty.contains(&ext)
            && !self.unbacked.contains(&ext)
            && sparse.evict(ext)
    }

    pub(crate) fn has_external_backing(&self) -> bool {
        matches!(self.bytes, ChunkBytes::Lazy(_))
    }

    /// Advance the lazy backing to the CURRENT geometry after the session's
    /// own checkpoint. No-op when detached.
    pub fn advance_backing(&mut self) {
        if let ChunkBytes::Lazy(sparse) = &mut self.bytes {
            sparse.snapshot_len = sparse.len;
        }
    }

    /// Pre-touch one extent (the adversarial-prefetch hook; no-op when
    /// detached or already resident).
    pub fn touch_extent(&self, ext: u32) {
        let per = CHUNK_EXTENT_BYTES as usize;
        let start = (ext as usize).saturating_mul(per);
        self.ensure_range_resident(start, (start.saturating_add(per)).min(self.len()));
    }

    /// Compare UTF-16BE payloads lexicographically, streaming lazy ranges
    /// in extent-sized steps so a cold prefix decides without touching a tail.
    pub fn compare_payloads(&self, a: ChunkOffset, b: ChunkOffset) -> std::cmp::Ordering {
        if matches!(self.bytes, ChunkBytes::Plain(_)) {
            return self.payload(a).cmp(&self.payload(b));
        }
        let a_len = self.len_of(a);
        let b_len = self.len_of(b);
        let mut a_pos = a.0 as usize;
        let mut b_pos = b.0 as usize;
        assert!(
            a_len <= self.len() - a_pos && b_len <= self.len() - b_pos,
            "chunk comparison outside arena"
        );
        let mut remaining = a_len.min(b_len);
        let per = CHUNK_EXTENT_BYTES as usize;
        while remaining != 0 {
            let count = remaining.min(per - a_pos % per).min(per - b_pos % per);
            let ordering = self
                .view(a_pos, a_pos + count)
                .cmp(&self.view(b_pos, b_pos + count));
            if ordering != std::cmp::Ordering::Equal {
                return ordering;
            }
            a_pos += count;
            b_pos += count;
            remaining -= count;
        }
        a_len.cmp(&b_len)
    }

    /// Explicitly fault a complete payload and its header.
    pub fn ensure_payload_resident(&self, off: ChunkOffset) {
        if matches!(self.bytes, ChunkBytes::Plain(_)) || off.is_null() {
            return;
        }
        let len = self.len_of(off);
        let start = off.0 as usize;
        let end = start.checked_add(len).expect("chunk range outside arena");
        self.ensure_range_resident(start, end);
    }

    /// Fault every attach-time extent in (`&self`).
    pub fn ensure_all_resident(&self) {
        if let ChunkBytes::Lazy(sparse) = &self.bytes {
            sparse.ensure_range(0, sparse.snapshot_len.min(sparse.len));
        }
    }

    /// Fault every attach-time extent and exclude all local rows from future
    /// eviction to the old backing. No-op on a detached arena.
    pub fn abandon_backing(&mut self) {
        if let ChunkBytes::Lazy(sparse) = &self.bytes {
            self.ensure_all_resident();
            self.unbacked
                .extend(0..sparse.len.div_ceil(CHUNK_EXTENT_BYTES as usize));
        }
    }

    /// Whether every attach-time extent is resident (trivially true when detached).
    pub fn is_fully_resident(&self) -> bool {
        match &self.bytes {
            ChunkBytes::Plain(_) => true,
            ChunkBytes::Lazy(sparse) => {
                sparse.resident_count()
                    == sparse
                        .snapshot_len
                        .min(sparse.len)
                        .div_ceil(CHUNK_EXTENT_BYTES as usize)
            }
        }
    }

    /// How many attach-time extents are resident (all of them when detached).
    pub fn resident_extent_count(&self) -> u32 {
        match &self.bytes {
            ChunkBytes::Plain(v) => v.len().div_ceil(CHUNK_EXTENT_BYTES as usize) as u32,
            ChunkBytes::Lazy(sparse) => sparse.resident_count() as u32,
        }
    }

    /// A shared view of byte range `[start, end)`, faulting it in first.
    #[inline]
    fn view(&self, start: usize, end: usize) -> ChunkSlice<'_> {
        #[cfg(test)]
        crate::interp::view_work::backing_read(start, end);
        match &self.bytes {
            ChunkBytes::Plain(v) => ChunkSlice::Plain(&v[start..end]),
            ChunkBytes::Lazy(sparse) => sparse.view(start, end),
        }
    }

    #[inline]
    fn len(&self) -> usize {
        match &self.bytes {
            ChunkBytes::Plain(v) => v.len(),
            ChunkBytes::Lazy(sparse) => sparse.len,
        }
    }

    fn write_loaded(&mut self, start: usize, data: &[u8]) {
        match &mut self.bytes {
            ChunkBytes::Plain(bytes) => bytes[start..start + data.len()].copy_from_slice(data),
            ChunkBytes::Lazy(sparse) => sparse.write_loaded(start, data),
        }
    }

    /// Mark every extent covering byte range `[start, end)` dirty.
    #[inline]
    fn mark_dirty_range(dirty: &mut BTreeSet<usize>, start: usize, end: usize) {
        if end > start {
            let per = CHUNK_EXTENT_BYTES as usize;
            dirty.extend(start / per..=(end - 1) / per);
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

    /// Inspect existing allocator knowledge without walking or faulting the arena.
    pub fn known_no_reusable_chunks(&self) -> bool {
        self.free_chunks
            .borrow()
            .as_ref()
            .is_some_and(FreeChunks::is_empty)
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
        let ceiling = ceiling.min(ChunkOffset::NULL.0 as usize);
        // Impossible at ANY address: refuse before consulting lazy storage.
        assert!(
            chunk_allocation_fits(0, data.len(), ceiling),
            "chunk:address-space-exhausted"
        );
        if let Some((header, span)) = self.free_chunk_for(data.len(), ceiling) {
            let size = CHUNK_HEADER + data.len();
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
            self.write_loaded(header, &(data.len() as u32).to_le_bytes());
            self.write_loaded(header + CHUNK_HEADER, data);
            if rest >= FREE_CHUNK_HEADER {
                self.write_loaded(header + size, &u32::MAX.to_le_bytes());
                self.write_loaded(header + size + CHUNK_HEADER, &(rest as u32).to_le_bytes());
            } else if rest >= CHUNK_HEADER {
                // Tiny remnants remain ordinary dead blocks, without an
                // index entry, until a later collection can merge them.
                self.write_loaded(header + size, &((rest - CHUNK_HEADER) as u32).to_le_bytes());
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
            Self::mark_dirty_range(&mut self.dirty, header, changed_end);
            return ChunkOffset((header + CHUNK_HEADER) as u32);
        }
        let header = self.len();
        assert!(
            chunk_allocation_fits(header, data.len(), ceiling),
            "chunk:address-space-exhausted"
        );
        if !self.can_allocate(data.len()) {
            heap_exhausted();
        }
        // A partial extent's stored prefix must be resident before writing
        // beside it. An aligned append starts a new extent and preserves the
        // previous extent as-is. The addressability guard precedes this read.
        if header % CHUNK_EXTENT_BYTES as usize != 0 {
            self.ensure_range_resident(header - 1, header);
        }
        let prefix = (data.len() as u32).to_le_bytes();
        match &mut self.bytes {
            ChunkBytes::Plain(bytes) => {
                // Addressability and the heap ceiling have already admitted
                // the requested bytes, so this is a host allocator refusal.
                if bytes.try_reserve(CHUNK_HEADER + data.len()).is_err() {
                    host_allocation_failed();
                }
                bytes.extend_from_slice(&prefix);
                bytes.extend_from_slice(data);
            }
            ChunkBytes::Lazy(sparse) => sparse.append(prefix, data),
        }
        let end = self.len();
        Self::mark_dirty_range(&mut self.dirty, header, end);
        ChunkOffset((header + CHUNK_HEADER) as u32)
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
    /// guard derefs to `[u8]` and borrows the arena, so callers cannot
    /// hold it across a mutation.
    #[inline]
    pub fn slice(&self, off: ChunkOffset, len: usize) -> ChunkSlice<'_> {
        assert!(len <= self.len_of(off), "chunk slice exceeds allocation");
        let start = off.0 as usize;
        let end = start.checked_add(len).expect("chunk range outside arena");
        self.view(start, end)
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
        let bytes = self.payload_byte_range(off, range)?;
        Some(self.view(bytes.start, bytes.end))
    }

    /// Copy a selected range straight into caller-owned storage without
    /// creating a contiguous temporary read guard for fragmented backing.
    pub(crate) fn copy_payload_range(
        &self,
        off: ChunkOffset,
        start: usize,
        output: &mut [u8],
    ) -> Option<()> {
        let range = self.payload_byte_range(off, start..start.checked_add(output.len())?)?;
        #[cfg(test)]
        crate::interp::view_work::backing_read(range.start, range.end);
        match &self.bytes {
            ChunkBytes::Plain(bytes) => output.copy_from_slice(&bytes[range]),
            ChunkBytes::Lazy(sparse) => {
                sparse.ensure_range(range.start, range.end);
                sparse.copy_loaded(range.start, output);
            }
        }
        Some(())
    }

    /// Preflight the whole selected range before handing its bytes to the
    /// caller in ascending contiguous pieces. An empty range has no pieces.
    pub(crate) fn visit_payload_range(
        &self,
        off: ChunkOffset,
        range: std::ops::Range<usize>,
        mut visit: impl FnMut(&[u8]),
    ) -> Option<()> {
        let bytes = self.payload_byte_range(off, range)?;
        if bytes.is_empty() {
            return Some(());
        }
        #[cfg(test)]
        crate::interp::view_work::backing_read(bytes.start, bytes.end);
        match &self.bytes {
            ChunkBytes::Plain(storage) => visit(&storage[bytes]),
            ChunkBytes::Lazy(sparse) => {
                sparse.ensure_range(bytes.start, bytes.end);
                sparse.visit_loaded(bytes.start, bytes.end, visit);
            }
        }
        Some(())
    }

    fn payload_byte_range(
        &self,
        off: ChunkOffset,
        range: std::ops::Range<usize>,
    ) -> Option<std::ops::Range<usize>> {
        if range.start > range.end || range.end > self.len_of(off) {
            return None;
        }
        let start = (off.0 as usize).checked_add(range.start)?;
        let end = (off.0 as usize).checked_add(range.end)?;
        assert!(end <= self.len(), "chunk range outside arena");
        Some(start..end)
    }

    /// Fault and dirty the extents covering the requested write. A partial
    /// overwrite requires the old bytes on both sides within those extents.
    pub(crate) fn payload_range_mut(
        &mut self,
        off: ChunkOffset,
        range: std::ops::Range<usize>,
    ) -> Option<&mut [u8]> {
        let bytes = self.payload_byte_range(off, range)?;
        self.ensure_range_resident(bytes.start, bytes.end);
        let view = match &mut self.bytes {
            ChunkBytes::Plain(storage) => &mut storage[bytes.clone()],
            ChunkBytes::Lazy(sparse) => sparse.view_mut_loaded(bytes.start, bytes.end),
        };
        Self::mark_dirty_range(&mut self.dirty, bytes.start, bytes.end);
        Some(view)
    }

    /// Write exactly the selected payload range without requiring a shared
    /// contiguous allocation for all destination extents.
    pub(crate) fn write_payload_range(
        &mut self,
        off: ChunkOffset,
        start: usize,
        data: &[u8],
    ) -> Option<()> {
        self.write_payload_ranges(off, &[(start, data)])
    }

    /// Preflight every destination before the first write. Overlapping writes
    /// are applied in the order supplied.
    pub(crate) fn write_payload_ranges(
        &mut self,
        off: ChunkOffset,
        writes: &[(usize, &[u8])],
    ) -> Option<()> {
        let len = self.len_of(off);
        let base = off.0 as usize;
        for &(start, bytes) in writes {
            let end = start.checked_add(bytes.len()).filter(|&end| end <= len)?;
            let end = base.checked_add(end)?;
            assert!(end <= self.len(), "chunk range outside arena");
            self.ensure_range_resident(base + start, end);
        }
        for &(start, bytes) in writes {
            let start = base + start;
            self.write_loaded(start, bytes);
            Self::mark_dirty_range(&mut self.dirty, start, start + bytes.len());
        }
        Some(())
    }

    /// Copy in ascending byte order. A forward overlap can read bytes that
    /// were already overwritten, unlike a snapshot or memmove.
    pub(crate) fn copy_payload_ascending(
        &mut self,
        off: ChunkOffset,
        source: usize,
        destination: usize,
        count: usize,
    ) -> Option<()> {
        let src = self.payload_byte_range(off, source..source.checked_add(count)?)?;
        let dst = self.payload_byte_range(off, destination..destination.checked_add(count)?)?;
        self.ensure_range_resident(src.start, src.end);
        self.ensure_range_resident(dst.start, dst.end);
        match &mut self.bytes {
            ChunkBytes::Plain(bytes) => {
                for offset in 0..count {
                    bytes[dst.start + offset] = bytes[src.start + offset];
                }
            }
            ChunkBytes::Lazy(sparse) => {
                sparse.copy_ascending_loaded(src.start, dst.start, count);
            }
        }
        Self::mark_dirty_range(&mut self.dirty, dst.start, dst.end);
        Some(())
    }

    /// The whole payload of the block at `off`, using its stored length.
    #[inline]
    pub fn payload(&self, off: ChunkOffset) -> ChunkSlice<'_> {
        let len = self.len_of(off);
        let start = off.0 as usize;
        let end = start.checked_add(len).expect("chunk range outside arena");
        self.view(start, end)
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
            .expect("mutable chunk slice exceeds allocation")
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
                let mut bytes = vec![0; total.min(start.saturating_add(per)) - start];
                reader.copy_into(start, &mut bytes);
                bytes
            });
        }
        prepared.retain(|&ext, bytes| {
            let start = ext * per;
            bytes.truncate(new_len.min(start.saturating_add(per)) - start);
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
        let changed: Vec<_> = prepared.keys().copied().collect();
        match &mut self.bytes {
            ChunkBytes::Plain(storage) => {
                for (ext, bytes) in prepared {
                    let start = ext * per;
                    storage[start..start + bytes.len()].copy_from_slice(&bytes);
                }
                storage.truncate(new_len);
            }
            ChunkBytes::Lazy(sparse) => sparse.install_rows(new_len, prepared),
        }
        let exts = new_len.div_ceil(per);
        self.dirty.retain(|&ext| ext < exts);
        self.dirty.extend(changed);
        self.unbacked.retain(|&ext| ext < exts);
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
        let mut fresh = matches!(self.bytes, ChunkBytes::Plain(_)).then(|| vec![0; new_len]);
        let mut rows = std::collections::BTreeMap::new();
        let mut dirty = BTreeSet::new();
        let mut run_index = 0;
        let mut next = vec![0; per];
        let mut previous = vec![0; per];
        for ext in 0..exts {
            let start = ext * per;
            let end = new_len.min(start.saturating_add(per));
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
            let was_dirty = self.dirty.contains(&ext);
            let was_unbacked = self.unbacked.contains(&ext);
            let tail_shrunk = ext == exts - 1 && total.min(start.saturating_add(per)) > new_len;
            let is_dirty = changed || was_dirty || tail_shrunk;
            let was_resident = match &self.bytes {
                ChunkBytes::Plain(_) => true,
                ChunkBytes::Lazy(sparse) => sparse.resident(ext),
            };
            let keep = was_resident || is_dirty || was_unbacked;
            if let Some(bytes) = &mut fresh {
                bytes[start..end].copy_from_slice(&next[..count]);
            } else if keep {
                rows.insert(ext, next[..count].to_vec());
            }
            if is_dirty {
                dirty.insert(ext);
            }
        }
        // All source reads and validation finish before replacing storage.
        // A source failure cannot empty or partially relocate the arena.
        drop(reader);
        match &mut self.bytes {
            ChunkBytes::Plain(bytes) => *bytes = fresh.unwrap(),
            ChunkBytes::Lazy(sparse) => sparse.replace_rows(new_len, rows),
        }
        self.unbacked.retain(|&ext| ext < exts);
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
        match &self.bytes {
            ChunkBytes::Plain(v) => v.clone(),
            ChunkBytes::Lazy(sparse) => {
                sparse.ensure_range(0, self.len());
                let mut output = vec![0; self.len()];
                sparse.copy_loaded(0, &mut output);
                output
            }
        }
    }

    /// Provide the canonical BLOC image. A detached arena borrows its
    /// bytes and a lazy arena materializes a contiguous snapshot view.
    pub fn raw_bytes(&self) -> ChunkSlice<'_> {
        self.view(0, self.len())
    }

    /// The bytes of one extent under the current logical length (the
    /// incremental checkpoint's unit). Dirty extents are resident by
    /// construction; this still faults defensively for arbitrary
    /// callers.
    pub fn extent_bytes(&self, ext: u32) -> Vec<u8> {
        let per = CHUNK_EXTENT_BYTES as usize;
        let start = (ext as usize).saturating_mul(per);
        let end = (start.saturating_add(per)).min(self.len());
        self.view(start, end).to_vec()
    }

    /// Rebuild a clean chunk arena from a serialized `BLOC` image.
    pub fn from_image(bytes: Vec<u8>) -> ChunkArena {
        ChunkArena {
            ceiling: DEFAULT_CHUNK_CEILING,
            commit_identity: None,
            bytes: ChunkBytes::Plain(bytes),
            dirty: BTreeSet::new(),
            unbacked: BTreeSet::new(),
            free_chunks: RefCell::new(None),
            side_reserved: 0,
        }
    }

    // --- incremental-checkpoint dirty tracking (store seam design) ---

    /// The extents whose bytes changed since the last
    /// [`ChunkArena::clear_dirty`], ascending. Peek-only, like
    /// [`SlotArena::dirty_pages`].
    pub fn dirty_extents(&self) -> Vec<u32> {
        self.dirty.iter().map(|&ext| ext as u32).collect()
    }

    /// Clear dirty extents after a commit that did NOT write into
    /// this arena's lazy backing — see [`SlotArena::clear_dirty`].
    pub fn clear_dirty(&mut self) {
        self.clear_dirty_after_commit(false);
    }

    /// Clear dirty extents after a successful checkpoint commit,
    /// recording whether its bytes landed in THIS arena's lazy backing.
    /// The slot-side [`SlotArena::clear_dirty_after_commit`] carries the
    /// reasoning; this is the same property one extent at a time.
    pub fn clear_dirty_after_commit(&mut self, landed_in_backing: bool) {
        for ext in std::mem::take(&mut self.dirty) {
            if landed_in_backing {
                self.unbacked.remove(&ext);
            } else {
                self.unbacked.insert(ext);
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
mod chunk_free_summary_tests;

#[cfg(test)]
mod sparse_chunk_ranges_tests;

#[cfg(test)]
mod dirty_tests {
    //! The dirty-tracking contract the incremental snapshot checkpoint
    //! relies on (store seam design): record/byte mutations mark their
    //! page/extent; free-list and mark-bit churn does not (those travel
    //! in the checkpoint's small state or are transient); restores
    //! start clean; a chunk compaction dirties exactly the new,
    //! possibly smaller, extent range.

    use super::*;

    struct PointSource {
        records: RefCell<Vec<Slot>>,
        reads: RefCell<Vec<u32>>,
    }

    impl PageSource for PointSource {
        fn slot_page(&self, _: u32) -> Vec<Slot> {
            panic!("a point source must never expand a slot page");
        }

        fn supports_slot_records(&self) -> bool {
            true
        }

        fn slot_record(&self, index: u32) -> Slot {
            self.reads.borrow_mut().push(index);
            self.records.borrow()[index as usize]
        }

        fn chunk_extent(&self, _: u32) -> Vec<u8> {
            unreachable!()
        }
    }

    #[test]
    fn point_slot_fault_isolates_reads_from_neighbor_records() {
        let poison = Slot::of(Kind::Reference, Payload::Reference(SlotIndex(3)));
        let source = Rc::new(PointSource {
            records: RefCell::new(vec![poison, Slot::integer(27), poison]),
            reads: RefCell::default(),
        });
        let arena = SlotArena::lazy_from_parts(3, vec![], 3, source.clone(), 64);
        assert_eq!(
            arena.slot_record_residency(),
            Some(SlotRecordResidency::default())
        );
        assert_eq!(arena.get(SlotIndex(1)).value, Payload::Integer(27));
        assert_eq!(arena.get(SlotIndex(1)).value, Payload::Integer(27));
        assert_eq!(&*source.reads.borrow(), &[1]);
        let stats = arena.slot_record_residency().unwrap();
        assert_eq!(stats.source_read_attempts, 1);
        assert_eq!(stats.cache_reads, 1);
        assert_eq!(stats.resident_records, 1);
        assert_eq!(stats.dirty_records, 0);
        assert_eq!(stats.dense_bookkeeping_bytes, 0);
        assert_eq!(arena.resident_page_count(), 0);

        for _ in 0..2 {
            let panic =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| arena.get(SlotIndex(0))))
                    .expect_err("a corrupted selected record must fail on every fault");
            let message = panic.downcast_ref::<String>().expect("named fault");
            assert!(message.contains("out-of-arena"), "{message}");
        }
        assert_eq!(&*source.reads.borrow(), &[1, 0, 0]);
        assert_eq!(arena.slot_record_residency().unwrap().resident_records, 1);
        assert!(arena.evict_page(0));
        assert!(!arena.evict_page(0));
        assert_eq!(arena.get(SlotIndex(1)).value, Payload::Integer(27));
        assert_eq!(&*source.reads.borrow(), &[1, 0, 0, 1]);
    }

    #[test]
    fn point_slot_writes_preserve_cold_tail_and_exact_export() {
        let source = Rc::new(PointSource {
            records: RefCell::new(vec![
                Slot::integer(10),
                Slot::integer(11),
                Slot::integer(12),
            ]),
            reads: RefCell::default(),
        });
        let mut arena = SlotArena::lazy_from_parts(3, vec![1], 2, source.clone(), 64);
        assert_eq!(arena.alloc(Slot::integer(21)), SlotIndex(1));
        assert_eq!(arena.alloc(Slot::integer(23)), SlotIndex(3));
        assert!(source.reads.borrow().is_empty());
        *arena.get_mut(SlotIndex(2)) = Slot::integer(22);
        assert_eq!(&*source.reads.borrow(), &[2]);
        assert_eq!(arena.dirty_record_indices(), Some(vec![1, 2, 3]));
        assert_eq!(arena.dirty_pages(), vec![0]);
        assert_eq!(
            arena.slot_record_for_checkpoint(3).unwrap().value,
            Payload::Integer(23)
        );
        assert!(!arena.evict_page(0));

        // A twin commit does not make these records evictable from this backing.
        arena.clear_dirty();
        assert!(!arena.evict_page(0));
        assert_eq!(arena.dirty_record_indices(), Some(vec![]));
        assert_eq!(
            arena
                .records()
                .into_iter()
                .map(|s| s.value)
                .collect::<Vec<_>>(),
            vec![
                Payload::Integer(10),
                Payload::Integer(21),
                Payload::Integer(22),
                Payload::Integer(23)
            ],
        );
        assert_eq!(&*source.reads.borrow(), &[2, 0]);
        assert!(arena.is_fully_resident());
        assert_eq!(arena.resident_page_count(), 1);
    }

    #[test]
    fn point_slot_eviction_waits_for_the_authoritative_checkpoint() {
        let source = Rc::new(PointSource {
            records: RefCell::new(vec![Slot::integer(10)]),
            reads: RefCell::default(),
        });
        let mut arena = SlotArena::lazy_from_parts(1, vec![], 1, source.clone(), 64);
        let appended = arena.alloc(Slot::integer(11));
        assert!(!arena.evict_page(0));

        // The pinned store now contains the independent record delta.
        source.records.borrow_mut().push(Slot::integer(11));
        arena.advance_backing(64);
        arena.clear_dirty_after_commit(true);
        assert!(arena.evict_page(0));
        assert_eq!(arena.get(appended).value, Payload::Integer(11));
        assert_eq!(&*source.reads.borrow(), &[appended.0]);
    }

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
        let before = arena.raw_vec();
        let unbacked = arena.unbacked.clone();
        let refusal = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            arena.alloc_with_address_ceiling(b"x", 12)
        }))
        .unwrap_err();
        assert_eq!(
            refusal.downcast_ref::<&str>(),
            Some(&"chunk:address-space-exhausted")
        );
        assert_eq!(arena.raw_vec(), before);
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
        assert!(arena.unbacked.is_empty());
    }

    #[test]
    fn ordered_free_stages_cross_segment_pops_and_appends_locally() {
        struct FreeSource {
            free: RefCell<Vec<u32>>,
            segments: RefCell<Vec<u32>>,
            bad_width: Cell<bool>,
        }

        impl PageSource for FreeSource {
            fn supports_slot_records(&self) -> bool {
                true
            }

            fn slot_page(&self, _: u32) -> Vec<Slot> {
                panic!("unexpected slot page");
            }

            fn chunk_extent(&self, _: u32) -> Vec<u8> {
                panic!("unexpected chunk extent");
            }

            fn free_slot_segment(&self, segment: u32, entries: usize) -> Vec<u32> {
                self.segments.borrow_mut().push(segment);
                if self.bad_width.get() {
                    return Vec::new();
                }
                let start = segment as usize * FREE_SLOTS_PER_SEGMENT;
                self.free.borrow()[start..start + entries].to_vec()
            }

            fn is_committed_slot_free(&self, index: u32) -> bool {
                let free = self.free.borrow();
                assert!(!free.is_empty(), "known empty inventory needs no probe");
                free.contains(&index)
            }
        }

        let boundary = FREE_SLOTS_PER_SEGMENT as u32;
        let source = Rc::new(FreeSource {
            free: RefCell::new((0..=2 * boundary).collect()),
            segments: RefCell::default(),
            bad_width: Cell::new(false),
        });
        let (mut arena, _, _) = BackingCommitAuthority::lazy_arenas_with_ordered_free(
            2 * boundary + 2,
            2 * FREE_SLOTS_PER_SEGMENT + 1,
            1,
            0,
            source.clone(),
        )
        .unwrap();
        let ack = arena.free_list_baseline();
        let live = SlotIndex(2 * boundary + 1);
        assert!(!arena.is_free_index(live));
        assert!(source.segments.borrow().is_empty());

        // The allocation faults before changing guest-visible allocator state.
        source.bad_width.set(true);
        assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            arena.alloc(Slot::integer(1))
        }))
        .is_err());
        assert_eq!(arena.live_count(), 1);
        assert_eq!(
            arena.free_list_unchanged_prefix(&ack),
            Some(2 * FREE_SLOTS_PER_SEGMENT + 1)
        );
        source.bad_width.set(false);
        source.segments.borrow_mut().clear();

        assert_eq!(arena.alloc(Slot::integer(1)), SlotIndex(2 * boundary));
        assert_eq!(arena.alloc(Slot::integer(2)), SlotIndex(2 * boundary - 1));
        assert!(!arena.is_free_index(SlotIndex(2 * boundary)));
        arena.free(live);
        assert!(arena.is_free_index(live));
        assert_eq!(
            arena.free_list_unchanged_prefix(&ack),
            Some(2 * FREE_SLOTS_PER_SEGMENT - 1)
        );
        let dirty = arena.free_list_segment(1);
        assert_eq!(dirty.last(), Some(&live.0));
        assert!(arena.free_list_segment(2).is_empty());
        assert_eq!(&*source.segments.borrow(), &[2, 1]);

        // A paired successor owns the revised order and projection. The next
        // allocation should read its tail and ignore the predecessor overlay.
        source.free.borrow_mut().truncate(FREE_SLOTS_PER_SEGMENT);
        source.free.borrow_mut().extend(dirty);
        arena.acknowledge_free_list();
        arena.advance_ordered_free();
        assert_eq!(arena.alloc(Slot::integer(3)), live);
        assert_eq!(&*source.segments.borrow(), &[2, 1, 1]);
        arena.hydrate_free_list();
        assert_eq!(&*source.segments.borrow(), &[2, 1, 1, 0]);
        assert_eq!(arena.free_list().last(), Some(&(2 * boundary - 2)));

        source.free.borrow_mut().pop();
        arena.acknowledge_free_list();
        arena.advance_ordered_free();
        arena.free(live);
        assert_eq!(arena.free_list_segment(1).last(), Some(&live.0));
        assert!(arena.free_list_segment(u32::MAX).is_empty());
        assert_eq!(&*source.segments.borrow(), &[2, 1, 1, 0, 1]);

        source.free.borrow_mut().clear();
        let (mut empty, _, _) =
            BackingCommitAuthority::lazy_arenas_with_ordered_free(1, 0, 1, 0, source.clone())
                .unwrap();
        assert!(!empty.is_free_index(SlotIndex(0)));
        empty.free(SlotIndex(0));
        assert!(empty.is_free_index(SlotIndex(0)));
        assert_eq!(empty.alloc(Slot::integer(4)), SlotIndex(0));
        assert!(!empty.is_free_index(SlotIndex(0)));
        assert_eq!(&*source.segments.borrow(), &[2, 1, 1, 0, 1]);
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
    fn typed_sort_subrange_loads_and_dirties_only_covering_extents() {
        struct Source {
            bytes: Vec<u8>,
            reads: RefCell<Vec<u32>>,
        }
        impl PageSource for Source {
            fn slot_page(&self, _: u32) -> Vec<Slot> {
                unreachable!()
            }
            fn chunk_extent(&self, extent: u32) -> Vec<u8> {
                self.reads.borrow_mut().push(extent);
                let width = CHUNK_EXTENT_BYTES as usize;
                let start = extent as usize * width;
                self.bytes[start..(start + width).min(self.bytes.len())].to_vec()
            }
        }

        let width = CHUNK_EXTENT_BYTES as usize;
        let mut seed = ChunkArena::new();
        let len = 5 * width;
        let data = seed.alloc(&vec![0xa5; len]);
        let source = Rc::new(Source {
            bytes: seed.raw_vec(),
            reads: RefCell::new(Vec::new()),
        });
        let mut arena = ChunkArena::lazy_from_parts(source.bytes.len(), source.clone());
        assert!(arena.payload_range_mut(data, len..len).unwrap().is_empty());
        assert!(arena.payload_range_mut(data, len..len + 1).is_none());
        assert!(arena.dirty_extents().is_empty());
        assert_eq!(*source.reads.borrow(), [0]); // Header only.

        let at = 3 * width - data.0 as usize - 1;
        arena
            .payload_range_mut(data, at..at + 2)
            .unwrap()
            .copy_from_slice(&[4, 5]);
        assert_eq!(*source.reads.borrow(), [0, 2, 3]);
        assert_eq!(arena.dirty_extents(), [2, 3]);
        assert_eq!(
            &*arena.payload_range(data, at - 1..at + 3).unwrap(),
            &[0xa5, 4, 5, 0xa5]
        );
    }

    #[test]
    fn chunk_sparse_dirt_survives_refresh_and_controls_eviction() {
        struct Source(RefCell<Vec<u8>>);
        impl PageSource for Source {
            fn slot_page(&self, _: u32) -> Vec<Slot> {
                unreachable!()
            }

            fn chunk_extent(&self, extent: u32) -> Vec<u8> {
                let width = CHUNK_EXTENT_BYTES as usize;
                let bytes = self.0.borrow();
                let start = extent as usize * width;
                bytes[start..(start + width).min(bytes.len())].to_vec()
            }
        }

        let width = CHUNK_EXTENT_BYTES as usize;
        let mut seed = ChunkArena::new();
        let data = seed.alloc(&vec![7; 32 * width - CHUNK_HEADER]);
        let source = Rc::new(Source(RefCell::new(seed.raw_vec())));
        let mut arena = ChunkArena::lazy_from_parts(seed.byte_size(), source.clone());
        let at = 30 * width - data.0 as usize;
        for value in [8, 9, 10] {
            arena.payload_range_mut(data, at..at + 1).unwrap()[0] = value;
            arena.payload_range_mut(data, 0..1).unwrap()[0] = value;
        }
        assert_eq!(arena.dirty_extents(), [0, 30]);
        assert_eq!(arena.dirty.len(), 2);
        assert!(!arena.evict_extent(30));
        arena.touch_extent(12);
        assert!(arena.evict_extent(12));

        arena.clear_dirty_after_commit(false);
        assert!(arena.dirty_extents().is_empty());
        assert!(!arena.evict_extent(30));
        arena.clear_dirty_after_commit(true);
        assert!(!arena.evict_extent(30));

        arena.payload_range_mut(data, at..at + 1).unwrap()[0] = 11;
        let appended = arena.alloc(b"new");
        assert_eq!(arena.dirty_extents(), [30, 32]);
        let tail = arena.extent_bytes(32);
        {
            let mut bytes = source.0.borrow_mut();
            bytes[30 * width..31 * width].copy_from_slice(&arena.extent_bytes(30));
            bytes.extend(tail);
        }
        arena.advance_backing();
        arena.clear_dirty_after_commit(true);
        assert_eq!(arena.dirty_extents(), []);
        assert!(!arena.evict_extent(0));
        assert!(arena.evict_extent(30));
        assert!(arena.evict_extent(32));
        assert_eq!(&*arena.payload_range(data, at..at + 1).unwrap(), &[11]);
        assert_eq!(&*arena.payload(appended), b"new");
    }

    #[test]
    fn chunk_compaction_discards_dirty_extents_past_the_new_tail() {
        let width = CHUNK_EXTENT_BYTES as usize;
        for local in [false, true] {
            let mut arena = ChunkArena::new();
            let keep = arena.alloc(&vec![7; width]);
            let discard = arena.alloc(&vec![9; 3 * width]);
            arena.clear_dirty();
            arena.payload_range_mut(keep, 0..1).unwrap()[0] = 8;
            let at = 2 * width;
            arena.payload_range_mut(discard, at..at + 1).unwrap()[0] = 10;
            assert_eq!(arena.dirty_extents(), [0, 3]);
            if local {
                assert!(arena.compact_local(&[keep]).is_empty());
            } else {
                assert!(arena.compact(&[keep]).is_empty());
            }
            assert_eq!(arena.byte_size(), width + CHUNK_HEADER);
            assert_eq!(arena.dirty_extents(), [0, 1]);
            assert_eq!(arena.payload(keep)[0], 8);
            arena.clear_dirty_after_commit(true);
            assert!(arena.dirty.is_empty());
        }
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
