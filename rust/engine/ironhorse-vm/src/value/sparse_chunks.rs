//! Extent-resident storage for lazy chunk arenas.
use super::*;

pub(super) const EXTENT: usize = CHUNK_EXTENT_BYTES as usize;

type Spans = std::collections::BTreeMap<usize, Rc<Vec<u8>>>;
type ReadPins = RefCell<Vec<ReadPin>>;

struct ReadPin {
    extents: (usize, usize),
    count: usize,
}

pub(super) struct SparseChunks {
    // All spans start on extent boundaries and cover complete logical rows.
    // Faults, append and range writes keep separate rows. The legacy mutable
    // slice interface can join selected rows to return a contiguous borrow.
    spans: RefCell<Spans>,
    readers: ReadPins,
    source: Rc<dyn PageSource>,
    pub(super) snapshot_len: usize,
    pub(super) len: usize,
}

pub struct SparseChunkSlice<'a> {
    bytes: Rc<Vec<u8>>,
    range: std::ops::Range<usize>,
    _pin: ReadPinGuard<'a>,
}

struct ReadPinGuard<'a> {
    readers: &'a ReadPins,
    extents: (usize, usize),
}

impl std::ops::Deref for SparseChunkSlice<'_> {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        &self.bytes[self.range.clone()]
    }
}

impl std::fmt::Debug for SparseChunkSlice<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        (**self).fmt(f)
    }
}

impl Drop for ReadPinGuard<'_> {
    fn drop(&mut self) {
        let mut pins = self.readers.borrow_mut();
        let index = pins
            .iter()
            .position(|pin| pin.extents == self.extents)
            .unwrap();
        pins[index].count -= 1;
        if pins[index].count == 0 {
            pins.swap_remove(index);
        }
    }
}

fn checked_vec(len: usize) -> Vec<u8> {
    let mut bytes = Vec::new();
    if bytes.try_reserve_exact(len).is_err() {
        host_allocation_failed();
    }
    bytes
}

fn find_span(spans: &Spans, ext: usize) -> Option<(usize, &Rc<Vec<u8>>)> {
    let (&first, bytes) = spans.range(..=ext).next_back()?;
    (ext - first < bytes.len().div_ceil(EXTENT)).then_some((first, bytes))
}

impl SparseChunks {
    pub(super) fn new(len: usize, source: Rc<dyn PageSource>) -> Self {
        Self {
            spans: RefCell::new(Spans::new()),
            readers: ReadPins::default(),
            source,
            snapshot_len: len,
            len,
        }
    }

    pub(super) fn resident(&self, ext: usize) -> bool {
        find_span(&self.spans.borrow(), ext).is_some()
    }

    pub(super) fn resident_count(&self) -> usize {
        let end = self.snapshot_len.min(self.len).div_ceil(EXTENT);
        self.spans
            .borrow()
            .range(..end)
            .map(|(&start, bytes)| bytes.len().div_ceil(EXTENT).min(end - start))
            .sum()
    }

    pub(super) fn read_backing(&self, ext: usize) -> Vec<u8> {
        let start = ext * EXTENT;
        assert!(
            start < self.snapshot_len,
            "missing locally allocated chunk extent"
        );
        let expected = (self.snapshot_len - start).min(EXTENT);
        let row = self.source.chunk_extent(ext as u32);
        assert_eq!(
            row.len(),
            expected,
            "extent source returned {} bytes for extent {ext}, expected {expected} (corrupt or torn store row)",
            row.len(),
        );
        row
    }

    pub(super) fn ensure_range(&self, start: usize, end: usize) {
        if end <= start {
            return;
        }
        assert!(end <= self.len, "chunk range outside arena");
        for ext in start / EXTENT..=(end - 1) / EXTENT {
            if !self.resident(ext) {
                let row = self.read_backing(ext);
                self.spans.borrow_mut().insert(ext, Rc::new(row));
            }
        }
    }

    pub(super) fn copy_resident(&self, start: usize, out: &mut [u8]) -> bool {
        let spans = self.spans.borrow();
        let Some((first, bytes)) = find_span(&spans, start / EXTENT) else {
            return false;
        };
        let within = start - first * EXTENT;
        out.copy_from_slice(&bytes[within..within + out.len()]);
        true
    }

    pub(super) fn copy_loaded(&self, mut start: usize, mut out: &mut [u8]) {
        while !out.is_empty() {
            let count = out.len().min(EXTENT - start % EXTENT);
            assert!(self.copy_resident(start, &mut out[..count]));
            start += count;
            out = &mut out[count..];
        }
    }

    pub(super) fn view(&self, start: usize, end: usize) -> ChunkSlice<'_> {
        assert!(start <= end && end <= self.len, "chunk range outside arena");
        if start == end {
            return ChunkSlice::Plain(&[]);
        }
        self.ensure_range(start, end);
        let one_span = {
            let spans = self.spans.borrow();
            find_span(&spans, start / EXTENT).and_then(|(first, bytes)| {
                let base = first * EXTENT;
                (end - base <= bytes.len()).then(|| (Rc::clone(bytes), start - base..end - base))
            })
        };
        let (bytes, range) = one_span.unwrap_or_else(|| {
            let len = end - start;
            let mut bytes = checked_vec(len);
            bytes.resize(len, 0);
            self.copy_loaded(start, &mut bytes);
            (Rc::new(bytes), 0..len)
        });
        ChunkSlice::Guard(SparseChunkSlice {
            bytes,
            range,
            _pin: self.pin(start, end),
        })
    }

    fn pin(&self, start: usize, end: usize) -> ReadPinGuard<'_> {
        let extents = (start / EXTENT, (end - 1) / EXTENT);
        let mut pins = self.readers.borrow_mut();
        if let Some(pin) = pins.iter_mut().find(|pin| pin.extents == extents) {
            pin.count += 1;
        } else {
            pins.push(ReadPin { extents, count: 1 });
        }
        ReadPinGuard {
            readers: &self.readers,
            extents,
        }
    }

    pub(super) fn visit_loaded(&self, mut start: usize, end: usize, mut visit: impl FnMut(&[u8])) {
        if start == end {
            return;
        }
        let _pin = self.pin(start, end);
        while start < end {
            let (first, bytes) = {
                let spans = self.spans.borrow();
                let (first, bytes) = find_span(&spans, start / EXTENT).expect("preflighted extent");
                (first, Rc::clone(bytes))
            };
            let within = start - first * EXTENT;
            let count = (end - start).min(bytes.len() - within);
            visit(&bytes[within..within + count]);
            start += count;
        }
    }

    pub(super) fn write_loaded(&mut self, mut start: usize, mut data: &[u8]) {
        let spans = self.spans.get_mut();
        while !data.is_empty() {
            let (&first, bytes) = spans.range_mut(..=start / EXTENT).next_back().unwrap();
            let within = start - first * EXTENT;
            let bytes = Rc::get_mut(bytes).expect("exclusive chunk write");
            let count = data.len().min(bytes.len() - within);
            assert!(count != 0, "missing destination extent");
            bytes[within..within + count].copy_from_slice(&data[..count]);
            start += count;
            data = &data[count..];
        }
    }

    #[inline(never)]
    pub(super) fn copy_ascending_loaded(
        &mut self,
        source: usize,
        destination: usize,
        count: usize,
    ) {
        // In forward overlap, stop each block before the first destination
        // byte could alter that block's input.
        let mut scratch = [0; 1024];
        let step = if destination > source {
            scratch.len().min(destination - source)
        } else {
            scratch.len()
        };
        for offset in (0..count).step_by(step) {
            let bytes = &mut scratch[..step.min(count - offset)];
            self.copy_loaded(source + offset, bytes);
            self.write_loaded(destination + offset, bytes);
        }
    }

    /// Split a preexisting borrowed span just before an extent boundary.
    /// Allocate and copy the suffix before changing its original ownership.
    fn split_before(&mut self, ext: usize) {
        let spans = self.spans.get_mut();
        let Some((first, bytes)) = find_span(spans, ext) else {
            return;
        };
        if first == ext {
            return;
        }
        let cut = (ext - first) * EXTENT;
        let mut right = checked_vec(bytes.len() - cut);
        right.extend_from_slice(&bytes[cut..]);
        let left = Rc::get_mut(spans.get_mut(&first).unwrap()).expect("exclusive extent split");
        left.truncate(cut);
        spans.insert(ext, Rc::new(right));
    }

    pub(super) fn view_mut_loaded(&mut self, start: usize, end: usize) -> &mut [u8] {
        if start == end {
            return &mut [];
        }
        let first = start / EXTENT;
        let last = (end - 1) / EXTENT;
        let containing = find_span(self.spans.get_mut(), first)
            .filter(|(base, bytes)| end - base * EXTENT <= bytes.len())
            .map(|(base, _)| base);
        let base = if let Some(base) = containing {
            base
        } else {
            self.split_before(first);
            self.split_before(last + 1);
            let len = self.len.min((last + 1).saturating_mul(EXTENT)) - first * EXTENT;
            let mut joined = checked_vec(len);
            let spans = self.spans.get_mut();
            while let Some(key) = spans.range(first..=last).next().map(|(&key, _)| key) {
                joined.extend_from_slice(&spans.remove(&key).unwrap());
            }
            assert_eq!(joined.len(), len);
            spans.insert(first, Rc::new(joined));
            first
        };
        let bytes = self.spans.get_mut().get_mut(&base).unwrap();
        let base = base * EXTENT;
        &mut Rc::get_mut(bytes).expect("exclusive chunk borrow")[start - base..end - base]
    }

    pub(super) fn evict(&self, ext: usize) -> bool {
        if self
            .readers
            .borrow()
            .iter()
            .any(|pin| (pin.extents.0..=pin.extents.1).contains(&ext))
        {
            return false;
        }
        let mut spans = self.spans.borrow_mut();
        let Some((first, old)) = find_span(&spans, ext) else {
            return false;
        };
        if old.len() <= EXTENT {
            spans.remove(&first);
            return true;
        }
        // A mutable borrow joined these rows. Split the remaining bytes once
        // so a later row eviction can release just that row without copying a
        // shrinking suffix. Disjoint read guards can keep the old span alive.
        let mut rows = Spans::new();
        for (index, bytes) in old.chunks(EXTENT).enumerate() {
            let row = first + index;
            if row != ext {
                let mut storage = checked_vec(bytes.len());
                storage.extend_from_slice(bytes);
                rows.insert(row, Rc::new(storage));
            }
        }
        spans.remove(&first);
        spans.extend(rows);
        true
    }

    pub(super) fn append(&mut self, header: [u8; CHUNK_HEADER], data: &[u8]) {
        let old = self.len;
        let end = old + CHUNK_HEADER + data.len();
        let first = old / EXTENT;
        let mut prepared = Spans::new();
        let mut prefix = &header[..];
        let mut payload = data;
        let mut tail_prefix = &[][..];
        let mut tail_payload = &[][..];
        for ext in first..=(end - 1) / EXTENT {
            let start = ext * EXTENT;
            let size = (end - start).min(EXTENT);
            let used = old.saturating_sub(start);
            let header_len = prefix.len().min(size - used);
            let payload_len = size - used - header_len;
            let (head, rest) = prefix.split_at(header_len);
            prefix = rest;
            let (body, rest) = payload.split_at(payload_len);
            payload = rest;
            if used == 0 {
                let mut row = checked_vec(size);
                row.extend_from_slice(head);
                row.extend_from_slice(body);
                prepared.insert(ext, Rc::new(row));
            } else {
                tail_prefix = head;
                tail_payload = body;
            }
        }
        if old % EXTENT != 0 {
            // A legacy joined borrow may include the tail. Separating it
            // copies at most one row, regardless of the prefix span's size.
            self.split_before(first);
            let tail = Rc::get_mut(self.spans.get_mut().get_mut(&first).unwrap())
                .expect("exclusive chunk append");
            let needed = tail.len() + tail_prefix.len() + tail_payload.len();
            if tail.capacity() < needed {
                // Reserve geometrically, up to a single extent. Stage every
                // new row and reserve the tail before extending its bytes.
                let capacity = needed.max(tail.capacity().saturating_mul(2).min(EXTENT));
                if tail.try_reserve_exact(capacity - tail.len()).is_err() {
                    host_allocation_failed();
                }
            }
            tail.extend_from_slice(tail_prefix);
            tail.extend_from_slice(tail_payload);
        }
        self.spans.get_mut().extend(prepared);
        self.len = end;
    }

    pub(super) fn install_rows(
        &mut self,
        len: usize,
        rows: std::collections::BTreeMap<usize, Vec<u8>>,
    ) {
        let end = len.div_ceil(EXTENT);
        let spans = self.spans.get_mut();
        // If the final span crosses the new tail, reserve its retained
        // prefix once, before the first mutation. Do not keep a large old
        // allocation alive merely to retain its short prefix.
        let truncated = end
            .checked_sub(1)
            .and_then(|last| find_span(spans, last))
            .and_then(|(first, bytes)| {
                let keep = len - first * EXTENT;
                (keep < bytes.len()).then(|| (first, keep, checked_vec(keep)))
            });
        // Replace complete rows in place when they already have storage.
        // Splitting a joined span at each changed row would repeatedly
        // copy its shrinking suffix, including rows that will be replaced.
        for (ext, row) in rows {
            if let Some((first, _)) = find_span(spans, ext) {
                let start = (ext - first) * EXTENT;
                let bytes = Rc::get_mut(spans.get_mut(&first).unwrap())
                    .expect("exclusive chunk compaction");
                bytes[start..start + row.len()].copy_from_slice(&row);
            } else {
                spans.insert(ext, Rc::new(row));
            }
        }
        if let Some((first, keep, mut prefix)) = truncated {
            prefix.extend_from_slice(&spans[&first][..keep]);
            spans.insert(first, Rc::new(prefix));
        }
        spans.split_off(&end);
        self.len = len;
    }

    pub(super) fn replace_rows(
        &mut self,
        len: usize,
        rows: std::collections::BTreeMap<usize, Vec<u8>>,
    ) {
        *self.spans.get_mut() = rows
            .into_iter()
            .map(|(ext, bytes)| (ext, Rc::new(bytes)))
            .collect();
        self.len = len;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Source {
        len: usize,
        reads: Cell<usize>,
    }

    impl PageSource for Source {
        fn slot_page(&self, _: u32) -> Vec<Slot> {
            unreachable!()
        }

        fn chunk_extent(&self, ext: u32) -> Vec<u8> {
            self.reads.set(self.reads.get() + 1);
            vec![ext as u8; (self.len - ext as usize * EXTENT).min(EXTENT)]
        }
    }

    #[test]
    fn small_appends_keep_one_tail_and_reserve_geometrically() {
        let len = 37;
        let source = Rc::new(Source {
            len,
            reads: Cell::new(0),
        });
        let mut sparse = SparseChunks::new(len, source.clone());
        assert!(sparse.spans.get_mut().is_empty());
        sparse.ensure_range(0, len);
        let row = Rc::as_ptr(&sparse.spans.get_mut()[&0]);
        let mut previous_capacity = len;
        let mut reserves = 0;
        for _ in 0..4096 {
            sparse.append(1u32.to_le_bytes(), &[7]);
            let spans = sparse.spans.get_mut();
            assert_eq!(spans.len(), 1);
            let tail = &spans[&0];
            assert_eq!(Rc::as_ptr(tail), row);
            assert!(tail.capacity() <= EXTENT);
            if tail.capacity() != previous_capacity {
                reserves += 1;
                previous_capacity = tail.capacity();
            }
        }
        assert!(reserves <= 10, "unexpected reserves: {reserves}");
        assert_eq!(source.reads.get(), 1);
        assert_eq!(sparse.len, len + 4096 * (CHUNK_HEADER + 1));
        assert_eq!(&sparse.spans.get_mut()[&0][..len], &[0; 37]);
    }

    #[test]
    fn evicting_a_joined_span_only_splits_its_neighbors_once() {
        let len = 16 * EXTENT;
        let source = Rc::new(Source {
            len,
            reads: Cell::new(0),
        });
        let mut sparse = SparseChunks::new(len, source);
        sparse.ensure_range(0, len);
        sparse.view_mut_loaded(0, len)[0] = 44;
        assert_eq!(sparse.spans.get_mut().len(), 1);
        assert!(sparse.evict(1));
        let spans = sparse.spans.get_mut();
        assert_eq!(spans.len(), 15);
        assert!(spans.values().all(|row| row.len() == EXTENT));
        let last = Rc::as_ptr(&spans[&15]);
        for ext in 2..15 {
            assert!(sparse.evict(ext));
            assert_eq!(Rc::as_ptr(&sparse.spans.get_mut()[&15]), last);
        }
        assert_eq!(sparse.spans.get_mut()[&0][0], 44);
        assert_eq!(sparse.spans.get_mut()[&15][EXTENT - 1], 15);
    }

    #[test]
    fn final_partial_extent_joins_and_evicts_without_dense_top_address_storage() {
        let len = u32::MAX as usize - 1;
        let start = (len / EXTENT) * EXTENT - 1;
        let source = Rc::new(Source {
            len,
            reads: Cell::new(0),
        });
        let mut sparse = SparseChunks::new(len, source.clone());
        sparse.ensure_range(start, len);
        assert_eq!(source.reads.get(), 2);
        let view = sparse.view_mut_loaded(start, len);
        view[0] = 7;
        view[len - start - 1] = 9;
        assert_eq!(sparse.spans.get_mut().len(), 1);
        assert!(sparse.evict(len / EXTENT - 1));
        assert_eq!(sparse.spans.get_mut().len(), 1);
        assert_eq!(&*sparse.view(len - 1, len), &[9]);
    }

    #[test]
    fn repeated_resident_reads_reuse_the_active_pin_storage() {
        let source = Rc::new(Source {
            len: 2 * EXTENT,
            reads: Cell::new(0),
        });
        let sparse = SparseChunks::new(source.len, source.clone());
        drop(sparse.view(0, 1));
        let (data, capacity) = {
            let pins = sparse.readers.borrow();
            (pins.as_ptr(), pins.capacity())
        };
        for _ in 0..4096 {
            let a = sparse.view(0, 1);
            let b = sparse.view(0, 1);
            assert_eq!(sparse.readers.borrow()[0].count, 2);
            drop((a, b));
            let pins = sparse.readers.borrow();
            assert!(pins.is_empty());
            assert_eq!(pins.as_ptr(), data);
            assert_eq!(pins.capacity(), capacity);
        }
        assert_eq!(source.reads.get(), 1);
    }

    #[test]
    fn regional_row_install_preserves_joined_storage_in_place() {
        let joined_rows = 32;
        let len = (joined_rows + 1) * EXTENT;
        let source = Rc::new(Source {
            len,
            reads: Cell::new(0),
        });
        let mut sparse = SparseChunks::new(len, source.clone());
        sparse.ensure_range(0, joined_rows * EXTENT);
        sparse.view_mut_loaded(0, joined_rows * EXTENT);
        let original = &sparse.spans.get_mut()[&0];
        let owner = Rc::as_ptr(original);
        let data = original.as_ptr();
        let capacity = original.capacity();

        // Install adjacent and sparse changed rows, including one cold
        // row. The joined allocation is kept, and old rows are untouched
        // outside the requested writes.
        let changed: Vec<_> = (1..joined_rows - 1)
            .filter(|ext| ext % 5 != 0)
            .chain([joined_rows])
            .collect();
        sparse.install_rows(
            len,
            changed.iter().map(|&ext| (ext, vec![99; EXTENT])).collect(),
        );
        let spans = sparse.spans.get_mut();
        assert_eq!(spans.len(), 2);
        assert_eq!(Rc::as_ptr(&spans[&0]), owner);
        assert_eq!(spans[&0].as_ptr(), data);
        assert_eq!(spans[&0].capacity(), capacity);
        assert_eq!(spans[&joined_rows].capacity(), EXTENT);
        assert_eq!(source.reads.get(), joined_rows);
        for ext in 0..=joined_rows {
            let expected = if changed.contains(&ext) {
                99
            } else {
                ext as u8
            };
            assert!(sparse
                .view(ext * EXTENT, (ext + 1) * EXTENT)
                .iter()
                .all(|&v| v == expected));
        }

        // A truncating collection reserves only the final size of the
        // retained prefix and keeps its newly written last row.
        let short = 3 * EXTENT + 21;
        sparse.install_rows(short, [(3, vec![77; 21])].into_iter().collect());
        let spans = sparse.spans.get_mut();
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[&0].capacity(), short);
        assert_eq!(&spans[&0][3 * EXTENT..], &[77; 21]);
        assert_eq!(sparse.len, short);
        assert_eq!(source.reads.get(), joined_rows);
    }

    #[test]
    fn span_lookup_refuses_an_out_of_range_extent_without_overflow() {
        let spans = [(0, Rc::new(vec![0; EXTENT]))].into_iter().collect();
        assert!(find_span(&spans, 0).is_some());
        assert!(find_span(&spans, 1).is_none());
        assert!(find_span(&spans, usize::MAX.div_ceil(EXTENT)).is_none());
        assert!(find_span(&spans, usize::MAX).is_none());
    }
}
