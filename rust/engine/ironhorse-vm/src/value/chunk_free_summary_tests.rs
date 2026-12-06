use super::*;

struct CountingSource {
    bytes: Vec<u8>,
    empty: bool,
    reads: RefCell<Vec<u32>>,
    fail_at: Cell<Option<u32>>,
}

impl CountingSource {
    fn new(bytes: Vec<u8>, empty: bool) -> Rc<Self> {
        Rc::new(Self {
            bytes,
            empty,
            reads: RefCell::new(Vec::new()),
            fail_at: Cell::new(None),
        })
    }

    fn attach(self: &Rc<Self>) -> ChunkArena {
        ChunkArena::lazy_from_parts(self.bytes.len(), self.clone())
    }

    fn take_reads(&self) -> Vec<u32> {
        std::mem::take(&mut *self.reads.borrow_mut())
    }
}

impl PageSource for CountingSource {
    fn slot_page(&self, _: u32) -> Vec<Slot> {
        unreachable!()
    }

    fn has_no_reusable_chunks(&self) -> bool {
        self.empty
    }

    fn chunk_extent(&self, ext: u32) -> Vec<u8> {
        self.reads.borrow_mut().push(ext);
        assert_ne!(self.fail_at.get(), Some(ext), "injected backing fault");
        let width = CHUNK_EXTENT_BYTES as usize;
        let start = ext as usize * width;
        self.bytes[start..(start + width).min(self.bytes.len())].to_vec()
    }
}

fn populated_without_holes() -> ChunkArena {
    let width = CHUNK_EXTENT_BYTES as usize;
    let mut seed = ChunkArena::new();
    for byte in 0..8 {
        seed.alloc(&vec![byte; width - CHUNK_HEADER]);
    }
    seed.alloc(b"old tail");
    seed
}

#[test]
fn empty_summary_skips_header_reads_but_loads_the_partial_append_extent() {
    let seed = populated_without_holes();
    assert!(seed.known_no_reusable_chunks());

    let certified = CountingSource::new(seed.raw_vec(), true);
    let mut fast = certified.attach();
    assert!(fast.can_allocate(4));
    assert!(fast.known_no_reusable_chunks());
    assert!(certified.take_reads().is_empty());
    let new = fast.alloc(b"next");
    assert_eq!(new.0 as usize, seed.byte_size() + CHUNK_HEADER);
    assert_eq!(certified.take_reads(), [8]);

    let unknown = CountingSource::new(seed.raw_vec(), false);
    let mut fallback = unknown.attach();
    assert!(!fallback.known_no_reusable_chunks());
    assert!(fallback.can_allocate(4));
    assert_eq!(unknown.take_reads(), (0..=8).collect::<Vec<_>>());
    assert!(fallback.known_no_reusable_chunks());
    assert_eq!(fallback.alloc(b"next"), new);
    assert_eq!(unknown.take_reads(), [8]);
    assert_eq!(fast.raw_vec(), fallback.raw_vec());
}

#[test]
fn aligned_append_leaves_the_previous_extent_cold() {
    let width = CHUNK_EXTENT_BYTES as usize;
    let mut legacy = ChunkArena::new();
    legacy.alloc(&vec![7; width - CHUNK_HEADER]);
    legacy.alloc(&vec![8; width - CHUNK_HEADER]);
    let baseline = legacy.raw_vec();
    let expected = legacy.alloc(b"next");

    for certified in [false, true] {
        let source = CountingSource::new(baseline.clone(), certified);
        let mut arena = source.attach();
        assert!(arena.can_allocate(4));
        let headers = source.take_reads();
        assert_eq!(headers, if certified { vec![] } else { vec![0, 1] });

        // Discovery is complete. Publication of the new extent must be
        // independent of the untouched historical row's availability.
        source.fail_at.set(Some(1));
        assert_eq!(arena.alloc(b"next"), expected);
        assert!(source.take_reads().is_empty());
        assert_eq!(arena.resident_extent_count(), 0);
        assert_eq!(arena.dirty_extents(), [2]);
        assert_eq!(arena.extent_bytes(2), legacy.extent_bytes(2));
        assert!(source.take_reads().is_empty());

        source.fail_at.set(None);
        assert_eq!(arena.raw_vec(), legacy.raw_vec());
    }
}

#[test]
fn interrupted_header_walk_does_not_certify_partial_knowledge() {
    let seed = populated_without_holes();
    let unknown = CountingSource::new(seed.raw_vec(), false);
    let arena = unknown.attach();
    unknown.fail_at.set(Some(4));
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| { arena.can_allocate(4) }))
            .is_err()
    );
    assert!(!arena.known_no_reusable_chunks());
    assert_eq!(unknown.take_reads(), [0, 1, 2, 3, 4]);
    unknown.fail_at.set(None);
    assert!(arena.can_allocate(4));
    assert!(arena.known_no_reusable_chunks());
    assert_eq!(unknown.take_reads(), (0..=8).collect::<Vec<_>>());
}

#[test]
fn unproved_holes_keep_smallest_fit_ties_splits_and_exact_reuse() {
    let mut seed = ChunkArena::new();
    let largest = seed.alloc(&[0; 28]);
    let first_small = seed.alloc(&[0; 16]);
    let second_small = seed.alloc(&[0; 16]);
    let tail = seed.alloc(b"live");
    let mut bytes = seed.raw_vec();
    for (offset, span) in [(largest, 32u32), (first_small, 20), (second_small, 20)] {
        let header = offset.0 as usize - CHUNK_HEADER;
        bytes[header..header + CHUNK_HEADER].copy_from_slice(&u32::MAX.to_le_bytes());
        bytes[header + CHUNK_HEADER..header + FREE_CHUNK_HEADER]
            .copy_from_slice(&span.to_le_bytes());
    }
    let unknown = CountingSource::new(bytes, false);
    let mut arena = unknown.attach();
    assert!(arena.can_allocate(16));
    assert!(!arena.known_no_reusable_chunks());
    assert_eq!(arena.alloc(&[1; 16]), first_small);
    assert_eq!(arena.alloc(&[2; 4]), second_small);
    assert_eq!(
        arena.alloc(&[3; 8]),
        ChunkOffset(second_small.0 + CHUNK_HEADER as u32 + 4)
    );
    // A remainder exactly one length header wide is an unindexed dead block.
    assert_eq!(arena.alloc(&[4; 24]), largest);
    assert!(arena.known_no_reusable_chunks());
    assert_eq!(arena.len(), seed.len());
    assert_eq!(&*arena.payload(tail), b"live");
}

#[test]
fn local_compaction_invalidates_empty_summary_and_full_compaction_reestablishes_it() {
    let mut seed = ChunkArena::new();
    let width = CHUNK_EXTENT_BYTES as usize;
    let discard = seed.alloc(&vec![0; 2 * width - CHUNK_HEADER]);
    let keep = seed.alloc(b"live");
    let source = CountingSource::new(seed.raw_vec(), true);
    let mut arena = source.attach();
    assert!(arena.known_no_reusable_chunks());
    assert!(arena.compact_local(&[keep]).is_empty());
    assert!(!arena.known_no_reusable_chunks());
    assert_eq!(arena.alloc(b"reused"), discard);
    assert!(!arena.known_no_reusable_chunks());
    let remap = arena.compact(&[discard, keep]);
    assert!(arena.known_no_reusable_chunks());
    assert_eq!(&*arena.payload(remap[&keep]), b"live");
    assert_eq!(&*arena.payload(discard), b"reused");
}
