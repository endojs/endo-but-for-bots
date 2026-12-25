use crate::{parse_symbols, ChunkArena, ChunkOffset, Interp, PageSource, Slot, CHUNK_EXTENT_BYTES};
use std::cell::RefCell;
use std::rc::Rc;

struct Source {
    bytes: Vec<u8>,
    reads: RefCell<Vec<u32>>,
}
impl PageSource for Source {
    fn slot_page(&self, _: u32) -> Vec<Slot> {
        panic!("chunk-only fixture");
    }

    fn chunk_extent(&self, ext: u32) -> Vec<u8> {
        self.reads.borrow_mut().push(ext);
        let extent = CHUNK_EXTENT_BYTES as usize;
        let start = ext as usize * extent;
        self.bytes[start..(start + extent).min(self.bytes.len())].to_vec()
    }
}

fn run_script(machine: &mut Interp, source: &str) {
    let (code, symbols) = ironhorse_compile::compile_atoms(source).unwrap();
    let names = parse_symbols(&symbols);
    let code = if machine.program_symbol_names().is_empty() {
        machine.link_intrinsics(&names);
        code
    } else {
        machine.relink_crank(&code, &names).unwrap()
    };
    let outcome = machine.run(&code);
    assert!(outcome.completed, "{source}: {:?}", outcome.halt);
    assert_eq!(outcome.result, "0", "{source}");
}

// req: IH-NATIVE-CHECKPOINT-1
// req: IH-RECOVERY-HEAP-1
#[test]
fn restored_buffer_native_writes_dirty_only_destination_extents() {
    let extent = CHUNK_EXTENT_BYTES as usize;
    let length = extent * 8;
    let mut machine = Interp::new();
    run_script(
        &mut machine,
        &format!("var bytes = new Uint8Array({length}); bytes[0] = 21; bytes[1] = 22; 0;"),
    );
    let backing = machine
        .array_buffers_snapshot()
        .into_iter()
        .find(|&(_, _, bytes, _, _)| bytes as usize == length)
        .map(|(_, offset, _, _, _)| ChunkOffset(offset))
        .expect("retained Uint8Array backing");
    let base = backing.0 as usize;
    let last = base + length - 1;
    let first_interior_extent = base.div_ceil(extent) as u32;
    let end_interior_extent = ((base + length) / extent) as u32;
    // Rebuild the chunk arena the way eager restore does. Code linking and
    // temporary guest allocations may touch the fringes of the backing, so
    // check the wholly retained extents separately from the endpoint bytes.
    machine.chunks = ChunkArena::from_image(machine.chunks.raw_vec());
    assert!(machine.chunks.dirty_extents().is_empty());

    let boundary = base.div_ceil(extent) * extent + 2 * extent;
    let crossing = boundary - base - 1;
    let far = crossing + extent + 20;
    let cases = [
        (
            "bytes[bytes.length - 1] = 11; 0;".to_string(),
            length - 1,
            vec![0, 11],
            (last / extent) as u32..(last / extent + 1) as u32,
        ),
        (
            format!("new DataView(bytes.buffer).setUint16({crossing}, 0xbeef); 0;"),
            crossing,
            vec![0, 0xbe, 0xef, 0],
            (boundary / extent - 1) as u32..(boundary / extent + 1) as u32,
        ),
        (
            format!("bytes.fill(7, {far}, {}); 0;", far + 2),
            far,
            vec![0, 7, 7, 0],
            ((base + far) / extent) as u32..((base + far) / extent + 1) as u32,
        ),
        (
            format!("bytes.copyWithin({}, 0, 2); 0;", far + 4),
            far + 4,
            vec![0, 21, 22, 0],
            ((base + far) / extent) as u32..((base + far) / extent + 1) as u32,
        ),
        (
            format!("bytes.set(new Uint8Array([9, 8]), {}); 0;", far + 8),
            far + 8,
            vec![0, 9, 8, 0],
            ((base + far) / extent) as u32..((base + far) / extent + 1) as u32,
        ),
        (
            format!(
                "bytes.subarray({}, {}).setFromHex('0102'); 0;",
                far + 12,
                far + 14
            ),
            far + 12,
            vec![0, 1, 2, 0],
            ((base + far) / extent) as u32..((base + far) / extent + 1) as u32,
        ),
    ];
    for (source, offset, expected, touched) in cases {
        machine.chunks.clear_dirty();
        run_script(&mut machine, &source);
        let dirty = machine.chunks.dirty_extents();
        assert!(
            touched.clone().all(|ext| dirty.contains(&ext)),
            "{source}: expected {touched:?} in {dirty:?}"
        );
        let interior = first_interior_extent..end_interior_extent;
        assert_eq!(
            dirty
                .into_iter()
                .filter(|ext| interior.contains(ext))
                .collect::<Vec<_>>(),
            touched
                .filter(|ext| interior.contains(ext))
                .collect::<Vec<_>>(),
            "{source}"
        );
        let bytes = machine.chunks.payload(backing);
        assert_eq!(
            &bytes[offset - 1..offset - 1 + expected.len()],
            expected,
            "{source}"
        );
        assert_eq!(&bytes[..2], [21, 22], "{source}");
    }
}

// req: IH-NATIVE-CHECKPOINT-1
#[test]
fn buffer_forward_copy_keeps_overlap_order_and_dirties_only_its_destination() {
    let extent = CHUNK_EXTENT_BYTES as usize;
    let mut chunks = ChunkArena::new();
    let backing = chunks.alloc(&vec![1; extent * 4]);
    let first = extent - 4 - 4;
    let later = extent * 3;
    chunks
        .payload_range_mut(backing, first..first + 4)
        .copy_from_slice(&[2, 3, 4, 5]);
    chunks.clear_dirty();

    chunks.copy_payload_forward(backing, first..first + 4, later);
    assert_eq!(chunks.dirty_extents(), [3]);
    assert_eq!(
        &chunks.payload(backing)[later - 1..later + 5],
        [1, 2, 3, 4, 5, 1]
    );

    chunks.clear_dirty();
    chunks.copy_payload_forward(backing, later..later + 3, later + 1);
    assert_eq!(chunks.dirty_extents(), [3]);
    assert_eq!(
        &chunks.payload(backing)[later - 1..later + 5],
        [1, 2, 2, 2, 2, 1]
    );
}

// req: IH-NATIVE-CHECKPOINT-1
// req: IH-RECOVERY-HEAP-1
#[test]
fn lazy_buffer_checkpoint_preserves_bytes_beside_boundary_write() {
    let extent = CHUNK_EXTENT_BYTES as usize;
    let length = extent * 8;
    let mut machine = Interp::new();
    run_script(
        &mut machine,
        &format!("var buffer = new ArrayBuffer({length}); var view = new DataView(buffer); 0;"),
    );
    let backing = machine
        .array_buffers_snapshot()
        .into_iter()
        .find(|&(_, _, bytes, _, _)| bytes as usize == length)
        .map(|(_, offset, _, _, _)| ChunkOffset(offset))
        .expect("retained DataView backing");
    let base = backing.0 as usize;
    let first_interior = base.div_ceil(extent);
    let interior = first_interior as u32..((base + length) / extent) as u32;
    let boundary_extent = first_interior + 2;
    let crossing = boundary_extent * extent - base - 1;
    let touched = [(boundary_extent - 1) as u32, boundary_extent as u32];
    let (code, symbols) =
        ironhorse_compile::compile_atoms(&format!("view.setUint16({crossing}, 0xbeef); 0;"))
            .unwrap();
    let code = machine
        .relink_crank(&code, &parse_symbols(&symbols))
        .unwrap();

    // Every untouched payload byte is distinguishable from a cold placeholder.
    machine.chunks.slice_mut(backing, length).fill(0x5a);
    let source = Rc::new(Source {
        bytes: machine.chunks.raw_vec(),
        reads: RefCell::new(Vec::new()),
    });
    machine.chunks = ChunkArena::lazy_from_parts(source.bytes.len(), source.clone());
    assert_eq!(machine.chunks.resident_extent_count(), 0);

    let outcome = machine.run(&code);
    assert!(outcome.completed, "{:?}", outcome.halt);
    assert_eq!(outcome.result, "0");
    let dirty = machine.chunks.dirty_extents();
    assert_eq!(
        dirty
            .iter()
            .copied()
            .filter(|ext| interior.contains(ext))
            .collect::<Vec<_>>(),
        touched
    );
    // Check faults before collecting checkpoint bytes, which can fault lazily too.
    assert_eq!(
        source
            .reads
            .borrow()
            .iter()
            .copied()
            .filter(|ext| interior.contains(ext))
            .collect::<Vec<_>>(),
        touched
    );

    // Replay only the dirty rows over the stored image and reopen it cold.
    let mut checkpoint = source.bytes.clone();
    checkpoint.resize(machine.chunks.byte_size(), 0);
    for ext in dirty {
        let bytes = machine.chunks.extent_bytes(ext);
        let start = ext as usize * extent;
        checkpoint[start..start + bytes.len()].copy_from_slice(&bytes);
    }
    let reopened = ChunkArena::lazy_from_parts(
        checkpoint.len(),
        Rc::new(Source {
            bytes: checkpoint,
            reads: RefCell::new(Vec::new()),
        }),
    );
    let bytes = reopened.payload(backing);
    assert_eq!(&bytes[crossing..crossing + 2], [0xbe, 0xef]);
    assert!(
        bytes[..crossing]
            .iter()
            .chain(&bytes[crossing + 2..])
            .all(|&byte| byte == 0x5a),
        "checkpoint changed bytes outside the DataView write"
    );
}

// req: IH-NATIVE-CHECKPOINT-1
// req: IH-RECOVERY-WAKE-1
#[test]
fn lazy_view_reads_fault_only_intersecting_interior_extents() {
    let extent = CHUNK_EXTENT_BYTES as usize;
    let length = 9 * extent;
    for operation in [
        "number", "bigint", "decimal", "dataview", "wide", "copy", "slice",
    ] {
        let mut machine = Interp::new();
        run_script(
            &mut machine,
            &format!(
                "var buf = new ArrayBuffer({length}); var view = new DataView(buf, 8);
                 var bytes = new Uint8Array(buf, 8); var ints = new BigUint64Array(buf, 8); 0;"
            ),
        );
        let backing = machine
            .array_buffers_snapshot()
            .into_iter()
            .find(|&(_, _, bytes, _, _)| bytes as usize == length)
            .map(|(_, offset, _, _, _)| ChunkOffset(offset))
            .unwrap();
        let base = backing.0 as usize;
        let interior = base.div_ceil(extent) as u32..((base + length) / extent) as u32;
        // Force both DataView loads across a boundary. Typed arrays instead need
        // aligned offsets into their backing, regardless of its arena placement.
        let crossing = (base.div_ceil(extent) + 3) * extent - base - 1;
        let start = match operation {
            "dataview" | "wide" | "copy" | "slice" => crossing,
            _ => 5 * extent + 8,
        };
        let index = start - 8;
        let word = index / 8;
        let (expression, width) = match operation {
            "number" => (format!("bytes[{index}] === 1"), 1),
            "bigint" => (format!("ints[{word}] === 0x0807060504030201n"), 8),
            "decimal" => (
                format!(
                    "ints.subarray({word}, {}).join() === '578437695752307201'",
                    word + 1
                ),
                8,
            ),
            "dataview" => (format!("view.getUint16({index}) === 0x0102"), 2),
            "wide" => (
                format!("view.getBigUint64({index}, true) === 0x0807060504030201n"),
                8,
            ),
            "copy" => (
                format!(
                    "bytes.copyWithin({}, {index}, {}); bytes[{}] === 4 && bytes[{}] === 1",
                    index + 1,
                    index + 4,
                    index + 4,
                    index + 1
                ),
                5,
            ),
            "slice" => (
                format!("bytes.slice({index}, {}).join() === '1,2,3,4'", index + 4),
                4,
            ),
            _ => unreachable!(),
        };
        machine
            .chunks
            .payload_range_mut(backing, start..start + 8)
            .copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
        let source = Rc::new(Source {
            bytes: machine.chunks.raw_vec(),
            reads: RefCell::new(Vec::new()),
        });
        machine.chunks = ChunkArena::lazy_from_parts(source.bytes.len(), source.clone());
        run_script(&mut machine, &format!("{expression} ? 0 : 1;"));
        let mut actual: Vec<_> = source
            .reads
            .borrow()
            .iter()
            .copied()
            .filter(|ext| interior.contains(ext))
            .collect();
        actual.sort_unstable();
        let expected =
            ((base + start) / extent) as u32..=((base + start + width - 1) / extent) as u32;
        assert_eq!(actual, expected.collect::<Vec<_>>(), "{operation}");
    }
}
