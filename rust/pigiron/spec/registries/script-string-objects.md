---
id: script-string-objects
kind: registry
target: rust
depends: [script-bindings-and-operators]
affects: [LANG-OBJECTS-1, HEAP-ROOTS-1, HEAP-EXECUTION-1, METER-SCHEDULE-1, BROWSER-PARITY-1]
---

# Persistent String exotic objects

This registry specifies the representation and work charges for the String exotic
objects admitted by [Script bindings and operators](script-bindings-and-operators.md).
Own properties and key order follow [ECMAScript 2025 String Exotic Objects](https://262.ecma-international.org/16.0/#sec-string-exotic-objects).
Calling and constructing String follow [the String constructor](https://262.ecma-international.org/16.0/#sec-string-constructor).

## Storage and virtual properties

In checkpoint format 5, the existing Heap object metadata point can hold the exact
byte 09 hex followed by its u32 big-endian StringData length in UTF-16 code units.
The length limit is 65,536 units, and earlier formats reject this metadata tag.
For each consecutive chunk of at most 256 units, write a Heap point with prefix
10 hex, the object identity in big-endian order and the zero-based chunk number as a
u32 big-endian integer.
The chunk contains just the corresponding big-endian UTF-16 units, including any
unpaired surrogates.
An empty StringData needs no chunk.
Stage the object counter, header and all chunks together.
Read only the affected chunk for one virtual indexed descriptor and read all chunks
in ascending order to return StringData.
A missing chunk or a chunk whose byte length differs from twice the expected unit
count fails as storage corruption, before that data is used.
The chunk points contain no heap references and transfer with their checkpoint.

The length descriptor is derived from the header.
An index below that length is virtual if its key is a nonempty sequence of ASCII
decimal digits with no leading zero except for the key "0".
The length limit makes this integer test equivalent to the canonical numeric index
test for in-range String indices.
Materialize one UTF-16 unit for each indexed descriptor.
Virtual descriptors are never entered in the ordinary property table or its key index.
An accepted compatible definition of a virtual property leaves storage untouched.
An incompatible definition, write or deletion fails according to the same strict
descriptor rules that apply to other nonconfigurable properties.
Out-of-range and noncanonical keys are ordinary properties and may be inherited.
For own-key reflection append the remaining ordinary array indices in ascending order
after the virtual indices, then length, then other strings and symbols in their
respective insertion orders.
Enumerable-only reflection omits length and other nonenumerable keys.
Freeze and harden visit ordinary own properties and prototype edges as usual.
The virtual properties already meet the frozen descriptor constraints.

## Work

String construction converts the argument before prototype selection and allocation.
It charges one normal property lookup for the admitted NewTarget's prototype and
uses the normal metered prototype walk if that lookup follows an edge.
Boxing charges one object allocation credit and the StringData copy charge of
one credit per started 64 UTF-16 units before staging the new record.
This applies to the directly admitted Object call and construction on a String
primitive and to other admitted operations that expose a String wrapper.
String conversion keeps its inherited charges, including its input copy where applicable.
Both String prototype methods charge per started 64 units before copying StringData.
A virtual property lookup uses the ordinary lookup schedule, including any existing
prototype-edge charges.
Own-key enumeration charges one per virtual index visited and one for a reflected
length key, in addition to existing work for stored own keys and the output array.
The StringData bound and ordinary stored own-key quota each apply independently.
