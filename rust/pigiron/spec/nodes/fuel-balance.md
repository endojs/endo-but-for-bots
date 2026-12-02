---
id: fuel-balance
kind: behaviour
target: rust
prefix: BALANCE
depends: []
---

# Debit a deterministic fuel balance

## Contract

```rust
pub fn debit(remaining: &mut u64, charge: u64) -> bool;
```

A caller holds exclusive access to the current delivery's remaining credits.
A successful debit permits the next scheduled work.
A failed debit leaves the caller at the same instruction or native phase.

## Requirements

- **BALANCE-DEBIT-1** — When the charge is at most the remaining balance, subtract it
  exactly and return true. Include zero, equality, and all representable unsigned 64-bit
  balances and charges.
- **BALANCE-REFUSE-1** — When the requested charge exceeds the remaining balance, return
  false with that balance unchanged. Further calls see the same balance.

## Vectors

- **BALANCE-DEBIT-1** — Begin with 12, debit 5, then 7, then 0.
  Observe true and successive balances 7, 0, 0.
  Begin with the largest u64 and debit that exact value. Observe true and zero.
- **BALANCE-REFUSE-1** — Begin with 3, request 4 and then the largest u64.
  Observe false twice and a remaining balance of 3 after each call.
  Then debit 3 successfully. Request 1 from the resulting zero and observe false and zero.

## Decisions

- [Fuel and separate logical resources](../decisions/fuel-model.md)

## Open questions

None.
