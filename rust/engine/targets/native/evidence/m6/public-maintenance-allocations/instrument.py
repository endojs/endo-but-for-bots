"""Install measurement boundaries only into an exported public Endo integration test."""
from pathlib import Path
import sys

root = Path(sys.argv[1])
assert not (root / ".git").exists()
workspace = root / "Cargo.toml"
old = 'exclude = ["rust/engine"]'
new = 'exclude = ["rust/engine", "tracking-allocator-0.4.0"]'
workspace_text = workspace.read_text()
assert workspace_text.count(old) == 1
workspace.write_text(workspace_text.replace(old, new))
test = root / "rust/endo/tests/ironhorse_authorized_child_delivery/scale.rs"
manifest = root / "rust/endo/Cargo.toml"
entry = "[dev-dependencies]\n"
s = manifest.read_text()
assert s.count(entry) == 1
manifest.write_text(s.replace(entry, entry + 'tracking-allocator = { path = "../../tracking-allocator-0.4.0", default-features = false }\n'))
s = test.read_text()
s += '\n#[path = "scale/allocation_probe.rs"]\nmod allocation_probe;\nuse allocation_probe::measured;\n'
(test.parent / "scale/allocation_probe.rs").write_bytes((Path(__file__).parent / "probe.rs").read_bytes())
for backend in ("memory", "sqlite"):
    for phase, call in [
        ("collect", "collect(collect, COLLECTION_FUEL)"),
        ("publish-collection", 'publish(id(collect), b"scale collect")'),
        ("notify", "notify_finalizations(notify, FUEL)"),
        ("publish-notify", 'publish(id(notify), b"scale notify")'),
        ("repeat", "notify_finalizations(repeat, FUEL)"),
        ("publish-repeat", 'publish(id(repeat), b"scale repeat notification")'),
    ]:
        old = backend + "." + call
        if phase == "publish-repeat":
            old = backend + '\n        .' + call
        assert s.count(old) == 1, (phase, old)
        s = s.replace(old, f'measured("{backend}", "{phase}", || {backend}.{call})')
test.write_text(s)
