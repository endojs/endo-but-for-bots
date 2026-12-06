//! GC v1: exact, non-generational mark-and-sweep over the slot arena,
//! plus extent-local compaction of the chunk arena (design § Value and heap
//! model).
//!
//! XS's collector (`fxCollect` in `xsMemory.c`) marks from the machine
//! roots (stack, globals, keys, host roots), sweeps unmarked slots to
//! the free list, and compacts the chunk heap. This port keeps that
//! shape, re-expressed over index arenas so it is `forbid(unsafe_code)`
//! safe: the mark phase is a worklist trace over [`SlotArena`] edges,
//! the sweep returns unmarked records to the free list, and the chunk
//! compaction slides live blocks within eligible regions and rewrites the `ChunkOffset`s the
//! surviving string slots hold — exactly where XS rewrites pointers.
//!
//! Because the heap is index-based, a stale index reaching a
//! kind-checked accessor is a deterministic panic (a crashed crank),
//! never undefined behavior; there are no raw pointers to invalidate,
//! which is what makes the collector safe code (design § Memory-safety
//! confidence).

use crate::value::{ChunkArena, ChunkOffset, SlotArena, SlotIndex};

/// A whole-machine collection request refused before any mutation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GcAdmissionError {
    /// Execution has not reached a supported, quiescent boundary.
    NotQuiescent,
    /// A previous collector failure permanently disqualified this machine.
    PreviousCollectionFailed,
    TrialMapUnsupported,
}

impl std::fmt::Display for GcAdmissionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::NotQuiescent => "collection requires a quiescent machine",
            Self::TrialMapUnsupported => "trial map collection is outside the profile",
            Self::PreviousCollectionFailed => "collection after failed garbage collection",
        })
    }
}

impl std::error::Error for GcAdmissionError {}

/// One page on which the standing counted side-table reference count
/// disagrees with a fresh enumeration of the bulk tables — the
/// counted-reference parity net's finding (see
/// `Interp::side_ref_parity`). `counted` is what the incrementally
/// maintained counts say; `walked` is what the bulk tables actually hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SideRefParityMismatch {
    pub page: u32,
    pub counted: u64,
    pub walked: u64,
}

impl std::fmt::Display for SideRefParityMismatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "counted side-table references on page {} disagree with the bulk tables: counted {}, walked {}",
            self.page, self.counted, self.walked
        )
    }
}

impl std::error::Error for SideRefParityMismatch {}

/// The machine heap: the slot arena and the chunk arena the collector
/// operates over together. The interpreter threads one of these as its
/// object heap; the collector is a method so the two arenas are
/// compacted consistently (a chunk offset is rewritten in the same slot
/// that keeps the chunk alive).
#[derive(Default)]
pub struct Heap {
    pub slots: SlotArena,
    pub chunks: ChunkArena,
}

/// What one collection reclaimed, for tests and heap-accounting parity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GcStats {
    /// Slots swept back onto the free list.
    pub slots_reclaimed: u32,
    /// Live slots remaining after the sweep.
    pub slots_live: u32,
    /// Chunk-arena bytes before compaction.
    pub chunk_bytes_before: usize,
    /// Logical chunk-arena length after compaction. Interior reusable holes
    /// still occupy addresses, so this measures tail truncation only.
    pub chunk_bytes_after: usize,
}

impl Heap {
    pub fn new() -> Heap {
        Heap {
            slots: SlotArena::new(),
            chunks: ChunkArena::new(),
        }
    }

    /// Collect: mark everything reachable from `roots`, sweep the rest,
    /// then compact the chunk arena extent-locally and rewrite the surviving
    /// string slots' offsets.
    pub fn collect(&mut self, roots: &[SlotIndex]) -> GcStats {
        struct NoHooks;
        impl GcHooks for NoHooks {
            fn extra_edges(&self, _: SlotIndex, _: &mut dyn FnMut(SlotIndex)) {}
            fn swept(&mut self, _: SlotIndex) {}
            fn external_chunk_refs(&mut self, _: &mut dyn FnMut(&mut ChunkOffset)) {}
        }
        collect_full(&mut self.slots, &mut self.chunks, roots, &mut NoHooks)
    }
}

/// The machine-state hooks [`collect_full`] traces through — one
/// object rather than separate closures so the machine's side tables
/// can be read during mark and rewritten during compaction under one
/// set of borrows.
pub trait GcHooks {
    /// Report `idx`'s side-table-held outgoing slot references.
    fn extra_edges(&self, idx: SlotIndex, visit: &mut dyn FnMut(SlotIndex));
    /// `idx` was reclaimed; the machine drops entries keyed by it.
    fn swept(&mut self, idx: SlotIndex);
    /// Enumerate every chunk offset held outside the slot arena.
    /// Called before compaction for liveness, and again for rewriting only
    /// when at least one chunk offset moves.
    fn external_chunk_refs(&mut self, visit: &mut dyn FnMut(&mut ChunkOffset));
    /// One EPHEMERON round: report slots that become reachable only
    /// because some already-marked state conditions them — a WeakMap
    /// value whose key is marked, a symbol descriptor whose interned
    /// key id sits on a marked property record. Called after the
    /// strong worklist drains and repeated (with the marks advanced)
    /// until a round marks nothing new; reporting an already-marked
    /// slot is harmless. Default: no conditional edges.
    fn ephemeron_edges(&self, slots: &SlotArena, visit: &mut dyn FnMut(SlotIndex)) {
        let _ = (slots, visit);
    }
    /// After the mark fixpoint, before the sweep: drop weak state
    /// whose condition died (dead-keyed WeakMap/WeakSet entries,
    /// unused symbol-key interns). Default: nothing to prune.
    fn prune_dead_keyed(&mut self, slots: &SlotArena) {
        let _ = slots;
    }
}

/// The full collection the machine wires: mark/sweep/compact over the two
/// arenas, extended with the machine state the arenas cannot see.
///
/// - `extra_edges(idx, visit)` is called once per newly marked slot;
///   the machine reports the slot's **side-table-held** outgoing slot
///   references (a closure's capture record, an iterator's target, a
///   generator frame's saved slots …) so keyed side-table state keeps
///   its object graph alive — as an edge from the keyed object, never
///   a root, so a dead object's table entry cannot leak it.
/// - `swept(idx)` is called for every reclaimed slot so the machine
///   drops the side-table entries keyed by it.
/// - `external_chunk_refs(visit)` enumerates every chunk offset the
///   machine holds **outside** the slot arena (a function's name
///   chunk, an ArrayBuffer's backing store, a string `Slot` stored in
///   a side table or on the value stack). It is called before compaction
///   so those chunks count as live, and again only when offsets move so
///   they are rewritten — exactly the treatment arena-resident string slots get.
///
/// This raw-arena primitive is for standalone heaps and collector implementations.
/// It does not establish an interpreter's quiescence or supply its side-table
/// roots. Do not apply it to an `Interp`'s public arenas: use
/// [`crate::Interp::collect_garbage`] for supported whole-machine collection.
/// Public arena access is a low-level mutation escape hatch, not a checked VM API.
pub fn collect_full(
    slots: &mut SlotArena,
    chunks: &mut ChunkArena,
    roots: &[SlotIndex],
    hooks: &mut dyn GcHooks,
) -> GcStats {
    let unmetered = || Ok::<_, std::convert::Infallible>(());
    mark_full(
        slots,
        roots,
        hooks,
        EdgeOrder::Traversal,
        |_, _, _| unmetered(),
        unmetered,
    )
    .unwrap();
    sweep_full(slots, chunks, hooks)
}

#[derive(Clone, Copy)]
pub(crate) enum EdgeOrder {
    Traversal,
    SlotIndex,
    IndexedRadix(SlotIndex),
}

const EDGE_RADIX_PASSES: u128 = 4;
const EDGE_RADIX_BUCKETS: usize = 256;

/// Logical recovery work for creating, counting and scattering four-byte edges
/// with the native indexed owner's fixed radix passes.
pub(crate) fn indexed_owner_order_work(edges: u64) -> u128 {
    let edges = u128::from(edges);
    // Four bytes initialize each scratch edge. Counting reads a four-byte
    // edge and reads and writes an eight-byte bucket (20 units). Scatter
    // reads and writes the edge and reads and writes the eight-byte offset
    // (24 units). Also reserve initialization, count read and offset write
    // for every bucket. These are logical byte-work units, not timing bounds.
    4 * edges + EDGE_RADIX_PASSES * (44 * edges + 24 * EDGE_RADIX_BUCKETS as u128)
}

fn order_indexed_owner_edges(edges: &mut Vec<SlotIndex>) {
    let mut scratch = vec![SlotIndex::NULL; edges.len()];
    for pass in 0..EDGE_RADIX_PASSES as u32 {
        let shift = 8 * pass;
        let bucket = |index: SlotIndex| ((index.0 >> shift) as u8) as usize;
        let mut offsets = [0usize; EDGE_RADIX_BUCKETS];
        for &edge in edges.iter() {
            offsets[bucket(edge)] += 1;
        }
        let mut start = 0;
        for offset in &mut offsets {
            let count = *offset;
            *offset = start;
            start += count;
        }
        for &edge in edges.iter() {
            let offset = &mut offsets[bucket(edge)];
            scratch[*offset] = edge;
            *offset += 1;
        }
        std::mem::swap(edges, &mut scratch);
    }
}

#[cfg(all(test, feature = "deterministic-math"))]
thread_local! {
    pub(crate) static OBSERVED_COLLECTION_ROUNDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
mod indexed_owner_order_tests {
    use super::*;
    include!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/native_collection_order.rs"
    ));
}

/// Run the exact strong and ephemeron trace with optional checked indexed edges.
pub(crate) fn mark_full<E>(
    slots: &mut SlotArena,
    roots: &[SlotIndex],
    hooks: &dyn GcHooks,
    ordering: EdgeOrder,
    mut extra_edges: impl FnMut(&SlotArena, SlotIndex, &mut Vec<SlotIndex>) -> Result<(), E>,
    mut newly_marked: impl FnMut() -> Result<(), E>,
) -> Result<(), E> {
    // --- mark (worklist trace, cycle-safe via the mark bit) ---
    slots.hydrate_free_list();
    slots.clear_marks();
    let mut worklist: Vec<SlotIndex> = Vec::new();
    for &r in roots {
        if slots.mark(r) {
            newly_marked()?;
            worklist.push(r);
        }
    }
    loop {
        while let Some(idx) = worklist.pop() {
            // Collect edges first (immutable borrow), then mark (mutable).
            let mut edges: Vec<SlotIndex> = Vec::new();
            slots.get(idx).each_ref_slot(|e| edges.push(e));
            hooks.extra_edges(idx, &mut |e| edges.push(e));
            extra_edges(&*slots, idx, &mut edges)?;
            match ordering {
                EdgeOrder::Traversal => {}
                EdgeOrder::IndexedRadix(owner) if owner == idx => {
                    order_indexed_owner_edges(&mut edges)
                }
                EdgeOrder::SlotIndex | EdgeOrder::IndexedRadix(_) => {
                    edges.sort_unstable_by_key(|edge| edge.0)
                }
            }
            for e in edges {
                if slots.mark(e) {
                    newly_marked()?;
                    worklist.push(e);
                }
            }
        }
        // Ephemeron fixpoint: conditional edges whose condition may
        // have been satisfied by the marks above (a WeakMap value's
        // key, a symbol-key id on a marked record). Terminates: each
        // productive round marks at least one new slot, and marks
        // only grow.
        let mut newly: Vec<SlotIndex> = Vec::new();
        #[cfg(all(test, feature = "deterministic-math"))]
        OBSERVED_COLLECTION_ROUNDS.set(OBSERVED_COLLECTION_ROUNDS.get() + 1);
        hooks.ephemeron_edges(&*slots, &mut |e| newly.push(e));
        if !matches!(ordering, EdgeOrder::Traversal) {
            newly.sort_unstable_by_key(|edge| edge.0);
        }
        let mut progressed = false;
        for e in newly {
            if slots.mark(e) {
                newly_marked()?;
                worklist.push(e);
                progressed = true;
            }
        }
        if !progressed {
            break;
        }
    }
    Ok(())
}

/// Sweep after a successful exact mark.
pub(crate) fn sweep_full(
    slots: &mut SlotArena,
    chunks: &mut ChunkArena,
    hooks: &mut dyn GcHooks,
) -> GcStats {
    let chunk_bytes_before = chunks.byte_size();
    // Dead-keyed weak state goes BEFORE the sweep, so the entries are
    // gone by the time their targets are reclaimed.
    hooks.prune_dead_keyed(&*slots);

    // --- sweep ---
    let slots_reclaimed = slots.sweep_each(&mut |idx| hooks.swept(idx));

    // --- compact chunks: gather the offsets the surviving string
    // slots AND the machine's external holders reference, reclaim within
    // extents, and rewrite the holders of blocks that actually moved. ---
    let mut live_offsets: Vec<ChunkOffset> = Vec::new();
    for i in 0..slots.capacity() {
        let idx = SlotIndex(i);
        if slots.is_marked(idx) {
            if let Some(off) = slots.get(idx).chunk_ref() {
                live_offsets.push(off);
            }
        }
    }
    hooks.external_chunk_refs(&mut |off: &mut ChunkOffset| live_offsets.push(*off));
    let remap = chunks.compact_local(&live_offsets);
    // A no-movement collection needs no second arena scan or holder walk.
    // The compactor emits entries only for offsets that actually changed.
    if !remap.is_empty() {
        for i in 0..slots.capacity() {
            let idx = SlotIndex(i);
            if slots.is_marked(idx) {
                if let Some(off) = slots.get(idx).chunk_ref() {
                    if let Some(&new_off) = remap.get(&off) {
                        slots.get_mut(idx).set_chunk_ref(new_off);
                    }
                }
            }
        }
        hooks.external_chunk_refs(&mut |off: &mut ChunkOffset| {
            if let Some(&new_off) = remap.get(off) {
                *off = new_off;
            }
        });
    }

    GcStats {
        slots_reclaimed,
        slots_live: slots.live_count(),
        chunk_bytes_before,
        chunk_bytes_after: chunks.byte_size(),
    }
}

#[cfg(test)]
mod incremental_compaction_tests {
    use super::*;
    use crate::value::{Kind, Payload, Slot, CHUNK_EXTENT_BYTES};

    /// Store seam phase 7 bar: post-compaction checkpoint I/O is
    /// proportional to what MOVED. An already-compact space (every
    /// chunk live, no gaps) compacts to identical bytes and leaves
    /// every extent clean; tail garbage dirties only the shrunk tail.
    #[test]
    fn compaction_dirties_only_moved_extents() {
        let mut h = Heap::new();
        let per = CHUNK_EXTENT_BYTES as usize;
        // Fill ~2.5 extents with live chunks.
        let mut roots = Vec::new();
        while h.chunks.byte_size() < per * 5 / 2 {
            let off = h.chunks.alloc(&vec![7u8; 1000]);
            roots.push(h.slots.alloc(Slot::of(Kind::String, Payload::String(off))));
        }
        h.slots.clear_dirty();
        h.chunks.clear_dirty();

        // Everything live: compaction moves nothing, so nothing is
        // newly dirty — neither chunk extents NOR slot pages. The slot
        // half locks the identity-remap guard: without it, the offset
        // rewrite loop `get_mut`s every string-holding slot and
        // re-dirties every slot page on every collection.
        let stats = h.collect(&roots.clone());
        assert_eq!(stats.chunk_bytes_before, stats.chunk_bytes_after);
        assert!(
            h.chunks.dirty_extents().is_empty(),
            "no-movement compaction stays clean, got {:?}",
            h.chunks.dirty_extents()
        );
        assert!(
            h.slots.dirty_pages().is_empty(),
            "no-movement compaction rewrites no slot offsets, got pages {:?}",
            h.slots.dirty_pages()
        );

        // Tail garbage: drop the last root; only the tail region
        // changes, and the leading extents stay clean. Nothing before
        // the dropped tail moves, so no slot offset is rewritten and
        // the slot pages stay clean too.
        h.slots.clear_dirty();
        h.chunks.clear_dirty();
        let dropped = roots.pop().unwrap();
        h.slots.free(dropped);
        h.collect(&roots);
        let dirty = h.chunks.dirty_extents();
        assert!(
            !dirty.contains(&0),
            "leading extent unchanged by tail-only compaction: {dirty:?}"
        );
        assert!(
            h.slots.dirty_pages().is_empty(),
            "tail-only compaction moves nothing, so no slot offset rewrite: {:?}",
            h.slots.dirty_pages()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value::{Kind, Payload, Slot};

    fn str_slot(off: ChunkOffset) -> Slot {
        Slot::of(Kind::String, Payload::String(off))
    }

    #[test]
    fn external_chunk_holders_are_revisited_only_when_offsets_move() {
        struct Hooks {
            offset: ChunkOffset,
            visits: usize,
        }
        impl GcHooks for Hooks {
            fn extra_edges(&self, _: SlotIndex, _: &mut dyn FnMut(SlotIndex)) {}
            fn swept(&mut self, _: SlotIndex) {}
            fn external_chunk_refs(&mut self, visit: &mut dyn FnMut(&mut ChunkOffset)) {
                self.visits += 1;
                visit(&mut self.offset);
            }
        }
        for moved in [false, true] {
            let mut chunks = ChunkArena::new();
            if moved {
                chunks.alloc(b"dead");
            }
            let offset = chunks.alloc(b"live");
            chunks.clear_dirty();
            let mut hooks = Hooks { offset, visits: 0 };
            collect_full(&mut SlotArena::new(), &mut chunks, &[], &mut hooks);
            assert_eq!(hooks.visits, if moved { 2 } else { 1 });
            assert_eq!(hooks.offset, ChunkOffset(4));
            assert_eq!(&*chunks.payload(hooks.offset), b"live");
            if !moved {
                assert!(chunks.dirty_extents().is_empty());
            }
        }
    }

    #[test]
    fn sweeps_unreachable_slots() {
        let mut h = Heap::new();
        let root = h.slots.alloc(Slot::integer(1));
        let _garbage_a = h.slots.alloc(Slot::integer(2));
        let _garbage_b = h.slots.alloc(Slot::integer(3));
        assert_eq!(h.slots.live_count(), 3);

        let stats = h.collect(&[root]);
        assert_eq!(stats.slots_reclaimed, 2, "two unreachable slots swept");
        assert_eq!(stats.slots_live, 1, "only the root survives");
        // The root is still addressable and intact.
        assert_eq!(h.slots.get(root).as_integer(), Some(1));
    }

    #[test]
    fn keeps_transitively_reachable_slots() {
        // root -> a (via next) -> b (via Reference payload)
        let mut h = Heap::new();
        let b = h.slots.alloc(Slot::integer(99));
        let a = h
            .slots
            .alloc(Slot::of(Kind::Reference, Payload::Reference(b)));
        let mut root_slot = Slot::integer(0);
        root_slot.next = a;
        let root = h.slots.alloc(root_slot);
        let _garbage = h.slots.alloc(Slot::integer(7));

        let stats = h.collect(&[root]);
        assert_eq!(stats.slots_reclaimed, 1, "only the garbage is swept");
        assert_eq!(stats.slots_live, 3);
        assert!(h.slots.is_marked(b), "transitively reachable slot kept");
    }

    #[test]
    fn tolerates_reference_cycles() {
        // a <-> b cycle, both reachable from root; the mark bit must
        // stop the trace from looping.
        let mut h = Heap::new();
        let a = h.slots.alloc(Slot::of(
            Kind::Reference,
            Payload::Reference(SlotIndex::NULL),
        ));
        let b = h
            .slots
            .alloc(Slot::of(Kind::Reference, Payload::Reference(a)));
        h.slots.get_mut(a).value = Payload::Reference(b);
        let stats = h.collect(&[a]);
        assert_eq!(stats.slots_reclaimed, 0, "the whole cycle is live");
        assert_eq!(stats.slots_live, 2);
    }

    #[test]
    fn frees_are_reused_after_sweep() {
        let mut h = Heap::new();
        let root = h.slots.alloc(Slot::integer(1));
        h.slots.alloc(Slot::integer(2));
        h.collect(&[root]);
        let before_cap = h.slots.capacity();
        // The freed record is reused rather than growing the arena.
        let reused = h.slots.alloc(Slot::integer(5));
        assert_eq!(h.slots.get(reused).as_integer(), Some(5));
        assert_eq!(h.slots.capacity(), before_cap, "swept record reused");
    }

    #[test]
    fn compacts_chunks_and_rewrites_offsets() {
        let mut h = Heap::new();
        // Three strings; only the middle one stays reachable.
        let _dead0 = h.chunks.alloc(b"hello");
        let keep_off = h.chunks.alloc(b"world!");
        let _dead1 = h.chunks.alloc(b"gone");
        let keep = h.slots.alloc(str_slot(keep_off));

        let before = h.chunks.byte_size();
        let stats = h.collect(&[keep]);
        assert!(
            stats.chunk_bytes_after < before,
            "compaction reclaimed dead chunk bytes ({} -> {})",
            before,
            stats.chunk_bytes_after
        );
        // The surviving slot's offset was rewritten and still reads the
        // same bytes.
        let new_off = h.slots.get(keep).chunk_ref().unwrap();
        assert_eq!(&*h.chunks.payload(new_off), b"world!");
    }

    #[test]
    fn compacts_bigint_digit_chunks_and_rewrites_offsets() {
        // A BigInt's digit chunk (`[sign: u8][LE u32 limbs]`) relocates in the
        // slide-compactor exactly like a String's, through the same
        // `chunk_ref`/`set_chunk_ref` edge — dead BigInt chunks are reclaimed
        // and the surviving BigInt slot's offset is rewritten to still read the
        // same sign+magnitude bytes.
        let mut h = Heap::new();
        let _dead = h.chunks.alloc(&[0u8, 7, 0, 0, 0]); // dead `7n`
                                                        // keep `-4294967297n` = 0x1_0000_0001, two limbs, negative.
        let keep_bytes = [1u8, 0x01, 0, 0, 0, 0x01, 0, 0, 0];
        let keep_off = h.chunks.alloc(&keep_bytes);
        let _dead2 = h.chunks.alloc(&[0u8, 9, 0, 0, 0]); // dead `9n`
        let keep = h
            .slots
            .alloc(Slot::of(Kind::BigInt, Payload::BigInt(keep_off)));

        let before = h.chunks.byte_size();
        let stats = h.collect(&[keep]);
        assert!(
            stats.chunk_bytes_after < before,
            "compaction reclaimed the dead BigInt chunk bytes ({} -> {})",
            before,
            stats.chunk_bytes_after
        );
        let new_off = h.slots.get(keep).chunk_ref().unwrap();
        assert_eq!(
            &*h.chunks.payload(new_off),
            &keep_bytes,
            "BigInt digits survive relocation"
        );
    }

    #[test]
    fn traces_an_instance_property_chain() {
        // An object-heap instance whose `next` chains
        // Property slots, one holding a Reference to a second instance.
        // Everything reachable from the root instance survives; a
        // detached instance + property are swept.
        let mut h = Heap::new();
        let inner = h.slots.alloc(Slot::instance(SlotIndex::NULL));
        // root instance -> prop "a" (Reference to inner) -> prop "b" (=7)
        let pa = h.slots.alloc(Slot::property(1, Payload::Reference(inner)));
        // fix up the property kind (property() defaults to Property kind
        // with a Reference payload, which is what we want here).
        assert_eq!(h.slots.get(pa).kind, Kind::Property);
        let pb = h.slots.alloc(Slot::property(2, Payload::Integer(7)));
        h.slots.get_mut(pa).next = pb;
        let root = h.slots.alloc(Slot::instance(SlotIndex::NULL));
        h.slots.get_mut(root).next = pa;
        // Detached garbage: an unreachable instance with a property.
        let dead_inst = h.slots.alloc(Slot::instance(SlotIndex::NULL));
        let dead_prop = h.slots.alloc(Slot::property(9, Payload::Integer(0)));
        h.slots.get_mut(dead_inst).next = dead_prop;

        let stats = h.collect(&[root]);
        assert_eq!(
            stats.slots_reclaimed, 2,
            "the detached instance + its property are swept"
        );
        assert!(h.slots.is_marked(inner), "Reference-held instance kept");
        assert!(
            h.slots.is_marked(pa) && h.slots.is_marked(pb),
            "the property chain is kept"
        );
        assert!(!h.slots.is_marked(dead_inst) && !h.slots.is_marked(dead_prop));
        // The chain is intact after the collection.
        assert_eq!(h.slots.get(root).next, pa);
        assert_eq!(h.slots.get(pa).next, pb);
    }

    #[test]
    fn traces_instance_prototype_edge() {
        // An instance's prototype (its payload Reference) is a GC edge:
        // a prototype-only-reachable instance survives.
        let mut h = Heap::new();
        let proto = h.slots.alloc(Slot::instance(SlotIndex::NULL));
        let obj = h.slots.alloc(Slot::instance(proto));
        let _garbage = h.slots.alloc(Slot::instance(SlotIndex::NULL));
        let stats = h.collect(&[obj]);
        assert_eq!(
            stats.slots_reclaimed, 1,
            "only the unrelated instance is swept"
        );
        assert!(
            h.slots.is_marked(proto),
            "the prototype is kept through the instance edge"
        );
    }

    #[test]
    fn empty_root_set_reclaims_everything() {
        let mut h = Heap::new();
        h.slots.alloc(Slot::integer(1));
        h.slots.alloc(Slot::integer(2));
        let stats = h.collect(&[]);
        assert_eq!(stats.slots_reclaimed, 2);
        assert_eq!(stats.slots_live, 0);
    }
}
