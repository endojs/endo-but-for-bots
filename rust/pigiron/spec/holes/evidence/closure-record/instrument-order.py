"""Replay the closure codec's validation-order witness on copied native sources."""
import json
import subprocess
from pathlib import Path
from tempfile import TemporaryDirectory

EVIDENCE = Path(__file__).resolve().parent
UNIT = EVIDENCE.parents[3] / "gen" / "closure-record"
HOOKS = r"""
std::thread_local! {
    static ORDER_EVENTS: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) };
}

fn note_order_event(allocation: bool) {
    ORDER_EVENTS.with(|events| {
        let (allocations, field_loads) = events.get();
        if allocation {
            events.set((allocations + 1, field_loads));
        } else {
            events.set((allocations, field_loads + 1));
        }
    });
}

pub fn take_order_events() -> (usize, usize) {
    ORDER_EVENTS.with(|events| events.replace((0, 0)))
}
"""


def instrument(source):
    sites = {
        "let mut bytes = Vec::with_capacity(": "true",
        "let mut scopes = Vec::with_capacity(": "true",
        "let code = bytes[..32]": "false",
    }
    for site, allocation in sites.items():
        if source.count(site) != 1:
            raise ValueError(f"Review instrumentation site {site!r} in the new source")
        source = source.replace(site, f"note_order_event({allocation});\n    {site}")
    return source + HOOKS


def check(directory, source, expected_failures):
    (directory / "lib.rs").write_text(instrument(source))
    rustc = ["rustup", "run", "1.91.1", "rustc", "--edition=2024"]
    library = directory / "libpigiron_closure_record.rlib"
    binary = directory / "witness"
    subprocess.run([*rustc, "--crate-name", "pigiron_closure_record", "--crate-type",
                    "lib", directory / "lib.rs", "-o", library], check=True)
    subprocess.run([*rustc, "--test", EVIDENCE / "instrumented-order.rs", "--extern",
                    f"pigiron_closure_record={library}", "-o", binary], check=True)
    run = subprocess.run([binary, "--test-threads=1"], capture_output=True, text=True)
    failed = {line.split()[1] for line in run.stdout.splitlines()
              if line.startswith("test ") and line.endswith(" ... FAILED")}
    if failed != expected_failures or (run.returncode == 0) != (not expected_failures):
        raise RuntimeError(run.stdout + run.stderr)
    return sorted(failed)


if __name__ == "__main__":
    base = (UNIT / "src/lib.rs").read_text()
    mutants = json.loads((EVIDENCE / "semantic-mutants.json").read_text())
    decode_test = "invalid_wire_lengths_do_not_reach_reservation_or_field_loads"
    expected = {"S39": {"oversized_records_do_not_reach_output_reservation"},
                "S40": {decode_test}, "S41": {decode_test}}
    with TemporaryDirectory(prefix="pigiron-closure-order-") as temp:
        path = Path(temp)
        outcomes = {"baseline": check(path, base, set())}
        for variant in mutants:
            ident = variant["id"]
            if ident in expected:
                before = variant["find"]
                if base.count(before) != 1:
                    raise ValueError(f"Review mutant {ident} against the new source")
                outcomes[ident] = check(path, base.replace(before, variant["replace"]), expected[ident])
        if set(outcomes) != {"baseline", *expected}:
            raise ValueError("Missing expected mutant")
        print(json.dumps(outcomes, indent=2))
