//! Whole-machine collection, side-table projections, and arena compaction.

use super::{gc_tables, is_promise_resolving_guard, Interp, PromiseJob, ReactionKind};

use crate::aot::NativeChildCatalog;
use crate::gc::EdgeOrder;
use crate::trial_map::successor;
use crate::{BackingCommitAuthority, DeliveryReceipt, GcStats, Payload, SlotArena, SlotIndex};
use std::{cell::Cell, convert::Infallible};

pub const NATIVE_COLLECTION_MAX_SLOTS: u32 = 65_536;
pub const NATIVE_COLLECTION_MAX_ROWS: u32 = 4_096;
pub const NATIVE_COLLECTION_MAX_CHUNK_BYTES: usize = 4 * 1024 * 1024;

/// Geometry selected by a trusted collection catalog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeCollectionGeometry {
    Trial,
    Large,
}

impl NativeCollectionGeometry {
    /// Logical recovery work for ordering the large indexed owner's edges.
    pub fn large_indexed_order_work(max_edges: u64) -> u128 {
        crate::gc::indexed_owner_order_work(max_edges)
    }

    pub const fn limits(self, fuel: u64) -> NativeCollectionLimits {
        let (max_slots, max_rows) = match self {
            Self::Trial => (NATIVE_COLLECTION_MAX_SLOTS, NATIVE_COLLECTION_MAX_ROWS),
            Self::Large => (4_194_304, 1_000_000),
        };
        NativeCollectionLimits {
            fuel,
            max_slots,
            max_rows,
            max_chunk_bytes: NATIVE_COLLECTION_MAX_CHUNK_BYTES,
        }
    }
}

/// Caller limits, bounded by the selected native collection geometry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeCollectionLimits {
    pub fuel: u64,
    pub max_slots: u32,
    pub max_rows: u32,
    pub max_chunk_bytes: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeCollectionError {
    Boundary,
    ChildHistory,
    Attachment,
    Geometry,
    Lookup(successor::Error<Infallible>),
    InvalidGraph,
    Budget {
        receipt: DeliveryReceipt,
        attempted_raw: u128,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub struct NativeCollectionOutcome {
    pub stats: GcStats,
    pub retired: Option<successor::Header>,
    pub receipt: DeliveryReceipt,
    pub gross_raw: u128,
}

struct CollectionMeter {
    budget: u64,
    spent: Cell<u64>,
}

impl CollectionMeter {
    fn receipt(&self) -> DeliveryReceipt {
        let whole = self.spent.get();
        DeliveryReceipt {
            raw: whole << 16,
            whole,
            remaining: self.budget - whole,
        }
    }

    fn debit(&self, whole: u64) -> Result<(), NativeCollectionError> {
        let attempted = self.spent.get() + whole;
        if attempted > self.budget {
            return Err(NativeCollectionError::Budget {
                receipt: self.receipt(),
                attempted_raw: u128::from(attempted) << 16,
            });
        }
        self.spent.set(attempted);
        Ok(())
    }
}

fn indexed_edges(
    group: &successor::Group,
    header: successor::Header,
    slots: &SlotArena,
    edges: &mut Vec<SlotIndex>,
) -> Result<(), NativeCollectionError> {
    let mut next = 0;
    let mut count = 0;
    while let Some(row) = group
        .next(header.owner, next)
        .map_err(NativeCollectionError::Lookup)?
    {
        count += 1;
        if count > header.count {
            return Err(NativeCollectionError::InvalidGraph);
        }
        next = row.order.ordinal + 1;
        for entry in [row.key, row.value] {
            if let Payload::Reference(edge) = entry.value {
                if edge.0 >= slots.capacity() || slots.is_free_index(edge) {
                    return Err(NativeCollectionError::InvalidGraph);
                }
                edges.push(edge);
            }
        }
    }
    if count != header.count {
        return Err(NativeCollectionError::InvalidGraph);
    }
    Ok(())
}

impl Interp {
    pub(super) fn is_native_collection_profile(&self) -> bool {
        self.mutable_maps
            .as_ref()
            .is_some_and(successor::Group::is_collection_reference)
    }

    fn admit_collection(&self) -> Result<(), crate::gc::GcAdmissionError> {
        if self.has_mutable_maps() {
            return Err(crate::gc::GcAdmissionError::TrialMapUnsupported);
        }
        if self.gc_failed {
            return Err(crate::gc::GcAdmissionError::PreviousCollectionFailed);
        }
        if !self.is_quiescent() && !self.fields_at_shared_collection_boundary() {
            return Err(crate::gc::GcAdmissionError::NotQuiescent);
        }
        Ok(())
    }

    /// Collect one clean reference-publication group under the logical trial meter.
    /// Charge one unit for admission, one per first mark, and the live row count
    /// of a marked indexed owner before visiting its rows.
    ///
    /// The attachment owner must stage any returned directory retirement with the
    /// sweep. After a backing fault that occurs during the sweep, rewind the session.
    pub fn collect_native_indexed(
        &mut self,
        authority: &BackingCommitAuthority,
        epoch: u64,
        limits: NativeCollectionLimits,
    ) -> Result<NativeCollectionOutcome, NativeCollectionError> {
        self.collect_native_indexed_with_geometry(
            authority,
            epoch,
            limits,
            NativeCollectionGeometry::Trial,
        )
    }

    /// Run the same exact collector with a trusted catalog's geometry.
    pub fn collect_native_indexed_with_geometry(
        &mut self,
        authority: &BackingCommitAuthority,
        epoch: u64,
        limits: NativeCollectionLimits,
        geometry: NativeCollectionGeometry,
    ) -> Result<NativeCollectionOutcome, NativeCollectionError> {
        self.collect_native_indexed_core(authority, epoch, limits, geometry, None)
    }

    /// Collect a shared native child history after checking its catalog binding.
    pub fn collect_native_indexed_child_with_geometry(
        &mut self,
        authority: &BackingCommitAuthority,
        epoch: u64,
        limits: NativeCollectionLimits,
        geometry: NativeCollectionGeometry,
        catalog: &NativeChildCatalog,
    ) -> Result<NativeCollectionOutcome, NativeCollectionError> {
        self.collect_native_indexed_core(authority, epoch, limits, geometry, Some(catalog))
    }

    fn collect_native_indexed_core(
        &mut self,
        authority: &BackingCommitAuthority,
        epoch: u64,
        limits: NativeCollectionLimits,
        geometry: NativeCollectionGeometry,
        catalog: Option<&NativeChildCatalog>,
    ) -> Result<NativeCollectionOutcome, NativeCollectionError> {
        use NativeCollectionError as Error;

        if self.gc_failed || !self.is_publication_quiescent() {
            return Err(Error::Boundary);
        }
        if let Some(catalog) = catalog {
            self.validate_native_child_history(catalog)
                .map_err(|_| Error::ChildHistory)?;
        } else if self.shared_compartments {
            return Err(Error::Boundary);
        }
        if self.slots.slot_record_residency().is_none()
            || self.check_backing_authority(authority).is_err()
        {
            return Err(Error::Attachment);
        }
        let group = self.mutable_maps.as_ref().ok_or(Error::Attachment)?;
        let base = group
            .clean_collection_base(epoch)
            .ok_or(Error::Attachment)?;
        let header = base.map(|base| base.header);
        let ceiling = geometry.limits(limits.fuel);
        if self.slots.capacity() > limits.max_slots.min(ceiling.max_slots)
            || self.chunks.byte_size() > limits.max_chunk_bytes.min(ceiling.max_chunk_bytes)
            || header.is_some_and(|h| h.count > limits.max_rows.min(ceiling.max_rows))
            || limits.fuel > (u64::MAX >> 16)
        {
            return Err(Error::Geometry);
        }
        if self.has_trial_maps() {
            return Err(Error::Attachment);
        }
        if header.is_some_and(|h| {
            h.owner >= self.slots.capacity() || self.slots.is_free_index(SlotIndex(h.owner))
        }) {
            return Err(Error::InvalidGraph);
        }

        let meter = CollectionMeter {
            budget: limits.fuel,
            spent: Cell::new(0),
        };
        meter.debit(1)?;
        let roots = self.gc_roots();
        let ordering = match (geometry, header) {
            (NativeCollectionGeometry::Large, Some(header)) => {
                EdgeOrder::IndexedRadix(SlotIndex(header.owner))
            }
            _ => EdgeOrder::SlotIndex,
        };
        let hooks = gc_tables!(borrow_gc_tables, self);
        let marked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            crate::gc::mark_full(
                &mut self.slots,
                &roots,
                &hooks,
                ordering,
                |slots, owner, edges| {
                    if let Some(header) = header.filter(|h| h.owner == owner.0) {
                        meter.debit(u64::from(header.count))?;
                        indexed_edges(group, header, slots, edges)?;
                    }
                    Ok(())
                },
                || meter.debit(1),
            )
        }));
        drop(hooks);
        match marked {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                self.slots.clear_marks();
                return Err(error);
            }
            Err(payload) => {
                self.slots.clear_marks();
                std::panic::resume_unwind(payload);
            }
        }

        let retired = header.filter(|h| !self.slots.is_marked(SlotIndex(h.owner)));
        self.gc_failed = true;
        self.snapshot_dirt.mark_all();
        self.mutable_maps
            .as_mut()
            .expect("checked trial group")
            .stage_collection(retired);
        let mut hooks = gc_tables!(borrow_gc_tables, self);
        let stats = crate::gc::sweep_full(&mut self.slots, &mut self.chunks, &mut hooks);
        let swept = std::mem::take(&mut hooks.swept);
        hooks.prune_late(&swept.into_iter().collect());
        drop(hooks);
        self.finish_full_collection();
        let receipt = meter.receipt();
        self.meter.commit_delivery_raw(receipt.raw);
        Ok(NativeCollectionOutcome {
            stats,
            retired,
            receipt,
            gross_raw: u128::from(receipt.raw),
        })
    }

    /// The machine's complete GC root set (registers, value stack,
    /// frames, globals, boot/proto anchors, run stacks, the completion
    /// register, the pending microtask queue, in-flight combinator
    /// state reachable from queued jobs, and the strong symbol
    /// registry) — the root assembly [`Self::collect_garbage`] marks
    /// from, exposed so store-side collectors (the phase-6
    /// summary-driven partial collect) can ask "which pages hold
    /// roots" without re-enumerating machine internals. Sorted and
    /// deduplicated, so the sequence really is fixed: two of the
    /// sources below are `HashMap`s whose iteration order varies per
    /// process, and the determinism claim on
    /// [`Self::collect_garbage`] must hold by construction, not by
    /// the mark set happening to be order-independent.
    pub fn gc_roots(&self) -> Vec<crate::value::SlotIndex> {
        let mut roots = Vec::new();
        self.append_gc_roots(&mut roots);
        roots.sort_unstable_by_key(|r| r.0);
        roots.dedup();
        roots
    }

    /// The boot anchors that appear in NO collector visitor — the Intl and
    /// Temporal namespace objects and prototype caches, the generator
    /// function prototypes — paired with whether each is currently a live,
    /// non-null slot. They are held only transitively, through the rooted
    /// `intrinsics` values and proto rows, and the GC ground-truth registry
    /// (`tests/gc_visitation_registry.rs`) classifies every one of them
    /// `TransitivelyRooted`; that claim is CHECKED by calling this after a
    /// full collection, when a swept anchor reads back dead. The two lists
    /// reconcile both ways, so a field can be neither added here without
    /// its classification nor classified without being probed.
    #[doc(hidden)]
    pub fn boot_anchor_liveness(&self) -> Vec<(&'static str, bool)> {
        let live = |idx: crate::value::SlotIndex| !idx.is_null() && !self.slots.is_free_index(idx);
        let mut out: Vec<(&'static str, bool)> = vec![
            ("intl_object", live(self.intl_object)),
            ("temporal_object", live(self.temporal_object)),
            ("temporal_now_object", live(self.temporal_now_object)),
            ("locale_proto", live(self.locale_proto)),
            ("collator_proto", live(self.collator_proto)),
            ("list_format_proto", live(self.list_format_proto)),
            ("plural_rules_proto", live(self.plural_rules_proto)),
            ("segmenter_proto", live(self.segmenter_proto)),
            ("segments_proto", live(self.segments_proto)),
            ("segment_iterator_proto", live(self.segment_iterator_proto)),
            ("date_time_format_proto", live(self.date_time_format_proto)),
            ("number_format_proto", live(self.number_format_proto)),
            ("temporal_instant_proto", live(self.temporal_instant_proto)),
            (
                "temporal_duration_proto",
                live(self.temporal_duration_proto),
            ),
            (
                "temporal_plain_protos",
                self.temporal_plain_protos.iter().all(|idx| live(*idx)),
            ),
            ("temporal_zoned_proto", live(self.temporal_zoned_proto)),
            (
                "generator_function_proto",
                live(self.generator_function_proto),
            ),
            ("async_generator_proto", live(self.async_generator_proto)),
            (
                "async_generator_function_proto",
                live(self.async_generator_function_proto),
            ),
        ];
        out.sort_unstable();
        out
    }

    /// Collect garbage across the WHOLE machine: arenas plus every
    /// side table. Roots are [`Self::gc_roots`]; a keyed side-table
    /// entry is an EDGE from its object, so dead objects drop their
    /// entries instead of leaking through them; side-table-held chunk
    /// offsets (function name chunks, ArrayBuffer backing stores,
    /// string `Slot`s stored outside the arena, the interned `typeof`
    /// strings) participate in compaction liveness and are rewritten
    /// like arena-resident strings. Deterministic: trace order is
    /// worklist order from a fixed (sorted) root sequence, sweep is
    /// index order.
    ///
    /// Only quiescent machines may collect. Refusal changes no state and
    /// does not queue work; consumers choose when to retry. Collector faults
    /// remain panics and permanently disqualify the machine.
    ///
    /// The sweep runs no guest code and charges the meter nothing: a dead
    /// `WeakRef` target is nulled and a `FinalizationRegistry` whose target
    /// died is flagged, and its cleanup callbacks wait for the operator's
    /// [`Self::notify_finalizations`] or, failing that, the end of the next
    /// completed crank's drain. [`Self::finalization_cleanup_pending`] says
    /// which state the machine is in; a pending cleanup persists and resumes
    /// as such, so an operator whose snapshots must carry none notifies
    /// before it snapshots.
    pub fn collect_garbage(&mut self) -> Result<crate::gc::GcStats, crate::gc::GcAdmissionError> {
        self.admit_collection()?;
        self.gc_failed = true;
        self.snapshot_dirt.mark_all();
        use crate::value::SlotIndex;

        let roots = self.gc_roots();

        let mut hooks = gc_tables!(borrow_gc_tables, self);
        let stats = crate::gc::collect_full(&mut self.slots, &mut self.chunks, &roots, &mut hooks);
        let swept = std::mem::take(&mut hooks.swept);
        let dead: std::collections::HashSet<SlotIndex> = swept.into_iter().collect();
        hooks.prune_late(&dead);
        drop(hooks);
        self.finish_full_collection();
        Ok(stats)
    }

    fn finish_full_collection(&mut self) {
        self.compact_code_segments();
        self.compact_reaction_arenas();
        // Dropped rows and pruned weak entries release their side storage.
        self.rederive_side_reserved();

        self.gc_failed = false;
    }

    /// Compact `combinators`, `from_async`, and `promise_guards`.
    /// An arena index is live while some surviving
    /// holder still names it: a `ReactionKind::Combine`/`FromAsync*`
    /// on a live promise's pending reactions or a queued job
    /// (combinators, fromAsync), or a live resolving-function pair's
    /// `guard` (promise_guards). The compaction keeps live entries in
    /// index order, re-points every holder onto the dense arena, and
    /// drops the rest. Runs at the end of both collectors' sweeps —
    /// deterministic (holder contents only, stable order) and
    /// guest-invisible (indices never surface; nothing is metered).
    fn compact_reaction_arenas(&mut self) {
        use std::collections::BTreeSet;
        let mut live_comb: BTreeSet<u32> = BTreeSet::new();
        let mut live_fa: BTreeSet<u32> = BTreeSet::new();
        {
            let mut note = |kind: &ReactionKind| match *kind {
                ReactionKind::Combine(ci, _) | ReactionKind::CombineDirect(ci, _) => {
                    live_comb.insert(ci);
                }
                ReactionKind::FromAsyncNext(fa)
                | ReactionKind::FromAsyncElem(fa)
                | ReactionKind::FromAsyncMap(fa)
                | ReactionKind::FromAsyncClose(fa) => {
                    live_fa.insert(fa);
                }
                _ => {}
            };
            for p in self.promises.values() {
                for r in &p.reactions {
                    note(&r.kind);
                }
            }
            for j in &self.promise_jobs {
                if let PromiseJob::Reaction { reaction, .. } = j {
                    note(&reaction.kind);
                }
            }
        }
        let live_guards: BTreeSet<usize> = self
            .promise_functions
            .values()
            .filter_map(|d| is_promise_resolving_guard(d.guard).then_some(d.guard))
            .collect();

        // Cardinality alone does not establish that an index set covers its
        // arena: an out-of-range index can replace a missing valid one.
        assert!(
            live_comb
                .iter()
                .all(|&i| (i as usize) < self.combinators.len()),
            "gc:combinator-index-out-of-arena"
        );
        assert!(
            live_fa
                .iter()
                .all(|&i| (i as usize) < self.from_async.len()),
            "gc:from-async-index-out-of-arena"
        );
        assert!(
            live_guards.iter().all(|&i| i < self.promise_guards.len()),
            "gc:promise-guard-index-out-of-arena"
        );

        // Fully-live arenas need no rewrite (every index below the
        // length is referenced, so every remap would be the identity).
        if live_comb.len() == self.combinators.len()
            && live_fa.len() == self.from_async.len()
            && live_guards.len() == self.promise_guards.len()
        {
            return;
        }

        let comb_map: std::collections::HashMap<u32, u32> = live_comb
            .iter()
            .enumerate()
            .map(|(new, &old)| (old, new as u32))
            .collect();
        let fa_map: std::collections::HashMap<u32, u32> = live_fa
            .iter()
            .enumerate()
            .map(|(new, &old)| (old, new as u32))
            .collect();
        let guard_map: std::collections::HashMap<usize, usize> = live_guards
            .iter()
            .enumerate()
            .map(|(new, &old)| (old, new))
            .collect();

        let repoint = |kind: &mut ReactionKind| match kind {
            ReactionKind::Combine(ci, _) | ReactionKind::CombineDirect(ci, _) => *ci = comb_map[ci],
            ReactionKind::FromAsyncNext(fa)
            | ReactionKind::FromAsyncElem(fa)
            | ReactionKind::FromAsyncMap(fa)
            | ReactionKind::FromAsyncClose(fa) => *fa = fa_map[fa],
            _ => {}
        };
        for p in self.promises.values_mut() {
            for r in &mut p.reactions {
                repoint(&mut r.kind);
            }
        }
        for j in &mut self.promise_jobs {
            if let PromiseJob::Reaction { reaction, .. } = j {
                repoint(&mut reaction.kind);
            }
        }
        for d in self.promise_functions.values_mut() {
            if is_promise_resolving_guard(d.guard) {
                d.guard = guard_map[&d.guard];
            }
        }

        let old = self.combinators.take();
        *self.combinators = old
            .into_iter()
            .enumerate()
            .filter(|(i, _)| live_comb.contains(&(*i as u32)))
            .map(|(_, e)| e)
            .collect();
        let old = self.from_async.take();
        *self.from_async = old
            .into_iter()
            .enumerate()
            .filter(|(i, _)| live_fa.contains(&(*i as u32)))
            .map(|(_, e)| e)
            .collect();
        let old = self.promise_guards.take();
        *self.promise_guards = old
            .into_iter()
            .enumerate()
            .filter(|(i, _)| live_guards.contains(i))
            .map(|(_, e)| e)
            .collect();
    }

    /// Drop code buffers no live guest function references and remap the
    /// surviving function→segment indices densely.
    fn compact_code_segments(&mut self) {
        // Dispatchers and native fences retain segment indices in Rust locals.
        // Those handles cannot participate in a machine-field remap. Keep code
        // indices stable while a crank runs or retains a halted activation;
        // the next collection after a completed crank may compact them.
        if !self.last_crank_completed {
            return;
        }
        let live: std::collections::BTreeSet<usize> =
            self.func_segments.values().copied().collect();
        assert!(
            live.iter().all(|&i| i < self.code_segments.len()),
            "gc:code-segment-index-out-of-arena"
        );
        if live.len() == self.code_segments.len()
            && live.iter().copied().eq(0..self.code_segments.len())
        {
            return;
        }
        let remap: std::collections::BTreeMap<usize, usize> = live
            .iter()
            .enumerate()
            .map(|(new, old)| (*old, new))
            .collect();
        let old = self.code_segments.take();
        *self.code_segments = old
            .into_iter()
            .enumerate()
            .filter_map(|(index, segment)| live.contains(&index).then_some(segment))
            .collect();
        self.remap_saved_handler_segments(&remap);
        for segment in self.func_segments.values_mut() {
            *segment = remap[segment];
        }
    }
}

// Page-granular freeing for the store-side partial collector.
impl Interp {
    /// Free every live slot in the given pages (deterministic index
    /// order) and drop the side-table entries keyed by them — the
    /// page-granular reclamation the summary-driven partial collector
    /// performs. The caller (the store layer) has proven the pages
    /// unreachable from the machine's [`Self::gc_roots`] **plus**
    /// [`Self::side_table_ref_slots`] via the persisted page-edge
    /// summaries; chunk space held by freed string slots is reclaimed
    /// by the next full [`Self::collect_garbage`] (partial collection
    /// never compacts). Returns the number of slots freed. Freeing
    /// never dirties: no record byte changes — the reclamation
    /// travels as free-list state (free-segment rows plus the
    /// manifest's `free_len`), exactly like a sweep.
    ///
    /// Requires quiescence in addition to the caller's reachability proof.
    /// Admission refusal occurs before any mutation, including dirty flags.
    pub fn free_pages(&mut self, pages: &[u32]) -> Result<u32, crate::gc::GcAdmissionError> {
        if self.has_trial_maps() {
            return Err(crate::gc::GcAdmissionError::TrialMapUnsupported);
        }
        use crate::value::{SlotIndex, SLOTS_PER_PAGE};
        self.admit_collection()?;
        self.gc_failed = true;
        let mut freed: Vec<SlotIndex> = Vec::new();
        let mut sorted: Vec<u32> = pages.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        for &page in &sorted {
            // u64 page math: `page * SLOTS_PER_PAGE` would wrap u32 at
            // the maximal page index, turning an out-of-range page
            // into a bogus in-range sweep.
            let start =
                (page as u64 * SLOTS_PER_PAGE as u64).min(self.slots.capacity() as u64) as u32;
            let end =
                ((start as u64 + SLOTS_PER_PAGE as u64).min(self.slots.capacity() as u64)) as u32;
            for i in start..end {
                let idx = SlotIndex(i);
                if !self.slots.is_free_index(idx) {
                    self.slots.free(idx);
                    freed.push(idx);
                }
            }
        }
        let dead: std::collections::HashSet<SlotIndex> = freed.iter().copied().collect();
        self.prune_dead_tables(&dead);
        self.compact_code_segments();
        self.compact_reaction_arenas();
        self.rederive_side_reserved();
        self.gc_failed = false;
        Ok(freed.len() as u32)
    }

    /// Every slot index held in a side-table VALUE — the same edge
    /// set [`Self::collect_garbage`]'s `extra_edges` hook reports,
    /// but enumerated over every entry regardless of its key's
    /// liveness. The summary-driven partial collector must root these
    /// pages: the persisted page-edge summaries carry only ARENA
    /// edges (`Slot.next` + `Payload::Reference`), so a reference
    /// held in a Rust-side table — an Array's element map, a Map/Set
    /// entry, a captured closure record, a bound function's target, a
    /// suspended generator/async frame, a pending reaction — is
    /// invisible to the stored graph, and a page reachable only
    /// through one would otherwise be freed while live.
    /// Treating every side-table value as a
    /// page root is strictly conservative: an entry whose key is dead
    /// keeps its values' pages one partial collection longer; the
    /// full [`Self::collect_garbage`] reclaims exactly.
    pub fn side_table_ref_slots(&self) -> Vec<crate::value::SlotIndex> {
        let mut out: Vec<crate::value::SlotIndex> = Vec::new();
        self.each_side_table_ref(&mut |r| out.push(r));
        for map in self.collections.values() {
            if let Some(trial) = &map.trial {
                trial.visit_references(&mut |r| out.push(r));
            }
        }
        out.sort_unstable_by_key(|r| r.0);
        out.dedup();
        out
    }

    /// The counted-reference parity net: the standing per-page counts the
    /// bulk tables' counted accessors maintain (`side_refs`) against a
    /// fresh recount of the SAME three tables — arrays' items, ordinary
    /// index properties, and collection entries — enumerated through the
    /// roster's `bulk` walk. The two sides share no term: the tail
    /// tables take no part, so a tail reference on a page can neither
    /// cancel nor mask a bulk discrepancy there, and the comparison is
    /// on exact counts rather than page bits, so a single missed
    /// increment or decrement beside a surviving reference is a
    /// finding even though the page set is unchanged. O(live bulk
    /// entries), in every build profile; the page projection runs it
    /// only under `debug_assertions` or `store-integrity`, callers that
    /// want the check elsewhere call it directly.
    ///
    /// What this net cannot see: a reference reachable through a
    /// side-table row whose field is walked but whose SUBFIELD the row
    /// policy omits. Both collectors' walks are generated from one
    /// per-row policy (`gc_slot_row!`), so such an omission is shared
    /// by every walk and is held by the behavioural twins
    /// (`gc_side_tables.rs`, `gc_frame_state.rs`, `gc_anchor_truth.rs`),
    /// not by this comparison.
    pub fn side_ref_parity(&self) -> Result<(), crate::gc::SideRefParityMismatch> {
        let mut walked: std::collections::HashMap<u32, u64> = std::collections::HashMap::new();
        self.each_side_table_ref_bulk(&mut |r| {
            if let Some(page) = crate::bulk::SideRefCounts::page_of(r) {
                *walked.entry(page).or_insert(0) += 1;
            }
        });
        match self.side_refs.mismatch_against(&walked) {
            Some(mismatch) => Err(mismatch),
            None => Ok(()),
        }
    }

    /// One flag per [`crate::value::SLOTS_PER_PAGE`]-slot page of the
    /// arena: whether any side-table value references a slot on it —
    /// the page-granular projection the summary-driven partial
    /// collector roots from. Bulk tables use standing page counts;
    /// the remaining tables are enumerated directly. In debug builds
    /// and with `store-integrity`, [`Self::side_ref_parity`] verifies
    /// the standing counts against a fresh bulk-only recount. A
    /// mismatch or counted-state underflow/overflow permanently
    /// prevents quiescence and page freeing, and returns all pages as
    /// roots. Out-of-arena indices (including the null sentinel) fall
    /// outside the bitmap and are skipped.
    pub fn side_table_ref_page_bits(&self) -> Vec<bool> {
        let pages = self.slots.capacity().div_ceil(crate::value::SLOTS_PER_PAGE) as usize;
        // The indexed pilot deliberately has no page-summary collector.
        if self.has_trial_maps() || self.has_mutable_maps() {
            return vec![true; pages];
        }
        let mut bits = vec![false; pages];
        // The TAIL tables (functions, promises, iterators, …) stay an
        // O(small) walk; the BULK tables (array items, ordinary index properties,
        // and collection entries) use the standing per-page refcounts the
        // counted accessors maintain (design § Plan: counted
        // side-table ref-page accessors) — O(pages-with-refs) instead
        // of O(live entries).
        self.each_side_table_ref_tail(&mut |r| {
            if !r.is_null() {
                if let Some(b) = bits.get_mut((r.0 / crate::value::SLOTS_PER_PAGE) as usize) {
                    *b = true;
                }
            }
        });
        self.side_refs.or_into_bits(&mut bits);
        // Parity net: the standing counts must agree with a fresh
        // recount of the bulk tables — a missed counted mutation shows
        // up HERE, before the collector can free a live page or pin a
        // dead one. Compared without the tail, so a tail reference
        // cannot mask the finding on a shared page.
        #[cfg(any(debug_assertions, feature = "store-integrity"))]
        if self.side_ref_parity().is_err() {
            self.side_refs.poison();
        }
        // Preserve the bitmap API conservatively. Store callers check
        // quiescence after this projection and return a refusal; other
        // callers receive no reclaimable pages, and free_pages is gated.
        if self.side_refs.is_poisoned() {
            bits.fill(true);
        }
        bits
    }
}

#[cfg(all(test, feature = "deterministic-math"))]
mod native_collection_tests {
    include!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/native_collection_geometry.rs"
    ));

    use super::*;
    use crate::value::{CHUNK_EXTENT_BYTES, SLOTS_PER_PAGE};
    use crate::{DeliveryCompletion, DeliveryControl, DeliveryLimits, PageSource, Slot};
    use std::rc::Rc;

    struct Backing {
        slots: Vec<Slot>,
        chunks: Vec<u8>,
    }

    impl PageSource for Backing {
        fn slot_page(&self, page: u32) -> Vec<Slot> {
            self.slots
                .chunks(SLOTS_PER_PAGE as usize)
                .nth(page as usize)
                .unwrap()
                .to_vec()
        }

        fn supports_slot_records(&self) -> bool {
            true
        }

        fn slot_record(&self, index: u32) -> Slot {
            self.slots[index as usize]
        }

        fn chunk_extent(&self, extent: u32) -> Vec<u8> {
            self.chunks
                .chunks(CHUNK_EXTENT_BYTES as usize)
                .nth(extent as usize)
                .unwrap()
                .to_vec()
        }
    }

    impl successor::Source for Backing {
        fn by_key(
            &self,
            _: successor::Base,
            _: crate::trial_map::TrialMapKey,
        ) -> Result<Option<successor::Row>, successor::SourceFault> {
            panic!("retired directory cannot read retained rows");
        }

        fn at_or_after(
            &self,
            _: successor::Base,
            _: u64,
        ) -> Result<Option<successor::Row>, successor::SourceFault> {
            panic!("retired directory cannot read retained rows");
        }

        fn predecessor(
            &self,
            _: successor::Base,
            _: u64,
        ) -> Result<Option<successor::Order>, successor::SourceFault> {
            panic!("retired directory cannot read retained rows");
        }

        fn successor(
            &self,
            _: successor::Base,
            _: u64,
        ) -> Result<Option<successor::Order>, successor::SourceFault> {
            panic!("retired directory cannot read retained rows");
        }
    }

    fn attach(vm: &mut Interp) -> BackingCommitAuthority {
        let backing = Rc::new(Backing {
            slots: (0..vm.slots.capacity())
                .map(|i| vm.slots.get(SlotIndex(i)))
                .collect(),
            chunks: vm.chunks.raw_vec(),
        });
        let (slots, chunks, authority) = BackingCommitAuthority::lazy_arenas(
            vm.slots.capacity(),
            vm.slots.free_list().to_vec(),
            vm.slots.live_count(),
            vm.chunks.byte_size(),
            backing.clone(),
        )
        .unwrap();
        vm.slots = slots;
        vm.chunks = chunks;
        vm.mutable_maps = Some(
            successor::Group::new_collection_reference(
                backing,
                7,
                &[],
                successor::Inventory { rows: 1, bytes: 65 },
            )
            .unwrap(),
        );
        authority
    }

    const DELIVERY_LIMITS: DeliveryLimits = DeliveryLimits {
        fuel: 1_000_000,
        max_output_records: 4,
        max_output_bytes: 4,
    };
    const COLLECTION_LIMITS: NativeCollectionLimits = NativeCollectionLimits {
        fuel: 1_000_000,
        max_slots: NATIVE_COLLECTION_MAX_SLOTS,
        max_rows: NATIVE_COLLECTION_MAX_ROWS,
        max_chunk_bytes: NATIVE_COLLECTION_MAX_CHUNK_BYTES,
    };

    #[test]
    fn indexed_child_collection_follows_escaped_functions_instead_of_guest_leases() {
        use crate::aot::{
            combined_source_digest, compiled_combined_metadata, ChildCatalogArtifact, ChildGrant,
            ColdVerificationBudget, SourceBinding, VerifiedCombinedScript, COMBINED_PROFILE,
            MAPPED_SCRIPT_CONTEXT,
        };
        use ironhorse_compile::{
            aot_producer::envelope, compile_atoms, compile_atoms_units_with_meter, Goal, ParseMeter,
        };

        let source: Vec<_> = "(() => lexicalHome);".encode_utf16().collect();
        let (code, symbols) =
            compile_atoms_units_with_meter(&source, Goal::Script, true, ParseMeter::new()).unwrap();
        let metadata = compiled_combined_metadata(&code, &symbols).unwrap();
        let wire = envelope(
            COMBINED_PROFILE,
            combined_source_digest(MAPPED_SCRIPT_CONTEXT, &source).unwrap(),
            &code,
            &symbols,
            &metadata,
        );
        let artifact_id = *VerifiedCombinedScript::verify(&wire).unwrap().artifact_id();
        let catalog = Rc::new(
            NativeChildCatalog::new_combined_with_budget(
                &[ChildCatalogArtifact {
                    wire: &wire,
                    binding: SourceBinding {
                        artifact_id,
                        context: MAPPED_SCRIPT_CONTEXT,
                        entry: 0,
                        source: &source,
                    },
                }],
                &[ChildGrant {
                    child: 1,
                    artifact_id,
                }],
                &mut ColdVerificationBudget::default(),
            )
            .unwrap(),
        );
        let mut vm = Interp::new_native_child_delivery();
        vm.install_native_child_delivery_emit(7).unwrap();
        vm.initialize_native_child_history(&catalog).unwrap();
        let (code, names) = compile_atoms(
            "'use strict';
             const lexicalHome = 99;
             {
                 const child = new Compartment({ globalLexicals: { lexicalHome: 42 } });
                 globalThis.escaped = child.evaluate('(() => lexicalHome);');
                 new Compartment({ globals: { abandoned: {} } });
             }",
        )
        .unwrap();
        let code = vm
            .relink_native_delivery(&code, &crate::parse_symbols(&names))
            .unwrap();
        let seed = vm
            .run_native_child_delivery_controlled(
                code.into(),
                DELIVERY_LIMITS,
                DeliveryControl::default(),
                catalog.clone(),
            )
            .unwrap();
        assert_eq!(seed.completion, DeliveryCompletion::Return);
        let mut children: Vec<_> = vm
            .guest_compartments
            .iter()
            .map(|(&owner, child)| (child.id.unwrap(), owner, child.global))
            .collect();
        children.sort_unstable_by_key(|&(id, _, _)| id);
        let [(1, escaped_owner, escaped_global), (2, orphan_owner, orphan_global)] =
            children.as_slice()
        else {
            panic!("expected two child compartments");
        };
        let authority = attach(&mut vm);
        assert_eq!(
            vm.collect_native_indexed(&authority, 7, COLLECTION_LIMITS),
            Err(NativeCollectionError::Boundary)
        );
        let wrong_catalog = NativeChildCatalog::new(&[], &[]).unwrap();
        assert_eq!(
            vm.collect_native_indexed_child_with_geometry(
                &authority,
                7,
                COLLECTION_LIMITS,
                NativeCollectionGeometry::Trial,
                &wrong_catalog,
            ),
            Err(NativeCollectionError::ChildHistory)
        );
        vm.collect_native_indexed_child_with_geometry(
            &authority,
            7,
            COLLECTION_LIMITS,
            NativeCollectionGeometry::Trial,
            &catalog,
        )
        .unwrap();
        assert!(vm.slots.is_free_index(*escaped_owner));
        assert!(vm.slots.is_free_index(*orphan_owner));
        assert!(vm.slots.is_free_index(*orphan_global));
        assert!(!vm.slots.is_free_index(*escaped_global));
        assert!(vm.guest_compartments.is_empty());
        assert!(vm.environment_context(*orphan_global).is_none());
        assert!(vm.environment_context(*escaped_global).is_some());

        let (code, names) =
            compile_atoms("'use strict'; emit(new Uint8Array([escaped()]));").unwrap();
        let outcome = vm
            .run_indexed_native_child_delivery(
                &authority,
                (&code, &crate::parse_symbols(&names)),
                DELIVERY_LIMITS,
                DeliveryControl::default(),
                catalog,
                |_| false,
            )
            .unwrap();
        assert_eq!(outcome.completion, DeliveryCompletion::Return);
        let [output] = outcome.outputs.as_slice() else {
            panic!("expected one child closure observation");
        };
        assert_eq!(output.bytes, [42]);
    }

    #[test]
    fn short_mark_leaves_attached_state_unchanged_and_notification_is_explicit() {
        let mut vm = Interp::new();
        vm.install_native_delivery_emit(7).unwrap();
        let (seed, names) = ironhorse_compile::compile_atoms(
            "'use strict';
             globalThis.token = {};
             globalThis.registry = new FinalizationRegistry(n => emit(new Uint8Array([n])));
             registry.register({}, 1, token);
             globalThis.throwingRegistry = new FinalizationRegistry(n => {
                 Promise.resolve().then(() => emit(new Uint8Array([n])));
                 throw 1;
             });
             throwingRegistry.register({}, 2);
             {
                 const orphan = new FinalizationRegistry(n => emit(new Uint8Array([n])));
                 orphan.register({}, { orphan });
             }",
        )
        .unwrap();
        let seed = vm
            .relink_native_delivery(&seed, &crate::parse_symbols(&names))
            .unwrap();
        assert!(vm
            .run_native_delivery(seed.into(), DELIVERY_LIMITS)
            .unwrap()
            .outputs
            .is_empty());
        let authority = attach(&mut vm);

        let raw = vm.meter.raw();
        let free = vm.slots.free_list().to_vec();
        assert_eq!(
            vm.collect_native_indexed(
                &authority,
                7,
                NativeCollectionLimits {
                    fuel: 1,
                    ..COLLECTION_LIMITS
                },
            ),
            Err(NativeCollectionError::Budget {
                receipt: DeliveryReceipt {
                    raw: 65_536,
                    whole: 1,
                    remaining: 0
                },
                attempted_raw: 131_072,
            }),
        );
        assert_eq!(vm.meter.raw(), raw);
        assert_eq!(vm.slots.free_list(), free);
        assert!(!vm.finalization_cleanup_pending());

        let first = vm
            .collect_native_indexed(&authority, 7, COLLECTION_LIMITS)
            .unwrap();
        assert_eq!(first.receipt.whole, 1 + u64::from(first.stats.slots_live));
        assert_eq!(vm.meter.raw(), raw + first.receipt.raw);
        assert_eq!(
            vm.collect_native_indexed(&authority, 7, COLLECTION_LIMITS),
            Err(NativeCollectionError::Attachment)
        );
        assert_eq!(
            vm.collect_garbage(),
            Err(crate::gc::GcAdmissionError::TrialMapUnsupported)
        );
        assert!(vm.finalization_cleanup_pending());

        let (job, names) = ironhorse_compile::compile_atoms(
            "'use strict'; if (!registry.unregister(token)) throw 2;",
        )
        .unwrap();
        let ordinary = vm
            .run_indexed_native_delivery(
                &authority,
                &job,
                &crate::parse_symbols(&names),
                DELIVERY_LIMITS,
                DeliveryControl::default(),
                |_| false,
            )
            .unwrap();
        assert_eq!(ordinary.completion, DeliveryCompletion::Return);
        assert!(ordinary.outputs.is_empty());
        let registries = vm.finalization_registries_snapshot();
        assert_eq!(registries.len(), 2);
        assert_eq!(registries.iter().filter(|row| row.changed).count(), 1);
        assert!(registries
            .iter()
            .any(|row| !row.changed && row.cells.is_empty()));

        let notification = vm
            .run_indexed_native_notification(
                &authority,
                DELIVERY_LIMITS,
                DeliveryControl::default(),
                |_| false,
            )
            .unwrap();
        assert_eq!(notification.completion, DeliveryCompletion::Throw);
        assert_eq!(notification.outputs.len(), 1);
        assert_eq!(notification.outputs[0].bytes, [2]);
        assert!(notification.receipt.raw > 0);
        assert!(!vm.finalization_cleanup_pending());

        vm.acknowledge_mutable_maps(8);
        assert!(vm
            .collect_native_indexed(&authority, 8, COLLECTION_LIMITS)
            .is_ok());
    }
}
