use super::*;

const WIDTH: usize = CHUNK_EXTENT_BYTES as usize;
const SELECTED: &[u8; 8] = b"selected";
const APPEND_A: &[u8; 8] = b"append-a";
const APPEND_B: &[u8; 8] = b"append-b";
const OFFSET: ChunkOffset = ChunkOffset(4);
const EDITED: &[u8; 8] = b"seXYcted";

#[derive(Default)]
pub(super) struct Work {
    pub(super) placeholder: usize,
    pub(super) initialized: usize,
    pub(super) range_visits: usize,
    pub(super) arena_reads: usize,
    pub(super) arena_bytes: usize,
    pub(super) reader_visits: usize,
    pub(super) reader_reads: usize,
    pub(super) reader_bytes: usize,
    pub(super) reader_resident: usize,
    pub(super) reader_cache: usize,
    pub(super) header_blocks: usize,
    pub(super) viewed: usize,
    pub(super) export_scan: usize,
    pub(super) export_copy: usize,
    pub(super) clear_scan: usize,
    pub(super) append_copy: usize,
}

thread_local! {
    static WORK: RefCell<Work> = RefCell::new(Work::default());
}

pub(super) fn observe(operation: impl FnOnce(&mut Work)) {
    WORK.with_borrow_mut(operation);
}

#[derive(Clone, Copy)]
struct Layout {
    total: usize,
    dense: bool,
}

impl Layout {
    // This computes exactly the requested row. Its output is valid BLOC data:
    // an eight-byte block, a filler to the end of extent zero, and either one
    // block per later extent or one block occupying every later extent.
    fn extent(self, index: u32) -> Vec<u8> {
        let index = index as usize;
        assert!(index * WIDTH < self.total);
        let mut row = vec![0xa5; WIDTH];
        let put_len = |row: &mut [u8], start, len: usize| {
            row[start..start + 4].copy_from_slice(&(len as u32).to_le_bytes());
        };
        if index == 0 {
            put_len(&mut row, 0, SELECTED.len());
            row[4..12].copy_from_slice(SELECTED);
            put_len(&mut row, 12, WIDTH - 16);
        } else if self.dense {
            put_len(&mut row, 0, WIDTH - 4);
        } else if index == 1 {
            put_len(&mut row, 0, self.total - WIDTH - 4);
        }
        row
    }
}

struct Source {
    layout: Layout,
    reads: Cell<usize>,
    bytes: Cell<usize>,
}

impl PageSource for Source {
    fn slot_page(&self, _: u32) -> Vec<Slot> {
        unreachable!("the probe has no slot-page traffic")
    }

    fn chunk_extent(&self, ext: u32) -> Vec<u8> {
        let row = self.layout.extent(ext);
        self.reads.set(self.reads.get() + 1);
        self.bytes.set(self.bytes.get() + row.len());
        row
    }
}

fn phase<T>(source: &Source, name: &str, action: impl FnOnce() -> T) -> T {
    source.reads.set(0);
    source.bytes.set(0);
    WORK.with_borrow_mut(|work| *work = Work::default());
    let result = action();
    let work = WORK.with_borrow_mut(std::mem::take);
    println!(
        "work {name} placeholder={} initialized={} range_visits={} arena_reads={} arena_bytes={} reader_visits={} reader_reads={} reader_bytes={} reader_resident={} reader_cache={} header_blocks={} viewed={} export_scan={} export_copy={} clear_scan={} append_copy={} source_reads={} source_bytes={}",
        work.placeholder, work.initialized, work.range_visits, work.arena_reads, work.arena_bytes,
        work.reader_visits, work.reader_reads, work.reader_bytes, work.reader_resident,
        work.reader_cache, work.header_blocks, work.viewed, work.export_scan, work.export_copy,
        work.clear_scan, work.append_copy, source.reads.get(), source.bytes.get()
    );
    result
}

fn capacity(arena: &ChunkArena) -> usize {
    match &arena.bytes {
        ChunkBytes::Lazy { cell, .. } => cell.borrow().capacity(),
        ChunkBytes::Plain(bytes) => bytes.capacity(),
    }
}

fn edit(arena: &mut ChunkArena) {
    for replacement in [b"AB", b"CD", b"UV", b"XY"] {
        arena
            .payload_range_mut(OFFSET, 2..4)
            .unwrap()
            .copy_from_slice(replacement);
    }
    assert_eq!(&*arena.payload(OFFSET), EDITED);
}

// Mirrors the chunk part of incremental checkpoint export.
fn export(arena: &ChunkArena) -> Vec<(u32, Vec<u8>)> {
    arena
        .dirty_extents()
        .into_iter()
        .map(|extent| (extent, arena.extent_bytes(extent)))
        .collect()
}

fn legacy(layout: Layout) -> ChunkArena {
    let mut image = Vec::with_capacity(layout.total + 24);
    for row in 0..(layout.total / WIDTH) as u32 {
        image.extend(layout.extent(row));
    }
    let arena = ChunkArena::from_image(image);
    assert_eq!(arena.validate_references(&[OFFSET]), Ok(()));
    // An interior pointer cannot pass the legacy full-chain validation.
    assert!(arena
        .validate_references(&[ChunkOffset(OFFSET.0 + 1)])
        .is_err());
    arena
}

#[test]
fn chunk_history_probe() {
    for mib in [1, 16, 128] {
        for dense in [false, true] {
            let layout = Layout {
                total: mib * 1024 * 1024,
                dense,
            };
            println!(
                "case mib={mib} geometry={}",
                if dense { "dense" } else { "sparse" }
            );
            let source = Rc::new(Source {
                layout,
                reads: Cell::new(0),
                bytes: Cell::new(0),
            });
            let attach = || ChunkArena::lazy_from_parts(layout.total, source.clone());

            let mut arena = phase(&source, "attach-edit", attach);
            let initial_capacity = capacity(&arena);
            assert!(phase(&source, "clean-export", || export(&arena)).is_empty());
            phase(&source, "read-cold", || {
                assert_eq!(&*arena.payload(OFFSET), SELECTED)
            });
            phase(&source, "read-warm", || {
                assert_eq!(&*arena.payload(OFFSET), SELECTED)
            });
            phase(&source, "write-repeat", || edit(&mut arena));
            let edited = phase(&source, "edit-export", || export(&arena));
            phase(&source, "edit-clear", || {
                arena.clear_dirty_after_commit(true)
            });
            assert!(phase(&source, "cleared-export", || export(&arena)).is_empty());
            phase(&source, "edit-close", || drop(arena));

            let mut arena = phase(&source, "attach-alloc", attach);
            let first = phase(&source, "alloc-first", || arena.alloc(APPEND_A));
            let grown_capacity = capacity(&arena);
            let second = phase(&source, "alloc-second", || arena.alloc(APPEND_B));
            let appended = phase(&source, "alloc-export", || export(&arena));
            phase(&source, "alloc-close", || drop(arena));

            let mut oracle = legacy(layout);
            edit(&mut oracle);
            assert_eq!(export(&oracle), edited);
            assert_eq!(edited[0].0, 0);
            drop(oracle);
            let mut oracle = legacy(layout);
            assert_eq!(oracle.alloc(APPEND_A), first);
            assert_eq!(oracle.alloc(APPEND_B), second);
            assert_eq!(oracle.validate_references(&[OFFSET, first, second]), Ok(()));
            assert_eq!(export(&oracle), appended);
            assert_eq!(&*oracle.payload(first), APPEND_A);
            assert_eq!(&*oracle.payload(second), APPEND_B);
            assert_eq!(appended[0].0 as usize, layout.total / WIDTH);
            println!(
                "result selected={} edit_payload={} append_payload={} append_first={} append_second={} edit_export={} append_export={} initial_capacity={initial_capacity} grown_capacity={grown_capacity}",
                SELECTED.len(), EDITED.len(), APPEND_A.len() + APPEND_B.len(), first.0, second.0,
                edited[0].1.len(), appended[0].1.len(),
            );
        }
    }
}
