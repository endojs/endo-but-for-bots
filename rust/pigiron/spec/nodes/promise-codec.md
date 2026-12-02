---
id: promise-codec
kind: behaviour
target: rust
world: closed
prefix: PROMISE-CODEC
depends: [promise-jobs]
---

# Promise point-record codec

## Contract

This unit supplies keys and canonical byte encodings for the VM's Promise scheduling records.
The trusted VM selects a typed decoder from the requested key, supplies bytes from its delivery
overlay or committed snapshot, and resolves referenced identities in that same view.
A successful decode checks the record's syntax. Reference kind, existence, lineage, reachability,
and scheduling consistency are VM checks. A `Resume` action carries the identity of a separately
stored async continuation. The VM stores the continuation frame and any associated input binding,
Promise capability and resolver function records separately.

The declarations use semicolons for function bodies that this unit supplies.

```rust
use pigiron_promise_jobs::{Job, JobQueue, PromiseId, PromiseState, Reaction, ResolverGate};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResolverGateId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    Truncated,
    InvalidTag,
    TrailingBytes,
}

pub struct RecordBytes { /* private */ }
impl RecordBytes {
    pub fn as_slice(&self) -> &[u8];
}

pub fn promise_state_key(promise: PromiseId) -> [u8; 17];
pub fn resolver_gate_key(gate: ResolverGateId) -> [u8; 17];
pub fn reaction_key(promise: PromiseId, index: u64) -> [u8; 25];
pub fn job_key(index: u64) -> [u8; 17];
pub fn job_queue_key() -> [u8; 9];

pub fn encode_promise_state(state: PromiseState) -> RecordBytes;
pub fn decode_promise_state(bytes: &[u8]) -> Result<PromiseState, DecodeError>;
pub fn encode_resolver_gate(gate: ResolverGate) -> RecordBytes;
pub fn decode_resolver_gate(bytes: &[u8]) -> Result<ResolverGate, DecodeError>;
pub fn encode_reaction(reaction: Reaction) -> RecordBytes;
pub fn decode_reaction(bytes: &[u8]) -> Result<Reaction, DecodeError>;
pub fn encode_job(job: Job) -> RecordBytes;
pub fn decode_job(bytes: &[u8]) -> Result<Job, DecodeError>;
pub fn encode_job_queue(queue: JobQueue) -> RecordBytes;
pub fn decode_job_queue(bytes: &[u8]) -> Result<JobQueue, DecodeError>;
```

The VM combines each key with the store's Execution space. The encoded value is the exact
slice returned by `RecordBytes::as_slice`. Checkpoint compatibility metadata selects the
record format. Each key names one record within the isolate's checkpoint lineage.
The VM's identity allocation rules define the valid identities for references. The codec
preserves the entire u64 domain, including zero and MAX, for all identity fields and for
counts, indices and cursors.

The VM installs queue metadata `{ head: 0, count: 0 }` when initializing a fresh isolate
with this format. A resolver pair's aliases share its gate identity. A pending promise's
count determines which reaction indices can be loaded, in registration order.
Queue mutations use the point index returned by the scheduling contract, including
after wraparound. The VM stages each cursor or state update together with the associated
records in its private overlay. The VM publishes quiescent checkpoints with queue count
zero, keeping the cursor as written by the last pop. Active fanout cursors are transient
within a delivery. Reopening loads selected records by key and retains continuations and
other execution references through the VM's heap reachability rules.

## Requirements

- **PROMISE-CODEC-KEY-1** — Every key starts with ASCII `promise/` followed by the one-byte
  selector and the fields shown below, with no separator, terminator or padding.
  Encode all multibyte fields in keys and values as eight-byte unsigned big-endian words.

  | Function | Selector (hex) | Fields in order |
  | --- | --- | --- |
  | `promise_state_key` | `01` | Promise identity |
  | `resolver_gate_key` | `02` | Gate identity |
  | `reaction_key` | `03` | Promise identity, reaction index |
  | `job_key` | `04` | Queue index |
  | `job_queue_key` | `05` | Empty |

- **PROMISE-CODEC-STATE-1** — Encode `Pending` as byte `00` then count. Encode
  `Settled(Fulfill(value))` as `01` then value identity and `Settled(Reject(value))`
  as `02` then value identity. Encode gates `Open` and `Used` as one byte,
  `00` and `01` respectively. Decode the same tags and fields into the respective types.
- **PROMISE-CODEC-REACTION-1** — Encode the fulfilled branch followed by the rejected branch.
  Each branch is its compartment identity followed by its action. Encode `Then` as `00`,
  its optional callable identity, and its result capability identity. Encode `Resume`
  as `01` then its continuation identity. An optional identity is `00` with no further
  bytes for `None`, or `01` followed by its identity for `Some`. Decode the same tags
  and fields. The option encoding also applies to the active script in a job.
- **PROMISE-CODEC-JOB-1** — Encode the job kind tag, compartment identity, optional
  active script identity, then the selected kind payload. For tag `00` (`Reaction`),
  the payload is its action, then its completion. A completion is `00` for fulfillment
  or `01` for rejection, then the value identity. For tag `01` (`Thenable`),
  the payload is the promise identity, receiver value identity and method callable
  identity, in that order. Decode the same tags and fields.
- **PROMISE-CODEC-QUEUE-1** — Encode queue metadata as head followed by count, and
  decode both exactly, including a nonzero head at count zero. The metadata encoding
  accepts every pair of u64 fields. Pending counts and all identities likewise retain
  all 64 bits in their respective record formats.
- **PROMISE-CODEC-DECODE-1** — Read the required fields left to right. Return `Truncated`
  on the first required field whose fixed width cannot be read. Return `InvalidTag`
  immediately upon reading a tag outside the set for its position, including an option
  byte other than `00` or `01`. After reading all required fields, return
  `TrailingBytes` if any bytes remain. Apply this ordering even when multiple faults
  are present. Each encoder returns exactly the bytes of its fields. Each typed decoder
  accepts exactly that encoder's image. Decoding and re-encoding an accepted slice
  reproduces the slice byte for byte.
- **PROMISE-CODEC-WORK-1** — Each call works on one key or one record with no heap
  allocation, store access or callbacks. Inspect at most 52 input bytes, plus the slice's
  length, and use a fixed amount of temporary storage. Return at most 25 key bytes
  or 52 value bytes. Work is bounded independently of the number of pending reactions or
  runnable jobs and of the length of any trailing data. Counts and indices are scalar
  fields and do not control traversal.

## Vectors

Space-separated hexadecimal groups concatenate to form one byte string.
`P` is `70726f6d6973652f`. Single letters A through G in byte strings denote respectively
`0102030405060708`, `0000000000000000`, `ffffffffffffffff`, `0000000000000009`,
`000000000000000a`, `000000000000000b`, and `000000000000000c`.
These words also denote their numeric values in the typed input column.
Bare identities in typed values construct the corresponding newtypes.
`Then(handler, result)`, `Resume(continuation)`, `Reaction(fulfilled, rejected)` and
`Job(compartment, script, kind)` use declaration field order.
`ReactionJob(action, completion)` is `JobKind::Reaction`.
`Thenable(promise, receiver, method)` is `JobKind::Thenable`.
`Queue(head, count)` is `JobQueue`.

| Requirement | Key call | Expected bytes |
| --- | --- | --- |
| PROMISE-CODEC-KEY-1 | `promise_state_key(A)` | `P 01 A` |
| PROMISE-CODEC-KEY-1 | `resolver_gate_key(A)` | `P 02 A` |
| PROMISE-CODEC-KEY-1 | `reaction_key(A, B)` | `P 03 A B` |
| PROMISE-CODEC-KEY-1 | `reaction_key(C, A)` | `P 03 C A` |
| PROMISE-CODEC-KEY-1 | `job_key(C)` | `P 04 C` |
| PROMISE-CODEC-KEY-1 | `job_key(B)` | `P 04 B` |
| PROMISE-CODEC-KEY-1 | `job_queue_key()` | `P 05` |

Each value row checks encoding and decoding against the given bytes.
For each row also decode every proper prefix and expect `Truncated`, then append
`00` to the full encoding and expect `TrailingBytes` (PROMISE-CODEC-DECODE-1).

| Requirement | Typed value | Expected bytes |
| --- | --- | --- |
| PROMISE-CODEC-STATE-1, PROMISE-CODEC-QUEUE-1 | `Pending { count: C }` | `00 C` |
| PROMISE-CODEC-STATE-1 | `Settled(Fulfill(A))` | `01 A` |
| PROMISE-CODEC-STATE-1 | `Settled(Reject(B))` | `02 B` |
| PROMISE-CODEC-STATE-1 | `Open` | `00` |
| PROMISE-CODEC-STATE-1 | `Used` | `01` |
| PROMISE-CODEC-REACTION-1, PROMISE-CODEC-WORK-1 | `Reaction((A, Then(Some(B), C)), (D, Then(Some(E), F)))` | `A 00 01 B C D 00 01 E F` (52 bytes) |
| PROMISE-CODEC-REACTION-1 | `Reaction((A, Resume(C)), (D, Then(None, E)))` | `A 01 C D 00 00 E` |
| PROMISE-CODEC-JOB-1 | `Job(A, Some(B), ReactionJob(Then(Some(C), D), Reject(E)))` | `00 A 01 B 00 01 C D 01 E` |
| PROMISE-CODEC-JOB-1 | `Job(D, None, ReactionJob(Resume(F), Fulfill(G)))` | `00 D 00 01 F 00 G` |
| PROMISE-CODEC-JOB-1 | `Job(A, Some(E), Thenable(C, B, D))` | `01 A 01 E C B D` |
| PROMISE-CODEC-JOB-1 | `Job(A, None, Thenable(C, B, D))` | `01 A 00 C B D` |
| PROMISE-CODEC-QUEUE-1 | `Queue(A, B)` | `A B` |
| PROMISE-CODEC-QUEUE-1 | `Queue(C, C)` | `C C` |
| PROMISE-CODEC-QUEUE-1 | `Queue(C, A)` | `C A` |

| Requirement | Decoder | Bytes | Error |
| --- | --- | --- | --- |
| PROMISE-CODEC-DECODE-1 | Promise state | `03` | `InvalidTag` |
| PROMISE-CODEC-DECODE-1 | Resolver gate | `02 00` | `InvalidTag` |
| PROMISE-CODEC-DECODE-1 | Reaction | `A 02` | `InvalidTag` |
| PROMISE-CODEC-DECODE-1 | Reaction | `A 00 ff` | `InvalidTag` |
| PROMISE-CODEC-DECODE-1 | Reaction | `A 01 C D 00 02` | `InvalidTag` |
| PROMISE-CODEC-DECODE-1 | Job | `02` | `InvalidTag` |
| PROMISE-CODEC-DECODE-1 | Job | `01 A 80` | `InvalidTag` |
| PROMISE-CODEC-DECODE-1 | Job | `00 A 00 02` | `InvalidTag` |
| PROMISE-CODEC-DECODE-1 | Job | `00 A 00 01 F 02` | `InvalidTag` |
| PROMISE-CODEC-DECODE-1, PROMISE-CODEC-WORK-1 | Job | `01 A 00 C B D` plus 65,536 zero bytes | `TrailingBytes` |

## Decisions

- [promise-point-format](../decisions/promise-point-format.md) selects the execution key
  family, big-endian words and per-position tags for PROMISE-CODEC-KEY-1,
  PROMISE-CODEC-STATE-1, PROMISE-CODEC-REACTION-1, PROMISE-CODEC-JOB-1,
  PROMISE-CODEC-QUEUE-1, PROMISE-CODEC-DECODE-1 and PROMISE-CODEC-WORK-1.

## Open questions

- Does the owner approve this point key and value format for durable checkpoints?
  The [promise-point-format](../decisions/promise-point-format.md) decision tracks approval
  of the format requirements listed above.
