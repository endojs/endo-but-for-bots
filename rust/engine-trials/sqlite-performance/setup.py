"""Prepare a disposable Cargo project from the trial sources."""
import argparse
import json
import shutil
from pathlib import Path

HERE = Path(__file__).resolve().parent


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("pigiron_checkout", type=Path)
    parser.add_argument("ironhorse_checkout", type=Path)
    parser.add_argument("destination", type=Path)
    args = parser.parse_args()
    args.destination.mkdir()
    shutil.copytree(HERE / "src", args.destination / "src")
    shutil.copyfile(HERE / "Cargo.lock", args.destination / "Cargo.lock")
    manifest = (HERE / "Cargo.toml.in").read_text()
    for token, checkout in (
        ("PIGIRON_ROOT", args.pigiron_checkout),
        ("IRONHORSE_ROOT", args.ironhorse_checkout),
    ):
        # The token is inside TOML basic-string quotes.
        manifest = manifest.replace(token, json.dumps(str(checkout.resolve()), ensure_ascii=False)[1:-1])
    (args.destination / "Cargo.toml").write_text(manifest)


if __name__ == "__main__":
    main()
