//! Guest buffer operations on a short nonzero view of a cold 100 MiB backing.
use super::*;
use crate::value::{ChunkOffset, CHUNK_EXTENT_BYTES, SLOTS_PER_PAGE};
use crate::{BackingCommitAuthority, PageSource};
use std::{cell::RefCell, collections::BTreeSet};

const EXTENT: usize = CHUNK_EXTENT_BYTES as usize;
const LENGTH: usize = 100 * 1024 * 1024;
const BYTES: [u8; 10] = [99, 10, 20, 30, 40, 50, 60, 70, 80, 77];

struct Backing {
    slots: Vec<Slot>,
    prefix: Vec<u8>,
    len: usize,
    pattern_start: usize,
    reads: RefCell<BTreeSet<u32>>,
}

impl PageSource for Backing {
    fn slot_page(&self, page: u32) -> Vec<Slot> {
        let start = (page * SLOTS_PER_PAGE) as usize;
        self.slots[start..(start + SLOTS_PER_PAGE as usize).min(self.slots.len())].to_vec()
    }

    fn supports_slot_records(&self) -> bool {
        true
    }

    fn slot_record(&self, index: u32) -> Slot {
        self.slots[index as usize]
    }

    fn has_no_reusable_chunks(&self) -> bool {
        true
    }

    fn chunk_extent(&self, extent: u32) -> Vec<u8> {
        self.reads.borrow_mut().insert(extent);
        let start = extent as usize * EXTENT;
        let end = (start + EXTENT).min(self.len);
        let mut bytes = vec![0; end - start];
        if start < self.prefix.len() {
            let limit = end.min(self.prefix.len());
            bytes[..limit - start].copy_from_slice(&self.prefix[start..limit]);
        }
        for (offset, byte) in BYTES.into_iter().enumerate() {
            if let Some(index) = (self.pattern_start + offset)
                .checked_sub(start)
                .filter(|&index| index < bytes.len())
            {
                bytes[index] = byte;
            }
        }
        bytes
    }
}

const SCRIPT: &str = r#"'use strict';
    const view = new Uint8Array(backingBuffer, backingOffset, 8);
    const data = new DataView(backingBuffer, backingOffset, 8);
    if (data.getUint32(1) !== 0x141e2832 ||
        data.getUint32(1, true) !== 0x32281e14) throw 1;
    view.set(view.subarray(0, 5), 2);
    if (view[2] !== 10 || view[6] !== 50) throw 2;
    view.copyWithin(0, 2, 7);
    if (view[0] !== 10 || view[4] !== 50 || view[7] !== 80) throw 3;
    view.set(view.subarray(2, 7), 0);
    if (view[0] !== 30 || view[2] !== 50 || view[4] !== 50) throw 4;
    view.copyWithin(2, 0, 5);
    if (view[2] !== 30 || view[4] !== 50 || view[6] !== 50) throw 5;
    view.reverse();
    data.setUint32(1, 0x11223344, true);
    if (view[0] !== 80 || view[1] !== 68 || view[4] !== 17 || view[7] !== 30) throw 6;
    const priorBits = data.getUint32(2, true);
    const nanBytes = new Uint8Array([1, 0, 192, 127]);
    const nanView = new Float32Array(backingBuffer, backingOffset + 2, 1);
    nanView.set(new Float32Array(nanBytes.buffer));
    if (data.getUint32(2, true) !== 0x7fc00001) throw 7;
    data.setUint32(2, priorBits, true);
    const copied = new Uint8Array(backingBuffer.slice(backingOffset, backingOffset + 8));
    if (copied[0] !== 80 || copied[1] !== 68 || copied[7] !== 30) throw 8;
    class Source extends Uint8Array {
        static get [Symbol.species]() {
            return function () { return new Uint8Array(backingBuffer, backingOffset + 2, 6); };
        }
    }
    new Source(backingBuffer, backingOffset, 8).slice(0, 6);
    emit(view);
"#;

struct Attached {
    vm: Interp,
    authority: BackingCommitAuthority,
    source: Rc<Backing>,
    payload: usize,
    selected: usize,
}

fn attach(names: &[SymbolName], cross_extent: bool) -> Attached {
    let mut vm = Interp::new();
    vm.link_intrinsics(names);
    vm.install_native_delivery_emit(7).unwrap();
    let buffer = vm.alloc_array_buffer(0).unwrap();
    // Add a valid padding block so the large buffer's four-byte header
    // straddles the boundary. The selected bytes are far from that header.
    let mut prefix = vm.chunks.raw_vec();
    let header = EXTENT - 2;
    let padding = header - prefix.len() - 4;
    prefix.extend_from_slice(&(padding as u32).to_le_bytes());
    prefix.resize(header, 0);
    prefix.extend_from_slice(&(LENGTH as u32).to_le_bytes());
    let payload = prefix.len();
    let len = payload + LENGTH;
    let boundary = (len / EXTENT - 1) * EXTENT;
    let selected = boundary - if cross_extent { 4 } else { 16 };
    let data = vm.array_buffers.get_mut(&buffer).unwrap();
    data.data = ChunkOffset(payload as u32);
    data.length = LENGTH as u32;
    let buffer_id = vm.symbol_ids.get("backingBuffer").copied().unwrap();
    let offset_id = vm.symbol_ids.get("backingOffset").copied().unwrap();
    vm.create_global_property(buffer_id, (Kind::Reference, Payload::Reference(buffer)));
    vm.create_global_property(
        offset_id,
        (Kind::Integer, Payload::Integer((selected - payload) as i32)),
    );
    let source = Rc::new(Backing {
        slots: vm.slots.records(),
        prefix,
        len,
        pattern_start: selected - 1,
        reads: RefCell::default(),
    });
    let (slots, chunks, authority) = BackingCommitAuthority::lazy_arenas(
        vm.slots.capacity(),
        vm.slots.free_list().to_vec(),
        vm.slots.live_count(),
        len,
        source.clone(),
    )
    .unwrap();
    vm.slots = slots;
    vm.chunks = chunks;
    Attached {
        vm,
        authority,
        source,
        payload,
        selected,
    }
}

#[test]
fn short_buffer_views_fault_only_the_header_and_selected_ranges() {
    let (code, names) = ironhorse_compile::compile_atoms(SCRIPT).unwrap();
    let names = crate::parse_symbols(&names);

    let mut receipt = None;
    for cross_extent in [false, true] {
        let Attached {
            mut vm,
            authority,
            source,
            payload,
            selected,
        } = attach(&names, cross_extent);
        let len = source.len;
        let outcome = vm
            .run_indexed_native_delivery(
                &authority,
                &code,
                &names,
                DeliveryLimits {
                    fuel: 1_000_000,
                    max_output_records: 1,
                    max_output_bytes: 8,
                },
                DeliveryControl::default(),
                |_| false,
            )
            .unwrap();
        assert_eq!(outcome.completion, DeliveryCompletion::Return);
        assert_eq!(outcome.outputs[0].bytes, [80, 68, 80, 68, 80, 68, 80, 68]);
        if let Some(expected) = receipt {
            assert_eq!(outcome.receipt, expected);
        }
        receipt = Some(outcome.receipt);
        let actual = source.reads.borrow();
        let selected_extent = (selected / EXTENT) as u32;
        assert!(actual.contains(&selected_extent));
        assert!(actual.contains(&0) && actual.contains(&1));
        let end_extent = ((len - 1) / EXTENT) as u32;
        assert!(
            actual.iter().all(|&extent| {
                [0, 1, selected_extent, (selected_extent + 1), end_extent].contains(&extent)
            }),
            "unexpected extent reads in a short view: {} distinct extents",
            actual.len()
        );
        assert_eq!(actual.contains(&(selected_extent + 1)), cross_extent);
        let guarded = vm
            .chunks
            .payload_range(
                ChunkOffset(payload as u32),
                selected - payload - 1..selected - payload + 9,
            )
            .unwrap();
        assert_eq!(guarded[0], 99);
        assert_eq!(guarded[9], 77);
    }
}

#[test]
fn short_emit_refuses_before_reading_the_selected_cold_extents() {
    let (code, names) = ironhorse_compile::compile_atoms(
        "'use strict'; emit(new Uint8Array(backingBuffer, backingOffset, 8));",
    )
    .unwrap();
    let names = crate::parse_symbols(&names);
    let Attached {
        mut vm,
        authority,
        source,
        selected,
        ..
    } = attach(&names, true);
    let outcome = vm.run_indexed_native_delivery(
        &authority,
        &code,
        &names,
        DeliveryLimits {
            fuel: 1_000_000,
            max_output_records: 1,
            max_output_bytes: 7,
        },
        DeliveryControl::default(),
        |_| false,
    );
    assert!(matches!(
        outcome,
        Err(DeliveryError::Quota {
            resource: DeliveryQuota::OutputBytes,
            limit: 7,
            ..
        }),
    ));
    let actual = source.reads.borrow();
    let first = (selected / EXTENT) as u32;
    assert!(!actual.contains(&first) && !actual.contains(&(first + 1)));
}
