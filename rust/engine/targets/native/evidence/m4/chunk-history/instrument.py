"""Install the probe and optionally add logical work counters to disposable sources."""
from pathlib import Path
import sys

path = Path("rust/engine/ironhorse-vm/src/value.rs")
source = path.read_text()
module = '\n#[cfg(test)]\nmod chunk_history_probe;\n'
if module not in source:
    source += module


def replace(old, new):
    global source
    assert source.count(old) == 1, old
    source = source.replace(old, new)


def before(anchor, operation, indentation=8):
    indent = " " * indentation
    replace(anchor, f"{indent}#[cfg(test)]\n"
            f"{indent}chunk_history_probe::observe(|work| {{ {operation} }});\n"
            + anchor)


if sys.argv[1] == "observed":
    before(
        "        ChunkArena {\n            ceiling: DEFAULT_CHUNK_CEILING,\n"
        "            commit_identity: None,\n            bytes: ChunkBytes::Lazy {",
        "work.placeholder += snapshot_len; work.initialized += 3 * exts;",
    )
    before("            let Some(bit) = resident.get(ext) else {",
           "work.range_visits += 1;", 12)
    before("            let mut v = cell.borrow_mut();\n            v[ext_start..",
           "work.arena_reads += 1; work.arena_bytes += bytes.len();", 12)
    before("                    if resident.get(ext).is_none_or(|bit| bit.get()) {",
           "work.reader_visits += 1;", 20)
    before("                        out[..count].copy_from_slice(&cell.borrow()[start..start + count]);",
           "work.reader_resident += count;", 24)
    replace(
        "                            self.cached = Some((ext, bytes));\n                        }",
        """                            #[cfg(test)]
                            chunk_history_probe::observe(|work| {
                                work.reader_reads += 1;
                                work.reader_bytes += bytes.len();
                            });
                            self.cached = Some((ext, bytes));
                        } else {
                            #[cfg(test)]
                            chunk_history_probe::observe(|work| work.reader_cache += 1);
                        }""",
    )
    before("                let (end, reusable) = reader.block_at(header, self.len());",
           "work.header_blocks += 1;", 16)
    before("        #[cfg(test)]\n        crate::interp::view_work::backing_read(start, end);",
           "work.viewed += end - start;")
    before("        v.extend_from_slice(&(data.len() as u32).to_le_bytes());",
           "work.append_copy += CHUNK_HEADER + data.len();")
    before("        self.view(start, end).to_vec()\n    }\n\n    /// Rebuild a chunk arena",
           "work.export_copy += end - start;")
    before("        self.dirty\n            .iter()\n            .enumerate()\n"
           "            .filter_map(|(e, &d)| if d { Some(e as u32) } else { None })",
           "work.export_scan += self.dirty.len();")
    before("        for (ext, d) in self.dirty.iter_mut().enumerate() {",
           "work.clear_scan += self.dirty.len();")
else:
    assert sys.argv[1] == "baseline"

path.write_text(source)
