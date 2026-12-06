"""Run the grouped rollback check in an isolated Cargo project."""
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
pigiron = HERE.parents[2]
ironhorse = Path(sys.argv[1]).resolve(strict=True)
with tempfile.TemporaryDirectory(prefix="paired-rollback-") as tmp:
    root = Path(tmp)
    manifest = (HERE / "Cargo.toml.in").read_text()
    for key, repo in (("PIGIRON_ROOT", pigiron), ("IRONHORSE_ROOT", ironhorse)):
        manifest = manifest.replace(key, json.dumps(str(repo))[1:-1])
    (root / "Cargo.toml").write_text(manifest)
    src = root / "src"
    src.mkdir()
    shutil.copyfile(HERE / "main.rs", src / "main.rs")
    shutil.copyfile(ironhorse / "rust/endo/src/ironhorse_engine.rs", src / "ironhorse_engine.rs")
    subprocess.run(["cargo", "run", "--release", "--offline", "-j2"], cwd=root, check=True)
