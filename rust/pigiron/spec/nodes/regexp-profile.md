---
id: regexp-profile
kind: behaviour
target: rust
world: closed
prefix: REPROFILE
depends: [regexp-case-data, regexp-frontend, regexp-matcher, assignment-patterns, intrinsic-manifest-v18]
sources: [upstream:ecma262-regexp-literal, upstream:ecma262-regexp-literal-lex, upstream:ecma262-regexp-construction, upstream:ecma262-regexp-execution]
---

# First strict Script RegExp profile

## Contract

Integrate the admitted match leaf with guest syntax, standard RegExp object
semantics, deterministic charges, canonical Code and heap records, and
mandatory native qualification. The roadmap names subsequent pattern and
protocol requirements that remain open.

## Requirements

- **REPROFILE-LITERAL-1** — Resolve RegExp versus division lexical goals, preserve exact source, certify literal errors in dead code, allocate fresh instances.
- **REPROFILE-OBJECT-1** — Apply call/construct, IsRegExp, new-target and coercion ordering; expose branded exec and observable RegExpExec.
- **REPROFILE-STATE-1** — Apply ordinary lastIndex Get, ToLength and Set order; materialize complete result descriptors including capture entries, groups and d indices.
- **REPROFILE-WIRE-1** — Bind verified Code and heap records to the versioned profile and support fresh-process checkpoint restart and predecessor compatibility.
- **REPROFILE-REALM-1** — Verify shared frozen prototype identity, local instance state and descriptor hardening with existing authority boundaries.
- **REPROFILE-QUAL-1** — Qualify the exact frozen native tuple with independent guest, runtime resource, wire, SQL reopen and full official evidence.

## Vectors

| Requirement | Independent observation |
| --- | --- |
| REPROFILE-LITERAL-1 | Division and a context-permitted literal both work. In `if (false)`, an invalid literal fails admission; repeated invocation of a function returning a literal yields distinct instances. |
| REPROFILE-OBJECT-1 | Constructor pattern/flag conversions and subclass new-target lookup have exact order and abrupt behavior; branded exec rejects arbitrary receivers while test uses a valid custom exec result. |
| REPROFILE-STATE-1 | Non-global exec still coerces lastIndex but preserves its raw value. Sticky failure and global success perform ordinary writes. Frozen g/y instances throw at writes. Unmatched captures are own undefined entries and d adds the index array. |
| REPROFILE-WIRE-1 | Restore arbitrary object-valued lastIndex, descriptors, aliases, dormant literal Code and saved exec across an independent reader/process. Reject malformed records and incompatible tuples before guest effects. |
| REPROFILE-REALM-1 | Distinct compartment globals expose realm-policy intrinsic identities and a hardened instance's ordinary lastIndex write cannot succeed. |
| REPROFILE-QUAL-1 | Join exact native IDs, publish predecessor results, reconcile harness staging and independently test restart and budget rollback. |

Run the [guest integration vectors](intrinsic-manifest-v18.md#guest-integration-vectors)
on the native VM, including descriptor aliases across compartments and fresh-process reopen.

## Decisions

The [profile decision](../decisions/regexp-profile-roadmap.md) and
[profile 43 registry](../registries/script-regexp.md) specify the guest operations,
durable encodings and work schedule.
The [frontend](regexp-frontend.md) defines the admitted pattern grammar.

## Open questions

The interior-surrogate result projection is the open guest behavior in the profile decision.
The native compiler, interpreter and SQLite adapter implement the development tuple.
The [native results](../registries/regexp-test262.md) record the current qualification evidence.
