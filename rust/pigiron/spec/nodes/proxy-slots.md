---
id: proxy-slots
kind: behaviour
target: rust
world: closed
prefix: PROXY-SLOTS
depends: []
---

# Proxy slots

## Contract

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProxyKind { NonCallable, Callable, Constructor }

impl ProxyKind {
    pub fn is_callable(self) -> bool;
    pub fn is_constructible(self) -> bool;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProxyLinks<R> {
    Live { target: R, handler: R },
    Revoked,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProxySlots<R> {
    pub kind: ProxyKind,
    pub links: ProxyLinks<R>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RevokerSlot<I> { Active(I), Inactive }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Revocation<'a, R, I> {
    pub proxy: &'a I,
    pub proxy_slots: ProxySlots<R>,
    pub revoker_slot: RevokerSlot<I>,
}

pub fn revoke<'a, R, I, E>(
    revoker: &'a RevokerSlot<I>,
    read: impl FnOnce(&I) -> Result<ProxySlots<R>, E>,
) -> Result<Option<Revocation<'a, R, I>>, E>;
```

`R` is the caller's full object reference type.
In PigIron this includes heap objects and admitted native references, such as intrinsic
identities represented by their canonical manifest names in durable value records.
`I` is the caller's identity for a stored Proxy object.
The caller validates both live references, derives the kind from the target at creation,
and supplies the validated proxy record for an active revoker in the current transaction.
The caller owns record encoding, error classification, publication, guest call semantics,
and the checks that an active revoker names its own Proxy.
A successful revocation plan specifies two replacements to stage together in that transaction.
An error or `None` yields no replacements.

## Requirements

- **PROXY-SLOTS-LINKS-1** — A live proxy carries its target and handler in that order,
  preserving both reference values, including aliases.
  A revoked proxy carries neither reference.
  An active revoker carries its proxy identity, and an inactive revoker carries none.
- **PROXY-SLOTS-KIND-1** — `NonCallable` denotes neither internal method, `Callable`
  denotes only `[[Call]]`, and `Constructor` denotes both `[[Call]]` and
  `[[Construct]]`.
  The two query methods report the presence of the respective internal methods.
  Revocation retains the exact kind, regardless of which reference values were cleared.
- **PROXY-SLOTS-REVOKE-1** — For an active revoker, call `read` once with its stored
  identity.
  On success, return a plan identifying that same proxy and replacing its links with
  `Revoked` and the revoker slot with `Inactive`.
  Applying both replacements removes all three references from those slots.
  A successful read of already revoked slots produces the same replacements as a live
  read of the same kind.
- **PROXY-SLOTS-INACTIVE-1** — For an inactive revoker, return `Ok(None)` without
  invoking `read`.
  This includes a repeat invocation after publishing the replacements.
- **PROXY-SLOTS-ERROR-1** — If the read fails, return its error unchanged.
  The input revoker slot is borrowed and remains available for retry.

## Vectors

Here `heap:9` and `heap:10` denote distinct heap object references, and `native:Array`,
`native:Array.prototype.map`, and `native:Math` denote distinct canonical intrinsic references.
The fixture can represent both forms with an enum.
Proxy identities `p1` and `p2` are distinct from each other.

| Requirements | Input and action | Expected result |
| --- | --- | --- |
| PROXY-SLOTS-LINKS-1 | Inspect live slots with target `native:Array` and handler `heap:9`. | Live slots expose those references in their original roles. |
| PROXY-SLOTS-LINKS-1 | Inspect live slots with target and handler both `heap:10`. | Both roles carry `heap:10`. |
| PROXY-SLOTS-KIND-1 | Query callable, then constructible, for `NonCallable`, `Callable`, and `Constructor`. | Respectively `(false, false)`, `(true, false)`, and `(true, true)`. |
| PROXY-SLOTS-LINKS-1, PROXY-SLOTS-REVOKE-1, PROXY-SLOTS-KIND-1 | Invoke `Active(p1)` with a successful read of live noncallable slots holding target `heap:9` and handler `native:Math`. | Read `p1` once. Plan `p1`, `NonCallable` with `Revoked` links, `Inactive`. |
| PROXY-SLOTS-KIND-1, PROXY-SLOTS-REVOKE-1 | Invoke `Active(p2)` with a successful read of live callable slots holding target `native:Array.prototype.map` and handler `heap:9`. | Read `p2` once. Plan `p2`, `Callable` with `Revoked` links, `Inactive`. |
| PROXY-SLOTS-KIND-1, PROXY-SLOTS-REVOKE-1 | Invoke `Active(p1)` with a successful read of live constructor slots holding target `native:Array` and handler `heap:10`. | Read `p1` once. Plan `p1`, `Constructor` with `Revoked` links, `Inactive`. |
| PROXY-SLOTS-REVOKE-1 | Invoke `Active(p1)` with a successful read of revoked constructor slots. | Read `p1` once. Plan `p1`, `Constructor` with `Revoked` links, `Inactive`. |
| PROXY-SLOTS-INACTIVE-1 | Invoke `Inactive`, including the slot obtained from any successful plan. | Zero reads and `Ok(None)`. |
| PROXY-SLOTS-ERROR-1, PROXY-SLOTS-REVOKE-1 | Invoke `Active(p2)` with a read that returns the sentinel error 17, then retry with a successful read of live noncallable slots holding target `heap:9` and handler `heap:10`. | Each call reads `p2` once. First return `Err(17)`, then a plan for `p2` with noncallable revoked slots and an inactive revoker. |

## Decisions

The [typed revocation plan](../decisions/proxy-slot-transition.md) defines the Rust
representation and read-error behavior.
The embedding determines the durable key and value layout.

## Open questions

None for the typed transition.
