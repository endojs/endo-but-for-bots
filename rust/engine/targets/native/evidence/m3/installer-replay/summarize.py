"""Validate a probe trace and emit one deterministic row per backend and case."""
from collections import defaultdict
from pathlib import Path
import sys


def fields(line):
    return dict(token.split("=", 1) for token in line.split() if "=" in token)


def state(encoded):
    """Installed floor, current name count, earlier runtime name, next, late roster."""
    return tuple(int(value) for value in encoded.split(":"))


def cases(lines):
    case = None
    phase = None
    for line in lines:
        if line.startswith("case store="):
            if case:
                yield case
            case = (fields(line), defaultdict(lambda: defaultdict(list)))
            phase = "seed"
        elif line.startswith("phase "):
            phase = line.split()[1]
        elif case and line.startswith(("probe ", "install ", "result ")):
            tokens = line.split()
            rule = tokens[1] if tokens[0] == "probe" else tokens[0]
            case[1][phase][rule].append(fields(line))
    if case:
        yield case


def one(phase, rule):
    [record] = phase[rule]
    return record


def summarize(info, phases):
    backend, site, count = info["store"], info["site"], int(info["names"])
    funded = phases["funded"]
    exact = phases["cold-exact"]
    replay = phases["private-recovery"]
    durable = phases["cold-post-publication"]
    first = one(funded, "entry")
    assert one(exact, "entry") == one(replay, "entry") == first, info
    restore, relink, after = (state(first[phase]) for phase in ("before", "relinked", "after"))
    for phase in (phases["seed"], exact, replay):
        attached = one(phase, "attach")
        assert int(attached["frontier"]) == 1 and state(attached["state"]) == restore, info
    refusal = one(replay, "refusal")
    assert state(refusal["before"]) == after, info
    assert state(refusal["relinked"])[:2] == (after[1], after[1]), info
    attached = one(durable, "attach")
    assert int(attached["frontier"]) == 2 and state(attached["state"]) == after, info
    reopened = one(durable, "entry")
    assert state(reopened["before"]) == after, info
    assert state(reopened["relinked"])[:2] == (after[1], after[1]), info
    assert restore[0] + 1 == restore[1] == restore[2], info
    assert relink[0] == relink[1] and relink[2] == restore[2], info
    assert after[1] - relink[1] == count and after[2] == restore[2], info
    assert restore[3] == relink[3] == after[3] != 0, info
    assert restore[4] == relink[4] == after[4] == 0, info
    assert funded["install"] == exact["install"] == replay["install"], info

    calls = len(replay["install"])
    if site == "source-miss":
        assert calls == 0 and after[1] - after[0] == count, info
        metering = ("-", "-", "-")
    else:
        assert calls == 1 and after[0] == after[1], info
        install = one(replay, "install")
        assert int(install["suffix"]) == count, info
        assert install["floor"] == f"{relink[0]}->{after[0]}", info
        assert install["table"] == f"{after[1]}->{after[1]}", info
        assert install["positional"] == "true" and install["unrecorded"] == "false", info
        metering = tuple(install[field] for field in ("raw", "gross", "polls"))
        assert metering == ("0", "0", "0"), info

    result = one(durable, "result")
    assert result["raw"] == first["raw"] and result["replay_gross"] == first["gross"], info
    assert result["replay_dispatches"] == first["dispatches"], info
    return (backend, site, count, first["before"], first["relinked"], first["after"],
            attached["state"], calls, *metering, first["raw"], result["whole"], first["gross"],
            first["dispatches"], result["conversion"], result["reopened"])


lines = Path(sys.argv[1]).read_text().splitlines()
assert any("test result: ok. 1 passed" in line for line in lines)
rows = [summarize(info, phases) for info, phases in cases(lines)]
sites = ("source-miss", "acquired-next", "intrinsic-array")
expected = [(backend, site, count) for count in (0, 1, 32, 128)
            for site in sites for backend in ("memory", "sqlite")]
assert [row[:3] for row in rows] == expected
for memory, sqlite in zip(rows[::2], rows[1::2]):
    assert memory[1:] == sqlite[1:], (memory, sqlite)
print("store\tsite\tnames\trestored\trelinked\tafter-entry\tafter-reopen\tinstaller-calls"
      "\tinstaller-raw\tinstaller-gross\tinstaller-polls\treceipt-raw\treceipt-whole"
      "\treplay-gross\treplay-dispatches\tconversion\treopened")
for row in rows:
    print("\t".join(map(str, row)))
