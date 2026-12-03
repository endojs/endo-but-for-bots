---
id: private-class-elements-profile
kind: decision
target: rust
status: convention
affects: [PRIVATECLASS-GRAMMAR-1, PRIVATECLASS-ACCESS-1, PRIVATECLASS-INITIALIZE-1, PRIVATECLASS-VERIFY-1, PRIVATECLASS-RECOVER-1, PRIVATECLASS-METER-1, PRIVATECLASS-COMPAT-1, PRIVATECLASS-QUAL-1, AOT-FORMAT-1, HEAP-RECORDS-1, STORE-COMPATIBILITY-1]
sources: [upstream:ecma262-private-class-syntax, upstream:ecma262-private-environment, upstream:ecma262-class-instance-elements, upstream:ecma262-class-evaluation]
---

# Private class elements profile

## Decision

Stage private classes under profile 38, Script wire 2 and Realm manifest v16.
Reuse the unique class scope and a verified declaration ordinal as the private
identity, with a bounded scope authority point.
Resolve lexical owners in Code and select the exact dynamic scope retained by the
current activation.
Keep receiver contents and per-class method values in separate point families.
Use canonical Object identity for Heap and Native receivers.
Keep private names out of the Value codec, property keys and the manifest.
An accessor pair shares an ordinal and two verified function creation sites.
Use separate declaration and access instructions with existing callable and
initializer roles.

## Alternatives

Storing private names as Symbols would make existing public operations capable of
carrying the names and require auditing every ordinary property path.
Using the receiver's public prototype as the brand would conflate derived instances,
replacement receivers and different evaluations of the same definition.
A single receiver payload would make point access depend on unrelated elements and
duplicate immutable method values on every instance.
A new Realm manifest would imply bootstrap identities that do not exist in ECMAScript.
