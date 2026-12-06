"""Add non-mutating ownership observations to a pinned disposable candidate."""
from pathlib import Path
import sys

fixture = Path(sys.argv[1])
value = Path("rust/engine/ironhorse-vm/src/value.rs")
sparse = value.with_name("value") / "sparse_chunks.rs"


def replace_once(text, anchor, replacement):
    assert text.count(anchor) == 1, anchor
    return text.replace(anchor, replacement)


source = sparse.read_text()
source = replace_once(
    source,
    "fn checked_vec(len: usize) -> Vec<u8> {",
    """thread_local! {
    static SPARSE_PROBE_SCRATCH: Cell<(usize, usize)> = const { Cell::new((0, 0)) };
}

fn sparse_probe_allocation_request(capacity: usize) {
    SPARSE_PROBE_SCRATCH.with(|sample| {
        let (total, maximum) = sample.get();
        sample.set((total + capacity, maximum.max(capacity)));
    });
}

fn checked_vec(len: usize) -> Vec<u8> {""",
)
source = replace_once(
    source,
    """    bytes
}

fn find_span""",
    """    sparse_probe_allocation_request(bytes.capacity());
    bytes
}

fn find_span""",
)
source = replace_once(
    source,
    "                if tail.try_reserve_exact(capacity - tail.len()).is_err() {",
    """                sparse_probe_allocation_request(capacity);
                if tail.try_reserve_exact(capacity - tail.len()).is_err() {""",
)
sparse.write_text(source + """
impl SparseChunks {
    pub(super) fn sparse_probe_sample(&self) -> (usize, usize, usize, usize, usize, bool) {
        let spans = self.spans.borrow();
        let capacity = spans.values().map(|row| row.capacity()).sum::<usize>();
        // Keep recorder work constant for the measured small working set.
        let known = spans.len() <= 4;
        if known {
            let pointers = spans.values()
                .filter(|row| row.capacity() != 0)
                .map(|row| format!("{}", row.as_ptr() as usize))
                .collect::<Vec<_>>()
                .join(",");
            std::env::set_var("IH_SPARSE_PROBE_POINTERS", pointers);
        } else {
            std::env::remove_var("IH_SPARSE_PROBE_POINTERS");
        }
        let (scratch, max_request) = SPARSE_PROBE_SCRATCH.with(|sample| sample.replace((0, 0)));
        (capacity, spans.len(), self.readers.borrow().capacity(), scratch, max_request, known)
    }
}
""")
value.write_text(value.read_text() + """
impl ChunkArena {
    pub fn observe_sparse_probe(&self) -> (usize, usize, usize, usize, usize, usize, bool) {
        match &self.bytes {
            ChunkBytes::Lazy(sparse) => {
                let (capacity, spans, pins, scratch, scratch_max, usable_known) = sparse.sparse_probe_sample();
                (capacity, spans, spans + self.dirty.len() + self.unbacked.len(),
                    pins, scratch, scratch_max, usable_known)
            }
            ChunkBytes::Plain(_) => unreachable!("measured indexed arena is attached"),
        }
    }
}
""")

probe = (fixture / "probe.rs").read_text()
start = probe.index("    let (len, cap, ptr, resident) =")
end = probe.index("    io::stdout().flush()", start)
probe = probe[:start] + """    if vm.is_none() {
        std::env::remove_var("IH_SPARSE_PROBE_POINTERS");
    }
    let (len, cap, resident, spans, entries, pins, scratch, scratch_max, usable_known) =
        vm.map_or((0, 0, 0, 0, 0, 0, 0, 0, false), |vm| {
            let arena = vm.chunks();
            let (cap, spans, entries, pins, scratch, scratch_max, usable_known) =
                arena.observe_sparse_probe();
            (arena.byte_size(), cap, arena.resident_extent_count(), spans, entries, pins,
                scratch, scratch_max, usable_known)
        });
    println!(
        "phase {name} len={len} cap={cap} ptr=0 resident={resident} rows={rows} raw={raw} spans={spans} entries={entries} pins={pins} scratch={scratch} scratch_max={scratch_max} usable_known={}",
        u8::from(usable_known)
    );
""" + probe[end:]
Path("probe/src/main.rs").write_text(probe)

allocator = (fixture / "allocator.c").read_text()
allocator = replace_once(
    allocator,
    "static _Atomic size_t large_callocs, calloc_request, calloc_usable;",
    """static _Atomic size_t large_mallocs, malloc_request, malloc_usable;
static _Atomic size_t large_callocs, calloc_request, calloc_usable;

static void *observed_malloc(size_t size) {
  void *pointer = malloc(size);
  if (pointer && size >= LARGE) {
    atomic_fetch_add(&large_mallocs, 1);
    atomic_store(&malloc_request, size);
    atomic_store(&malloc_usable, malloc_size(pointer));
  }
  return pointer;
}

static size_t sparse_usable(void) {
  const char *text = getenv("IH_SPARSE_PROBE_POINTERS");
  size_t usable = 0;
  while (text && *text) {
    char *end;
    uintptr_t address = (uintptr_t)strtoull(text, &end, 10);
    if (end == text || address == 0) {
      break;
    }
    usable += malloc_size((void *)address);
    text = *end == ',' ? end + 1 : end;
  }
  return usable;
}""",
)
allocator = replace_once(allocator, "if (usable >= LARGE && after)", "if ((size >= LARGE || usable >= LARGE) && after)")
allocator = replace_once(allocator, '" task_status=%d rss=%zu rss_peak=%zu virtual=%zu\\n",',
                         '" task_status=%d rss=%zu rss_peak=%zu virtual=%zu"\n'
                         '        " large_mallocs=%zu malloc_request=%zu malloc_usable=%zu chunk_usable=%zu\\n",')
allocator = replace_once(allocator, "(size_t)vm.virtual_size);",
                         "(size_t)vm.virtual_size, atomic_load(&large_mallocs),"
                         "\n        atomic_load(&malloc_request), atomic_load(&malloc_usable), sparse_usable());")
allocator = replace_once(allocator, "INTERPOSE(observed_calloc, calloc);",
                         "INTERPOSE(observed_malloc, malloc);\nINTERPOSE(observed_calloc, calloc);")
Path("allocator.c").write_text(allocator)

measure = (fixture / "measure.py").read_text()
start = measure.index('        assert end["cap"] >= end["len"]')
end = measure.index('        if mode == "evicted":', start)
measure = measure[:start] + '        assert end["len"] == start["len"] + 12\n' + measure[end:]
Path("measure.py").write_text(measure)
