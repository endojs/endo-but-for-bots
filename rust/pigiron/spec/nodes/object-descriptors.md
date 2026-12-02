---
id: object-descriptors
kind: behaviour
target: rust
world: closed
prefix: DESC
depends: []
---

# Ordinary own property descriptor transitions

## Contract

This unit supplies the ordinary descriptor rules below the VM's property-key lookup and
exotic dispatch. Intrinsic installation, native lockdown, and the heap overlay can use the
same complete descriptors and transition decisions. The caller owns object identity, key
order, prototype links, and storage, and translates a refused transition into the boolean
or exception required at the call site.

```rust
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Descriptor<V, C> {
    pub enumerable: bool,
    pub configurable: bool,
    pub kind: Property<V, C>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Property<V, C> {
    Data { value: V, writable: bool },
    Accessor { get: Option<C>, set: Option<C> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Patch<V, C> {
    pub enumerable: Option<bool>,
    pub configurable: Option<bool>,
    pub kind: PatchKind<V, C>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PatchKind<V, C> {
    Generic,
    Data { value: Option<V>, writable: Option<bool> },
    Accessor { get: Option<Option<C>>, set: Option<Option<C>> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change<V, C> {
    Rejected,
    Unchanged,
    Replace(Descriptor<V, C>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Integrity {
    Sealed,
    Frozen,
}

pub fn same_number(left: f64, right: f64) -> bool;

pub fn define<V: Clone, C: Clone + Eq>(
    current: Option<&Descriptor<V, C>>,
    extensible: bool,
    patch: &Patch<V, C>,
    undefined: &V,
    same_value: impl Fn(&V, &V) -> bool,
) -> Change<V, C>;

pub fn can_delete<V, C>(current: Option<&Descriptor<V, C>>) -> bool;

pub fn set_ordinary_integrity<'a, V: 'a, C: 'a>(
    extensible: &mut bool,
    own: impl IntoIterator<Item = &'a mut Descriptor<V, C>>,
    level: Integrity,
) -> bool;

pub fn has_ordinary_integrity<'a, V: 'a, C: 'a>(
    extensible: bool,
    own: impl IntoIterator<Item = &'a Descriptor<V, C>>,
    level: Integrity,
) -> bool;
```

The trusted caller supplies a primitive undefined value, a pure ECMAScript SameValue
predicate for its guest values, and callable handles whose Rust equality represents
guest object identity. The predicate distinguishes the two Number zero signs, equates
all Number NaNs, compares strings by code units, and compares object and symbol handles by
scoped guest identity. The caller validates any guest descriptor object before constructing
the patch, including rejection of mixed data/accessor fields and non-callable accessors.
A data or accessor variant with both fields omitted acts as Generic. In an accessor patch,
outer `None` omits the field, `Some(None)` sets it to undefined, and `Some(Some(handle))`
sets it to that callable. A data value containing guest undefined is a supplied field.

`define` considers one own descriptor, including absence, with no mutation of the input.
`Replace` supplies a complete descriptor to insert at the selected key or overwrite in
place. An existing key keeps its position. The caller stages only a replacement in the
heap overlay and retains a complete descriptor with its flags and reference identities.
The integrity functions take the complete set of present ordinary own descriptors of one
object, including symbol keys, with unique mutable references for the setter. They never
inspect descriptor values, backing slots, prototypes, or missing keys. A caller that makes
an exotic wrapper nonextensible must dispatch the object's internal method and handle its
exotic descriptors separately. Native harden validates the reachable graph before mutation
and separately follows the permitted prototypes, values, and accessor references. Ordinary
integrity alone establishes shallow seal or freeze.

## Requirements

- **DESC-SAME-1** — Binary64 SameValue considers all NaNs equal regardless of payload or
  sign, distinguishes positive from negative zero, and otherwise uses numeric equality.
- **DESC-NEW-1** — An absent key on a nonextensible object returns `Rejected`. On an
  extensible object return `Replace`. Missing common flags default to false. For a
  Generic or Data patch create data with defaults undefined and nonwritable. For an
  Accessor patch create an accessor with each omitted callable defaulting to undefined.
- **DESC-COMMON-1** — On a present nonconfigurable key, reject a supplied configurable
  true or a supplied enumerable flag different from the existing one. Extensibility
  plays no role for a present key.
- **DESC-KIND-1** — A Generic patch leaves the kind and its fields intact. A Data or
  Accessor patch of the existing kind retains every omitted field. A kind change requires
  configurability, keeps omitted common flags, and starts new kind fields at the
  creation defaults before applying supplied values.
- **DESC-DATA-1** — A nonconfigurable, nonwritable data property rejects writable true
  and any supplied value that fails SameValue with the old value. A nonconfigurable
  writable data property can change value and become nonwritable in the same patch.
- **DESC-ACCESS-1** — A nonconfigurable accessor rejects a supplied getter or setter
  different from the old one, including replacing or removing a callable and replacing
  undefined with a callable. Use handle identity or equality of two undefined fields.
- **DESC-RESULT-1** — After all validation, return `Unchanged` when every resulting flag,
  kind and accessor identity is unchanged and any resulting data value is SameValue to
  the old one. Otherwise return `Replace` with all merged fields. Failure returns only
  `Rejected`, with no partial replacement. Present-key updates can be performed with
  the single selected descriptor and the object's extensibility flag.
- **DESC-DELETE-1** — `can_delete` returns true for an absent key or a configurable
  descriptor and false for a present nonconfigurable descriptor.
- **DESC-SEAL-1** — Setting either ordinary integrity level sets extensibility and
  configurability of every present own descriptor to false. Sealing preserves writable
  flags, values, and accessor handles. Freezing also sets writable to false for data
  and preserves values and accessor handles. Return true exactly when extensibility or
  at least one descriptor flag changed.
- **DESC-TEST-1** — An ordinary object has either integrity level only if nonextensible
  with every present descriptor nonconfigurable. The Frozen level additionally requires
  each data property to be nonwritable. An empty nonextensible object meets both levels.

## Vectors

Descriptor notation is `D(value,writable,enumerable,configurable)` or
`A(get,set,enumerable,configurable)`. The literal `u` is guest undefined, `-` is an
absent descriptor or callable, `g` and `h` are distinct callable identities, and
`r1` and `r2` are distinct object identities. Flag literals are `0` for false and
`1` for true. A patch uses `G`, `D`, or `A` and then any supplied fields:
`v` value, `w` writable, `e` enumerable, `c` configurable, `g` getter, `s`
setter. Unwritten fields are omitted. Number test NaNs use binary64 encodings
`0x7ff8000000000001` and `0xfff8000000000002` for `nan1` and `nan2`.

| Requirement | Current | Extensible | Patch | Outcome |
| --- | --- | --- | --- | --- |
| DESC-NEW-1 | - | 0 | G | Rejected |
| DESC-NEW-1 | - | 1 | G | Replace D(u,0,0,0) |
| DESC-NEW-1 | - | 1 | D w=1 e=1 | Replace D(u,1,1,0) |
| DESC-NEW-1 | - | 1 | A g=g c=1 | Replace A(g,-,0,1) |
| DESC-KIND-1 | D(3,1,1,1) | 1 | A | Unchanged |
| DESC-COMMON-1 | D(3,1,1,0) | 1 | G c=1 | Rejected |
| DESC-COMMON-1 | D(3,1,1,0) | 0 | D v=4 e=0 | Rejected |
| DESC-COMMON-1 | D(3,1,1,0) | 0 | D v=4 e=1 c=0 | Replace D(4,1,1,0) |
| DESC-KIND-1 | D(3,1,1,1) | 0 | G e=0 | Replace D(3,1,0,1) |
| DESC-KIND-1 | D(3,1,1,1) | 0 | A s=h | Replace A(-,h,1,1) |
| DESC-KIND-1 | A(g,h,1,1) | 0 | D w=1 c=0 | Replace D(u,1,1,0) |
| DESC-KIND-1 | A(g,h,1,0) | 1 | D v=3 | Rejected |
| DESC-KIND-1 | D(3,1,1,0) | 1 | A g=g | Rejected |
| DESC-DATA-1 | D(3,1,0,0) | 0 | D v=4 w=0 | Replace D(4,0,0,0) |
| DESC-DATA-1 | D(3,0,0,0) | 1 | D w=1 | Rejected |
| DESC-DATA-1 | D(3,0,0,0) | 1 | D v=u | Rejected |
| DESC-SAME-1, DESC-DATA-1 | D(+0,0,0,0) | 0 | D v=-0 | Rejected |
| DESC-SAME-1, DESC-RESULT-1 | D(-0,0,0,0) | 0 | D v=-0 | Unchanged |
| DESC-SAME-1, DESC-RESULT-1 | D(nan1,0,0,0) | 0 | D v=nan2 | Unchanged |
| DESC-SAME-1, DESC-DATA-1 | D(nan1,0,0,0) | 0 | D v=3 | Rejected |
| DESC-RESULT-1 | D(r1,0,0,0) | 0 | D v=r1 | Unchanged |
| DESC-DATA-1 | D(r1,0,0,0) | 0 | D v=r2 | Rejected |
| DESC-RESULT-1 | D(3,0,0,1) | 0 | D v=u | Replace D(u,0,0,1) |
| DESC-ACCESS-1 | A(g,h,0,0) | 0 | A g=g s=h | Unchanged |
| DESC-ACCESS-1 | A(g,h,0,0) | 0 | A g=- | Rejected |
| DESC-ACCESS-1 | A(g,-,0,0) | 0 | A s=h | Rejected |
| DESC-ACCESS-1 | A(g,h,0,0) | 0 | A s=g | Rejected |
| DESC-ACCESS-1 | A(g,-,0,0) | 0 | A s=- | Unchanged |
| DESC-RESULT-1 | A(g,h,0,1) | 0 | A s=- | Replace A(g,-,0,1) |

For `can_delete`, the outcomes on `-`, `A(g,h,0,1)`, and `D(3,1,1,0)` are
`1`, `1`, and `0` respectively (**DESC-DELETE-1**).

Each integrity row takes the input state `(extensible; own descriptors)`. Check the two
tests on the input before applying the optional setter. A dash means no setter call.

| Requirement | Input | Sealed / Frozen | Set level | Changed | Output |
| --- | --- | --- | --- | --- | --- |
| DESC-TEST-1 | (1; []) | 0 / 0 | - | - | - |
| DESC-TEST-1 | (0; []) | 1 / 1 | - | - | - |
| DESC-TEST-1 | (0; [A(g,-,1,1)]) | 0 / 0 | - | - | - |
| DESC-SEAL-1 | (1; []) | 0 / 0 | Frozen | 1 | (0; []) |
| DESC-SEAL-1 | (1; [D(r1,1,1,1), A(g,h,0,1)]) | 0 / 0 | Sealed | 1 | (0; [D(r1,1,1,0), A(g,h,0,0)]) |
| DESC-TEST-1, DESC-SEAL-1 | (0; [D(r1,1,1,0), A(g,h,0,0)]) | 1 / 0 | Frozen | 1 | (0; [D(r1,0,1,0), A(g,h,0,0)]) |
| DESC-TEST-1, DESC-SEAL-1 | (0; [D(r1,0,1,0), A(g,h,0,0)]) | 1 / 1 | Frozen | 0 | (0; [D(r1,0,1,0), A(g,h,0,0)]) |
| DESC-TEST-1, DESC-SEAL-1 | (0; [A(g,h,0,1)]) | 0 / 0 | Frozen | 1 | (0; [A(g,h,0,0)]) |

## Decisions

- [Ordinary descriptor transition boundary](../decisions/object-descriptors-interface.md) specifies the Rust
  transition interface and its relation to REALM-LOCKDOWN-1, REALM-HARDEN-1, and HEAP-RECORDS-1.

## Open questions

None.
