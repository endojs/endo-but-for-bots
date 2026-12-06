"""Small controls for the paired language and application observations."""

import argparse
import json
from pathlib import Path

from paired import harness_for, iron_run, pig_run, select, sha, strict_source, verdict

PROBES = {
    "frozen-object-prototype": """
        if (!Object.isFrozen(Object.prototype)) throw RangeError("mutable");
    """,
    "frozen-inherited-assignment": """
        const record = {};
        record.toString = () => "own";
    """,
    "own-to-string": """
        const record = {};
        Object.defineProperty(record, "toString", { value: () => "own" });
        if (record.toString() !== "own") throw RangeError("own method");
    """,
    "function-global": 'if (typeof Function !== "function") throw ReferenceError("Function");',
    "float64array-global": 'if (typeof Float64Array !== "function") throw ReferenceError("Float64Array");',
    "assert-global": 'if (typeof assert !== "function") throw ReferenceError("assert");',
    "unadmitted-source": """
        if (new Compartment().evaluate("22 + 20") !== 42) throw RangeError("result");
    """,
    "map-iterator-active-after-clear": """
        const map = new Map([["x", 1]]);
        const keys = map.keys();
        map.clear();
        map.set("y", 2);
        const next = keys.next();
        if (next.done || next.value !== "y") throw RangeError("missing y");
    """,
    "map-iterator-consumed-x-after-clear": """
        const map = new Map([["x", 1]]);
        const keys = map.keys();
        if (keys.next().value !== "x") throw RangeError("missing x");
        map.clear();
        map.set("y", 2);
        const next = keys.next();
        if (next.done || next.value !== "y") throw RangeError("missing y");
    """,
    "map-iterator-previously-done-after-clear": """
        const map = new Map([["x", 1]]);
        const keys = map.keys();
        if (keys.next().value !== "x" || !keys.next().done) throw RangeError("setup");
        map.clear();
        map.set("y", 2);
        if (!keys.next().done) throw RangeError("resurrected iterator");
    """,
    "is-view": """
        const view = new Uint8Array([1, 2, 3]);
        if (typeof ArrayBuffer.isView !== "function") throw ReferenceError("isView");
        if (!ArrayBuffer.isView(view) || ArrayBuffer.isView(Object.create(Uint8Array.prototype))) {
            throw RangeError("view brand");
        }
    """,
    "array-from-binding": """
        if (typeof Array.from !== "function") throw ReferenceError("Array.from");
    """,
    "string-trim-binding": """
        if (typeof String.prototype.trim !== "function") throw ReferenceError("trim");
    """,
    "string-split-binding": """
        if (typeof String.prototype.split !== "function") throw ReferenceError("split");
    """,
    "debugger-statement": "debugger;",
    "resize-binding": """
        if (typeof ArrayBuffer.prototype.resize !== "function") throw ReferenceError("resize");
    """,
    "fixed-buffer-alias": """
        const buffer = new ArrayBuffer(4);
        const all = new Uint8Array(buffer);
        const fixed = new Uint8Array(buffer, 1, 2);
        all[1] = 23;
        if (all.length !== 4 || fixed.length !== 2 || fixed[0] !== 23) {
            throw RangeError("alias");
        }
    """,
    "resizable-buffer-alias": """
        const buffer = new ArrayBuffer(4, { maxByteLength: 8 });
        const all = new Uint8Array(buffer);
        const fixed = new Uint8Array(buffer, 1, 2);
        all[1] = 23;
        let called = 0;
        buffer.resize({valueOf() { called += 1; return 1; }});
        if (called !== 1 || all.length !== 1 || fixed.length !== 0) {
            throw RangeError("shrink");
        }
        buffer.resize(5);
        if (all.length !== 5 || fixed.length !== 2 || fixed[0] !== 0) {
            throw RangeError("grow");
        }
    """,
}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pig", type=Path, required=True)
    parser.add_argument("--iron", type=Path, required=True)
    parser.add_argument("--endo", type=Path, required=True)
    parser.add_argument("--timeout", type=float, default=10)
    parser.add_argument("--fuel", type=int, default=1_000_000)
    parser.add_argument("--corpus", type=Path)
    parser.add_argument("--inventory", type=Path)
    args = parser.parse_args()
    if (args.corpus is None) != (args.inventory is None):
        parser.error("provide both --corpus and --inventory for the custom-error control")

    def check(name, source):
        print(json.dumps({
            "name": name, "inputBytes": len(source), "inputSha256": sha(source),
            "pig": pig_run(args, source, []),
            "iron": iron_run(args, source, []),
            "ironUnlocked": iron_run(args, source, [], locked=False),
        }))

    for name, source in PROBES.items():
        check(name, strict_source((source + '\n"ok";').encode()))

    for size in (65536, 65537):
        fixed = strict_source(b'/**/\n"ok";')
        index = fixed.index(b"*/")
        source = fixed[:index] + b"x" * (size - len(fixed)) + fixed[index:]
        check("source-size-" + str(size), source)

    for depth in (48, 62, 63, 64, 65, 80, 128):
        body = """
          function recurse(n) { return n === 0 ? 0 : 1 + recurse(n - 1); }
          if (recurse(DEPTH) !== DEPTH) throw RangeError("recursion");
          "ok";
        """.replace("DEPTH", str(depth))
        check("recursive-call-" + str(depth), strict_source(body.encode()))

    init = (args.endo / "base64.endoScript.init.js").read_bytes()
    check("base64-encode", init + b'''
      if (app.encodeBase64(new Uint8Array([102, 111, 111])) !== "Zm9v") {
        throw RangeError("encode");
      }
      "ok";
    ''')
    check("base64-decode", init + b'''
      const bytes = app.decodeBase64("Zm9v");
      if (bytes.length !== 3 || bytes[0] !== 102 || bytes[2] !== 111) {
        throw RangeError("decode");
      }
      "ok";
    ''')
    invoke = (args.endo / "base64.endoScript.invoke.js").read_bytes()
    # Localization only. The trial passes a genuine Uint8Array, for which the
    # two predicates agree. This substitution is invalid as a polyfill.
    before = b"ArrayBuffer.isView(bytes)"
    assert invoke.count(before) == 1
    diagnostic = invoke.replace(before, b"bytes instanceof Uint8Array")
    check("base64-native-input-brand-control", diagnostic)

    if args.corpus:
        for entry in select(json.loads(args.inventory.read_text()), 0):
            if entry.get("negative", {}).get("type") != "Test262Error":
                continue
            original = (args.corpus / entry["path"]).read_bytes()
            # These cases use only a directly constructed Test262Error as a
            # sentinel for executed text. Substitute a native sentinel so
            # both host boundaries can identify the type without a guest trap.
            assert b"throw new Test262Error(" in original
            source = strict_source(original)
            _, _, helpers = harness_for(args, entry)
            helpers.append(b'"use strict"; Test262Error = RangeError;')
            expected = {"phase": "runtime", "type": "RangeError"}
            print(json.dumps({
                "name": "custom-error-control", "path": entry["path"],
                "bodySha256": sha(source),
                "pig": verdict(pig_run(args, source, helpers, negative=expected), expected, False),
                "iron": verdict(iron_run(args, source, helpers, negative=expected), expected, False),
            }))


if __name__ == "__main__":
    main()
