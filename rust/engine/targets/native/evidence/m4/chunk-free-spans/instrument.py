"""Count chunks at the legacy nonempty free-index rebuild in a scratch VM."""
from pathlib import Path

path = Path("rust/engine/ironhorse-vm/src/value.rs")
source = path.read_text()


def replace(old, new):
    global source
    assert source.count(old) == 1, old
    source = source.replace(old, new)


def before(anchor, operation, indentation=8):
    indent = " " * indentation
    replace(anchor, f"{indent}#[cfg(test)]\n"
            f"{indent}chunk_free_spans_probe::observe(|work| {{ {operation} }});\n"
            + anchor)


before("            let mut v = cell.borrow_mut();\n            v[ext_start..",
       "work.arena_reads += 1; work.arena_bytes += bytes.len();", 12)
replace(
    "                            self.cached = Some((ext, bytes));\n                        }",
    """                            #[cfg(test)]
                            chunk_free_spans_probe::observe(|work| {
                                work.reader_reads += 1;
                                work.reader_bytes += bytes.len();
                            });
                            self.cached = Some((ext, bytes));
                        } else {
                            #[cfg(test)]
                            chunk_free_spans_probe::observe(|work| work.reader_cache += 1);
                        }""",
)
before("                let (end, reusable) = reader.block_at(header, self.len());",
       "work.header_blocks += 1;", 16)
before("            self.ensure_range_resident(header, changed_end);",
       "work.reuse_bytes += changed_end - header;", 12)
before("        v.extend_from_slice(&(data.len() as u32).to_le_bytes());",
       "work.append_bytes += CHUNK_HEADER + data.len();")
before("        self.view(start, end).to_vec()", "work.export_copy += end - start;")
before("        self.dirty.iter().map(|&ext| ext as u32).collect()",
       "work.export_scan += self.dirty.len();")
path.write_text(source + "\n#[cfg(test)]\nmod chunk_free_spans_probe;\n")
