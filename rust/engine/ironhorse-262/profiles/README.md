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
  reads a result after the script (SpiderMonkey's printed `FAILED!`).
- `libjs/callback-prelude.js` and `callback-epilogue.js`: LibJS is graded
  per `test()` callback, as its runner reports. Each callback is a case:
  the whole script runs, every callback with it, and the case reads the
  outcome of its own callback alone, failing when that callback threw or
  never ran.
- `output-epilogue.js`: the check for the `output` adapter, which compares
  what the script printed with a ChakraCore baseline, Duktape's
  `/*=== ... ===*/` blocks, or Hermes' FileCheck `CHECK`, `CHECK-NEXT` and
  `CHECK-LABEL` lines.
- `scripts/generated.py`, `checks.js` and `checks-epilogue.js`: the
  `generated` adapter, for suites whose cases are tables or strings inside
  C++, Go, Rust, JSON or JavaScript test files (§ Generated profiles).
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

## Generated profiles

A `generated` profile's cases are written by `scripts/generated.py` from
its pinned files: each case is `checks.js`, then one check or a batch of
checks, then `checks-epilogue.js`, which throws once, after every check
ran, naming each failing check. Operands are built from their IEEE-754
bits (`__double__`), not parsed by the engine under test, and expected
spellings are re-derived by the ECMA-262 rules from the upstream digits.

- **`ryu`**: `String(x)` of each `ASSERT_D2S` operand in `d2s_test.cc`,
  `ieeeParts2Double` and `int64Bits2Double` forms included (the former ORs
  a 53-bit mantissa into the exponent's low bit, as upstream does), against
  Ryū's digits spelled by `Number::toString`. An operand repeated at a later
  line is checked once. One case per check, as jillclimb's 127.
- **`fast_float`**: `parseFloat` of each row of `javascript_fmt.cpp`'s
  `accept` and `accept_sloppy` lists, compared by `Object.is` with the
  row's value (the trailing junk is what `parseFloat` ignores). jillclimb's
  119 also compiles each rejected token and each row as source in both
  modes and reads the parse tree; with no parse tree here, those are left
  out, so 42 cases.
- **`go_big`**: the six tables jillclimb uses from `int_test.go`
  (`divisionSignsTests`, `quoTests`, `rshTests`, `lshTests`,
  `bitwiseTests`, `notTests`): truncating `/` and `%`, both shifts and the
  `TestLshRsh` round trip, `&`, `|`, `^`, `& ~` and `~` and `~~`, each
  compared as the decimal `String` of the result. Euclidean division and
  Go's representation checks are left out, as in jillclimb. One case per
  check, 182.
- **`double_conversion`**: every row of the three Gay tables
  (`gay-shortest.cc`, `gay-fixed.cc`, `gay-precision.cc`) as `String(x)`,
  `x.toFixed(n)` and `x.toPrecision(n)` checks against dtoa's digits. A
  case is a batch of 500 rows, so the 300,000 checks jillclimb counts one
  by one are 600 cases here, and one failing row marks its whole batch.
  The generator also derives each fixed and precision answer from the
  exact binary value by ECMA-262's rule (ties round up, where dtoa rounds
  to even) and would set a row aside where the two differ; none do at this
  pin. A shortest row whose digits differ from Python's `repr` would be
  set aside too; none do.
- **`regexpp`**: each pattern of `test/fixtures/parser/literal/*.json`,
  accepted or rejected as its fixture says, both as a literal (evaluated
  through indirect `eval`) and through `new RegExp(pattern, flags)`; a
  rejection is a `SyntaxError`. regexpp's trees, messages and offsets are
  not compared. A literal-level rejection (an empty body, a line
  terminator, an escaped closing slash) is checked as a literal only.
  Carried from jillclimb's `conflicts.tsv`: 23 rejections under an older
  `ecmaVersion` are set aside because a later fixture, and current
  ECMA-262, accepts the same literal (21 found by that rule, and
  `modifiers-invalid-2024` #2 and #3, which ES2025's modifiers accept).
  So 1,071 cases, and the 23 make jillclimb's 1,094. The fixtures marked
  `strict: true` turn Annex B off; Iron Horse is graded with Annex B, and
  none of those rejections is accepted under it at this pin.
- **`acorn`**: each `test` and `testFail` registration in
  `tests-class-features-2022.js`, accepted or rejected (`SyntaxError`) as a
  script through indirect `eval`, judged on acceptance and early errors,
  never the AST. The one `sourceType: "module"` registration is a module
  case with a parse-phase negative. Carried from jillclimb's
  `conflicts.tsv`: the two `ecmaVersion: 12` rejections (lines 1531 and
  2036) are set aside, since edition 13 and current ECMA-262 accept the
  same class fields. 158 cases.
- **`boa`**: each `#[test]` function of `builtins/map/tests.rs` and
  `builtins/regexp/tests.rs` is a case, its actions in order:
  `run_harness` defines Boa's `equals` and `arrayEquals`, a `run` source
  runs as the script's own code, and `assert`, `assert_eq` and
  `assert_native_error` evaluate their source through direct `eval` and
  check `true`, the expected value (`===`, NaN equal to itself) or the
  error's kind. Boa's error messages are its own wording and are not
  compared, and the three `assert_with_op` actions (Rust closures over
  Boa's display form) are left out. Direct `eval` stands in for Boa's
  script-per-action because Iron Horse's indirect `eval` and `Function`
  do not yet see a script's global `let` and `const` bindings. 40 cases.
- **`quickjs_ng`'s module tests**: `test_bigint.js` imports only
  `assert.js`, so it runs as a single-file module case with that import
  replaced by the helper's text (its `export`s dropped).
  `test_string_exports.js` is not adapted: its string export names need a
  second module, and `endot-ih` runs only single-file modules (an import
  is the named skip `unsupported-opcode:module:static-linking`).

## The profiles

Tier 1 of the supplemental-profiles study: ten engine suites, two parser
suites and four number-conversion suites. A script or output profile's
case is a whole script, and a generated profile's case is one upstream
check or a batch of them; jillclimb's counts are its own units (assertion
sequences, LibJS callbacks, one-line checks), so the two columns differ.

| Profile | Adapter | Cases | PASS | XFAIL | jillclimb count |
| --- | --- | --- | --- | --- | --- |
| `jerry` (JerryScript RegExp) | script | 20 | 13 | 7 | 20 |
| `mjsunit` (V8 ES6 iteration) | script | 22 | 14 | 8 | 22 |
| `non262` (SpiderMonkey RegExp) | script | 4 | 4 | 0 | 4 |
| `jsc` (JavaScriptCore stress) | script | 54 | 43 | 11 | 53 |
| `libjs` (LibJS Iterator, Proxy) | script, per callback | 362 | 206 | 156 | 362 |
| `quickjs_ng` (QuickJS-NG) | script | 3 | 2 | 1 | 4 |
| `chakra` (ChakraCore Array) | output | 46 | 31 | 15 | 48 |
| `duktape` (Duktape JSON) | output | 46 | 36 | 10 | 42 |
| `hermes` (Hermes BigInt, destructuring) | output | 39 | 32 | 7 | 38 |
| `boa` (Boa Map, RegExp) | generated | 40 | 35 | 5 | 39 |
| `acorn` (Acorn class features) | generated | 158 | 147 | 11 | 157 |
| `regexpp` (regexpp literals) | generated | 1,071 | 993 | 78 | 1,094 |
| `ryu` (Ryū d2s) | generated | 127 | 126 | 1 | 127 |
| `fast_float` (fast_float JavaScript format) | generated | 42 | 42 | 0 | 119 |
| `go_big` (Go math/big) | generated | 182 | 182 | 0 | 182 |
| `double_conversion` (double-conversion Gay tables) | generated | 600 | 575 | 25 | 300,000 |

Measured at the commit that last changed this table. Where the adapters are
coarser than jillclimb's, and what is left:

- **No assertion-count replay.** jillclimb also checks that each script
  ran its expected number of assertions, so a broken intrinsic cannot pass
  a negative assertion vacuously. Here a script passes when it completes
  and its epilogue is satisfied.
- **Engine-specific error text is graded.** jillclimb sets aside cases
  whose assertions need another engine's error messages
  (`implementation_details`); here they fail and sit in the known-failures
  list. 91 of `libjs`'s 156 are `toThrowWithMessage` checks of LibJS's
  wording; a callback-level row keeps them from hiding the callbacks that
  pass in the same file. 14 more are every callback of a file that
  exhausts Iron Horse's heap, and 8 need LibJS's host (`InternalError`,
  `runQueuedPromiseJobs`).
- **Not yet adapted.** `quickjs_ng`'s `test_string_exports.js`, which
  needs module linking (§ Generated profiles).
- **ChakraCore's catalog.** Every script with a baseline runs, without
  reading `rlexe.xml`'s per-test flags.
