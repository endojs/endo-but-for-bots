"""Summarize trial CSV or gzip CSV without third-party packages."""
import argparse
import csv
import gzip
import math
import statistics
from collections import defaultdict
from pathlib import Path


def p95(samples):
    return sorted(samples)[math.ceil(0.95 * len(samples)) - 1]


def stats(samples):
    if not samples:
        return "—"
    return "/".join(f"{v:.3f}" for v in (
        statistics.mean(samples), statistics.median(samples), p95(samples)
    ))


def read(filename):
    with (gzip.open(filename, "rt") if filename.suffix == ".gz" else filename.open()) as source:
        yield from csv.DictReader(source)


def matching(data, paired):
    verified = defaultdict(set)
    for (case, engine, sample), phases in data.items():
        if phases.get("verify:verify") and not phases.get("verify:failed"):
            verified[case, sample].add(engine)
    for key, phases in data.items():
        case, engine, sample = key
        if engine in verified[case, sample] and (not paired or len(verified[case, sample]) == 2):
            yield (case, engine), phases


def summarize(filename, paired):
    data = defaultdict(lambda: defaultdict(dict))
    for row in read(filename):
        case = (row["kind"], int(row["size"]), int(row["deliveries"]), int(row["batch"]))
        key = case, row["engine"], int(row["sample"])
        data[key][row["phase"]][int(row["index"])] = int(row["ns"]) / 1e6

    values = defaultdict(lambda: defaultdict(list))
    for key, phases in matching(data, paired):
        views = values[key]
        _, _, count, batch = key[0]
        for phase, by_index in phases.items():
            views[phase] += by_index.values()
        views["derived:fixed-host"].append(
            phases["session:wall"][0] - phases["session:child"][0]
        )
        views["derived:open-attach"].append(
            phases["session:open"][0] + phases.get("session:attach", {}).get(0, 0)
        )
        if count > batch:
            for first in range(batch + 1, count + 1, batch):
                last = min(count, first + batch - 1)
                components = (
                    phases.get("session:begin", {}).get(first, 0)
                    + phases["session:publish"][last]
                    + sum(
                        phases.get("session:link", {}).get(turn, 0) + phases["session:run"][turn]
                        for turn in range(first, last + 1)
                    )
                )
                views["derived:warm-durable"].append(components / (last - first + 1))
            views["derived:warm-run"] += [
                run for turn, run in phases["session:run"].items() if turn > 1
            ]

    columns = [
        "derived:open-attach", "session:begin", "session:link", "session:run", "derived:warm-run",
        "session:collect", "session:publish", "session:first-publish", "session:close",
        "derived:warm-durable", "session:session", "session:wall", "derived:fixed-host",
        "recover-interrupt:total", "recover-lost:total"
    ]
    print("Times in ms, mean/median/p95 (nearest rank).")
    print("Case | n | Engine | " + " | ".join(columns))
    for (case, engine), phases in sorted(values.items()):
        print(" | ".join([
            " ".join(map(str, case)), str(len(phases["session:session"])), engine,
            *(stats(phases[col]) for col in columns)
        ]))

    print("\nOne-delivery open-through-close saving / extra warm durable mean cost (batch 1).")
    for (case, engine), phases in sorted(values.items()):
        kind, size, count, batch = case
        cold_case = kind, size, 1, 1
        if engine != "pi" or count == 1 or batch != 1 or (cold_case, "pi") not in values:
            continue
        cold_ih, cold_pi = (
            statistics.mean(values[cold_case, key]["session:session"]) for key in ("ih", "pi")
        )
        warm_ih, warm_pi = (
            statistics.mean(values[case, key]["derived:warm-durable"]) for key in ("ih", "pi")
        )
        saving, extra = cold_ih - cold_pi, warm_pi - warm_ih
        crossover = 1 + saving / extra if saving > 0 and extra > 0 else None
        print(case, f"saving={saving:.3f} extra={extra:.3f} crossover={crossover}")


def summarize_memory(filename):
    data = defaultdict(list)
    for row in read(filename):
        if row["phase"] == "run" and int(row["turn"]) > 1:
            key = row["binding"], int(row["iterations"]), row["engine"]
            data[key].append(int(row["ns"]) / 1e6)
    print("Warm in-memory run times in ms, mean/median/p95.")
    for key, phases in sorted(data.items()):
        print(*key, stats(phases))


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("raw", type=Path)
    parser.add_argument("--unpaired", action="store_true")
    parser.add_argument("--memory", action="store_true")
    args = parser.parse_args()
    if args.memory:
        summarize_memory(args.raw)
    else:
        summarize(args.raw, not args.unpaired)
