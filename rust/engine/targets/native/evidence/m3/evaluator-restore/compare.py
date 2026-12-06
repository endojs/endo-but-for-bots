"""Compare restore work with guest effects in two pinned native runs."""

from collections import Counter
from pathlib import Path
import re
import sys


def events(text):
    return Counter((kind, int(size)) for kind, size in
                   re.findall(r"evaluator-(table|reference) rows=(\d+)", text))


def checked_log(directory, case):
    text = (directory / f"{case}.log").read_text()
    assert "test result: ok. 1 passed; 0 failed;" in text
    return text


def standalone(directory):
    rows = {}
    for block in re.split(r"case store=", checked_log(directory, "standalone"))[1:]:
        key = block.splitlines()[0]
        phases = re.split(r"^phase (.+)$", block, flags=re.MULTILINE)
        work = {"initial-attachment": events(phases[0])}
        for phase, log in zip(phases[1::2], phases[2::2]):
            work[phase] = events(log)
        result, = re.findall(r"^result (.+)$", block, flags=re.MULTILINE)
        assert key not in rows
        rows[key] = work, result
    return rows


def compare(before, after):
    old, new = standalone(before), standalone(after)
    assert set(old) == set(new) == {
        f"{store} blocks={size} summary=valid"
        for store in ["memory", "sqlite"] for size in [1, 64]
    }
    print("case\tphase\tevaluator_rows\ttables\tprior_builds\tcurrent_builds")
    for key in sorted(old):
        prior, old_result = old[key]
        current, new_result = new[key]
        assert old_result == new_result == (
            "raw=4557905 whole=69 gross=4557905 dispatches=60 effects=070b01 reopened=010b"
        )
        assert prior.keys() == current.keys() == {
            "initial-attachment", "cold-funded", "abort-and-cold-exact",
            "private-prefix-replay", "publish-and-reopen",
        }
        for phase, earlier in prior.items():
            count = 2 if phase == "abort-and-cold-exact" else 1
            assert earlier == {("table", 0): count, ("reference", 0): count}
            assert current[phase] == {("table", 0): count}
            print(f"{key}\t{phase}\t0\t{count}\t{count}\t0")
    for case, size, count in [
        ("evaluators_bound_wrappers_and_accessors_restore_before_their_users", 6, 2),
        ("malformed_contexts_and_cyclic_queued_callables_refuse_restore", 3, 7),
    ]:
        assert events(checked_log(before, case)) == events(checked_log(after, case)) == {
            ("table", size): count, ("reference", size): count,
        }
        print(f"{case}\tshared-restore\t{size}\t{count}\t{count}\t{count}")


if __name__ == "__main__":
    compare(Path(sys.argv[1]), Path(sys.argv[2]))
