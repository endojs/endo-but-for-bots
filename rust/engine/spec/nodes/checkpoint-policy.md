---
id: checkpoint-policy
kind: behaviour
target: rust
prefix: IH-POLICY
depends: []
---

# Decide when the worker writes its heap

## Contract

The Rust library `ironhorse_checkpoint_policy` exposes exactly these public items.
All three enums derive Clone, Copy, Debug, PartialEq and Eq.

```rust
pub enum Mode { Standalone, Create, Resume }
pub enum Event<'a> {
    Boot,
    Close,
    Disconnect,
    Checkpoint { close: Option<bool>, token: Option<&'a str> },
}
pub enum Action {
    Continue, Stop, Commit, CommitAndStop, InvalidClose, InvalidToken,
}
pub fn decide(mode: Mode, event: Event<'_>, reserved: &str) -> Action
```

The caller supplies the current reservation, a nonzero 32-character lowercase hex token.
It maps missing or wrongly typed wire fields to None.
The decision is pure and performs no I/O.
The caller owns reservation rotation, SQLite commits, error replies and termination.
Only Commit and CommitAndStop authorize a write.
On a failed commit the caller must abandon the worker.
A failed guest execution never reaches a checkpoint request.

## Requirements

- **IH-POLICY-BOOT-1** — For Boot return Commit in Standalone and Continue in Create
  and Resume.
  Boot denotes the boundary after startup, including any bootstrap scripts.
  A supervised bootstrap remains recoverable from its sources until explicit publication.
- **IH-POLICY-STOP-1** — For Close return CommitAndStop in Standalone and Stop otherwise.
  For Disconnect return Stop in every mode, even after a previous successful request.
- **IH-POLICY-REQUEST-1** — In every mode a Checkpoint with no boolean close returns
  InvalidClose before considering the token.
  Otherwise a missing token or any difference from the reservation returns InvalidToken.
  Compare the complete string exactly, including case, length and whitespace.
  On equality return CommitAndStop for true and Commit for false.
  Rejection leaves the same request with corrected fields admissible.

## Vectors

Use reservation `0123456789abcdef0123456789abcdef` throughout.
An asterisk means every mode.

| Mode | Event | Result |
| --- | --- | --- |
| Standalone | Boot | Commit |
| Create | Boot | Continue |
| Resume | Boot | Continue |
| Standalone | Close | CommitAndStop |
| Create | Close | Stop |
| Resume | Close | Stop |
| * | Disconnect | Stop |
| * | Checkpoint with both fields missing | InvalidClose |
| * | Checkpoint with false and no token | InvalidToken |
| * | Checkpoint with true and a different last digit | InvalidToken |
| * | Checkpoint with true and the reservation | CommitAndStop |
| * | Checkpoint with false and the reservation | Commit |

## Decisions

The caller retains the [publication contract](worker-checkpoint-recovery.md).

## Open questions

None.
