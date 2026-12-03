---
id: private-class-elements-test262
kind: registry
target: rust
depends: [private-class-elements, script-private-class-elements-abi, public-class-elements-test262, test262]
affects: [PRIVATECLASS-QUAL-1, TEST262-SELECT-1, TEST262-RUN-1, LANG-PROFILE-1]
---

# Native private class element qualification

## Official inventory

Use the [case table](private-class-elements-test262-cases.tsv) for corpus revision
`380d42b73e4b386bdd4364655ca130b03c3ba735` and tree SHA-256
`2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`.
Take every strict row from the pinned full native strict Script report with at least
one of these original metadata feature tags:

- `class-fields-private`
- `class-fields-private-in`
- `class-methods-private`
- `class-static-fields-private`
- `class-static-methods-private`
- `nonextensible-applies-to-private`

Only strict variants qualify for this focused shard.
Keep overlapping tags, parse negatives, stage paths, existing exclusions and other
grammar or host dependencies. Each case ID appears once.
Write the exact case ID as original path followed by `#strict` and sort in ascending
ASCII. Record matching tags in ascending ASCII separated by commas, the inherited
selector outcome and reason, the original negative phase and type or evaluate, and
the original includes in order. Mark absent fields with a hyphen.
The report's excluded and unclassified results preserve their selector outcomes.
Record every other report result as selected `unexecuted` in the case table.
The case table uses TSV with LF, header and final LF.

The inventory contains 4,243 IDs, of which 4,167 are selected, 69 are excluded
and seven await applicability review.
The table SHA-256 is
`3369c9b51150f9d63b0b59cb5036b54fb47a6c59d3d9259c2b06ff6f7968ca2f`.
The selected ID list SHA-256 (LF joined, with final LF) is
`aa1381a0d8b249e3b226522a873bc6b5fb6013b3d2d56baf1e19b93ed297518f`.
The selector SHA-256 is
`bc2cd2e55cc2faaca18cf6dd5a975a0bce7a3e63eb117138f2485bc1ac2750a4`.

The full native profile 37 report has 103,719 cases and SHA-256
`371c1f8bdff210394169e5716035457016a894c5c6d23f852b0f9d67bcdf20b2`.
Its selected focused rows contain 728 unimplemented parse negatives, 3,432
unimplemented evaluation cases and seven source-limit harness errors.
The exclusions consist of 64 runtime string compilation cases, three Test262
host-capability cases and two post-ES2025 proposal cases. The seven unclassified
records require a runtime compilation applicability review.

Run the 4,167 official selected IDs as their original checked-in bodies with their
original harness and includes on native profile 38. Compare the full inventory
and focused results with profile 37 using identical runner and policy bytes, and
exercise the explicit retained profile 37 mode on the new build.
Explain each changed outcome, including changes outside this shard, and record
parse or evaluation phase and exact cause for original harness limitations.
Independent syntax and direct native controls must cover private paths blocked by
unrelated release features. Keep diagnostic harness runs separate from official
results. Supplemental Wasm evidence starts after the native official and direct
controls have been reviewed.

## Native Test262 results

The native release adapters ran on Darwin arm64 with a five-second timeout per case.
The predecessor profile 37 adapter, candidate profile 38 adapter and retained profile
37 mode used the same runner, selector policy and pinned corpus.
The shared runner and policy SHA-256 is
`04f46536338252102bd81ec012e3671d9e57ebffea5816f9b9a025c4fae9c43f`.
The predecessor adapter SHA-256 is
`89fc7bd0ffe011e3055ae0e05bea4f5cf0148fe8b97652495bf4201a29086029`, and the candidate adapter SHA-256 is
`b75486d5e0f8589f893e2d715746eaa4f3b8a21c36e06098194976ecb94b19da`.
The frozen input manifest covers 433 paths and has SHA-256
`4dafe1a91655d211dc7f05311155cbfe31b7d41ee6c4d6d69fcac6ed2a442812`.
The manifest includes the Rust and Cargo inputs, runner, selector policy and case table.

### Official focused runs

| Exact 4,167 selected strict IDs | Passed | Failed | Harness error | Unimplemented |
| --- | ---: | ---: | ---: | ---: |
| Profile 37, original harness | 0 | 0 | 7 | 4,160 |
| Profile 38, original harness | 728 | 2 | 2,434 | 1,003 |

All 728 selected parse negatives now produce the expected parse-phase `SyntaxError`
before harness evaluation.
The 2,419 evaluation cases that reach the original harness complete `assert.js`
and throw a runtime `TypeError` in `sta.js`.
Its strict assignment to `Test262Error.prototype.toString` collides with the
locked inherited property before the test body runs.
Seven identifier controls still exceed the 65,536-byte source limit.
Eight additional identifier cases now reach the inherited 8,192-token limit.
Member logical assignment, destructuring assignment, optional chaining and async
generator execution retain their independent admission gates.

The corpus includes four Unicode 17.0 private-identifier positives.
The inherited [Unicode 16.0 identifier tables](strict-parse-slice.md) govern both
ordinary and private identifier spellings.
Unicode 17.0 was released in September 2025, after the June 2025 edition of
[ECMA-262 §12.7](https://262.ecma-international.org/16.0/index.html#sec-names-and-keywords).
Its identifier clause permits implementations to recognize later Unicode additions.
See the [Unicode 17.0 release](https://www.unicode.org/versions/Unicode17.0.0/).
The original `part-unicode-17.0.0-class-escaped.js` and
`start-unicode-17.0.0-class.js` strict cases receive a parse `SyntaxError` in
profile 38, which the runner records as failed.
The unescaped identifier part case remains unimplemented, and the escaped start case
still exceeds the source byte limit.

### Separate own-method diagnostic

| Exact 4,167 selected strict IDs | Passed | Failed | Harness error | Unimplemented |
| --- | ---: | ---: | ---: | ---: |
| Profile 37, own-method diagnostic | 0 | 0 | 7 | 4,160 |
| Profile 38, own-method diagnostic | 2,217 | 74 | 869 | 1,007 |

The diagnostic defines an own `toString` method in `sta.js`.
It reaches 1,489 normal test-body completions and repeats the 728 expected parse results.
The 854 new diagnostic harness errors occur in `propertyHelper.js`, which references
the unavailable `Function` global.
Four additional cases become unimplemented when `nativeFunctionMatcher.js` requires a
regular expression.
The 72 runtime body failures break down into 36 indirect eval assertions, 16 attempts to
replace the locked Array iterator, eight uses of the unavailable `Proxy` global,
eight calls to the unavailable `Reflect.has` method and four calls to unavailable
legacy accessor lookup methods.
Separate native controls reproduce each inherited limitation under both profiles.
The two pinned Unicode-table failures and 15 source-limit errors are also present
in this diagnostic.

### Full inventory and retained profile

| Full inventory | Passed | Failed | Harness error | Unimplemented | Unclassified | Excluded |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Profile 37 and retained 37 | 1,109 | 0 | 24,587 | 12,467 | 614 | 64,942 |
| Profile 38 | 1,853 | 2 | 27,024 | 9,284 | 614 | 64,942 |

Every retained profile 37 row, including its adapter reply, matches the predecessor
replay and the prior profile 37 report for all 103,719 IDs.
The full inventory includes 50,262 strict IDs.
The official comparison changes 3,183 rows, with 3,157 focused IDs and 26 outside
the shard.
Every previously passing row retains its exact result.
Fifteen outside-shard cases now certify parse errors for malformed or non-initial
hashbangs.
One outside-shard case certifies the parse error for a bare hash in a function body.
Nine outside-shard SpiderMonkey `PrivateName` staging cases and one field-order case
exercise untagged private syntax.
A direct native parse replay accepts these ten under profile 38.
Their official runs reach the same `sta.js` runtime `TypeError` as the focused cases.

The official row comparison and diagnostic triage SHA-256 values are
`c39f6c353dd7da8437c04d5a7c214787f1142ec54eb4d0691dd691e41f2c69ae` and
`52306f2a30c76ecf8870558e5df2d6b802b25ceb30761b5bea854133f92163e5`, respectively.
The full and focused official replays use the original checked-in bodies and harness.

## Independent native language vectors

Run each program in a fresh locked strict environment and assert the listed result.
Also test kind-certified parse SyntaxError in dead code for undeclared names,
escaped duplicate declarations, accessor duplicates, cross-static accessor pairs,
`#constructor`, `super.#x`, bare uses and grouped delete.

| Observation | Strict Script | Expected |
| --- | --- | --- |
| Per-evaluation identity and method sharing | `function make() { return class { #x = 2; #m() { return this.#x; } has(o) { return #x in o; } get() { return this.#m; } }; } const A = make(), B = make(), a = new A(), a2 = new A(), b = new B(); [a.has(a2),a.has(b),a.get() === a2.get(),a.get() === b.get(),a.get().name,a.get().call(a)];` | `[true,false,true,false,"#m",2]` |
| Lexical owner in heritage and body | `class Base {} class A { #x; make() { const o = this; return class B extends (#x in o ? Base : null) { #x; outer(o) { return #x in o; } }; } } const a = new A(), B = a.make(), b = new B(); [b instanceof Base,b.outer(a),b.outer(b)];` | `[true,false,true]` |
| Discovery captures and later declaration | `let has; class C { [(has = o => #later in o, 'm')]() {} #later; } const c = new C(); [has(c),has(C.prototype),has(Object.create(c))];` | `[true,false,false]` |
| Selected Building owner in an ancestor | `let probe; function call(f) { return f({}); } class C { [(probe = o => #x in o, call(probe) ? 'bad' : 'ok')]() { return 2; } #x; } const c = new C(); [c.ok(),probe(c)];` | `[2,true]` |
| Methods and accessors before fields and blocks | `let log = ''; class C { x = (log += this.#m(), 1); #y = (log += this.#n, 2); static { log += this.#s(); } static p = (log += 'p', 0); static #q = (log += 'q', 3); #m() { return 'm'; } get #n() { return 'n'; } static #s() { return 's'; } } new C(); log;` | `"spqmn"` |
| Accessor receiver and update | `class C { #v = 1; get #x() { return this.#v; } set #x(v) { this.#v = v; } run() { return [this.#x++, ++this.#x, (this.#x += 5), this.#x]; } } new C().run();` | `[1,3,8,8]` |
| Missing brand and assignment order | `let log = ''; class C { #x; static run(o) { try { o.#x = (log += 'a'); } catch (e) {} try { o.#x += (log += 'b'); } catch (e) {} try { #x in (log += 'c', 4); } catch (e) { log += e instanceof TypeError ? 't' : 'f'; } } } C.run(null); log;` | `"act"` |
| Frozen and repeated replacement | `const o = Object.freeze({}); let writes = 0; class B { constructor() { return o; } } class D extends B { #x = ++writes; static has(o) { return #x in o; } static set(o) { o.#x = 5; return o.#x; } } const d = new D(); let again; try { new D(); } catch (e) { again = e instanceof TypeError; } [d === o,D.has(o),Object.isFrozen(o),D.set(o),again,writes,Object.getOwnPropertyDescriptor(o,'#x') !== undefined];` | `[true,true,true,5,true,2,false]` |
| Locked native replacement | `class B { constructor() { return Object; } } class D extends B { #x = 3; #m() { return this.#x; } static has(o) { return #x in o; } static call(o) { return o.#m(); } } const o = new D(); [o === Object,D.has(Object),D.has(Array),D.call(Object),Object.getOwnPropertyDescriptor(Object,'#x') !== undefined];` | `[true,true,false,3,false]` |
| Static name and inherited constructor distinction | `class A { static #x = class { static observed = this.name; }; static read() { return this.#x.observed; } static has(o) { return #x in o; } } class D extends A {} [A.read(),A.has(A),A.has(D),A.has(new D())];` | `["#x",true,false,false]` |
| Field function naming and public nonalias | `class C { #prototype = (() => 9); '#prototype' = 4; run() { return [this.#prototype.name,this.#prototype(),this['#prototype'],Object.keys(this).join(',')]; } } new C().run();` | `["#prototype",9,4,"#prototype"]` |
| Abandoned discovery and escaped lexical capture | `let probe; try { class C { [(probe = o => #x in o, 'm')]() {} [(() => { throw 3; })()]() {} #x; } } catch (e) {} probe({});` | `false` |
| Failed static pass retains earlier state | `let C; try { class D { #x = 4; static { C = this; } static #y = 5; static stop = (() => { throw 7; })(); static #z = 6; #m() { return this.#x; } static check(o) { return [#y in this, #z in this, o.#m()]; } } } catch (e) {} C.check(new C());` | `[true,false,4]` |
| Private substitute and derived bind on throw | `const o = {}; let read; class B { constructor() { return o; } } class D extends B { #a = 2; #b = (() => { throw 3; })(); constructor() { read = () => this; super(); } static probe(o) { return [#a in o,#b in o]; } } try { new D(); } catch (e) {} [read() === o,D.probe(o)[0],D.probe(o)[1]];` | `[true,true,false]` |

Also check accessor-only read/write failure, inherited `super` inside private
methods, strict private calls from grouped and spread call targets, static field
named evaluation, and retained async/generator methods as admitted.
Use an earlier escaping closure with the same identifier spelling to distinguish
an outer private environment from its inner class's suspended heritage.
Test admitted lexical escapes, Unicode identifiers and legal reserved-word descriptions
in short exact-source cases independent of aggregate source size.

## Persistence, wire and cost qualification

- In a fresh process reopen same-site constructors, attached accessors, captured
  private closures and native and ordinary stamped Objects. Verify strict receiver,
  cross-compartment lexical authority, private callee lookup and actual inherited
  class home. Confirm a second compartment's unrelated class cannot inspect the
  branded Object even if it receives the same shared native intrinsic.
- Park and reopen during formed discovery after one private accessor half.
  Before resuming, use an earlier escaped private closure in a separate delivery
  to exercise the selected saved-owner membership path.
  Resume successfully and through rejected await or injected generator throw.
  Check matching method-prefix reads and surviving escaped closure behavior.
  Separately pause during derived heritage and verify the new scope is excluded
  from the private lookup projection.
- Retain a receiver after a caught initializer exception and distinguish an
  installed method, a prior field with value undefined and the missing next field.
  Check the inherited public/private order and no further initialization on replay.
- Verify exact profile, opcode, immediate and record vectors with independent
  encoding and isolated mutations. Mutate lexical owner, private declaration kind,
  accessor pair static flag, ClassKey ingress, class scope authority, method
  companion/site, Native receiver alias, receiver type and field canonical encoding.
  Test missing static tag, incomplete method set, impossible field prefix and
  fabricated old-tuple points. Corrupt selected cold points and separately exercise
  explicit native Memory/SQLite transfer checks in both directions.
- Measure exact and one-short fuel for get, set, membership, accessor reentry,
  method and field stamping, duplicate addition, constructor abandonment and prefix
  restore. Compare reads while increasing unrelated receiver brands and classes.
  Inject storage failure during scope creation, method staging and element writes.
  Verify ordered output, rollback and clean replay.
  Corrupt a Complete constructor's own mandatory static method tag and compare
  engine failure on that receiver with ordinary absence on another receiver.
- Verify immutable profile 37 ordinary and retained-consumer artifacts, unchanged
  historical work and compatibility rejection both ways.
  After native acceptance, compare Wasm and IndexedDB results and explicit transfer
  with SQLite in both directions, including shared native receiver encoding.

## Native persistence and metering results

The frozen Rust qualification passed 108 targeted native tests across SQLite,
checkpoint transfer, private element execution and the conformance adapter.
Nine helper entries run as subprocesses from their parent tests.
The native host matched Memory and SQLite on setup (454 credits), settlement (182),
verification (227), and retained transfer (1,095, publishing byte 79).
One-credit-short setup and settlement rolled back. Exact-budget retries used all
remaining credits and published the original outputs.

The cold SQLite tests restarted during derived heritage and between a private getter
and setter definition. They exercised successful settlement, rejection and a
generator throw, and compared the published points with uninterrupted execution.
The transfer tests retained an abandoned class and its escaped lexical closure.
They also rejected an internal derived scope as a private receiver or field value.
The frozen profile 37 checkpoints replayed at their historical fuel and point digests.

| Cold selected operation | Other private brands on the same native Map constructor | Fuel | Logical reads / bytes | SQLite records / bytes | SQLite VM steps |
| --- | --- | ---: | --- | --- | ---: |
| Read a private field | 1 and 256 | 104 | 137 / 8,208 | 112 / 8,412 | 4,112 |
| Check private membership and emit marker | 1 and 256 | 107 | 137 / 8,242 | 112 / 8,446 | 4,112 |

Both probes published byte 41 and performed zero full-scan steps at both scales.

## Complete native qualification

The all-features Rust test run at `b5401454a332b879b450719cfb3ec6a6a78b09d5`
passed 917 tests with 26 ignored entries.
The log SHA-256 is `655435467ac927a191e64865f7779a5312f1f1f629e2a58702a2ebccaa68c6e3`.
The cold SQLite fixture used 134 logical reads (7,143 bytes), 116 returned records
(7,356 bytes), 3,838 SQLite VM steps, zero full-scan steps and 68 guest credits
for one object-key Map hit at both 1,024 and 1,000,000 entries.

After the native suite passed, Chrome 158 and SQLite exchanged both checkpoint
variants in both directions. The resumed delivery and verification matched the
native oracle. The retained consumer delivered byte 79 at 1095 guest credits.
