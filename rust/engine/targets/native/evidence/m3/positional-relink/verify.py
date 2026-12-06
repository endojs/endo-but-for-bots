"""Pair native receipt/output observations and report funded relink work."""
import re
import sys
from pathlib import Path


def table(path):
    records = {}
    fixture = phase = None
    for line in Path(path).read_text().splitlines():
        if "fixture store=" in line:
            fixture = line.split("fixture ", 1)[1]
            records[fixture] = {"segments": [], "scopes": [], "ready": []}
            phase = None
        elif line.startswith("phase "):
            phase = line.split()[1]
        elif fixture and line.startswith(("result ", "refusal ")):
            records[fixture][line.split()[0]] = line
        elif fixture and phase in ("funded", "repeated-warm"):
            kind = next((kind for kind in ("relink", "segment", "ready installer")
                         if line.startswith(kind + " ")), None)
            if kind:
                field = {"relink": "scopes", "segment": "segments", "ready installer": "ready"}[kind]
                records[fixture][field].append((phase, dict(re.findall(r"(\w+)=([^ ]+)", line))))
    assert len(records) == 19, (path, len(records))
    assert "test result: ok. 1 passed" in Path(path).read_text()
    return records


base, new, disabled = map(table, sys.argv[1:4])
assert base.keys() == new.keys() == disabled.keys()
for key, row in base.items():
    paired, force = new[key], disabled[key]
    for metric in ("result", "refusal"):
        assert row[metric] == paired[metric] == force[metric], (key, metric)
    for older, newer, forced in zip(row["scopes"], paired["scopes"], force["scopes"], strict=True):
        phase, b = older
        assert phase == newer[0] == forced[0]
        c, f = newer[1], forced[1]
        assert b.keys() == c.keys() == f.keys()
        for field in ("historical", "history_bytes", "artifact", "novel", "floor", "suffix"):
            assert b[field] == c[field] == f[field], (key, phase, field)
        assert b["prefix_preserved"] == c["prefix_preserved"] == f["prefix_preserved"] == "true"
        if key.endswith("artifact=repeated") and phase == "funded":
            assert c["suffix"] == "7a7a52656c696e6b4e6f76656c,eda080"
        n = int(c["novel"])
        if n:
            assert int(c["clones"]) == 3 * n, (key, phase, c)
            assert int(c["copy_bytes"]) == 3 * sum(len(bytes.fromhex(name)) for name in c["suffix"].split(","))
            assert int(f["copy_bytes"]) == int(b["copy_bytes"]), (key, phase, b, f)
            assert int(f["copy_bytes"]) >= 3 * int(f["history_bytes"])
        else:
            assert b["copy_bytes"] == c["copy_bytes"] == f["copy_bytes"] == "0"
        if phase == "funded" or key.endswith("artifact=threshold"):
            print(key, phase, *(f"{field}={b[field]}/{c[field]}/{f[field]}"
                 for field in ("historical", "history_bytes", "novel", "clones", "copy_bytes",
                               "owned_hashes", "owned_hash_bytes", "forward_cap", "map_cap")))
    assert all(item[1]["surface_rows"] == item[1]["global_rows"] == "0"
               for item in paired["ready"]), (key, paired)
print("19 scenarios agree in native fuel, refusal, replay and effects")
if len(sys.argv) == 5:
    control = Path(sys.argv[4]).read_text()
    relink = control.split("phase funded\n", 1)[1].splitlines()[0]
    assert re.search(r"historical=984 .*floor=472->472\b", relink), relink
    assert "persisted floor=984 table=984" in control
    assert "test result: ok. 1 passed" in control
    print("Skipping the installer leaves the funded relink floor behind; guest execution later catches up")
