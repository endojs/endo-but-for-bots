"""Extend the existing PM instrument in a disposable Endo source archive."""
from pathlib import Path
import subprocess
import sys

root, pm = (Path(value).resolve() for value in sys.argv[1:])
manifest = root / "Cargo.toml"
contents = manifest.read_bytes()
subprocess.run([sys.executable, pm / "instrument.py", root], check=True)
# The PM runner selects a reduced workspace for its standalone SQLite tests.
manifest.write_bytes(contents)
vm = root / "rust/engine/ironhorse-vm"
fixture = root / "rust/endo/tests/ironhorse_delivery.rs"


def replace(file, old, new):
    text = file.read_text()
    assert text.count(old) == 1, (file, old)
    file.write_text(text.replace(old, new))


replace(
    vm / "src/interp/property/integrity.rs",
    "        if crate::u8h_alloc_probe::armed() {",
    '        if crate::u8h_alloc_probe::armed() {\n            eprintln!("m3-harden-entry");',
)
replace(
    vm / "src/interp/property/integrity.rs",
    "            sample.report(new_numeric_names);",
    '            sample.report(new_numeric_names);\n            eprintln!("m3-harden-return {}", result.is_ok());',
)
helper = r'''
fn sample_harden_input(
    machine: &mut DeliveryMachine<SqliteHeapStore>,
    size: usize,
    history: &str,
    phase: &str,
    ordinal: u64,
    name: &str,
    fuel: u64,
) -> Result<ironhorse_vm::DeliveryReceipt, Error> {
    use ironhorse_vm::u8h_alloc_probe;
    eprintln!("m3-input size={size} history={history} phase={phase} ordinal={ordinal} name={name} fuel={fuel}");
    u8h_alloc_probe::arm(true);
    let outcome = machine.deliver(ordinal, name, fuel);
    u8h_alloc_probe::arm(false);
    eprintln!("m3-result {outcome:?}");
    outcome
}
'''
replace(
    fixture,
    "fn harden_prefix_retry(\n    machine: &mut DeliveryMachine<SqliteHeapStore>,\n    exact: u64,",
    helper
    + "\nfn harden_prefix_retry(\n    machine: &mut DeliveryMachine<SqliteHeapStore>,\n"
    + "    exact: u64,\n    size: usize,\n    history: &str,",
)
replace(
    fixture,
    '    let a = machine.deliver(2, "a", LARGE).unwrap();\n    let short = machine.deliver(3, "b", exact - 1);',
    '    let a = sample_harden_input(machine, size, history, "prefix", 2, "a", LARGE).unwrap();\n'
    '    let short = sample_harden_input(machine, size, history, "one-short", 3, "b", exact - 1);',
)
replace(
    fixture,
    '    let b = machine.deliver(3, "b", exact).unwrap();',
    '    let b = sample_harden_input(machine, size, history, "exact", 3, "b", exact).unwrap();',
)
replace(
    fixture,
    "                let receipts = harden_prefix_retry(&mut machine, exact);",
    '                let receipts = harden_prefix_retry(&mut machine, exact, size, "fresh-retry");',
)
replace(
    fixture,
    '        let a = warm.deliver(2, "a", LARGE).unwrap();\n        let b = warm.deliver(3, "b", LARGE).unwrap();',
    '        let a = sample_harden_input(&mut warm, size, "resident", "funded-prefix", 2, "a", LARGE).unwrap();\n'
    '        let b = sample_harden_input(&mut warm, size, "resident", "funded", 3, "b", LARGE).unwrap();',
)
replace(
    fixture,
    "        let warm_retry = harden_prefix_retry(&mut warm, b.whole);",
    '        let warm_retry = harden_prefix_retry(&mut warm, b.whole, size, "resident-retry");',
)
replace(
    fixture,
    '            let json = stdout\n                .lines()\n                .find_map(|line| line.strip_prefix(RECEIPTS))',
    '            eprint!("{}", String::from_utf8_lossy(&output.stderr));\n'
    '            let json = stdout\n                .lines()\n                .find_map(|line| line.strip_prefix(RECEIPTS))',
)
