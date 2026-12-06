import os
from pathlib import Path
import random
import shutil
import subprocess
import sys

os.chdir(Path(__file__).resolve().parent)
process = "process.py"
exe = "target/release/examples/wake_red"

def run(*args):
    subprocess.run([sys.executable, process, "180", exe, *map(str, args)], check=True)

for n in (1024, 1_000_000):
    seed = Path(f"wake-{n}.sqlite")
    if not seed.exists():
        run("seed", seed, n)
    x = 0x57ab376d
    keyed = {}
    with open(f"oracle-{n}.tsv", "w") as oracle:
        for i in range(n):
            x = (x * 1664525 + 1013904223) % 2**32
            keyed[2 * i] = x
            print(2 * i, x, sep="\t", file=oracle)
    for label, key in (("first", 0), ("middle", n), ("last", 2 * n - 2),
                       ("choice", 2 * random.Random(742139).randrange(1, n - 1)),
                       ("gap", n + 1), ("outside", 2 * n), ("plain", 0)):
        sample = Path(f"wake-{n}-{label}.sqlite")
        if sample.exists():
            sample.unlink()
        shutil.copyfile(seed, sample)
        print(f"run={label} n={n}", flush=True)
        run("plain" if label == "plain" else "probe", sample, n, key,
            42 if label == "plain" else keyed.get(key, "miss"))
