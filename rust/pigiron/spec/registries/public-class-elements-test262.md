---
id: public-class-elements-test262
kind: registry
target: rust
depends: [public-class-elements, test262, arguments-object-test262]
affects: [PUBLICCLASS-QUAL-1, TEST262-SELECT-1, TEST262-RUN-1, LANG-PROFILE-1]
---

# Native public class element qualification

## Official inventory

Use the [case table](public-class-elements-test262-cases.tsv) with corpus
`380d42b73e4b386bdd4364655ca130b03c3ba735`.
From the release inventory take each strict row whose upstream feature list contains
`class-fields-public`, `class-static-fields-public` or `class-static-block`.
Include the two unflagged staging companions
`test/staging/sm/class/fields-instance-class-name-binding.js#strict` and
`test/staging/sm/class/fields-static-class-name-binding.js#strict`.
Keep overlapping feature tags, private features and independent grammar dependencies.
Sort by exact case ID using ascending ASCII.
For each row record the matching feature names in sorted order or `staging-name-binding`,
the inventory selector outcome and reason, the negative phase and type (or evaluate),
and the upstream includes in order. Use a hyphen for each absent field.

The inventory has 2,268 distinct IDs, including 2,179 selected, 87 excluded and two
awaiting applicability review. The focused official execution uses the 2,179 selected
IDs under the original harness.
The SHA-256 of the table including its header is
`33aef2cd4cb41dcb54a22469b7a4b4e12a8eb6d328a7dbac48b6e94296bf827d`.
The SHA-256 of selected IDs joined with LF including a final LF is
`45a8aaa4301f5719cf3206110b649190de3063f9f1f68e914000eebd8969fa97`.
Compare native profiles 36 and 37 using identical runner and policy bytes.
Compare the full inventory including cases outside the shard and the explicit retained
profile 36 mode from the new adapter. Report the actual phase and cause of harness
errors. Record any diagnostic harness run separately.

The profile 36 full native run provides the predecessor outcomes for this exact set.
Twenty selected parse negatives passed, 316 parse negatives were unimplemented,
and 1,843 evaluation cases were unimplemented.

## Native Test262 results

The native release adapter ran on Darwin arm64 with a 5-second timeout per case.
The profile 36 predecessor, profile 37 adapter and retained profile 36 mode used the same
runner, selector policy and pinned corpus.
The full predecessor replay reproduced all 103,719 rows reported by the previous
qualification.
The runner and policy SHA-256 is
`bc2cd2e55cc2faaca18cf6dd5a975a0bce7a3e63eb117138f2485bc1ac2750a4`.
The predecessor adapter SHA-256 is
`2ab34e8ec1e8254410fde34194f8b55f59e9a32617d7c1cde427ddcfb79e6e4d`.
The profile 37 adapter SHA-256 is
`89fc7bd0ffe011e3055ae0e05bea4f5cf0148fe8b97652495bf4201a29086029`.
The frozen input manifest covers 423 paths, including Rust source, Cargo inputs, the
runner, selector policy and case table. Its SHA-256 is
`c2a7bc190124fbfc93632fa665d933bf466455f425b1c20e179b9f112576749a`.
The corpus tree SHA-256 is
`2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`.

| Exact 2,179 selected IDs | Passed | Failed | Harness error | Unimplemented |
| --- | ---: | ---: | ---: | ---: |
| Profile 36, official | 20 | 0 | 0 | 2,159 |
| Profile 37, official | 145 | 0 | 569 | 1,465 |
| Profile 36, own-method diagnostic | 20 | 0 | 0 | 2,159 |
| Profile 37, own-method diagnostic | 444 | 38 | 232 | 1,465 |

The 125 new official passes are expected parse-phase `SyntaxError` replies without
harness execution.
The official evaluation cases that reached the harness failed in `sta.js` after
`assert.js` completed.
The assignment to `Test262Error.prototype.toString` throws a runtime `TypeError`
because the inherited property is locked.
The official unimplemented cases contain 185 private-feature parse negatives,
six public-field identifier parse negatives, 1,246 private-feature evaluation cases
and 28 evaluation cases with async generator methods.
Isolated native controls for the same identifier escapes and an async generator
method also return `unimplemented` in both profiles.

The diagnostic uses an own property definition for `Test262Error.prototype.toString`.
It records 299 normal evaluations, including the two staging name-binding companions.
All 232 diagnostic harness failures are runtime `ReferenceError` replies while loading
`propertyHelper.js`, which references the unavailable global `Function`.
The 38 test-body failures cover 36 indirect eval cases and two Proxy cases.
The direct Proxy case throws a runtime `ReferenceError`.
The other Proxy case and the 36 indirect eval cases throw Test262 assertion failures
after receiving an exception of the wrong type.
Native controls confirm the runtime `ReferenceError` from accessing `Function`, `Proxy`
or indirect eval under this profile.

### Full inventory and retained profile

| Full inventory | Passed | Failed | Harness error | Unimplemented | Unclassified | Excluded |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Profile 36 and retained 36 | 984 | 0 | 23,984 | 13,195 | 614 | 64,942 |
| Profile 37 | 1,109 | 0 | 24,587 | 12,467 | 614 | 64,942 |

The exact-case comparison matched every retained profile 36 row with the predecessor,
including selector fields and adapter replies.
The 728 profile 37 changes comprise 694 focused IDs and 34 strict SpiderMonkey
Iterator staging IDs outside the focused shard.
Each of these 34 exercises untagged public fields in an Iterator subclass.
A parse-only native replay with its original strict source changes from
`unimplemented` to normal parse completion for each ID.
All 34 original-harness runs fail at the same `sta.js` assignment before the body runs.
Every previously passing row retains its exact result.
The full inventory reports 103,719 distinct IDs including 50,262 strict IDs.
The inherited applicability ledger records 64,942 exclusions and 614 cases awaiting review.

The frozen formatted build reproduced every full, focused and diagnostic row from
the preliminary runs.
The following SHA-256 values cover the complete original-harness JSON reports.

| Native report | SHA-256 |
| --- | --- |
| Profile 36 full | `670adf36ed8d9b3e7255fe0537d8c67a6749e0f13284510cdedb0fb748b7edf2` |
| Profile 37 full | `371c1f8bdff210394169e5716035457016a894c5c6d23f852b0f9d67bcdf20b2` |
| Retained profile 36 full | `6513b12ec47872e4cfde9d66dd957db91170ed65aa441edceea52267829b6e61` |

The retained SHA-256 listing covers reports, exact-case comparisons, replay scripts
and native controls.
Its SHA-256 is `b04d303eb7273ceae7e83ab18999685d7ab12ec83f9288db0e37e37e82ce81db`.

## Direct native Script vectors

Evaluate each Script in a fresh locked environment and compare its result elements.
The profile 36 native release adapter returned `unimplemented` on all twelve programs.
The outcomes below specify the profile 37 checks.

| Observation | Strict Script | Expected values |
| --- | --- | --- |
| Computed keys and static effects | `let trace = ''; function key(x) { trace += x; return x; } class C { [key('a')] = (trace += 'i', 4); static [key('b')] = (trace += 's', new C().a); static { trace += 'B'; } [key('c')]() {} } [trace, C.b];` | `["abcsiB",4]` |
| Instance descriptors | `let calls = 0; class B { set x(v) { calls++; } } class D extends B { x = 3; empty; } const d = new D(); const p = Object.getOwnPropertyDescriptor(d, 'x'); [d.x,calls,p.writable,p.enumerable,p.configurable,Object.keys(d).join(','),d.empty];` | `[3,0,true,true,true,"x,empty",undefined]` |
| Base initialization before formals | `let trace = ''; class B { x = (trace += 'f', 12); constructor(a = (trace += 'p', this.x)) { trace += 'b'; this.y = a; } } const b = new B(); [trace,b.y];` | `["fpb",12]` |
| Derived replacement receiver | `const target = {}; class B { constructor() { return target; } } class D extends B { a = this; constructor() { const enter = () => super(); const result = enter(); this.same = result === this; } } const d = new D(); [d === target,d.a === target,d.same];` | `[true,true,true]` |
| Instance plan available during static initialization | `let saved; class C { static { saved = new this(); } late = 19; } [saved.late,saved instanceof C];` | `[19,true]` |
| Caught failed static initializer | `let saved; let skipped = 0; try { class C { x = 11; static { saved = this; } static first = 7; static stop = (() => { throw 3; })(); static later = ++skipped; } } catch (e) {} [saved.first, new saved().x, skipped, Object.getOwnPropertyDescriptor(saved,'stop') === undefined];` | `[7,11,0,true]` |
| Computed Symbol initializer name | `const k = Symbol('job'); class C { [k] = () => 6; static [k] = function() {}; } const v = new C()[k]; [v.name,C[k].name,v()];` | `["[job]","[job]",6]` |
| Block environment and lexical closure | `let x = 1; class C { static { var x = 4; this.f = () => ++x; } static { let x = 20; this.g = () => x; } } [C.f(),C.g(),x,C.f()];` | `[5,20,1,6]` |
| Distinct class homes and new.target | `class B { get x() { return this.n; } static get x() { return this.n; } } class C extends B { n=5; static n=12; read=()=>[super.x,new.target]; static read=()=>[super.x,new.target]; } [new C().read()[0], C.read()[0], new C().read()[1] === undefined, C.read()[1] === undefined];` | `[5,12,true,true]` |
| Keys in enclosing arguments context | `function make(k) { return class { [arguments[0]] = function() { return arguments.length; }; }; } const C = make('m'); const f = new C().m; [f.name,f(1,2)];` | `["m",2]` |
| Earlier effects of failed instance definition | `const receiver = {}; Object.defineProperty(receiver, 'fixed', {value:1}); let side = 0; class B { constructor() { return receiver; } } class C extends B { first = 2; fixed = ++side; after = ++side; } let caught; try { new C(); } catch (e) { caught = e instanceof TypeError; } [caught,receiver.first,receiver.fixed,side];` | `[true,2,1,1]` |
| Computed forbidden static property | `let effects = 0; let caught; try { class C { static ['prototype'] = ++effects; } } catch (e) { caught = e instanceof TypeError; } [caught,effects];` | `[true,1]` |

For the computed static key `prototype`, check initializer evaluation before the
failed own-property definition. Test262's pinned case asserts the TypeError.
ES2025 DefineField establishes the observable order of the side effect.
Node 22.23.4 reported `[true,0]` on this vector and agreed on the other eleven.
For grammar, exercise `let await = 17; class C { x = await; } new C().x;` at strict
Script scope and expect 17. In an outer async or generator function separately check
the distinction between an admitted suspended computed key, a syntactically complete
directly suspending field RHS awaiting implementation, and an incomplete RHS.
[DefineField](../upstream/ecma262-class-instance-elements.md).

## Native checkpoint and work vectors

- Retain a constructor with computed String and Symbol instance keys, an escaped arrow
  with a method home, and two distinct evaluations of the same class source.
  Reopen in a fresh process and compare identity, field order, receiver, home, and
  ordered outbound calls with uninterrupted execution.
- Pause in a computed key between two completed elements using an outer generator
  yield or async await. Restore the outer activation, perform the remaining conversion
  once, and initialize exactly the recorded class. Include rejection and injected throw.
- Catch a static initializer throw after it saves the constructor. Commit, reopen, and
  construct with the saved function. Check earlier static writes and the entire instance
  plan, including a field declared after the throwing block. Check that later static
  actions did not run.
- Repeat a selected lookup across unrelated retained classes at two scales. Record
  native logical reads and bytes, SQLite row counts, VM steps, fuel and ordered outputs.
  Construction work may depend on fields of the selected class and actual guest effects.
  Looking up an already initialized plain field requires ordinary point work.
- At exact and one-short budgets compare guest-visible state and output with a clean
  replay. A caught JavaScript exception can preserve earlier effects.
  Exhaustion and store failure roll the delivery back.
- Exercise both checkpoint tuples and native memory/SQLite logical transfer, verified
  artifact roles, rejected malformed references, unmodified historical profile 36
  snapshots and exact retained legacy results.
  Cross-runtime transfer follows the native Rust and SQLite checks.

## Native Rust and SQLite results

The frozen native focused suite passed 304 tests. Two manual subprocess fixtures
were ignored by the default invocation.
Independent guest scripts exercised an escaped constructor after an abrupt static
block and the order of computed key evaluation, field initialization and naming.
A native SQLite checkpoint of a pending reaction consumed 326 work credits in setup,
148 on settlement and 218 on verification. Retained consumer delivery consumed 864
and published byte 75. The same outcomes held after rollback and retry.

| Cold native operation | Unrelated retained classes | Fuel | Logical reads / bytes | SQLite rows / bytes | SQLite VM steps |
| --- | --- | ---: | --- | --- | ---: |
| Read initialized field | 1 and 256 | 21 | 53 / 5,402 | 51 / 5,522 | 1,573 |
| Construct with a persisted computed key | 1 and 256 | 61 | 100 / 6,724 | 84 / 6,891 | 2,691 |

Both scales published the same marker and reported zero scans.

## Complete native qualification

The all-features Rust test run at `b37c91039f209694d52d06612cecce472e1fd26f`
passed 860 tests with 24 ignored entries.
The log SHA-256 is `445c4ebd0c5de1a3a2eda60e7035ea486ff4ab99fbc01207529d1f91485bcbbc`.
The cold SQLite fixture used 134 logical reads (7,143 bytes), 116 returned records
(7,356 bytes), 3,838 SQLite VM steps, zero full-scan steps and 68 guest credits
for one object-key Map hit at both 1,024 and 1,000,000 entries.

After the native suite passed, Chrome 158 and SQLite exchanged both checkpoint
variants in both directions. The resumed delivery and verification matched the
native oracle. The retained consumer delivered byte 75 at 864 guest credits.
