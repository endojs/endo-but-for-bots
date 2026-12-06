"""Observe the evaluator recipe builder at its call site in a disposable source tree."""

from pathlib import Path

source = Path("rust/engine/ironhorse-vm/src/interp/shared_persist.rs")
prefix, function = source.read_text().split("    pub(super) fn restore_shared_evaluators(", 1)
signature = "    ) -> Result<(), RestoreError> {\n"
builder = "        let boot = Self::new_shared_realm_machine();"
assert function.count(builder) == 1
function = function.replace(
    signature, signature + '        eprintln!("evaluator-table rows={}", rows.len());\n', 1
).replace(
    builder, '        eprintln!("evaluator-reference rows={}", rows.len());\n' + builder, 1
)
source.write_text(prefix + "    pub(super) fn restore_shared_evaluators(" + function)
