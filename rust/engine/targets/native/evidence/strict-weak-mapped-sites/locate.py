"""Record which reviewed metadata rule an unmodified Test262 compilation first encounters."""
import re
import sys
from pathlib import Path

root = Path(sys.argv[1]).resolve()
assert not (root / ".git").exists(), "Use the source archive prepared by run.sh"
aot = root / "rust/engine/ironhorse-vm/src/aot"
for path in [aot / "rooted.rs", aot / "rooted/values.rs", aot / "rooted/continuations.rs"]:
    code, marker, tests = path.read_text().partition("#[cfg(test)]\nmod tests")
    if path.name == "rooted.rs":
        assert code.count("fn require(condition: bool)") == 1
        code = code.replace("fn require(condition: bool)", "#[track_caller] fn require(condition: bool)")
        code = code.replace(
            "condition.then_some(()).ok_or(Refusal::Malformed)",
            "if condition { Ok(()) } else { let site = std::panic::Location::caller(); "
            "Err(note(Refusal::Malformed, site.file(), site.line())) }",
        )
    note = "crate::aot::rooted::note"
    refusal = r"(Refusal::(?:Malformed|Incompatible|Limit))"
    code = re.sub(r"Err\(" + refusal + r"\)", rf"Err({note}(\1,file!(),line!()))", code)
    # ok_or eagerly constructs the error, including on success. Report only the failing branch.
    code = re.sub(r"\.ok_or\(" + refusal + r"\)", rf".ok_or_else(|| {note}(\1,file!(),line!()))", code)
    if path.name == "rooted.rs":
        old = "let width = match op {"
        assert code.count(old) == 1
        code = code.replace(old, "CURRENT_OP.set(Some(op)); " + old)
        # Keep every original non-test source line at its original number.
        code += """
std::thread_local! { static CURRENT_OP: std::cell::Cell<Option<Opcode>> = const { std::cell::Cell::new(None) }; }
pub(super) fn note(e: Refusal, file: &str, line: u32) -> Refusal {
    eprintln!("metadata-site {e:?} {file}:{line} {:?}", CURRENT_OP.get());
    e
}
"""
    path.write_text(code + marker + tests)
