# Supplemental test profiles

Other engines' and libraries' own test suites, run on Iron Horse alone and
graded apart from test262. They catch regressions those engines met that
test262 under-covers: iterator closing, destructuring, array length edges,
generator corners, RegExp syntax, JSON, BigInt.

They are **informational**. The nightly `ironhorse-full-test262.yml` sweep
runs them in their own step, with `continue-on-error`, and reports one
summary row per profile; they never fail the night, and nothing in per-PR CI
runs them. Parity with XS stays the bar.

## The pieces

- `manifest.tsv`: every pinned upstream file, as profile, GitHub project,
  revision, path and SHA-256. The pins are copied from
  [openai/jillclimb](https://github.com/openai/jillclimb) at
  `e5474ac9121e949be6c1de8c71cf2e58aa5415dc`
  (`tests/conformance/additional/<profile>/pins.MODULE.bazel`, Apache-2.0).
  The fixtures are fetched, never vendored: each upstream keeps its own
  license, and the manifest pins exactly which bytes run.
- `profiles.tsv`: each profile's tier, adapter, title, which pinned paths
  are cases, and which are helpers prepended to every case.
- `<profile>/shim.js`: the few host functions the suite's own shell
  provided (`print`, JerryScript's one-argument `assert`, jsc's
  `testLoopCount`), and `<profile>/epilogue.js` where the suite's runner
  reads a result after the script (LibJS's `__TestResults__`, SpiderMonkey's
  printed `FAILED!`).
- `output-epilogue.js`: the check for the `output` adapter, which compares
  what the script printed with a ChakraCore baseline, Duktape's
  `/*=== ... ===*/` blocks, or Hermes' FileCheck `CHECK`, `CHECK-NEXT` and
  `CHECK-LABEL` lines.
- `<profile>/known-failures.txt`: the profile's known failures, exact
  `case:mode` IDs, shrink-only by convention, as
  `expectations/known-failures.txt` is for test262.

`scripts/profiles.py` fetches, builds and runs them. A built profile is a
test262-shaped tree whose cases are `raw` scripts: the shim, the helpers,
the unmodified upstream script (its leading `"use strict"` hoisted above
the shim), then the epilogue. `endot-ih --no-oracle` grades the tree with
the same verdicts as test262's spec grade (PASS, FAIL, XFAIL, XPASS).
There is no XS oracle here: most of these suites test parts of the language
XS omits, and a peer engine never grades.

## Running them

```sh
cd rust/engine
cargo build --locked --release -p ironhorse-262 --bin endot-ih
p=ironhorse-262/scripts/profiles.py
python3 $p fetch --cache /var/tmp/ih-profiles/fixtures
python3 $p build --cache /var/tmp/ih-profiles/fixtures --out /var/tmp/ih-profiles/built
python3 $p run --out /var/tmp/ih-profiles/built \
  --endot-ih target/release/endot-ih --report /var/tmp/ih-profiles/report
```

`run` writes each profile's `endot-ih` report (`<profile>.yaml`) and log,
and `summary.md` and `summary.json`. A profile's status is `fail` when it
has a FAIL (a new failure) or an XPASS (a fixed case still listed). After a
fix, `run --update-known-failures` rewrites the lists; the diff should only
remove lines. `ironhorse-xst <case>` prints why one built case fails.

The unit tests: `python3 -m unittest discover -s ironhorse-262/scripts -p 'test_*.py'`.

## The profiles

Tier 1 of the supplemental-profiles study: ten engine suites, two parser
suites and four number-conversion suites. Cases here are whole scripts;
jillclimb's counts are its own units (assertion sequences, LibJS
callbacks, one-line checks), so the two columns differ.

| Profile | Adapter | Cases | PASS | XFAIL | jillclimb count |
| --- | --- | --- | --- | --- | --- |
| `jerry` (JerryScript RegExp) | script | 20 | 13 | 7 | 20 |
| `mjsunit` (V8 ES6 iteration) | script | 22 | 14 | 8 | 22 |
| `non262` (SpiderMonkey RegExp) | script | 4 | 4 | 0 | 4 |
| `jsc` (JavaScriptCore stress) | script | 54 | 43 | 11 | 53 |
| `libjs` (LibJS Iterator, Proxy) | script | 49 | 10 | 39 | 362 |
| `quickjs_ng` (QuickJS-NG) | script | 2 | 1 | 1 | 4 |
| `chakra` (ChakraCore Array) | output | 46 | 31 | 15 | 48 |
| `duktape` (Duktape JSON) | output | 46 | 36 | 10 | 42 |
| `hermes` (Hermes BigInt, destructuring) | output | 39 | 32 | 7 | 38 |
| `boa` | pending | | | | 39 |
| `acorn` | pending | | | | 157 |
| `regexpp` | pending | | | | 1,094 |
| `ryu` | pending | | | | 127 |
| `fast_float` | pending | | | | 119 |
| `go_big` | pending | | | | 182 |
| `double_conversion` | pending | | | | 300,000 |

Measured at the commit that added this file. Where the adapters are
coarser than jillclimb's, and what is left:

- **No assertion-count replay.** jillclimb also checks that each script
  ran its expected number of assertions, so a broken intrinsic cannot pass
  a negative assertion vacuously. Here a script passes when it completes
  and its epilogue is satisfied.
- **Engine-specific error text is graded.** jillclimb sets aside cases
  whose assertions need another engine's error messages
  (`implementation_details`); here they fail and sit in the known-failures
  list. Most of `libjs`'s 39 are `toThrowWithMessage` checks of LibJS's
  wording inside otherwise passing files, which callback-level rows would
  separate.
- **Not yet adapted.** `quickjs_ng`'s two module tests (`test_bigint.js`,
  `test_string_exports.js`); `boa`, whose cases are JavaScript strings
  inside Rust test files; the parsers (`acorn`'s AST tests and `regexpp`'s
  JSON fixtures, judged on acceptance and early errors); and the
  number-conversion suites, whose C++ and Go tables become
  `Number.prototype.toString`, `toFixed`, `toPrecision`, `parseFloat` and
  `BigInt` checks. Their files are pinned and fetched already.
- **ChakraCore's catalog.** Every script with a baseline runs, without
  reading `rlexe.xml`'s per-test flags.
