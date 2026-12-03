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
