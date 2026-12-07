"""Apply phase-local instrumentation only to an archive of the pinned engine."""
import shutil
import sys
from pathlib import Path

root = Path(sys.argv[1]).resolve()
packet = Path(__file__).resolve().parent
vm = root / "rust/engine/ironhorse-vm"
fixture = root / "rust/endo/ironhorse-store-sqlite/tests/native_view.rs"


def substitute(file, before, after, count=1):
    text = file.read_text()
    assert text.count(before) == count, (file, before)
    file.write_text(text.replace(before, after))


assert not (root / ".git").exists()
(root / "Cargo.toml").write_text(
    '[workspace]\nmembers = ["rust/endo/ironhorse-store-sqlite"]\n'
    'exclude = ["rust/engine", "tracking-allocator-0.4.0"]\nresolver = "2"\n'
    '[profile.release]\noverflow-checks = true\n'
)
substitute(vm / "Cargo.toml", "[dependencies]\n", """[dependencies]
tracking-allocator = { path = "../../../tracking-allocator-0.4.0", default-features = false }
""")
shutil.copyfile(packet / "probe.rs", vm / "src/u8h_alloc_probe.rs")
with (vm / "src/lib.rs").open("a") as f:
    f.write("\npub mod u8h_alloc_probe;\n")

declaration = "fn do_harden(&mut self, code: &[u8], arg0: Slot) -> Result<Slot, Step> {"
substitute(vm / "src/interp/property/integrity.rs", declaration, declaration + """
        if crate::u8h_alloc_probe::armed() {
            let Payload::Reference(inst) = arg0.value else { panic!("expected a direct test view") };
            let ta = self.typed_arrays[&inst];
            let buffer = &self.array_buffers[&ta.buffer];
            let first = buffer.data.0 as usize;
            let end = first + buffer.length as usize;
            let before = self.symbol_names.len();
            let (result, sample) = crate::u8h_alloc_probe::sample(first, end, || {
                self.do_harden_inner(code, arg0)
            });
            let new_numeric_names = self.symbol_names[before..].iter()
                .filter(|name| name.as_str().is_some_and(|s| s.parse::<u32>().is_ok()))
                .count();
            sample.report(new_numeric_names);
            return result;
        }
        self.do_harden_inner(code, arg0)
    }

    fn do_harden_inner(&mut self, code: &[u8], arg0: Slot) -> Result<Slot, Step> {""")

for bounds in ["start, end", "range.start, range.end", "bytes.start, bytes.end"]:
    old = f"#[cfg(test)]\n        crate::interp::view_work::backing_read({bounds});"
    substitute(vm / "src/value.rs", old, f"crate::u8h_alloc_probe::backing_read({bounds});\n        " + old)
old = "#[cfg(test)]\n                super::view_work::indexed_key();"
substitute(vm / "src/interp/property.rs", old, "crate::u8h_alloc_probe::indexed_key();\n                " + old)
signature = "fn read_key_slot(&mut self, key: ReadKey) -> Result<Slot, Step> {"
substitute(vm / "src/interp/property/keys.rs", signature, signature + """
        if matches!(key, ReadKey::Index(_) | ReadKey::WideIndex(_)) {
            crate::u8h_alloc_probe::spelling();
        }""")
call = "let out = vm.run_bounded(&runnable, STEP_LIMIT);"
substitute(fixture, call, """ironhorse_vm::u8h_alloc_probe::arm(source == checks::harden());
    """ + call + """
    ironhorse_vm::u8h_alloc_probe::arm(false);""")
with fixture.open("a") as f:
    f.write("""
#[test]
#[ignore = "disposable meter-10 sensitivity control"]
fn alloc_stock_eight() { matrix(&[(8, false)]); }
""")
