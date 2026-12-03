---
id: bigint-operators-test262
kind: registry
target: rust
depends: [bigint-guest-operators, bigint-comparison-test262, bigint-boxing-test262, script-exponentiation, test262]
affects: [BIGINT-OPERATORS-QUAL-1, TEST262-SELECT-1, TEST262-RUN-1, TEST262-REPORT-1]
---

# Native BigInt operator Test262 qualification

## Selection

The `bigint-operators-development` shard selects 108 strict originals under the
existing pinned-corpus inventory.
It covers 45 BigInt unary, bitwise, shift and exponentiation expressions,
35 Number compound-assignment reference cases, and 28 `Math.pow` originals.
The compound originals cover one computed public-key family and four private
reference families for each of `&=`, `|=`, `^=`, `<<=`, `>>=`, `>>>=`, and `**=`.
The pinned compound-assignment directory has no BigInt-specific originals for
these operators, and the `Math.pow` originals have no BigInt operands.
The directed probes exercise BigInt assignments and the `Math.pow` BigInt
coercion boundary separately.
The three BigInt logical-assignment cases exercise a separate operator family.

The ordered case IDs, one UTF-8 ID per line with a final LF, hash to
`c010d1f672839aefb24574e2f1bd9bad577de05d75af3ef4cb4a906dae46c520` with SHA-256.
The selector adds a development shard and a native profile 59 argument.
The before-and-after inventories had identical release and selection summaries,
including the complete ordered 103,719 case records and 38,163 variants permitted
to execute.
The existing Number bitwise and exponentiation shards retain their scope.

## Profile 58 baseline

The original `sta.js` initialization throws TypeError for all 108 focused cases.
The own-method diagnostic changes the existing inherited `Test262Error.prototype`
assignment in `sta.js` to an own definition.
Its remaining three harness errors stop at the unchanged `propertyHelper.js` used
by the `Math.pow` length, name and descriptor cases.
The 35 original compound reference bodies all pass this diagnostic.
All six BigInt unsigned-right-shift originals also pass, including the required
TypeError outcomes.

| Original source family | Count | Own-method passes | Own-method harness errors | Own-method unimplemented |
| --- | ---: | ---: | ---: | ---: |
| BigInt unary and binary expressions | 45 | 18 | 0 | 27 |
| Number compound references | 35 | 35 | 0 | 0 |
| Math.pow | 28 | 25 | 3 | 0 |
| Total | 108 | 78 | 3 | 27 |

An empty-harness directed Script confirms that the profile 58 `Math.pow` path
calls a throwing exponent hook after the base hook returned a BigInt.
The same observation under `**` is the required operator behavior.
A separate directed `Math.pow(1n, 1n)` call yields unimplemented under profile 58.

## Reproduction

Use Test262 revision `380d42b73e4b386bdd4364655ca130b03c3ba735` with tree SHA-256
`2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`.
The measured host was Darwin arm64, with Node 22.23.4 and a 5,000 ms adapter timeout.
Use the pinned native release executables and set `profile` to 58 or 59.
Each command emits a separate report.

```sh
runner=rust/pigiron/conformance/test262.mjs
node "$runner" --corpus "$corpus_dir" --engine "$engine" --script-profile "$profile" \
  --shard bigint-operators-development --report "/tmp/operators-$profile-original.json"
node "$runner" --corpus "$corpus_dir" --engine "$engine" --script-profile "$profile" \
  --shard bigint-operators-development --diagnose-own-method \
  --report "/tmp/operators-$profile-own-method.json"
node "$runner" --corpus "$corpus_dir" --engine "$engine" --script-profile "$profile" \
  --report "/tmp/operators-$profile-full.json"
```

The boxing and Number control shards are `bigint-boxing-development`,
`bitwise-development`, and `exponentiation-development`.
Run boxing with `--diagnose-own-method` and the Number controls with the
original harness.

| Baseline artifact | SHA-256 |
| --- | --- |
| Pinned profile 58 adapter | `6448c173c5a65f88f9ffe0e4ea683ec70f93f255776d1ebc39565e1f2c993cdc` |
| Profile 58 focused originals | `0b383369b70b4ab79d2fc0c68e0733e59f67a0914ba96f52e8d1b32633dbf3ca` |
| Profile 58 own-method diagnostic | `a0be0fc7cf6104acb574aa51d3ce929c643a60d405bb53e94787d2fcc8d9b485` |
| Profile 58 directed Script probes | `cadfbecf840ad7eafa61af261e78dad1a02de4cb360e213a2e3ff0d8fcf9c152` |
| Profile 58 boxing diagnostic | `757a56a5731c15b439ddbd49f698a7be81a30356de8c2ed7b559b670007e94a3` |
| Profile 58 full original report | `5f6f05c12b6d81c72cb527b15c882e905d18c62d442aeb342d65ca9122a344e3` |
| Selector and selection policy for focused reports | `4c4945dd0f9e92a50e9411fa4482949d4499b72e455cbfb9b74ee7c1a76d2f63` |

## Native profile 59 results

The focused original reports match all case records and summaries.
Each still records 108 original `sta.js` harness errors.
The own-method diagnostic passes all 45 BigInt operator bodies and all 35
Number compound reference bodies.
It retains the three `propertyHelper.js` initialization errors in the
`Math.pow` metadata cases.

| Diagnostic shard and profile | Attempted | Passed | Harness errors | Body failures | Unimplemented |
| --- | ---: | ---: | ---: | ---: | ---: |
| Operators 58 | 108 | 78 | 3 | 0 | 27 |
| Operators 59 | 108 | 105 | 3 | 0 | 0 |
| Boxing 58 | 104 | 71 | 18 | 2 | 13 |
| Boxing 59 | 104 | 84 | 18 | 2 | 0 |

All 27 focused changes and all 13 boxing changes are from unimplemented to passed.
The remaining focused and boxing diagnostic rows match their predecessor case
records, including their full adapter replies.
The boxing changes include `Number/bigint-conversion.js`, whose original uses
BigInt exponentiation to construct numeric edge values.
The remaining boxing harness and body outcomes retain the dependencies described
in the [boxing residual ledger](bigint-boxing57-test262-residual.tsv).
The diagnostics contribute zero official passes.
Selecting profile 58 explicitly on the same optimized executable reproduces
all 108 saved profile 58 focused diagnostic records.

The [focused case ledger](bigint-operators-test262.tsv) records both profile
diagnostics and the shared official outcome and adapter reply, with hashes of the
unchanged upstream test source.
The [directed ledger](bigint-operators-probes.tsv) records exact strict guest
Script bodies and the adapter replies on both profiles.
All 11 profile 59 directed probes complete normally.
They cover the BigInt operator paths, compound writes, signed shifts and saturation,
negative exponent RangeError, unsigned-right-shift TypeError, `Math.pow`'s early
ToNumber failure, and the inherited Number and operator coercion paths.
The directed comparison also verifies the expected results in Node 22.23.4.

Run a directed replay against either native adapter by setting `engine` and
`profile`, preserving the empty harness and strict Script directive.

```sh
python3 - "$engine" "$profile" rust/pigiron/spec/registries/bigint-operators-probes.tsv <<'PY'
import json
import subprocess
import sys

engine, profile, ledger = sys.argv[1:]
profile = int(profile)
assert profile in (58, 59)
with open(ledger, encoding="utf-8") as rows:
    next(rows)
    for row in rows:
        label, body, previous, current = row.rstrip("\n").split("\t")
        source = '"use strict";\n' + json.loads(body)
        request = {"harness": [], "source": source, "raw": False,
                   "scriptProfile": profile, "async": False}
        reply = subprocess.run([engine], input=json.dumps(request), text=True,
                               capture_output=True, check=True, timeout=5)
        assert json.loads(reply.stdout) == json.loads(previous if profile == 58 else current), label
PY
```

The original Number control reports match every ordered case record and summary.
The bitwise shard returns 60 official passes and 394 harness errors.
The exponentiation shard returns 13 official passes and 67 harness errors.

### Full official replay

The fresh profile 58 run reproduced its previously recorded full report byte
for byte.
The profile 59 full replay matches all 103,719 ordered case records and both
release and execution summaries, including flags, includes, negative metadata,
applicability, exclusions and exact adapter replies.
For each profile, all 108 focused original rows also match the corresponding
full-run rows.

| Native profiles | Attempted | Passed | Failed | Harness errors | Unimplemented | Excluded | Unclassified |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 58 and 59, each | 38,163 | 3,130 | 23 | 33,903 | 1,107 | 64,942 | 614 |

Both full runs recorded zero timeouts and exited with status 1.
The release gate remains unsatisfied.

| Candidate artifact | SHA-256 |
| --- | --- |
| Profile 59 optimized native adapter | `671b9a9d99e1268ce9d3c4fcbdb970e826d8abd14aca2ec48084954ccc43b7a5` |
| Profile 59 focused originals | `0dc2bc7f0ed8cf0e2a19eb3b1a4e4d9a1bbe2f205f0a2f1adeff9274a78932ed` |
| Profile 59 own-method diagnostic | `deb8ec56d24f329736b16361c6912bc715030d05da5e9a7263bd2a6eb9c43f7c` |
| Profile 59 boxing diagnostic | `26dfa8508bb615b54e6f950f583278a28c0f5544689317da9835dd1cb416c79d` |
| Profile 59 full original report | `e81364f471c4b8cfdebd475c6a451b60cc91ff311ae91016af2298c73bc6f34f` |
| Full original report comparison | `02ab38dd5d8e08b5c8c88b37c699ec2c939eaa125dc0b41e3d682b595dfd1ae6` |
| Profile 59 directed Script probes | `8ca49db62a1f9ba1f0a7aa529ae5cae2283328d3bf06dea2ab5d0a4bf78f5145` |
| Focused and control report comparison | `04f4f45036b55cc24aadc4bc7d4a323cae3674e571e3f9d4dc9a238ef3426c5d` |
| Focused case ledger | `62b71cbfca28519c6ec91b01ff7350df2cf9ec3bfb099e46531a29dec238e78f` |
| Directed probe ledger | `25c58c5d2f52237777460f805301c14ac5de9563c9bfe675e507b7d44fa4711b` |
