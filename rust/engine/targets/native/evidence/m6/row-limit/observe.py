from pathlib import Path

# Diagnostic only, no limit or arithmetic changes. Applies to both arms.
p = Path("rust/engine/ironhorse-snapshot/src/mutable_map.rs")
source = p.read_text()
before = """        if slots.records().len() > 2_048
"""
assert source.count(before) == 1
s = '''        if request.transaction.as_slice() == [2] {
            let slot_page_bytes: usize = batch.slot_pages.iter().map(|(_, bytes)| bytes.len()).sum();
            let chunk_bytes: usize = batch.chunk_extents.iter().map(|(_, bytes)| bytes.len()).sum();
            let free_bytes: usize = batch.free_segs.iter().map(|(_, bytes)| bytes.len()).sum();
            let edge_bytes: usize = batch.page_edges.iter().map(|(_, edges)| 4 * edges.len()).sum();
            let record_target_bytes: usize = slots.records().iter().map(|record| 4 * record.targets.len()).sum();
            eprintln!("exact-write-set slots={} pages={} page_bytes={slot_page_bytes} chunk_extents={} chunk_bytes={chunk_bytes} free_segments={} free_bytes={free_bytes} small_bytes={small_bytes} page_edge_bytes={edge_bytes} record_target_bytes={record_target_bytes} gate_heap_bytes={heap_bytes} journal_bytes={journal_bytes} map_deltas={}",
                slots.records().len(), batch.slot_pages.len(), batch.chunk_extents.len(), batch.free_segs.len(), deltas.len());
        }
'''
p.write_text(source.replace(before, s + before))
