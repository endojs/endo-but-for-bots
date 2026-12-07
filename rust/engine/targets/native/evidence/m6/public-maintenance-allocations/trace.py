"""Enable stack capture only for large allocations during finalizer notification."""
import sys
from pathlib import Path

root = Path(sys.argv[1])
assert not (root / ".git").exists()
probe = root / "rust/endo/tests/ironhorse_authorized_child_delivery/scale/allocation_probe.rs"
s = probe.read_text()
old = '    static ACTIVE: Cell<Option<Window>> = const { Cell::new(None) };'
assert s.count(old) == 1
s = s.replace(old, old + '\n    static TRACE_NOTIFY: Cell<bool> = const { Cell::new(false) };')
old = '                w.allocations += 1;'
assert s.count(old) == 1
s = s.replace(old, '''                if bytes >= 1_000_000 && TRACE_NOTIFY.get() {
                    eprintln!("notification allocation {bytes} bytes\\n{}", std::backtrace::Backtrace::force_capture());
                }
''' + old)
old = '    let (result, w) = track(f);'
assert s.count(old) == 1
s = s.replace(old, '''    TRACE_NOTIFY.set(phase == "notify");
''' + old + '''
    TRACE_NOTIFY.set(false);''')
probe.write_text(s)
