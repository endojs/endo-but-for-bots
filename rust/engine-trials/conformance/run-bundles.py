"""Test source admission, initialization and checked bundle invocation."""

import argparse
import json
from pathlib import Path

from paired import iron_run, pig_run, sha, strict_source

THIX_EXPORTS = {
    "exec": "makeExecScope",
    "factory": "make",
    "session": "makeSpareMaker",
}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pig", type=Path, required=True)
    parser.add_argument("--iron", type=Path, required=True)
    parser.add_argument("--endo", type=Path, nargs="+", required=True)
    parser.add_argument("--thix", type=Path)
    parser.add_argument("--worker", type=Path)
    parser.add_argument("--timeout", default=20, type=float)
    parser.add_argument("--fuel", default=1_000_000, type=int)
    args = parser.parse_args()

    def check(name, phase, source, helpers=(), worker=False):
        negative = {"phase": "parse"} if phase == "compile" else None
        outcomes = {
            "pig": pig_run(args, source, helpers, negative=negative),
            "iron": iron_run(
                args, source, helpers, negative=negative, locked=not worker, loose=worker
            ),
        }
        print(json.dumps({
            "name": name, "phase": phase, "inputBytes": len(source),
            "inputSha256": sha(source), "helperSha256": list(map(sha, helpers)),
            **outcomes,
        }), flush=True)

    for directory in args.endo:
        for init in sorted(directory.glob("*.init.js")):
            stem = init.name.removesuffix(".init.js")
            name = f"{directory.name}/{stem}"
            invocation = init.with_name(stem + ".invoke.js").read_bytes()
            check(name, "compile", invocation)
            check(name, "initialize", init.read_bytes())
            check(name, "invoke", invocation)

    if args.thix:
        for name, export in THIX_EXPORTS.items():
            source = (args.thix / (name + ".js")).read_bytes()
            check(f"thix-{name}", "compile", strict_source(source))
            checked = strict_source(
                b"const guest = " + source.rstrip().removesuffix(b";")
                + f';\nif (typeof guest.{export} !== "function") throw TypeError("export");\n"ok";\n'.encode()
            )
            check(f"thix-{name}", "initialize-bare", checked)

    if args.worker:
        boot = (args.worker / "boot.js").read_bytes()
        peer = (args.worker / "worker-peer.js").read_bytes()
        check("thix-worker-boot", "compile", boot)
        check("thix-worker-peer", "compile", peer)
        check(
            "thix-worker", "initialize",
            strict_source(
                b'if (typeof thixotropeDispatch !== "function") throw TypeError("dispatch");\n"ok";'
            ),
            [boot, peer],
            worker=True,
        )
        prelude_path = args.worker / "guest-prelude.js"
        if prelude_path.exists():
            prelude = prelude_path.read_bytes()
            for name in THIX_EXPORTS:
                launch = (args.worker / (name + ".launch.js")).read_bytes()
                check("thix-" + name, "load-guest", launch, [boot, peer, prelude], worker=True)

        for directory in args.endo:
            for counter in sorted(directory.glob("counter.*.invoke.js")):
                check(f"{directory.name}/{counter.name}", "worker-invoke", counter.read_bytes(),
                      [boot, peer], worker=True)


if __name__ == "__main__":
    main()
