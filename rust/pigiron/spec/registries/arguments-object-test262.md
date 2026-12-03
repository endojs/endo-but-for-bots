---
id: arguments-object-test262
kind: registry
target: rust
depends: [arguments-object, script-arguments-object, intrinsic-manifest-v16, reflect-call-test262, derived-classes-test262, test262, sqlite]
affects: [ARGUMENTS-QUAL-1, ARGUMENTS-BINDING-1, ARGUMENTS-SHAPE-1, ARGUMENTS-BRAND-1, ARGUMENTS-METER-1, ARGUMENTS-COMPAT-1, HEAP-RECORDS-1, TEST262-SELECT-1, TEST262-RUN-1]
---

# Native qualification for ordinary strict arguments objects

## Pinned inventory

Use Test262 revision `380d42b73e4b386bdd4364655ca130b03c3ba735` and corpus tree
SHA-256 `2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`.
The [development inventory](arguments-object-test262-cases.tsv) contains every strict row
from the engine-free selector under `test/language/arguments-object/` and
`test/built-ins/ThrowTypeError/`, plus the exact four companions below.

- `test/built-ins/Array/prototype/toString/non-callable-join-string-tag.js#strict`
- `test/built-ins/Object/prototype/toString/Object.prototype.toString.call-arguments.js#strict`
- `test/language/statements/async-function/evaluation-unmapped-arguments.js#strict`
- `test/language/statements/class/strict-mode/arguments-callee.js#strict`

Keep exact ID, scope, selector outcome, reason, phase, error type and ordered includes.
Use `evaluate` for ordinary evaluation and `-` for missing fields.
Sort by case ID.
The TSV's 224 IDs include 221 selected, two runtime-compilation review rows and one
host-capability exclusion. The byte and ordered ID hashes appear below.

- Engine-free selector SHA-256 `0c404bc1c12d3bfa70b9852846fc43c517bcf156576a73a1b3bd3f99abbf7dab`
- TSV SHA-256 `5e7e4bf3c7c094aca3afb6ca2b34a80a8aa5764df7c7e22aef28dc912b791488`
- SHA-256 of the first column after the header, each ID followed by LF
  `8a79e7dfb036bb74ce91240bc565e7f242b53d8f4467a1575cb6e994b75ebace`

The strict shard does not rewrite tests marked `noStrict` even when they have a nested strict
function. In particular the following cases remain excluded as `non-strict-script`.

- `test/language/arguments-object/unmapped/Symbol.iterator.js#sloppy`
- `test/built-ins/ArrayIteratorPrototype/next/args-unmapped-iteration.js#sloppy`
- `test/built-ins/ArrayIteratorPrototype/next/args-unmapped-expansion-before-exhaustion.js#sloppy`
- `test/built-ins/ArrayIteratorPrototype/next/args-unmapped-expansion-after-exhaustion.js#sloppy`
- `test/built-ins/ArrayIteratorPrototype/next/args-unmapped-truncation-before-exhaustion.js#sloppy`

Use unchanged official sources and harness with the native adapter, comparing v35 and v36
under identical corpus, policy and runner bytes. Preserve actual phase, outcome, error type
and cause, including harness failures, unsupported unrelated features, selector reviews and
exclusions. Compare the full strict release inventory by exact ID outside the shard and
explain changed outcomes, including those whose harness runs ordinary functions and uses
arguments reflection. Keep the selector's release applicability decisions intact.

- `test/built-ins/ThrowTypeError/unique-per-realm-function-proto.js#strict` refers to global
  Function. Prove the alias using the inherited Function.prototype reached through admitted
  function syntax. Keep the actual official result.
- `test/built-ins/ThrowTypeError/distinct-cross-realm.js#strict` uses host Realm creation.
  Exercise same-Realm compartments through the approved capability and separate isolate
  lineages independently. Compartments share their Realm's thrower. A separate isolate
  starts a separate identity domain.
- Some strict rows use a mutable primordial, dynamic compilation, non-strict variants or
  other unrelated facilities outside the staged profile. Record whichever phase the official
  fixture actually reaches. Use separate native witnesses for any claim those tests do not
  reach and keep inherited applicability.
- Report the class companion independently after checking both the inherited function
  restriction and the admitted constructor body's arguments poison. The earlier profile 34
  report records the body behavior as an existing reflection gap.

## Native results

Both native adapters ran on darwin-arm64 with the same runner, policy, corpus and
5-second per-case timeout.
The results use the adapter runner and policy SHA-256
`1b4c97ba372c20936136e381b182692610ce568e9b21614b8f16bfecc28abef0`.
The engine-free selector hash above identifies the earlier inventory used to pin the case IDs.
The profile 35 baseline adapter SHA-256 is
`877133b9cdd44164de848fb67640c1f10ab4e384d7693e1a685ee0e79a0e657d`.
The profile 36 release adapter SHA-256 is
`2ab34e8ec1e8254410fde34194f8b55f59e9a32617d7c1cde427ddcfb79e6e4d`.
The release snapshot has 421 engine inputs, with manifest SHA-256
`754a22fc1a93dea1a39c9a07bbe2206e15a86900ec84effcb18df3ebd577f298`.

| Exact 221 selected IDs | Passed | Failed | Harness error | Unimplemented |
| --- | ---: | ---: | ---: | ---: |
| Profile 35, official | 0 | 0 | 119 | 102 |
| Profile 36, official | 0 | 0 | 119 | 102 |
| Profile 35, own-method diagnostic | 93 | 20 | 6 | 102 |
| Profile 36, own-method diagnostic | 110 | 3 | 6 | 102 |

The official rows agree by exact ID, including each adapter reply.
Each official harness error occurs at runtime in `sta.js` after one harness
evaluation, with a guest `TypeError` from assigning `Test262Error.prototype.toString`
over the inherited locked property.
The diagnostic replaces that assignment with an own method.
It moves 17 cases from an unexpected throw to a normal result.
All six remaining diagnostic harness errors come from `propertyHelper.js`
resolving the absent global `Function` after two harness evaluations.
The three diagnostic failures are ThrowTypeError tests.
`prototype.js` and `unique-per-realm-function-proto.js` now reach the absent
global `Function` and throw `ReferenceError`.
`property-order.js` still throws `TypeError` at the unavailable Array `indexOf`
after retrieving the own names.
A direct native control used `Reflect.ownKeys` to observe the exact
`length`, `name` order and reached the canonical `Function.prototype` and both
restricted accessor pairs through a guest function.
Two compartments in the same isolate received the same saved object and observed
the same canonical thrower on independent invocations.

| Companion | Official profiles 35 and 36 | Own-method diagnostic |
| --- | --- | --- |
| Array `toString`, non-callable join | Unimplemented | Unimplemented in both profiles |
| Object `toString`, arguments | Harness runtime `TypeError` | Unexpected throw in 35, normal in 36 |
| Async unmapped arguments | Harness runtime `TypeError` | Normal with async completion in both profiles |
| Class strict `arguments.callee` | Harness runtime `TypeError` | Unexpected throw in 35, normal in 36 |

The Array companion uses unsupported features including BigInt literals.
A direct call with non-callable `join` observes the Arguments fallback and a custom
String tag in profile 36.
The class control splits the two assertions.
Reading the superclass function's inherited `arguments` poison throws `TypeError`
in both profiles.
Invoking the synthesized derived constructor reaches the superclass body in both profiles.
That body's `arguments.callee` completes in profile 35 and throws `TypeError` in
profile 36.

Both runtime-compilation reviews and the host Realm exclusion retain their
recorded dispositions.
The 221 official shard outcomes have the same canonical exact-ID payload SHA-256
`aefa4512b6f0ac44cafc4e8da52072bfd6855e5a927235ab3dda6e49763b611d`.
The corresponding diagnostic payload hashes are
`d2d6c973fc75eb2d84183739ecd8aff047bfdb1fc5317faa1dfad682e0170793` for 35 and
`2c97fa62312bd60b453efd275783f52e402211f6133a306038ccdaeb82f59843` for 36.
Each sorted line contributes the case ID, a tab and compact JSON with sorted
keys for the recorded outcome, reason, detail and adapter reply when present.

### Full release inventory and retained profile

The complete 103,719-case inventory contains 50,262 strict IDs.
The official comparison has zero changed IDs across the inventory, including cases outside
the development shard and cases whose harness uses ordinary functions.
The profile 36 adapter running with profile 35 selected reproduces every profile 35 row,
including phase, error type and cause.
The release applicability and exclusion ledger remain as recorded by the inherited selector.

| Scope in each of the three comparisons | Passed | Harness error | Unimplemented | Unclassified | Excluded |
| --- | ---: | ---: | ---: | ---: | ---: |
| Full inventory | 984 | 23,984 | 13,195 | 614 | 64,942 |
| Strict IDs | 984 | 23,984 | 13,169 | 614 | 11,511 |

The canonical exact-ID payload SHA-256 is
`1fe5458defb81a44df62e7ca7d37035d373f148cab5b4a87150731ae8255007c` for the strict rows
and `2cf6bdca09f9525f0c8adae7f2ae107423ad21175cfdd76aa5e6df58ead7f493` for all rows.

| Native report | SHA-256 of the JSON report |
| --- | --- |
| Profile 35 full | `650b5ec8e667b47663bd4840a9f1b167caa75aceb4dd45ca811cbe5e74221890` |
| Profile 36 full | `78e40a58eae01b8c2be4f5e0cdb2fbe5278a1db3b338db4db702eb77a1dc132c` |
| Profile 35 retained under the profile 36 build | `baaaa1dbb21091acde9cf8dfaaf327d53d0c91f11d7f636710c8c425be2d94ce` |

The retained run manifest for the reports, comparison and replay scripts, direct
controls and adapter has SHA-256
`9f0284af66dfddda0047d0afec39fb3eadc7e0ce57320029cc7e10b3a4539431`.
The final formatted-source build reproduced the exact full, retained, focused, and
diagnostic rows from the first independent replay.

The committed runtime at `582cadf1d7c1acdda14608fc2fc4be70a9e12fc5` matches
the frozen release adapter inputs. The generated manifest's mutation report subsequently
recorded the completed review. Its Rust library source was identical.

## Native isolation and cold SQLite results

A native process restored each saved activation, including simple and non-simple generator
and async signatures. Parking used 1,009 credits, settlement used 288 on the bare tuple
and 3,917 on the retained tuple, and the verification call used 477.
Malformed callee descriptors failed both selected resume and whole-image transfer.
A deleted configurable property survived transfer.
A selected lookup and brand check used 26 credits and 52 logical reads at both scales,
including the fixture with 2,048 extra own properties, 2,048 unrelated objects, and a
65,536-code-unit String. The largest point read held 309 bytes.
The frozen profile 35 controls replayed at their original 387 and 2,219 credits.

The independent native host fixture ran on SQLite and exchanged a retained message with
a fresh native store. Setup, settlement and verification used 212, 168 and 123 credits.
The retained reply published byte 71 using 1,265 credits and reproduced the native
control after import.

The complete native Rust suite at `582cadf1d7c1acdda14608fc2fc4be70a9e12fc5`
passed 819 tests with 22 ignored entry points or probes.
The first run exhausted local disk space while seeding the million-entry SQLite fixture.
The complete suite ran again from the same source archive and passed.
Its log SHA-256 is `facae18dc34e560577f3d208dff1aab1ec86119369f71c423e6f783b97443b16`.
At 1,024 and 1,000,000 entries the saved bound Map lookup used 68 guest credits,
134 logical point reads and 7,143 logical bytes.
SQLite returned 116 records and 7,356 bytes, executing 3,838 VM steps with zero
full-scan steps at each size.

After native qualification, headless Chrome 158 and native SQLite exchanged the
ordinary and retained checkpoints in both directions.
The resumed outputs, resulting state and guest fuel matched the native controls.
The retained response published byte 71 at 1,265 credits in both stores.

## Direct native oracles

Run each row as its own strict Script. Compare exact Values and typed guest throws.
Record predecessor witnesses as actual observations.

| Script | Observation |
| --- | --- |
| `const a = (function() { return arguments; })(1, undefined, 9); const k = Reflect.ownKeys(a); [a.length,k.length,k[0],k[1],k[2],k[3],k[4],k[5] === Symbol.iterator,Object.getPrototypeOf(a) === Object.prototype,Array.isArray(a)];` | `[3,6,"0","1","2","length","callee",true,true,false]` |
| `const a = (function(x,y) { return arguments; })(undefined); [a.length,Object.keys(a).join(","),Object.getOwnPropertyDescriptor(a,"1") === undefined,Object.getOwnPropertyDescriptor(a,"0").enumerable,Object.getOwnPropertyDescriptor(a,"length").enumerable];` | `[1,"0",true,true,false]` |
| `function f(x = (arguments[1] = 10), y = 20, ...r) { x = 11; r[0] = 12; return [x,y,arguments[0],arguments[1],arguments[2],r[0],arguments.length]; } f(undefined, 7, 8);` | `[11,7,undefined,10,8,12,3]` |
| `function f(x) { const a = arguments; const get = () => arguments; x = 5; a[0] = 6; return [x,get() === a,() => arguments[0],a]; } const q = f(1); const r = f(1); [q[0],q[1],q[2](),q[3] !== r[3],(() => (function() { return arguments[0]; })(9))()];` | `[5,true,6,true,9]` |
| `const a = (function() { return arguments; })(1,2); const v = a[Symbol.iterator]; const i = v.call(a); a.length = 0; const first = i.next(); a.length = 2; [v === Array.prototype.values,a[0],first.done,i.next().done];` | `[true,1,true,true]` |
| `const a = (function() { return arguments; })(1,2); const i = a[Symbol.iterator](); const first = i.next(); delete a[1]; const p = {1: 8}; Object.setPrototypeOf(a,p); a[2] = 9; a.length = 3; [first.value,i.next().value,i.next().value,i.next().done];` | `[1,8,9,true]` |
| `function f() { return arguments; } const a = f(); const p = Object.getPrototypeOf(f); const d = Object.getOwnPropertyDescriptor(a,"callee"); const t = d.get; const k = Reflect.ownKeys(t); [t === d.set,t === Object.getOwnPropertyDescriptor(p,"caller").get,t === Object.getOwnPropertyDescriptor(p,"arguments").set,Object.getPrototypeOf(t) === p,t.length,t.name,Object.isFrozen(t),k.join(","),d.enumerable,d.configurable];` | `[true,true,true,true,0,"",true,"length,name",false,false]` |
| `const a = (function() { return arguments; })(); const d = Object.getOwnPropertyDescriptor(a,"callee"); Object.defineProperty(a,"callee",d); let n = 0; let first; try { a.callee; } catch(e) { if (e instanceof TypeError) { first = e; n++; } } try { a.callee = 4; } catch(e) { if (e instanceof TypeError && e !== first) n++; } try { delete a.callee; } catch(e) { if (e instanceof TypeError) n++; } try { new d.get(); } catch(e) { if (e instanceof TypeError) n++; } n;` | `4` |
| `const a = (function() { return arguments; })(1); const faux = {}; for (const k of Reflect.ownKeys(a)) { Object.defineProperty(faux,k,Object.getOwnPropertyDescriptor(a,k)); } const t = Object.prototype.toString; Object.setPrototypeOf(a,null); delete a.length; delete a[0]; delete a[Symbol.iterator]; const s = t.call(a); a[Symbol.toStringTag] = 3; const n = t.call(a); a[Symbol.toStringTag] = ""; [s,n,t.call(a),t.call(faux)];` | `["[object Arguments]","[object Arguments]","[object ]","[object Object]"]` |

Also run the following independent controls.

- Check every descriptor attribute, the absence of own caller, no prototype key and
  noncallable and nonconstructor roles. Exercise compatible and incompatible callee
  redefinition, both extracted accessor calls, a bound poison call and `Reflect.construct`
  with the thrower and arguments object as targets. Compare error prototypes and fresh
  guest error identities. Exercise ordinary length and symbol iterator deletion, replacement,
  strings added after callee, high numeric keys, symbol order and `for…in`.
- Call an admitted strict function through direct, method, bound, spread,
  `Reflect.apply` and `Reflect.construct` paths. Cover missing and explicit undefined,
  extra values, destructuring, defaults, rest, formal writes and default-expression
  writes to later indices. Cover ordinary methods, class constructors including
  explicit derived super forwarding, synchronous generator prologue and async arrow
  lexical lookup. A top-level arrow uses the existing global lookup.
- Verify `Symbol.toStringTag` inherited getter receiver and a thrown sentinel, counting
  attempts. Compare array, plain object, arguments lookalike, built-in fallback and
  genuine arguments with throwing, empty String and non-String tags. Check spread,
  destructuring, iterator exhaustion, object rest/spread copying, descriptor
  reflection, integrity controls and harden. Harden must visit the actual descriptor graph
  without invoking the poison or a custom tag getter.
- Use authorized distinct compartments in one isolate. Pass a guest function from
  one to the other and obtain a branded arguments object from it. Confirm exact incoming
  reference and lexical compartment identity, the shared Object.prototype, both
  canonical functions, and the same saved object from a returned arrow. Show distinct
  invocation identities in either compartment.
- Save a branded object, a copied descriptor lookalike, the exact extracted functions
  and an arrow closure capturing the original. Also save an async result and its pending
  input resolver when the async body needs arguments after await. Persist a live arguments
  iterator. Cold reopen SQLite without a compiler, resume, then transfer through the
  logical checkpoint between native storage instances in both directions. Include
  prototype, descriptor, integrity and custom tag changes made before transfer.
  Compare exact results and identities, point bytes, ordered output, fuel, and later
  iterator/Promise results against uninterrupted execution.
- Inspect the logical point set. Verify byte `1d`, the ordinary point keys and bounded
  values, exact native names and absence of new per-intrinsic points. Exercise a saved
  argument by ordinary read and branding beside large own-property counts, large saved
  strings and unrelated objects. Instrument point sizes and key counts. Neither read
  enumerates descriptors, fetches unrelated values or follows references.
- Compare 0, 1, 64 and 65 UTF-16 units, including unpaired surrogates and repeated values.
  Probe full argument count and Value bounds of each producer used by the suite.
  Check exact and one-short creation-debit boundaries at initial length, a selected index,
  iterator and callee, and compare the resulting rollback and retry. Add a native adapter
  fault after a staged descriptor and check rollback including published frontier, outputs,
  Promise jobs and identity allocation on retry.
- Use independently built, frozen v35 artifacts and checkpoint bytes with bare and
  retained consumer headers. Record revision, artifact/checkpoint digests, expected values,
  work and logical points. Reopen without reseeding. Save an escaped arguments object
  and arrow and compare the old enumerable length, plain tag and absent callee and iterator.
  Verify ordinary v35 Reflect behavior and existing ThrowTypeError identities.
  Reject wire-2 profile substitutions, each crossed checkpoint/work tuple and malformed
  or oversized `1d` records, plus a well-formed `1d` record under v35.
  Check both v36 tuples even though their manifest matches v35.

## Activation and compartment controls

- Park simple and non-simple async functions and generators separately, and retain
  each arguments object across resume. Check identity, immutable cell flags and the
  absence of another creation debit. Mutate only the parked cell’s mutability and
  require rejection under the exact profile, alongside the frozen v35 controls.
  Replace the saved arguments reference with an ordinary object, delete its permanent
  callee descriptor, and substitute another callable for the getter or setter in separate
  copies. Check selected resume and whole-image validation at their specified boundaries.
  Deleting the configurable length and iterator properties remains valid.
- Distinguish a throwing default at generator invocation from a rejected Promise
  at async invocation. Verify the callee creates its implicit object before the
  default and compare delivery work with a body that never reads `arguments`.
- Compare the inherited Reflect handoff work with the target’s own per-index charges.
  Verify both explicit base and derived constructor activations and an otherwise
  identical synthesized derived constructor that only forwards the incoming list.
- Pass the object to another compartment as the value of a data endowment and check
  identity, the shared thrower and defining-compartment behavior. Using the object
  as the bag must fail even after deleting its indices and iterator. Its own callee
  accessor remains. Keep source-grant and profile-mismatch rejection controls.
