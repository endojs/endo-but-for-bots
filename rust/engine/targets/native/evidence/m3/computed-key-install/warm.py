"""Build pinned release probes and compare timed delivery in fresh processes."""
import argparse
from pathlib import Path
import shutil
import statistics
import subprocess
import tempfile

PACKET = Path(__file__).resolve().parent
ROOT = Path(subprocess.check_output(
    ["git", "-C", str(PACKET), "rev-parse", "--show-toplevel"], text=True).strip())
SHAPES = ("settled-static", "settled-computed", "pending-static", "pending-computed")


def build(revision, binary):
    with tempfile.TemporaryDirectory() as temporary:
        work = Path(temporary)
        with (work / "source.tar").open("wb") as stream:
            subprocess.run(["git", "archive", revision, "rust/engine"], cwd=ROOT,
                           stdout=stream, check=True)
        subprocess.run(["tar", "-xf", "source.tar"], cwd=work, check=True)
        engine = work / "rust/engine"
        examples = engine / "ironhorse-vm/examples"
        examples.mkdir(exist_ok=True)
        shutil.copy(PACKET / "warm.rs", examples / "computed_key_warm.rs")
        subprocess.run(["cargo", "+1.91.1", "build", "--release", "--locked", "--offline",
                        "-p", "ironhorse-vm", "--features", "consensus,native-view-harden",
                        "--example", "computed_key_warm", "--target-dir", str(work / "target")],
                       cwd=engine, check=True)
        shutil.copy(work / "target/release/examples/computed_key_warm", binary)


def compare(before, after):
    receipts = {}
    times = {}
    print("sample\tbuild\tshape\titerations\traw\tgross\tdispatched\tnanoseconds")
    for sample in range(13):
        builds = [("before", before), ("after", after)]
        if sample % 2:
            builds.reverse()
        for shape in SHAPES:
            for label, executable in builds:
                row = subprocess.check_output([executable, shape], text=True).strip().split("\t")
                assert len(row) == 6 and row[0] == shape
                assert receipts.setdefault(shape, row[1:5]) == row[1:5], row
                print(sample, label, *row, sep="\t")
                if sample:
                    times.setdefault((shape, label), []).append(int(row[-1]))
    for shape in SHAPES:
        before_ns, after_ns = (statistics.median(times[shape, label]) for label in ("before", "after"))
        print(f"# {shape} median before_ns={before_ns:g} after_ns={after_ns:g}"
              f" ratio={after_ns / before_ns:.3f}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    compiler = commands.add_parser("build")
    compiler.add_argument("revision")
    compiler.add_argument("binary", type=Path)
    runner = commands.add_parser("compare")
    runner.add_argument("before", type=Path)
    runner.add_argument("after", type=Path)
    options = parser.parse_args()
    if options.command == "build":
        build(options.revision, options.binary.resolve())
    else:
        compare(options.before.resolve(), options.after.resolve())
