---
id: promise-jobs
kind: behaviour
target: rust
world: closed
prefix: PROMISE
depends: []
---

# Promise settlement and job scheduling records

## Contract

The unit supplies point-record transitions for a trusted VM.
The VM supplies stable identities, owns the transaction and record encoding, and implements
JavaScript execution, thenable inspection, resolver calls, callback completion, and async resume.
The declarations use semicolons for function bodies that this unit supplies.

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PromiseId(pub u64);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ValueId(pub u64);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallableId(pub u64);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CapabilityId(pub u64);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContinuationId(pub u64);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CompartmentId(pub u64);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScriptId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResolverGate { Open, Used }
impl ResolverGate {
    pub fn claim(&mut self) -> bool;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Completion { Fulfill(ValueId), Reject(ValueId) }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReactionAction {
    Then { handler: Option<CallableId>, result: CapabilityId },
    Resume(ContinuationId),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReactionBranch {
    pub compartment: CompartmentId,
    pub action: ReactionAction,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reaction {
    pub on_fulfilled: ReactionBranch,
    pub on_rejected: ReactionBranch,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobKind {
    Reaction { action: ReactionAction, completion: Completion },
    Thenable { promise: PromiseId, receiver: ValueId, method: CallableId },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Job {
    pub compartment: CompartmentId,
    pub active_script: Option<ScriptId>,
    pub kind: JobKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordLimit { Reactions, Jobs }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Registration { Retain { index: u64, reaction: Reaction }, Enqueue(Job) }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromiseState { Pending { count: u64 }, Settled(Completion) }
impl PromiseState {
    pub fn register(
        &mut self, reaction: Reaction, active_script: Option<ScriptId>,
    ) -> Result<Registration, RecordLimit>;
    pub fn settle(
        &mut self, completion: Completion, active_script: Option<ScriptId>,
    ) -> Option<Fanout>;
}

pub struct Fanout { /* private */ }
impl Fanout {
    pub fn next_index(&self) -> Option<u64>;
    pub fn schedule_next(&mut self, reaction: Reaction) -> Option<Job>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JobWrite {
    pub index: u64,
    pub job: Job,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JobQueue {
    pub head: u64,
    pub count: u64,
}
impl JobQueue {
    pub fn enqueue(&mut self, job: Job) -> Result<JobWrite, RecordLimit>;
    pub fn pop_index(&mut self) -> Option<u64>;
}
```

A fresh promise uses `Pending { count: 0 }`.
One heap resolver-gate record is shared by both functions of a resolving pair, including aliases.
A gate claim precedes guest-visible work, including a thenable getter.
A successful claim can leave the promise pending.
For a callable thenable method, the VM enqueues a `Thenable` job with the captured receiver and
method, the target promise, the method's compartment, and the enqueue-time active script.
The VM uses a fresh shared gate when creating that job's resolving pair.
When the call throws, it uses that pair's reject path, which claims the same gate.
The VM handles self-resolution and getter exceptions before scheduling and calls `settle` at
the final fulfillment or rejection.

A pending reaction record is keyed by its owning promise and the returned index.
A reaction branch carries the compartment and the registered handler or continuation authority.
An absent handler requests ordinary propagation through the VM capability identified by
`result`, which refers to a Promise capability record.
`active_script` on a reaction job comes from the operation that makes it runnable.
The caller supplies the enclosing operation's script, including `None` where absent.

The caller applies each returned write plan and its cursor or state update in the same private
delivery overlay.
For the first settlement, the caller drains the returned `Fanout` before guest reentry or
another enqueue, even if the transition is metered over multiple native steps.
For each index it supplies the retained reaction at that index for this promise, appends the
emitted job to the isolate queue, and removes the retained reaction record.
For a queue pop it loads and removes the job record at the returned index.
The caller discards the active delivery overlay on execution failure requiring rollback.
Fuel prices, storage errors, identity validation, and recovery from inconsistent or untrusted
records belong to callers.
The portable checkpoint boundary has an empty runnable queue and zero active fanouts.
A pending promise retains its count, indexed reactions and associated resolver gates across
this boundary, together with the VM records referenced by them.

## Requirements

- **PROMISE-CLAIM-1** — On `Open` return true and replace it with `Used`.
  On `Used` return false and leave it `Used`.
- **PROMISE-REGISTER-1** — On `Pending { count }` below `u64::MAX`, return
  `Ok(Retain { index: count, reaction })` with the input reaction unchanged, and increment
  the count by one. At `u64::MAX`, return `Err(Reactions)` with the state unchanged.
- **PROMISE-REGISTER-2** — On `Settled(completion)`, return `Ok(Enqueue(job))` with
  the same job that scheduling the input reaction with that completion and the supplied
  active script would produce. Leave the state unchanged.
- **PROMISE-SETTLE-1** — On `Pending { count }`, replace the state with
  `Settled(completion)` and return `Some(fanout)` over exactly indices zero through
  `count - 1` in increasing order, with an empty range for zero.
  On `Settled`, return `None` and preserve the old completion.
- **PROMISE-FANOUT-1** — `next_index` returns the next index without advancing.
  `schedule_next` advances by one index and returns the job for the supplied reaction,
  the completion and active script captured at settlement. At the end of the range
  both methods return `None`, and further calls remain at the end.
- **PROMISE-JOB-1** — For `Fulfill`, choose the reaction's `on_fulfilled` branch.
  For `Reject`, choose its `on_rejected` branch.
  A resulting job has that branch's compartment and exact action, the supplied
  active script, and `JobKind::Reaction` with the unchanged completion.
- **PROMISE-ENQUEUE-1** — Treat `head` as the oldest occupied index when `count` is
  positive. Append at `head.wrapping_add(count)`, return that index and the unchanged
  job in `Ok(JobWrite)`, and increment `count` by one without changing `head`.
  When `count == u64::MAX`, return `Err(Jobs)` and leave both fields unchanged.
- **PROMISE-POP-1** — If the queue is empty, return `None` with both fields unchanged.
  Otherwise return the old `head`, advance `head` by one modulo 2⁶⁴, and decrement
  `count` by one.
- **PROMISE-WORK-1** — Each method performs bounded work over a fixed number of
  fixed-width fields. It performs no dynamic allocation, external record access, or traversal
  of pending reactions or queued jobs. The caller can price each settlement fanout step
  independently of the other steps.

## Vectors

Numbers in identity positions construct the corresponding newtype.
`F(x)` and `R(x)` are `Fulfill(ValueId(x))` and `Reject(ValueId(x))`.
Let `A` have fulfilled branch `(CompartmentId(1), Then { handler: Some(CallableId(11)),
result: CapabilityId(12) })` and rejected branch `(CompartmentId(2), Resume(ContinuationId(21)))`.
Let `B` have fulfilled branch `(CompartmentId(3), Resume(ContinuationId(31)))` and
rejected branch `(CompartmentId(4), Then { handler: None, result: CapabilityId(42) })`.
`J(A,F(7),9)` means a `Reaction` job with compartment 1, the fulfilled action from A,
completion `F(7)` and `active_script = Some(ScriptId(9))`.
Apply the same notation to B, rejection and an absent script (`None`).
`T` is a job with compartment 5, script 6, and
`Thenable { promise: PromiseId(50), receiver: ValueId(51), method: CallableId(52) }`.
`MAX` means `u64::MAX`.

| Requirement | Setup and calls | Observable result |
| --- | --- | --- |
| PROMISE-CLAIM-1 | Claim one `Open` gate twice. Separately claim a freshly opened gate. | The calls on the first gate return true and false, and the fresh gate returns true. Both gates are `Used`. |
| PROMISE-REGISTER-1 | Register A then B on a fresh promise, with script 6 on each call. Separately start at pending count `MAX - 1` and register A then B. | The fresh sequence retains A at 0 and B at 1, leaving count 2. The second sequence retains A at `MAX - 1`, then reports `Err(Reactions)` with count `MAX`. |
| PROMISE-REGISTER-2, PROMISE-JOB-1 | Register A on `Settled(F(7))` with script 9 and B on `Settled(R(8))` with no script. | Return `Ok(Enqueue(J(A,F(7),9)))` and `Ok(Enqueue(J(B,R(8),None)))`. Both settlements are unchanged. |
| PROMISE-SETTLE-1, PROMISE-FANOUT-1 | On a fresh promise settle with `R(8)` and no script, then with `F(7)` and script 9. Inspect the first fanout and call `schedule_next(A)`. | Keep `Settled(R(8))`. The first settle returns an empty fanout, both fanout methods return `None`, and the second settle returns `None`. |
| PROMISE-FANOUT-1, PROMISE-JOB-1 | Register A then B with script 6. Settle with `R(8)` and script 9. Inspect the index twice before supplying A, then inspect and supply B. Inspect and call `schedule_next(B)` again. | Indices are 0, 0, 1, then `None`. Scheduling returns `J(A,R(8),9)`, `J(B,R(8),9)`, then `None`. |
| PROMISE-ENQUEUE-1, PROMISE-POP-1 | Start at `head = MAX, count = 0`. Pop, enqueue T, enqueue `J(A,F(7),9)`, pop three times. Separately enqueue T at `head = 7, count = MAX`. | The first pop returns `None` at the original cursor. Writes are T at `MAX` and the reaction job at 0. Pops return `MAX`, 0, then `None`, leaving head 1 and count 0. The enqueue on the full queue returns `Err(Jobs)` with both fields unchanged. |
| PROMISE-CLAIM-1, PROMISE-SETTLE-1, PROMISE-FANOUT-1, PROMISE-ENQUEUE-1, PROMISE-POP-1 | Register A then B on promise 50, with script 6. Copy the pending state, retained reactions, shared `Open` gate and queue cursor `(0,0)` into a new instance of the record holder at quiescence. In each instance claim the gate twice, enqueue and pop T, then use a fresh gate to claim, settle `F(7)` with script 9, and claim again as for a subsequent throw. Append the fanout jobs, then append the result of registering A again with no script and drain the queue. | Each instance accepts the first claim of each gate only. The first claim and T enqueue leave the promise pending and emit no reaction jobs. After T is popped at 0, the final drain yields `J(A,F(7),9)`, `J(B,F(7),9)`, `J(A,F(7),None)` from indices 1, 2, 3. The settlement remains `F(7)` and the queue ends at `(4,0)`. |
| PROMISE-CLAIM-1, PROMISE-FANOUT-1, PROMISE-POP-1 | Register B on promise 50 with no script, claim its first gate, and enqueue T from a queue at `(0,0)`. Pop T and create the fresh gate for its pair. The method retains this new pair and returns without claiming it. Restore copies of the pending promise, B, the two gates, and the queue at quiescence. Claim the original gate, then claim the new gate and use it to settle `R(8)` with no script. Schedule B, enqueue the job and pop it. | The original gate returns false and the new gate returns true. The restored queue starts empty at `(1,0)`. B schedules `J(B,R(8),None)`, and the pop returns its index 1, leaving `(2,0)`. |
| PROMISE-WORK-1 | Settle pending counts 1 and `MAX`, inspect the first index of each and schedule only A with the same completion and script. | Both return index 0 and the same first job. The remaining cursors report `None` and index 1 respectively. Neither call needs any other reaction record. |

## Decisions

- [promise-record-transitions](../decisions/promise-record-transitions.md) places indexed
  scheduling transitions and their record ownership at the VM boundary for
  PROMISE-REGISTER-1, PROMISE-SETTLE-1, PROMISE-FANOUT-1, PROMISE-ENQUEUE-1,
  PROMISE-POP-1, and PROMISE-WORK-1.

## Open questions

None.
