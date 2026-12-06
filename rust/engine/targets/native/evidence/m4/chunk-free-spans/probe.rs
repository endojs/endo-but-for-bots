use super::*;

const WIDTH: usize = CHUNK_EXTENT_BYTES as usize;
const SELECTED: ChunkOffset = ChunkOffset(4);
const DATA: &[u8; 8] = b"selected";
const WRITE: &[u8; 8] = b"composed";
const NEED: usize = CHUNK_HEADER + WRITE.len();

#[derive(Default)]
pub(super) struct Work {
    pub(super) arena_reads: usize,
    pub(super) arena_bytes: usize,
    pub(super) reader_reads: usize,
    pub(super) reader_bytes: usize,
    pub(super) reader_cache: usize,
    pub(super) header_blocks: usize,
    pub(super) reuse_bytes: usize,
    pub(super) append_bytes: usize,
    pub(super) export_scan: usize,
    pub(super) export_copy: usize,
}

thread_local! {
    static WORK: RefCell<Work> = RefCell::new(Work::default());
}

pub(super) fn observe(operation: impl FnOnce(&mut Work)) {
    WORK.with_borrow_mut(operation);
}

#[derive(Copy, Clone, Debug)]
enum Case {
    Early,
    Late,
    Many,
    Exact,
}

#[derive(Copy, Clone)]
struct Layout {
    extents: usize,
    case: Case,
}

impl Layout {
    fn hole(self, extent: usize) -> Option<usize> {
        match self.case {
            _ if extent == 0 => None,
            Case::Early => (extent == 1).then_some(16),
            Case::Late => (extent == self.extents - 2).then_some(16),
            Case::Many | Case::Exact => Some(match extent {
                1 => 15,
                2 => 32,
                3 | 5 if matches!(self.case, Case::Exact) => 12,
                3 | 5 => 16,
                _ => 24 + extent % 29,
            }),
        }
    }

    fn row(self, extent: u32) -> Vec<u8> {
        let extent = extent as usize;
        assert!(extent < self.extents);
        let mut row = vec![0xa5; WIDTH];
        let put = |row: &mut [u8], at, word: u32| {
            row[at..at + 4].copy_from_slice(&word.to_le_bytes());
        };
        let span = if extent == 0 {
            put(&mut row, 0, DATA.len() as u32);
            row[4..12].copy_from_slice(DATA);
            12
        } else if let Some(span) = self.hole(extent) {
            put(&mut row, 0, u32::MAX);
            put(&mut row, 4, span as u32);
            span
        } else {
            put(&mut row, 0, 12);
            16
        };
        put(&mut row, span, (WIDTH - span - CHUNK_HEADER) as u32);
        row
    }

    fn size(self) -> usize {
        self.extents * WIDTH
    }

    fn resident(self) -> ChunkArena {
        let mut image = Vec::with_capacity(self.size() + 2 * NEED);
        for i in 0..self.extents {
            image.extend(self.row(i as u32));
        }
        let arena = ChunkArena::from_image(image);
        assert_eq!(arena.validate_references(&[SELECTED]), Ok(()));
        arena
    }

    fn eligible(self) -> Vec<(usize, usize)> {
        let mut spans: Vec<_> = (1..self.extents)
            .filter_map(|extent| self.hole(extent).map(|span| (span, extent * WIDTH)))
            .filter(|&(span, _)| span == NEED || span >= NEED + CHUNK_HEADER)
            .collect();
        spans.sort_unstable();
        spans
    }
}

struct Source {
    layout: Layout,
    rows: Cell<usize>,
    bytes: Cell<usize>,
}

impl PageSource for Source {
    fn slot_page(&self, _: u32) -> Vec<Slot> {
        unreachable!()
    }

    fn chunk_extent(&self, extent: u32) -> Vec<u8> {
        let row = self.layout.row(extent);
        self.rows.set(self.rows.get() + 1);
        self.bytes.set(self.bytes.get() + row.len());
        row
    }
}

fn phase<T>(source: &Source, phase: &str, action: impl FnOnce() -> T) -> T {
    source.rows.set(0);
    source.bytes.set(0);
    WORK.with_borrow_mut(|work| *work = Work::default());
    let result = action();
    let work = WORK.with_borrow_mut(std::mem::take);
    let rows = source.rows.get();
    let bytes = source.bytes.get();
    println!(
        "work {phase} headers={} reader_rows={} reader_bytes={} cache_hits={} arena_rows={} arena_bytes={} reuse_bytes={} append_bytes={} export_scan={} export_copy={} source_rows={rows} source_bytes={bytes}",
        work.header_blocks, work.reader_reads, work.reader_bytes, work.reader_cache,
        work.arena_reads, work.arena_bytes, work.reuse_bytes, work.append_bytes,
        work.export_scan, work.export_copy,
    );
    result
}

fn export(arena: &ChunkArena) -> Vec<(u32, Vec<u8>)> {
    arena
        .dirty_extents()
        .into_iter()
        .map(|extent| (extent, arena.extent_bytes(extent)))
        .collect()
}

#[test]
fn nonempty_chunk_free_spans_probe() {
    for mib in [1, 16, 128] {
        for case in [Case::Early, Case::Late, Case::Many, Case::Exact] {
            let layout = Layout {
                extents: mib * 1024 * 1024 / WIDTH,
                case,
            };
            let choices = layout.eligible();
            let (span, header) = choices[0];
            let payload = ChunkOffset((header + CHUNK_HEADER) as u32);
            let warm_header = choices.get(1).map_or(layout.size(), |choice| choice.1);
            let warm_payload = ChunkOffset((warm_header + CHUNK_HEADER) as u32);
            let first_address = choices.iter().map(|choice| choice.1).min().unwrap();
            println!("case mib={mib} layout={case:?} holes={} best_header={header} best_span={span} next_header={warm_header} ceiling_header={first_address}",
                (0..layout.extents).filter(|&extent| layout.hole(extent).is_some()).count());

            let mut resident = layout.resident();
            assert!(resident.can_allocate(WRITE.len()));
            assert_eq!(resident.alloc(WRITE), payload);
            let expected_first = export(&resident);
            assert_eq!(resident.alloc(WRITE), warm_payload);
            let expected_both = export(&resident);
            assert_eq!(
                resident.validate_references(&[SELECTED, payload, warm_payload]),
                Ok(())
            );
            assert_eq!(&*resident.payload(SELECTED), DATA);
            drop(resident);

            let source = Rc::new(Source {
                layout,
                rows: Cell::new(0),
                bytes: Cell::new(0),
            });
            let attach = || ChunkArena::lazy_from_parts(layout.size(), source.clone());
            let mut arena = phase(&source, "attach", attach);
            assert!(phase(&source, "preflight", || arena.can_allocate(WRITE.len())));
            assert_eq!(arena.resident_extent_count(), 0);
            assert!(!arena.known_no_reusable_chunks());
            assert_eq!(
                phase(&source, "allocate-after-preflight", || arena.alloc(WRITE)),
                payload
            );
            assert_eq!(
                phase(&source, "export-first", || export(&arena)),
                expected_first
            );
            assert_eq!(
                phase(&source, "warm-repeat", || arena.alloc(WRITE)),
                warm_payload
            );
            assert_eq!(
                phase(&source, "export-both", || export(&arena)),
                expected_both
            );
            assert_eq!(
                arena.resident_extent_count(),
                if warm_header == layout.size() { 1 } else { 2 }
            );
            assert_eq!(&*arena.payload(SELECTED), DATA);
            drop(arena);

            let mut direct = attach();
            assert_eq!(
                phase(&source, "cold-allocate", || direct.alloc(WRITE)),
                payload
            );
            assert_eq!(export(&direct), expected_first);
            drop(direct);

            if span == 16 {
                // A four-byte remainder is an ordinary dead block, not a marker.
                assert_eq!(&expected_first[0].1[NEED..NEED + CHUNK_HEADER], &[0; 4]);
            }

            let mut limited = attach();
            limited.set_ceiling(first_address + NEED - 1).unwrap();
            assert!(!phase(&source, "ceiling-preflight-refused", || limited
                .can_allocate(WRITE.len())));
            assert!(limited.dirty_extents().is_empty());
            limited.set_ceiling(first_address + NEED).unwrap();
            assert!(phase(&source, "ceiling-preflight-exact", || limited
                .can_allocate(WRITE.len())));
            assert_eq!(
                phase(&source, "address-limit-exclusive", || limited
                    .free_chunk_for(WRITE.len(), first_address + NEED)),
                None,
            );
            assert_eq!(
                phase(&source, "address-limit-next", || limited
                    .free_chunk_for(WRITE.len(), first_address + NEED + 1)),
                Some((first_address, layout.hole(first_address / WIDTH).unwrap())),
            );
            assert_eq!(
                phase(&source, "ceiling-allocate", || limited.alloc(WRITE)).0 as usize,
                first_address + CHUNK_HEADER,
            );
            let expected_ceiling = export(&limited);
            if matches!(case, Case::Many | Case::Exact) {
                assert_eq!(
                    &expected_ceiling[0].1[NEED..NEED + 4],
                    &u32::MAX.to_le_bytes()
                );
                assert_eq!(
                    &expected_ceiling[0].1[NEED + 4..NEED + 8],
                    &20u32.to_le_bytes()
                );
            }
            drop(limited);
            let mut resident = layout.resident();
            resident.set_ceiling(first_address + NEED).unwrap();
            assert!(resident.can_allocate(WRITE.len()));
            assert_eq!(
                resident.alloc(WRITE).0 as usize,
                first_address + CHUNK_HEADER
            );
            assert_eq!(export(&resident), expected_ceiling);
            println!(
                "result oracle=match old_payload_bytes=8 first_dirty={} repeat_dirty={}",
                expected_first.len(),
                expected_both.len()
            );
        }
    }
}
