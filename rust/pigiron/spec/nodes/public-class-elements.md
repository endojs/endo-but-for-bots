---
id: public-class-elements
kind: behaviour
target: rust
world: closed
prefix: PUBLICCLASS
depends: [derived-classes, arguments-object, reflect-call, closure-record, object-descriptors]
sources: [upstream:ecma262-public-class-elements, upstream:ecma262-public-class-element-grammar, upstream:ecma262-class-evaluation, upstream:ecma262-class-instance-elements, upstream:ecma262-class-construct]
---

# Public class fields and static initialization blocks

## Contract

Profile 37 adds public field definitions and static initialization blocks to strict Script.
The [semantics registry](../registries/script-public-class-elements.md) fixes syntax and
observable order.
The [ABI registry](../registries/script-public-class-elements-abi.md) fixes the profile
tuple, verifier, persisted points and work schedule.

## Requirements

- **PUBLICCLASS-GRAMMAR-1** — Admit public fields and static blocks in the pinned class
  grammar, including context-sensitive names and independent lexical early errors.
- **PUBLICCLASS-DEFINITION-1** — Evaluate and convert each computed key once in source
  order, define methods in that pass, initialize the inner name and instance plan,
  then run static elements in their relative source order.
- **PUBLICCLASS-CONSTRUCT-1** — Define own instance data properties in source order at
  base entry or immediately after the successful derived receiver bind, including a
  bind performed from a lexical arrow. Apply the corresponding default routes.
- **PUBLICCLASS-CONTEXT-1** — Run initializer and block code with the prescribed strict
  receiver, live super-property home, lexical context and undefined new target.
  Apply NamedEvaluation and static block declaration instantiation.
- **PUBLICCLASS-VERIFY-1** — Bind private entries, plans, progress and lexical captures
  to exact verifier-owned sites and reject forged use even in unreachable code.
- **PUBLICCLASS-RECOVER-1** — Authenticate selected saved class discovery and retained
  instances after cold restart and explicit transfer. Preserve a sealed constructor
  exposed by a static element that subsequently throws.
- **PUBLICCLASS-METER-1** — Bound and meter selected plan, capture and record work,
  inherit ordinary descriptors and execution costs, and use delivery rollback.
- **PUBLICCLASS-COMPAT-1** — Select the exact profile tuple and preserve predecessor
  artifacts, point bytes, schedules, grants and manifest.
- **PUBLICCLASS-QUAL-1** — Require native semantic, verifier, persistence and official
  Test262 evidence before selecting the profile, with supplemental Wasm checks after
  native acceptance.

## Vectors

| Requirement | Probe | Outcome |
| --- | --- | --- |
| PUBLICCLASS-GRAMMAR-1 | Compare literal and computed reserved names and independently parse a block with duplicate lexical declarations. | Literal reserved names and duplicate declarations fail at parse time. Computed field keys follow ordinary own definition. |
| PUBLICCLASS-DEFINITION-1 | Interleave keys, methods, static fields and blocks. Log each key conversion and each static effect. | All keys convert in discovery order before static effects. Static code can invoke later methods. A computed static prototype field runs its initializer before the own descriptor attempt throws. |
| PUBLICCLASS-CONSTRUCT-1 | Compare a base constructor default and a derived SuperCall through an arrow with a throwing field initializer. | The base field runs before its default. The derived binding still holds the receiver after the initializer throws. |
| PUBLICCLASS-CONTEXT-1 | Create a named anonymous class through a Symbol-keyed field and retain an arrow using super after the initializer ends. | Naming precedes nested static work. The arrow retains the strict receiver and reads the current parent of its own home. |
| PUBLICCLASS-VERIFY-1 | Point ordinary callable creation or a saved activation at a synthetic entry and substitute a neighboring class layout. | Verification or selected restoration rejects each forged path before guest work. |
| PUBLICCLASS-RECOVER-1 | Park during a computed key and reopen in another process. Separately escape a constructor through a static block that throws and construct it after reopening. | Keys already converted remain identical. A sealed constructor retains its instance plan without running more static code. |
| PUBLICCLASS-METER-1 | Compare exact and one-short budgets and trace point reads while changing unrelated classes. | One-short work rolls back and unrelated classes add no reads to selected operations. |
| PUBLICCLASS-COMPAT-1 | Reopen frozen profile 36 bytes and inject a profile 37 role into an older artifact. | The predecessor keeps its original execution and cost. The new role is rejected under the old row. |
| PUBLICCLASS-QUAL-1 | Run official strict cases alongside independent direct, replay and corruption fixtures. | Native evidence records observable outcomes and applicability before supplemental Wasm parity. |

## Decisions

[Public class elements profile](../decisions/public-class-elements-profile.md).

## Open questions

Selection remains gated on independent review and native qualification.
