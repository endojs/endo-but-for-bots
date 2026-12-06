use super::*;

const WIDTH: usize = CHUNK_EXTENT_BYTES as usize;

struct PatternSource {
    total: usize,
    headers: Vec<(usize, [u8; CHUNK_HEADER])>,
    reads: RefCell<Vec<u32>>,
    fail_at: Cell<Option<u32>>,
}

impl PatternSource {
    fn new(payload_lengths: &[usize]) -> Rc<Self> {
        let mut total = 0;
        let headers = payload_lengths
            .iter()
            .map(|&payload| {
                let header = total;
                total += CHUNK_HEADER + payload;
                (header, (payload as u32).to_le_bytes())
            })
            .collect();
        Rc::new(Self {
            total,
            headers,
            reads: RefCell::new(Vec::new()),
            fail_at: Cell::new(None),
        })
    }

    fn attach(self: &Rc<Self>) -> ChunkArena {
        ChunkArena::lazy_from_parts(self.total, self.clone())
    }

    fn pattern(address: usize) -> u8 {
        ((address ^ (address >> 8) ^ (address >> 16)) % 251) as u8
    }

    fn row(&self, extent: u32) -> Vec<u8> {
        let start = extent as usize * WIDTH;
        let end = (start + WIDTH).min(self.total);
        assert!(start < end);
        let mut bytes: Vec<u8> = (start..end).map(Self::pattern).collect();
        for (header, encoded) in &self.headers {
            for (i, byte) in encoded.iter().copied().enumerate() {
                let address = header + i;
                if (start..end).contains(&address) {
                    bytes[address - start] = byte;
                }
            }
        }
        bytes
    }

    fn take_reads(&self) -> Vec<u32> {
        std::mem::take(&mut *self.reads.borrow_mut())
    }

    fn expected(&self, off: ChunkOffset, range: std::ops::Range<usize>) -> Vec<u8> {
        let start = off.0 as usize;
        (start + range.start..start + range.end)
            .map(Self::pattern)
            .collect()
    }
}

impl PageSource for PatternSource {
    fn slot_page(&self, _: u32) -> Vec<Slot> {
        unreachable!()
    }

    fn has_no_reusable_chunks(&self) -> bool {
        true
    }

    fn chunk_extent(&self, extent: u32) -> Vec<u8> {
        self.reads.borrow_mut().push(extent);
        assert_ne!(self.fail_at.get(), Some(extent), "injected extent fault");
        self.row(extent)
    }
}

#[test]
fn simultaneous_sparse_ranges_survive_overlap_and_a_disjoint_cold_fault() {
    let source = PatternSource::new(&[WIDTH - 10, 2 * WIDTH + 13]);
    let arena = source.attach();
    let payload = ChunkOffset((WIDTH - 2) as u32);

    let cross = arena.payload_range(payload, 0..8).unwrap();
    let overlap = arena.payload_range(payload, 1..7).unwrap();
    assert_eq!(source.take_reads(), [0, 1]);
    let far = 2 * WIDTH + 5..2 * WIDTH + 13;
    let separate = arena.payload_range(payload, far.clone()).unwrap();
    assert_eq!(source.take_reads(), [3]);
    assert_eq!(&*cross, source.expected(payload, 0..8));
    assert_eq!(&*overlap, source.expected(payload, 1..7));
    assert_eq!(&*separate, source.expected(payload, far));
    assert!(!arena.evict_extent(3));
    drop(separate);
    assert!(arena.evict_extent(3));
    assert_eq!(&*overlap, source.expected(payload, 1..7));
}

#[test]
fn split_chunk_header_resolves_only_its_rows_and_selected_range() {
    let source = PatternSource::new(&[WIDTH - 6, 3 * WIDTH]);
    let arena = source.attach();
    let payload = ChunkOffset((WIDTH + 2) as u32);

    let selected = 2 * WIDTH + 11..2 * WIDTH + 19;
    assert_eq!(
        &*arena.payload_range(payload, selected.clone()).unwrap(),
        source.expected(payload, selected),
    );
    assert_eq!(source.take_reads(), [0, 1, 3]);
    assert!(arena.dirty_extents().is_empty());
}

#[test]
fn cross_extent_write_fault_preserves_both_rows_and_dirty_state() {
    let source = PatternSource::new(&[WIDTH - 10, 16]);
    let mut arena = source.attach();
    let payload = ChunkOffset((WIDTH - 2) as u32);
    let destination = 0..8;
    let replacement = [41, 7, 8, 64, 57, 65, 13, 100];
    assert_eq!(arena.len_of(payload), 16);
    assert_eq!(source.take_reads(), [0]);

    source.fail_at.set(Some(1));
    let attempted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        arena
            .payload_range_mut(payload, destination.clone())
            .unwrap()
            .copy_from_slice(&replacement);
    }));
    assert!(attempted.is_err());
    assert!(arena.dirty_extents().is_empty());
    assert_eq!(source.take_reads(), [1]);
    source.fail_at.set(None);

    assert_eq!(arena.extent_bytes(0), source.row(0));
    assert_eq!(arena.extent_bytes(1), source.row(1));
    arena
        .payload_range_mut(payload, destination)
        .unwrap()
        .copy_from_slice(&replacement);
    assert_eq!(arena.dirty_extents(), [0, 1]);

    let mut left = source.row(0);
    left[WIDTH - 2..].copy_from_slice(&replacement[..2]);
    let mut right = source.row(1);
    right[..6].copy_from_slice(&replacement[2..]);
    assert_eq!(arena.extent_bytes(0), left);
    assert_eq!(arena.extent_bytes(1), right);
    assert!(!arena.evict_extent(0));
    assert!(!arena.evict_extent(1));
}

#[test]
fn hundred_mib_suffix_faults_only_header_and_touched_rows() {
    let mib_100 = 100 * 1024 * 1024;
    for payload_len in [mib_100 - CHUNK_HEADER, mib_100] {
        let source = PatternSource::new(&[payload_len]);
        let mut arena = source.attach();
        let payload = ChunkOffset(CHUNK_HEADER as u32);
        let suffix = payload_len - 8..payload_len;
        let tail = (mib_100 / WIDTH - 1) as u32;
        let mut touched = vec![tail];
        if payload_len == mib_100 {
            touched.push(tail + 1);
        }

        assert_eq!(
            &*arena.payload_range(payload, suffix.clone()).unwrap(),
            source.expected(payload, suffix.clone()),
        );
        assert_eq!(source.take_reads(), [&[0], &touched[..]].concat());
        arena
            .payload_range_mut(payload, suffix.clone())
            .unwrap()
            .copy_from_slice(b"selected");
        assert_eq!(arena.dirty_extents(), touched);
        assert!(source.take_reads().is_empty());
        assert_eq!(&*arena.payload_range(payload, suffix).unwrap(), b"selected");

        // Check unchanged prefix and suffix bytes within each changed row.
        let start = CHUNK_HEADER + payload_len - 8;
        for extent in touched {
            let mut expected = source.row(extent);
            let base = extent as usize * WIDTH;
            for (i, value) in b"selected".iter().copied().enumerate() {
                if (base..base + expected.len()).contains(&(start + i)) {
                    expected[start + i - base] = value;
                }
            }
            assert_eq!(arena.extent_bytes(extent), expected);
        }
    }
}
