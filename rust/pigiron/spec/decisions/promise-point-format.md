---
id: promise-point-format
kind: decision
status: convention
affects: [PROMISE-CODEC-KEY-1, PROMISE-CODEC-STATE-1, PROMISE-CODEC-REACTION-1, PROMISE-CODEC-JOB-1, PROMISE-CODEC-QUEUE-1, PROMISE-CODEC-DECODE-1, PROMISE-CODEC-WORK-1]
---

# Promise execution point format

## Decision

The initial release has no previously shipped Promise point records.
An earlier checkpoint with none of these records has an empty queue and remains readable.
A missing record named by a durable object is corruption. An incompatible future format
requires a version gate or an explicit migration before decoding.
Reserve the `promise/` prefix in the Execution space for Promise scheduling records.
One selector byte identifies promise state, resolver gate, retained reaction, queue element
or queue metadata. Append the applicable stable identity or index, using both promise identity
and reaction index for a retained reaction. Each isolate has one queue metadata key.
Use unsigned big-endian u64 fields, in line with the point heap's fixed-width identity
encoding. Store the full u64 bit pattern for the typed scheduling identities and counters.
Types and reference validity are checked in their VM context.

Use the record layouts and per-position one-byte tags from the
[Promise codec contract](../nodes/promise-codec.md). Options have payloads only when present,
so they preserve the distinction between an absent reference and every identity bit pattern.
Key space and selector determine the decoder. Checkpoint compatibility metadata selects the
format, so records need no per-value version field.
A compatibility change to the key or value format requires the VM to gate the old format
before interpreting its Promise records.

The key layout makes the records individually addressable with fixed-size keys and values.
The delivery overlay can update one gate or queue position without reconstructing surrounding
state. Publication carries durable cursor metadata and pending reactions at quiescence.
Runnable job records serve the private delivery overlay. Async continuation frames and
Promise capabilities have separate VM record formats referenced by typed identities.

## Alternatives

Little-endian words would match the script wire format but diverge from the durable
heap identity convention and lose numeric ordering within a fixed key prefix.
A single encoded list for each promise or for the queue would make point operations
proportional to list length. Fixed-size padded variants would make record lengths uniform
within each family, at the cost of reserving bytes whose canonical contents also need
validation. A per-record version would support mixed layouts within one checkpoint, adding
a discriminator check to each read and requiring rules for mixtures.
