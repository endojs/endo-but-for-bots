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

## Native profile 58 results

Profile 58 attempts the same 61 strict originals as profile 57.
The official focused reports match all case records and summaries across the two profiles.
All 61 focused originals still stop during the original `sta.js` initialization.
In the separate own-method diagnostic, all 61 pass, including the radix loop.
The 22 profile 57 passes have identical adapter replies, and all 39 former
unimplemented cases complete normally.
The [profile 58 case ledger](bigint-comparison58-test262.tsv) preserves both result lanes
and the SHA-256 of each original source.

| Profile and diagnostic shard | Attempted | Passed | Harness errors | Body failures | Unimplemented |
| --- | ---: | ---: | ---: | ---: | ---: |
| 57 comparison | 61 | 22 | 0 | 0 | 39 |
| 58 comparison | 61 | 61 | 0 | 0 | 0 |
| 57 boxing | 104 | 68 | 18 | 2 | 16 |
| 58 boxing | 104 | 71 | 18 | 2 | 13 |

Exactly three boxing diagnostic cases change from unimplemented to passed.
They are `BigInt/prototype/toString/a-z.js`, `equals/bigint-and-object.js`, and
`does-not-equals/bigint-and-object.js`.
The other 101 records match exactly, including the original flags and includes and
the full adapter replies.
The [predecessor boxing residual ledger](bigint-boxing57-test262-residual.tsv)
describes the remaining locked-realm, exponentiation, bitwise, and shift dependencies.
On the same optimized executable, explicitly selecting profile 57 reproduced all 61
comparison and 104 boxing diagnostic case records from the saved profile 57 reports.
All 22 directed comparison probes complete normally on profile 58.
The directed and own-method observations contribute zero official passes.

### Full original-harness comparison

The profile 58 release run matches all 103,719 ordered case records from the saved
profile 57 run, including original metadata, applicability, exclusions, outcomes
and complete adapter replies.
The release and execution summaries match, and every focused original record also
matches its counterpart in the full profile 58 report.

| Native profiles | Attempted | Passed | Failed | Harness errors | Unimplemented | Excluded | Unclassified |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 57 and 58, each | 38,163 | 3,130 | 23 | 33,903 | 1,107 | 64,942 | 614 |

There were zero timeouts in either full run.
The release gate remains unsatisfied.

### Reproduction on the profile 58 adapter

Use the same pinned corpus and an optimized native profile 58 adapter built with
`conformance-cli`.
The measured binary was copied from the release target into the run directory
before executing any lane.
The host was Darwin arm64 with Node 22.23.4, using the default 5,000 ms adapter timeout.
Each command writes its own report.
The comparison diagnostic exits zero and the other three commands exit with status 1.

```sh
node "$runner" --corpus "$corpus_dir" --engine "$engine" --script-profile 58 \
  --shard bigint-comparison-development --report /tmp/comparison58-official.json
node "$runner" --corpus "$corpus_dir" --engine "$engine" --script-profile 58 \
  --shard bigint-comparison-development --diagnose-own-method \
  --report /tmp/comparison58-own-method.json
node "$runner" --corpus "$corpus_dir" --engine "$engine" --script-profile 58 \
  --shard bigint-boxing-development --diagnose-own-method \
  --report /tmp/boxing58-own-method.json
node "$runner" --corpus "$corpus_dir" --engine "$engine" --script-profile 58 \
  --report /tmp/comparison58-full-official.json
```

For the directed replay, set `scriptProfile=58` in the baseline procedure above
and expect `{"asyncComplete":false,"harnessEvaluated":0,"status":"normal"}` for
every probe.

| Artifact | SHA-256 |
| --- | --- |
| Native profile 58 optimized adapter | `6448c173c5a65f88f9ffe0e4ea683ec70f93f255776d1ebc39565e1f2c993cdc` |
| Runner and selection policy | `9899127d87f96b56f9714dee0a42f8a0b4cde77b2cedf8a43c6628c530a49002` |
| Focused comparison original report | `0d2fc6f1a30740440f53702baba8353aa1a0358a1b9c4bfc2e84e7861d6e6a81` |
| Focused comparison own-method report | `33dc1b7301c16f4bbd23829ee40277aa09fa875674e6be8d24dfdd9837849754` |
| Boxing own-method report | `757a56a5731c15b439ddbd49f698a7be81a30356de8c2ed7b559b670007e94a3` |
| Full profile 58 original report | `5f6f05c12b6d81c72cb527b15c882e905d18c62d442aeb342d65ca9122a344e3` |
| Full original case comparison | `661aaf65501130dc6bccbb90902ed219952e4e7f55416fd609db0b7a1b76ca06` |
| Directed comparison replay | `55d7b24db1e061a10232da52945a6a181babbb251b0c04e304d137aa24f3b209` |
| Per-case comparison ledger | `0a29d8dc62f29f7702c0c20ebe360e43bcd3c3ba3be80ecd7aa0823938189843` |
