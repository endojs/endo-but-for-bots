"""Specialize the original raw chunk-history probe for aligned append."""
from pathlib import Path
import sys

source = Path(sys.argv[1]).read_text()
changes = [
    ("    layout: Layout,\n    reads:", "    layout: Layout,\n    hint: bool,\n    reads:"),
    ("    fn chunk_extent(&self,", "    fn has_no_reusable_chunks(&self) -> bool { self.hint }\n\n    fn chunk_extent(&self,"),
    ("for mib in [1, 16, 128]", "for mib in [128]"),
    ("for dense in [false, true]", "for (dense, hint) in [(false, false), (false, true), (true, false), (true, true)]"),
    ('case mib={mib} geometry={}', 'case mib={mib} geometry={} hint={hint}'),
    ("                layout,\n                reads:", "                layout,\n                hint,\n                reads:"),
    (
        "            let grown_capacity = capacity(&arena);",
        """            let grown_capacity = capacity(&arena);
            let ChunkBytes::Lazy { resident, .. } = &arena.bytes else { unreachable!() };
            let tail_resident = resident.last().unwrap().get();
            println!("tail resident={tail_resident}");""",
    ),
]
for before, after in changes:
    assert source.count(before) == 1, before
    source = source.replace(before, after)
Path("rust/engine/ironhorse-vm/src/value/chunk_history_probe.rs").write_text(source)
