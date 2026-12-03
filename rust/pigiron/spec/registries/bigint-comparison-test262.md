---
id: bigint-comparison-test262
kind: registry
target: rust
depends: [bigint-guest-comparison, bigint-boxing-test262, test262]
affects: [BIGINT-COMPARE-QUAL-1, TEST262-SELECT-1, TEST262-RUN-1, TEST262-REPORT-1]
---

# Native profile 57 BigInt comparison baseline

The `bigint-comparison-development` shard attempts 61 strict originals.
It selects 60 BigInt comparison tests in the eight equality and relational expression
directories, plus `BigInt/prototype/toString/a-z.js`.
That built-in test runs an original mixed comparison in its inner loop, `i < radix`,
where `i` is a BigInt and `radix` is a Number.
The strict equality cases provide controls for primitive value identity, wrapper identity,
and other primitive types.
The arithmetic and boxing shards keep their existing scope.

The Array `sort/call-with-primitive.js` original tests receiver boxing.
The Array `toString/non-callable-join-string-tag.js` original uses a BigInt-valued
`join` property to test the fallback tag.
The Array resizable-buffer sorting cases require buffer and typed-array behavior, and
the staging BigInt large-bit-length test exercises `BigInt.asIntN` and `BigInt.asUintN`.
Those built-in families retain their existing dispositions.
A directed comparison with an Array operand isolates its ordinary coercion.

## Native results

Every official case throws TypeError during pinned `sta.js` initialization.
Each exact original-harness case record matches the corresponding record in the stored
full profile 57 report.
The own-method diagnostic uses the same cases and test sources with the established
single change to `sta.js`.

| Original source family | Attempted | Original harness errors | Own-method passes | Own-method unimplemented |
| --- | ---: | ---: | ---: | ---: |
| Strict equality and inequality | 16 | 16 | 16 | 0 |
| Abstract equality and inequality | 16 | 16 | 4 | 12 |
| Relational operators | 28 | 28 | 2 | 26 |
| Radix loop | 1 | 1 | 0 | 1 |
| Total | 61 | 61 | 22 | 39 |

The abstract equality passes cover same-kind BigInts and incomparable primitives.
The two relational passes exercise the expected TypeError with a Symbol operand.
The [case ledger](bigint-comparison57-test262.tsv) records strict case IDs, original
source SHA-256, outcomes, and exact adapter replies from both lanes.
The focused ID sequence, encoded as one UTF-8 case ID per line with a final LF, has
SHA-256 `10e7865b631da99f500e84663595ee54a5ac0d37cb785b78eb34fc27fb8760ba`.
The diagnostic contributes zero official passes.

The [directed probes](bigint-comparison57-probes.tsv) use independent strict Scripts
and an empty harness, outside the Test262 denominators.
Five of the 22 probes complete normally on profile 57, covering strict primitive
and wrapper identity, same-kind abstract equality, BigInt wrapper unboxing for
abstract equality, and relational TypeError with a Symbol.
The other 17 report unimplemented, including all four relational operators on
same-kind BigInts, Number precision and non-finite cases, BigInt/String conversion
and invalid strings, wrapper and ordinary-object coercion, Array coercion, and the
mixed comparison from the radix loop.
All 22 expected behaviors were checked independently with Node 22.23.4.

## Reproduction and selection audit

Use the pinned Test262 revision `380d42b73e4b386bdd4364655ca130b03c3ba735` with tree
SHA-256 `2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`.
The baseline used the final profile 57 native release adapter from the
[boxing qualification](bigint-boxing-test262.md#reproduction-and-final-build), Darwin
arm64, Node 22.23.4, and a 5,000 ms adapter timeout.
Set `corpus_dir` to the pinned tree and `engine` to that profile 57 executable.
Run from the repository root.
Both shard commands write reports and exit with status 1.

```sh
runner=rust/pigiron/conformance/test262.mjs
node "$runner" --corpus "$corpus_dir" --engine "$engine" --script-profile 57 \
  --shard bigint-comparison-development --report /tmp/comparison57-official.json
node "$runner" --corpus "$corpus_dir" --engine "$engine" --script-profile 57 \
  --shard bigint-comparison-development --diagnose-own-method \
  --report /tmp/comparison57-own-method.json
```

Join the official `cases` and the separate `diagnosticCases` on path and variant
in diagnostic order, hashing the original source bytes for each joined row.
The directed ledger contains the exact Script bodies and can be replayed independently.

```sh
python3 - "$engine" rust/pigiron/spec/registries/bigint-comparison57-probes.tsv <<'PY'
import json
import subprocess
import sys

engine, ledger = sys.argv[1:]
with open(ledger, encoding="utf-8") as rows:
    next(rows)
    for row in rows:
        label, body, expected = row.rstrip("\n").split("\t")
        source = '"use strict";\n' + json.loads(body)
        request = dict(harness=[], source=source, raw=False, scriptProfile=57,
                       **{"async": False})
        reply = subprocess.run([engine], input=json.dumps(request), text=True,
                               capture_output=True, check=True, timeout=5)
        assert json.loads(reply.stdout) == json.loads(expected), label
PY
```

The old and new inventory runs had identical release and selection summaries and
all 103,719 ordered case records, including original variants, flags, includes,
negative metadata, applicability details and exclusions.
Both inventory runs selected 38,163 variants for execution.
The before-and-after original arithmetic shard reports match every case record,
with 40 attempts.
The replay of the boxing shard matches every case record in its saved report,
with 104 attempts.
The focused official comparison reports match all 61 corresponding records in
the saved full profile 57 report.

| Artifact | SHA-256 |
| --- | --- |
| Pinned native release adapter | `b25383fc3f83c05ec5ab3d67389a2ce7fb1171112125772fed39b34e7121a96a` |
| Original full profile 57 report | `32629f1394ac2d2206ce265b48c4c2fa862bb199ed77516daf13b480f43d9f12` |
| Focused comparison original report | `cf7551a368840667029e059002a575a7f02e2d39d8e239759d4c38f9a463cd9a` |
| Focused comparison own-method report | `1efb44bf3f9de5f2c76133678890098e3a66ca7420f7d375a6b99a12c627420b` |
| Runner and selection policy, before | `1b45e096ffb4d499c2963aabe68fe0584f7c7d000effcc982cda3527d209eca0` |
| Runner and selection policy, after | `8c85249e06dcd7c03e7c24aea872fde9ef794aaf7f9396836b5923cfd1dbfb12` |
| Inventory case records as compact sorted-key JSON | `679fae78fa38b5a8dba5b9c6445f39478c11c05af59972719ddd09d3d7f660b4` |
| Per-case ledger | `a843afc88e374192a053b49ac41f21f9c934313a0a5e7c1868b1ee873aa2b7ec` |
| Directed probe ledger | `af78814e64cf6ab2fc8fda20adcd43aa101c23f6ac76a72a383c2bcbb1595dac` |
