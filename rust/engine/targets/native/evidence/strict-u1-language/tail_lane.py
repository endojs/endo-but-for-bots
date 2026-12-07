#!/usr/bin/env python3
"""Process the final batches while the three forward workers handle slow subtrees."""
import argparse
import json
from pathlib import Path
import time

from sweep import atomic_json, file_sha, observe, roster


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("inventory", "corpus", "runner", "out"):
        parser.add_argument(name, type=Path)
    args = parser.parse_args()
    corpus, runner, out = (path.resolve() for path in (args.corpus, args.runner, args.out))
    config = json.loads((out / "run.json").read_text())
    assert config["roster"] == file_sha(args.inventory)
    assert config["binary"] == file_sha(runner)
    assert config["corpus"] == str(corpus)
    paths = [r["path"] for r in roster(args.inventory)]
    size = config["batch_size"]
    slices = [paths[i:i + size] for i in range(0, len(paths), size)]
    start = time.monotonic()
    accepted = 0
    for i in range(len(slices) - 1, 599, -1):
        checkpoint = out / f"{i:04}.done"
        # The main queue only consumes a tail checkpoint after reports are complete.
        # Stop starting new tail work long before the forward workers reach this slice.
        if (out / f"{i - 25:04}.log").exists():
            break
        if checkpoint.exists():
            continue
        batch = slices[i]
        ready = [p for p in batch if (corpus / p).is_file()]
        found = {p: [p, "missing-source", "file missing", "-", {}] for p in batch if p not in ready}
        if ready:
            found.update(observe(ready, out, corpus, runner, f"tail-{i:04}",
                                 config["case_timeout"], config["batch_timeout"]))
        # Prefixes for the raw reports are disjoint even if the forward queue
        # advanced while this bounded process was running.
        if not (out / f"{i:04}.log").exists() and not checkpoint.exists():
            atomic_json(checkpoint, [found[p] for p in batch])
            accepted += len(batch)
        if i % 10 == 0:
            print(f"tail at {i}: {accepted} paths checkpointed, "
                  f"{accepted / (time.monotonic() - start):.1f} paths/s", flush=True)
    print(f"tail done: {accepted} paths checkpointed", flush=True)


if __name__ == "__main__":
    main()
