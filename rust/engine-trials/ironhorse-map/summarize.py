"""Summarize the fresh-process trials printed by run.sh."""
from collections import defaultdict
import statistics
import sys

samples = defaultdict(list)
pairs = defaultdict(dict)

def fields(line):
    return dict(word.split("=", 1) for word in line.split() if "=" in word)

for line in open(sys.argv[1], encoding="utf-8"):
    if line.startswith("fixture="):
        fixture = fields(line)["fixture"]
    elif line.startswith("sample "):
        mode = fields(line)["mode"]
        repetition = fields(line)["repetition"]
    elif line.startswith("op="):
        sample = fields(line)
        samples[fixture, sample["op"], mode].append(sample)
        pairs[fixture, repetition, sample["op"]][mode] = (
            sample["result"], sample["run_raw"], sample["computrons"]
        )
    elif line.startswith(("read ", "write ", "indexed ", "arena ", "peak_rss_bytes=")):
        if line.startswith("read "):
            sample.update({"read_" + k: v for k, v in fields(line).items()})
        elif line.startswith("write "):
            sample.update({"write_" + k: v for k, v in fields(line).items()})
        else:
            sample.update(fields(line))

for key, pair in pairs.items():
    if set(pair) != {"stock", "indexed"} or pair["stock"] != pair["indexed"]:
        raise ValueError(f"result or meter mismatch {key}: {pair}")
print(f"# {len(pairs)} matching guest result and raw meter pairs")

metrics = ("open_ms", "attach_ms", "execute_ms", "warm_ms", "publish_ms", "close_ms")
print("fixture op mode n open attach guest warm publish close total rss_mib coll_read coll_write wal")
for key, group in samples.items():
    if len(group) != 5:
        raise ValueError(f"incomplete sample set {key}: {len(group)}")
    medians = [statistics.median(float(item[field]) for item in group) for field in metrics]
    full = statistics.median(
        sum(float(item[field]) for field in metrics if field != "warm_ms") for item in group
    )
    rss_mib = statistics.median(int(item["peak_rss_bytes"]) / (1024 * 1024) for item in group)
    print(*key, len(group), *(f"{value:.3f}" for value in medians), f"{full:.3f}",
          f"{rss_mib:.1f}", group[0]["read_coll"], group[0]["write_coll"], group[0]["write_wal_bytes"])
