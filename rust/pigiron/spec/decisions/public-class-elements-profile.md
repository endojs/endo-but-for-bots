---
id: public-class-elements-profile
kind: decision
target: rust
status: convention
affects: [PUBLICCLASS-GRAMMAR-1, PUBLICCLASS-DEFINITION-1, PUBLICCLASS-CONSTRUCT-1, PUBLICCLASS-CONTEXT-1, PUBLICCLASS-VERIFY-1, PUBLICCLASS-RECOVER-1, PUBLICCLASS-METER-1, PUBLICCLASS-COMPAT-1, PUBLICCLASS-QUAL-1, AOT-FORMAT-1, HEAP-RECORDS-1, STORE-COMPATIBILITY-1]
sources: [upstream:ecma262-public-class-elements, upstream:ecma262-public-class-element-grammar, upstream:ecma262-class-evaluation, upstream:ecma262-class-instance-elements, upstream:ecma262-class-construct]
---

# Public class elements profile

## Decision

Stage public class fields and static initialization blocks under profile 37 with Script
wire 2, manifest v16 and dedicated checkpoint and schedule rows.
Use the reserved function-row word for private synchronous entries and keep the
existing flags.
Resolve element plans from verified Code and checkpoint the dynamic computed keys by
constructor and verified site.
The existing class builder ordinal tracks discovery through methods, fields and blocks.
Seal the constructor before entering static initialization so reentrant code sees the
instance plan and initialized class-name binding.
Hold initializer identity inside its verified class activation and persist the needed
context of ordinary guest closures independently of the static pass.

## Alternatives

Emitting field definitions as constructor body statements would place base fields after
parameter evaluation and miss default construction and SuperCall through arrows.
Using property assignment would invoke inherited setters and change descriptor behavior.
Executing static initializers while discovering elements would expose an incomplete class
and reverse the required order of later key effects and earlier static effects.
Encoding synthetic roles as existing flag combinations would make verification depend
on overloaded meanings for currently independent bits.
A persistent plan array would duplicate verified Code structure and require a bulk cold
read when a selected construction only needs its own computed instance keys.
