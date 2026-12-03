from pathlib import Path
import os
import random
import shutil
import signal
import subprocess
import sys

here = Path(__file__).resolve().parent
graph = Path(sys.argv[1])
stage = here / "isolated"
for name in ("bigint-arithmetic", "bigint-representation"):
    src, dest = graph / "gen" / name, stage / name
    for file in ("src/lib.rs", "Cargo.toml", "Cargo.lock"):
        (dest / file).parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(src / file, dest / file)
unit = stage / "bigint-representation"
(unit / "check").mkdir(exist_ok=True)
shutil.copyfile(graph / "gen/bigint-representation/check/checks.rs", unit / "check/checks.rs")
shutil.copyfile(here / "adv-python-oracle.rs", unit / "check/adv-python-oracle.rs")
with (unit / "Cargo.toml").open("a") as f:
    f.write('\n[[test]]\nname = "adv-python-oracle"\npath = "check/adv-python-oracle.rs"\n')
rng = random.Random(0x494E444550)
with (here / "vectors.tsv").open("w") as f:
    for i in range(100_000):
        length = (i % 79) if i < 99_975 else 32765 + i % 12
        value = rng.getrandbits(length * 8)
        if i % 9 == 0:
            value = 1 << (i % 513)
        if i % 13 == 0:
            value *= 1 << (i % 61)
        if i % 97 == 0:
            value = 0
        negative = bool(i % 2 and value)
        length = (value.bit_length() + 7) // 8
        payload = bytes((negative,)) + value.to_bytes(length, "big")
        words = []
        while value:
            value, digit = divmod(value, 2**32)
            words.append(f"{digit:08x}")
        print(payload.hex(), ",".join(words), sep="\t", file=f)
    for i in range(100_000):
        count = [i, 2**62 + i % 33 - 16, rng.getrandbits(64), i % 2][i % 4]
        top = [0, 1, 255, 256, 65535, 65536, 16777215, 16777216, 2**32 - 1, rng.getrandbits(32)][i % 10]
        width = 1 if not count and not top else 1 + 4 * (count - 1) + (top.bit_length() + 7) // 8
        expected = "M" if bool(count) != bool(top) else "O" if width >= 2**64 else str(width)
        print(count, top, expected, sep="\t", file=f)

env = os.environ | {"CARGO_TARGET_DIR": str(here / "build"), "ORACLE_TSV": str(here / "vectors.tsv")}
args = ["cargo", "+1.91.1", "test", "--frozen", "--manifest-path", str(unit / "Cargo.toml")]
for flags in ([], ["--release"]):
    task = subprocess.Popen(args + flags + ["--", "--nocapture", "--test-threads=1"], env=env, start_new_session=True)
    try:
        if code := task.wait(timeout=45):
            sys.exit(code)
    except subprocess.TimeoutExpired:
        os.killpg(task.pid, signal.SIGKILL)
        task.wait()
        raise
