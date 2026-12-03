---
id: derived-classes-test262
kind: registry
target: rust
depends: [derived-classes, script-derived-classes, script-derived-class-abi, test262, sqlite, base-classes-test262]
affects: [DERIVEDCLASS-QUAL-1, DERIVEDCLASS-NATIVE-1, DERIVEDCLASS-VERIFY-1, DERIVEDCLASS-RECOVER-1, TEST262-SELECT-1, TEST262-RUN-1, AOT-VERIFY-1, AOT-RESTART-1]
---

# Native qualification for public derived classes

## Native acceptance and supplementary transfer

All 775 native Rust tests passed at `fbe317ef4aa532550e7874d062f6e22bcfbf5d1e`,
with 20 ignored. The suite ran serially against a fresh archive of that commit.

After native acceptance Chrome and the native host transferred the derived-class fixture
in both directions. The ordinary transfer matched the native SQLite retry, exhausting
372 credits and settling with 373. Verification matched the uninterrupted native result
at 185 credits. The retained consumer reply reproduced its native state and output,
publishing byte 63 for 959 credits.

| Artifact | SHA-256 |
| --- | --- |
| Native checkpoint host | `98b2146dd2ad738c59056f654b5956f24f14b8f8016f27a2e824958a1c96767f` |
| Wasm checkpoint host | `c19a4b22c0de0b1abc2e02a01f13112a24350b8b8f661eb1697a0db15054c35b` |
| Native controls | `7a406d9f286813bb77771fb77fb4b23cebb74ef8a206aafa4d5b513a191a77fa` |

## Pinned inventory

Use Test262 revision `380d42b73e4b386bdd4364655ca130b03c3ba735` and corpus tree
SHA-256 `2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`.
The [development inventory](derived-classes-test262-cases.tsv) records 463 strict
IDs, of which 80 expect parse SyntaxError and 383 use ordinary evaluation.
The file's SHA-256 is
`07acc119194bc7e6776a131d85022f323e750390ba208112a2cc57e198e43002`.
The first column after the header, with a line feed after each case ID,
has SHA-256 `d0ab0560eee13403ea26ef8f4ec9ae59c82c8facfc12f8e36548dd137fb5ce30`.

Derive the 456 rows marked `class` from the `--deferred` output of the
[base class inventory generator](base-classes-test262-inventory.mjs), using the
pinned corpus and unchanged engine-free release inventory.
Require the exact deferred output digest recorded in the
[base class qualification registry](base-classes-test262.md).
Keep every row whose comma-delimited dependencies include the exact token
`derived`. Retain its original dependencies as inventory provenance.
Add the seven rows marked `companion` by exact ID.
Join against the selector inventory by path and variant, require selected
engine-free outcomes, copy negative phase and type and include order, then sort
by case ID. Use `evaluate` for ordinary execution and `-` for absent columns.
A previous dependency label, including `new-target`, records how a case was
classified during base class work. It does not decide profile 34 applicability.
The development inventory is a focused slice of the release inventory.

The syntactic inventory tool can identify candidates.
Only the PigIron strict Script parser can certify the phase and kind of a
negative result under its admission rules.
Where a case reaches supported heritage or constructor behavior alongside a
separate unsupported feature, record each independent disposition and add a
direct supported witness.
Examples include absent native families, private elements, fields, static
blocks, dynamic compilation, alternate-target public reflection and multi-Script
fixtures. Keep each inherited selector exclusion or review row in the full report.
An official case that attempts to override a protected intrinsic may fail before
its constructor behavior is reached.
In particular, preserve the official result for
`test/language/statements/class/subclass/default-constructor-spread-override.js#strict`
and use a separate dispatch witness with an actual argument list and a zero
iterator-work observation.

## Official native Test262

Both release adapters used the profile 34 runner, unmodified Test262 harness and
pinned selector and corpus bytes.
The frozen profile 33 adapter was built from revision
`e89be9dffbfd2f9012aee7f6d304cd5e197c5db2`.
The profile 34 adapter was built from revision
`fbe317ef4aa532550e7874d062f6e22bcfbf5d1e`.

| Scope | Profile | Attempted | Passed | Harness error | Unimplemented | Failed |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Development shard | 33 | 463 | 2 | 0 | 461 | 0 |
| Development shard | 34 | 463 | 27 | 273 | 163 | 0 |
| Full release scope | 33 | 38,163 | 959 | 23,410 | 13,794 | 0 |
| Full release scope | 34 | 38,163 | 984 | 23,984 | 13,195 | 0 |

The full profiles agree on all 103,719 selection rows, including 64,942
excluded and 614 unclassified cases.
Every focused result matches its full-scope result.
The full run of the profile 34 adapter with explicit profile 33 selection
reproduces every predecessor case row and adapter reply.
The predecessor report produced with the profile 34 runner also reproduces
the historical report's complete case array.
The exclusion ledger remains under review and all official reports retain
`targetConformant: false`.

The 599 full-scope changes start from `unimplemented`.
All 25 new passes are development-shard parse negatives that report SyntaxError
with no harness execution. They cover four invalid heritage array expressions,
20 unowned SuperCalls in methods or accessors, and one strict-mode `with` statement.
Node also rejects each strict source independently.
Every other changed row stops in the original `sta.js` with a runtime TypeError
after one completed harness script.
The inherited frozen `Object.prototype.toString` prevents the assignment to
`Test262Error.prototype.toString`.
There are 273 such rows within the shard and 301 outside it.
The outside-shard rows include 155 Iterator, 27 Promise and 15 Set built-in cases,
plus language, staging and other built-in fixtures.
The [result ledger](derived-classes-test262-results.tsv) records each focused
ID and every changed ID outside the shard, with official and diagnostic replies
in separate columns.

The 163 remaining official shard `unimplemented` results include 162 with an
independent grammar dependency in the reviewed inventory.
These comprise 109 evaluation cases involving fields, private elements, static
blocks or async generators, and 53 parse negatives involving private elements
or async generators whose syntax or early errors remain unimplemented.
The other result is `superPropDestructuring.js`, which requires
[destructuring assignment](script-binding-patterns.md) to super properties.

## Own-method diagnostic

The separate diagnostic defines an own `Test262Error.prototype.toString`
property in `sta.js`.
It retains the frozen realm, test sources and other harness includes.

| Profile | Attempted | Passed | Failed | Unimplemented | Harness error |
| --- | ---: | ---: | ---: | ---: | ---: |
| 33 | 463 | 2 | 0 | 461 | 0 |
| 34 | 463 | 211 | 67 | 168 | 17 |

The profile 34 diagnostic includes 27 parse passes and 184 normal runtime results.
Five optional `nativeFunctionMatcher.js` includes add to the 163 official
`unimplemented` bodies. The include uses regular expression literals, and the
isolated include and a minimal literal both report `unimplemented`.
Fourteen `propertyHelper.js` includes reach the absent global `Function` and
two `testTypedArray.js` includes reach unavailable typed-array families.
The remaining harness-error reply is the configured 64-frame call-depth limit in
`superPropChains.js`, which constructs through more than 100 heritage links.
A separate short-chain witness reaches and verifies the method chain.

The case ledger identifies the dependency for each of the 67 runtime failures.

| Dependency or observed gap | Cases |
| --- | ---: |
| Absent native constructor globals | 40 |
| Disabled runtime compilation or absent global Function | 8 |
| Proxy, public Reflect.construct or additional Realm creation | 9 |
| Absent ArrayBuffer, Number or String prototype methods | 3 |
| Absent Math.sin | 2 |
| Frozen Array or Object prototype | 4 |
| Strict Arguments accessor | 1 |
Separate no-harness witnesses exercise the admitted portions of the Object,
Array, ArrayBuffer, Number and String fixtures, as well as null heritage, live
superclass mutation, argument ordering and shorter super chains.
The default-constructor oracle compares ordinary forwarding with explicit spread
through a payload whose own iterator records each use.
Two upstream fixtures attempt to overwrite the shared Array iterator.
Their diagnostic bodies throw TypeError before the default constructor runs.

The inherited strict Arguments failure appears in
`test/language/statements/class/strict-mode/arguments-callee.js#strict`.
In both profiles the strict no-harness source below completes normally,
showing that the read yields undefined. The corresponding derived-default
witness in profile 34 reaches the same ordinary-function body.
The Test262 case expects the inherited strict Arguments accessor to throw
TypeError, and remains a recorded failure in the diagnostic.

```js
"use strict";
function f() {
  if (arguments.callee !== undefined) throw 1;
}
f();
```

## Replay from clean checkouts

Set `source33` to a clean checkout of the revision above, `source34` to a
clean checkout of the profile 34 implementation or the extracted frozen
build source, `corpus` to the pinned Test262 tree and `out` to a fresh report
directory. Use absolute paths.
Install JavaScript dependencies for the current runner.
Build each adapter from its corresponding checkout.

```sh
mkdir -p "$out"
(cd "$source34" && corepack yarn install --immutable) || exit 1
for src in "$source33" "$source34"; do
  (cd "$src" && cargo build --release -p pigiron --bin pigiron-test262 \
    --features conformance-cli --locked --target-dir "$src/target") || exit 1
done

runner="$source34/rust/pigiron/conformance/test262.mjs"
old="$source33/target/release/pigiron-test262"
new="$source34/target/release/pigiron-test262"
report() {
  name=$1 engine=$2 profile=$3
  shift 3
  report_status=0
  node "$runner" --target native --corpus "$corpus" --engine "$engine" \
    --script-profile "$profile" --report "$out/$name.json" "$@" || report_status=$?
  test "$report_status" -eq 1 && test -s "$out/$name.json"
}
for profile in 33 34; do
  engine=$old
  if [ "$profile" = 34 ]; then engine=$new; fi
  report "full-$profile" "$engine" "$profile" || exit 1
  report "shard-$profile" "$engine" "$profile" --shard derived-classes-development || exit 1
  report "diagnostic-$profile" "$engine" "$profile" --shard derived-classes-development \
    --diagnose-own-method || exit 1
done
report retained-33 "$new" 33 || exit 1
```

Compare the case arrays independently of adapter paths and build hashes.
Set `ledger` to the absolute path to the committed result ledger.

```sh
python3 - "$out" "$ledger" <<'PYTHON'
import csv
import json
import pathlib
import sys
from collections import Counter

out = pathlib.Path(sys.argv[1])
def read(name):
    return json.loads((out / (name + '.json')).read_text())
def key(row):
    return row['path'], row['variant']
def metadata(row):
    return {k: v for k, v in row.items() if k not in ('outcome', 'reply', 'detail')}

old, new = (read('full-' + p)['cases'] for p in ('33', '34'))
assert len(old) == len(new) == 103719
assert old == read('retained-33')['cases']
assert list(map(metadata, old)) == list(map(metadata, new))
assert Counter((a['outcome'], b['outcome']) for a, b in zip(old, new) if a != b) == {
    ('unimplemented', 'passed'): 25,
    ('unimplemented', 'harness-error'): 574,
}
diagnostics = {}
for profile, full in ((33, old), (34, new)):
    shard = read(f'shard-{profile}')
    diagnostic = read(f'diagnostic-{profile}')
    diagnostics[profile] = {key(r): r for r in diagnostic['diagnosticCases']}
    focused = diagnostics[profile].keys()
    assert len(focused) == 463
    assert [r for r in full if key(r) in focused] == [
        r for r in shard['cases'] if key(r) in focused]
    for report in (read(f'full-{profile}'), shard, diagnostic):
        print(profile, report['shard'], report.get('diagnostic', 'official'),
              report['executionScope']['outcomes'])

def case_id(row):
    return '#'.join(key(row))

with pathlib.Path(sys.argv[2]).open() as file:
    rows = {r['case_id']: r for r in csv.DictReader(file, delimiter='\t')}

assert set(rows) == {
    case_id(b) for a, b in zip(old, new) if a != b or key(b) in diagnostics[34]
}
for profile, full in ((33, old), (34, new)):
    for entry in full:
        row = rows.get(case_id(entry))
        if row is None:
            continue
        assert entry['outcome'] == row[f'official_{profile}']
        assert entry['reply'] == json.loads(row[f'official_reply_{profile}'])
        diagnostic = diagnostics[profile].get(key(entry))
        if diagnostic is not None:
            assert diagnostic['outcome'] == row[f'diagnostic_{profile}']
            assert diagnostic['reply'] == json.loads(row[f'diagnostic_reply_{profile}'])
PYTHON
```


## Archived artifacts

The release adapters ran on Darwin arm64 with Rust 1.91.1 and Node v22.23.4.
Each of the seven reports exited with code 1.
The frozen profile 34 source, build log, adapter, reports and comparison tools
are in `/private/tmp/pigiron-derived34-final.qdeyf9un`.
The frozen predecessor adapter and historical full profile 33 report are in
`/private/tmp/pigiron-newtarget33-final.8ipu1n29`.
The absolute adapter paths are embedded in the reports.
Replay with the archived binaries to compare raw report hashes on that host.

```sh
run=/private/tmp/pigiron-derived34-final.qdeyf9un
predecessor=/private/tmp/pigiron-newtarget33-final.8ipu1n29
replay=$(mktemp -d)
old="$predecessor/pigiron-test262"
new="$run/pigiron-test262"
inventory="$run/source/rust/pigiron/spec/registries/derived-classes-test262-cases.tsv"
sh "$run/test262-replay.sh" "$run/source" "$corpus" "$old" "$new" "$replay"
python3 "$run/test262-report.py" "$replay" "$inventory" \
  "$replay/derived-classes-test262-results.tsv" "$predecessor/full-33.json"
python3 "$run/test262-controls.py" "$old" "$new" "$replay/capability-controls.json" "$corpus"
python3 "$run/test262-parse-crosscheck.py" "$replay" "$corpus"
(cd "$replay" && shasum -c "$run/test262-sha256.txt")
```

The combined selector digest hashes the runner and profile bytes in that order.

| Artifact | SHA-256 |
| --- | --- |
| `Combined selector` | `509260669d0572b09fbb254cd3cdd9f6d8e1522d8e780c3f0bee83b4629908ac` |
| `Profile 33 adapter` | `5e04bf14bf3cd0ac073f5b3e9639f00fcaa46035c3f4364447d701e95be9d9aa` |
| `Profile 34 adapter` | `5702e6b54d5a70234eb118a4dbfd8ce2162f3797061ff620c2e7e20b3a137314` |
| `full-33.json` | `c4e32c9816499a6adcfbb79de6e2143f842433eed24756508179f1f5135e0426` |
| `full-34.json` | `60f5f6bb6d37364aa1f04d441e29ab8ba057776277cb34bf74b621bd8024b8c9` |
| `retained-33.json` | `1d5609528b1b07746944e33947e9ff0658777d60d2407fffda7df87de439c90e` |
| `shard-33.json` | `cecd58da5e1f316c5f6573b2a2cd395cd245a05780d60ce9cf56e2b8a3f6b1c7` |
| `shard-34.json` | `48206dc4da130b4c2612e2efc83f2bb7daa56a978a2da91b8de20d3d9338085f` |
| `diagnostic-33.json` | `94f5b66e646f3538bdcb152f00a8ab71ea199081002e3e251e861ce8141d3784` |
| `diagnostic-34.json` | `2bd7777c44ecda7b0a20ecdadc40321d7c5d9eed5cf66000c0c3d4d3d507516d` |
| `derived-classes-test262-results.tsv` | `9f61e1203ba222ddad83ebfdf423866a5704b6a927ff886b863b143e9decf3e5` |
| `capability-controls.json` | `c03957a6aba8bcacbf4aa68541ceb54cffe354a0e563c7645eac343096a8f13a` |
| `independent-parse-checks.json` | `ed8a976f307ad971422f3a9d2f52148d88296d79cb1a15fb05ae76aaee2fa43e` |

## Direct Script oracles

Use the strict Script execution entry point and compare exact Values or named
error kinds. Each row is a separate Script. Guest catches demonstrate exception
semantics and control flow; they do not certify engine failure handling.

| Witness | Observation |
| --- | --- |
| `class A {} class B extends A {} const b = new B; [Object.getPrototypeOf(B) === A, Object.getPrototypeOf(B.prototype) === A.prototype, b instanceof B, B.length];` | `[true, true, true, 0]` |
| `let s = ''; class A {} function h() { s += 'h'; return A; } class B extends h() { [(s += 'x')]() {} [(s += 'y')]() {} } s;` | `'hxy'` |
| `let s = 0; try { class C extends C { [(s = 1)]() {} } } catch (e) { s += e.name === 'ReferenceError' ? 2 : 4; } s;` | `2` |
| `class A {} class B extends A.bind(null) {}` | Runtime TypeError from missing bound superclass prototype |
| `function A() {} A.prototype = null; class B extends A {} [Object.getPrototypeOf(B) === A, Object.getPrototypeOf(B.prototype) === null];` | `[true, true]` |
| `class C extends null { constructor() { return {}; } } [Object.getPrototypeOf(C) === Object.getPrototypeOf(function() {}), Object.getPrototypeOf(C.prototype) === null, new C instanceof C];` | `[true, true, false]` |
| `class C extends null {} new C;` | Runtime TypeError |
| `class C extends null { constructor() {} } new C;` | Runtime ReferenceError |
| `class C extends null { constructor() { return null; } } new C;` | Runtime TypeError |
| `class A {} class B extends A { constructor(f = () => this) { let early; try { f(); } catch (e) { early = e.name; } const x = super(); x.v = [early, f() === x, new.target === B]; } } (new B).v;` | `['ReferenceError', true, true]` |
| `let f; class A {} class B extends A { constructor() { f = () => super(); return {}; } } const replacement = new B; const bound = f(); [replacement === bound, bound instanceof B];` | `[false, true]` |
| `let seen = 0; class A { constructor() { seen += 1; } } class B extends A { constructor() { super(); try { super(); } catch (e) { this.name = e.name; } } } const b = new B; [seen, b.name];` | `[2, 'ReferenceError']` |
| `let seen = 0; class A {} class B extends A { constructor() { super((seen += 1)); } } Object.setPrototypeOf(B, null); try { new B; } catch (e) { seen += e.name === 'TypeError' ? 2 : 4; } seen;` | `3` |
| `class A { constructor() { this.a = 1; } } class Z { constructor() { this.a = 2; } } class B extends A { constructor() { super(Object.setPrototypeOf(B, Z)); } } [(new B).a, (new B).a];` | `[1, 2]` |
| `let n = 0; class A {} class B extends A { constructor() { try { super[n++]; } catch (e) { super(); this.kind = e.name; } } } const b = new B; [n, b.kind];` | `[0, 'ReferenceError']` |
| `let n = 0; function A(x, y) { n = x * 10 + y; this.target = new.target; } const H = A.bind(null, 2); H.prototype = A.prototype; class B extends H {} const T = B.bind(null, 5); const b = new T; [n, b.target === B, b instanceof A, b instanceof B];` | `[25, true, true, true]` |
| `class A {} class B extends A { constructor() { try { return false; } finally { return super(); } } } new B instanceof B;` | `true` |
| `class A {} class B extends A { constructor() { function f() { super(); } } }` | Parse SyntaxError even if `f` is unreachable |
| `class A {} class B extends A { m() { super(); } }` | Parse SyntaxError |
| `class B { constructor() { super(); } }` | Parse SyntaxError |
| `const x = {}; class O extends Object {} const o = new O(x); [o === x, Object.getPrototypeOf(o) === O.prototype];` | `[false, true]` |
| `class A extends Array {} const a = new A(3); [Array.isArray(a), a.length, 0 in a, a instanceof A];` | `[true, 3, false, true]` |
| `class E extends TypeError {} const e = new E('x'); [e instanceof E, e instanceof TypeError, e.message];` | `[true, true, 'x']` |
| `class I extends Iterator { next() { return { done: true }; } } const i = new I; [i instanceof I, i[Symbol.iterator]() === i, i.next().done];` | `[true, true, true]` |
| `class S extends Symbol { constructor() { return {}; } } [Object.getPrototypeOf(S) === Symbol, new S instanceof S];` | `[true, false]` |
| `let s = ''; function A() {} const H = A.bind(null); Object.defineProperty(H, 'prototype', { get() { s += 'p'; return A.prototype; } }); class B extends H { [(s += 'k')]() {} } [s, Object.getPrototypeOf(B.prototype) === A.prototype];` | `['pk', true]` |
| `let n = 0; class A { constructor() { if (++n === 1) throw 17; } } class B extends A { constructor() { try { super(); } catch (e) { if (e !== 17) throw e; } super(); } } [(new B) instanceof B, n];` | `[true, 2]` |
| `class B extends Boolean {} class N extends Number {} class S extends String {} const b = new B(1), n = new N('12'), s = new S('xy'); [b instanceof B, b.valueOf(), n instanceof N, n.valueOf(), s instanceof S, s[1], s.valueOf()];` | `[true, true, true, 12, true, 'y', 'xy']` |
| `class E extends AggregateError {} const e = new E([8], 'x', { cause: 9 }); [e instanceof E, e instanceof AggregateError, e.message, e.errors[0], e.cause];` | `[true, true, 'x', 8, 9]` |
| `let seen; class M extends Map { set(k, v) { seen = Object.getPrototypeOf(this) === M.prototype; return super.set(k, v); } } const m = new M([[1, 2]]); [seen, m instanceof M, m.get(1), m.size];` | `[true, true, 2, 1]` |
| `let seen; class S extends Set { add(v) { seen = Object.getPrototypeOf(this) === S.prototype; return super.add(v); } } const s = new S([7]); [seen, s instanceof S, s.has(7), s.size];` | `[true, true, true, 1]` |
| `let resolve; class P extends Promise {} const p = new P(r => { resolve = r; }); resolve(3); [p instanceof P, p instanceof Promise, typeof resolve];` | `[true, true, 'function']` |
| `class B extends ArrayBuffer {} class U extends Uint8Array {} const b = new B(4), u = new U(b, 1, 2); u[1] = 9; [b instanceof B, b.byteLength, u instanceof U, u.buffer === b, u.byteOffset, u.length, new Uint8Array(b)[2]];` | `[true, 4, true, true, 1, 2, 9]` |

Two ordering vectors use pinned algorithm oracles.
The prototype mutation during SuperCall arguments uses the superclass captured
before the update for the first construction and the updated parent for the
second. The bound superclass prototype getter runs before the computed key.
These expected sequences come from the pinned SuperCall and class definition steps.

Use the PigIron-only Compartment witness
`class C extends Compartment {} const c = new C({ sample: 41 });`
and require `Object.getPrototypeOf(c) === C.prototype`,
`c.globalThis.sample === 41`, and `typeof sample === 'undefined'`.
The internal distinct-target vector records the target prototype getter
before the endowment validation failure and checks Object.prototype fallback
separately from the direct constructor's Compartment.prototype.

Extend the family vectors to every admitted native constructor identity.
Observe a real brand operation as well as the exact prototype wherever the
family provides one. In dispatch vectors with a distinct ordinary target,
set its allocatable prototype to null,
a primitive, or an object and check the family-specific fallback or exact
result. Confirm callback and error order with observable logs. Include Promise
executor failure and escaped settlement, a Compartment subtype with preserved
endowment isolation and profile-specific prototype selection, and adversarial
coercion and exception priority for array lengths and byte overloads.

## Recovery, refusal and predecessor controls

- Suspend in named heritage and a later computed method key in separate
  deliveries. Reopen natively and check exactly-once heritage and key evaluation,
  class TDZ, completed member identity and inheritance. Repeat with an abrupt
  resume and compare observable effects and lexical restoration.
- Commit two escaped arrows that share a still-uninitialized binding. Reopen and
  observe ReferenceError from the reader. Bind from the second arrow, reopen,
  and observe the identical branded receiver in both. Attempt duplicate bind
  after successful superclass work and check its ReferenceError and prior state.
  Repeat with nested arrows and a suspended async arrow.
- Reopen while a subclass Promise is pending. Settle once through the retained
  resolving pair and confirm the same Promise brand and prototype in subsequent
  reactions. Fault the commit of a bind or settlement and apply the exact-head
  recovery protocol before retrying.
- Corrupt each new wire or saved-state role in isolation. Require rejection for
  an unreachable unowned SuperCall, a forged synthetic body, a private builder
  value at a public edge, wrong-stage continuation, missing receiver state, stale
  constructor, wrong artifact or profile, and duplicate or extraneous ownership.
- Qualify exact and one-short fuel on formation, lexical capture, duplicate bind,
  guest throw and native allocation. Verify failed delivery rollback of receiver,
  jobs, frontier and output with an earlier quiescent delivery still staged.
- Run canonical profile 32 and 33 artifact and checkpoint controls under their
  exact tuples, including base construction, lexical new.target and native
  same-target construction. Reject crossed checkpoint, wire, manifest, schedule
  and grant combinations before decoding candidate state.
- After native Rust and SQLite acceptance, require the same semantic and
  exact-row transfer controls for the browser adapter before claiming parity.

## Native SQLite receiver and heritage measurements

The [cold-process fixture](../../tests/derived_classes_sqlite.rs) compares two stores
with 1 and 256 additional live derived activations. Each retains its own receiver
through a reachable arrow. A separate constructor returns an object before its
async arrow finishes a pending `super(await gate)`. The fixture changes the
constructor's parent while it is suspended. A generator is also parked inside
a second class's heritage expression.

| Fresh-process delivery | Guest credits | Successful reads of derived records | SQLite records read | SQLite bytes read |
| --- | ---: | ---: | ---: | ---: |
| Resume the saved superclass call and advance the generator to a computed key | 292 | 5 | 294 | 14,836 |
| Finish the class, construct it, and read both receivers | 440 | 6 | 370 | 17,296 |

Each column matched at both sizes. Both deliveries recorded zero SQLite
full-scan steps. A restart with 291 credits left the parked revision intact
and published no batch. A second process replayed with exactly 292 credits
and emitted the value from the original superclass. Injecting a failure on
the receiver-binding write left the same revision available for replay.
Removing the parked heritage's reverse owner caused the next cold delivery
to reject the checkpoint before publication.

Reproduce these measurements from the repository root.

```sh
cargo test --locked -p pigiron --features native-sqlite --test derived_classes_sqlite -- --nocapture
```

The native checkpoint host built from the frozen source also ran the ordinary Script
and retained-consumer transfer on SQLite.
The ordinary fixture consumed 486 credits during setup, 373 during settlement and 185
during verification.
Repeating the run with one-credit-short setup and settlement attempts produced the
same published state and ordered output after replay.
The retained resolver emitted byte 63 using 959 credits in both the independently
seeded SQLite control and the freshly imported SQLite store.
