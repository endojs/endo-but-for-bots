---
id: output-retention
kind: decision
status: decided
affects: [TURN-DELIVERY-1, TURN-EFFECT-1, HEAP-ROOTS-1, STORE-COMMIT-1, STORE-FAILURE-1]
---

# Durable outbound batches and retention

## Decision

The published checkpoint exposes an ordered batch of explicit syscall records to the trusted
consumer. Each record has a stable ID and payload that recover identically after publication,
including when publication acknowledgement was lost.
IDs are unique among published records in the vat lineage.
Order records by delivery order and by syscall execution order within each delivery.
The logical batch is published once. Recovery and external dispatch can read or retry it
repeatedly using those same IDs and payloads.

The consumer owns dispatch, retention, deduplication, and any acknowledgment policy.
The published records remain recoverable until the consumer durably records a disposition or
durably transfers responsibility to another consumer-owned record.
The consumer may retain obligations from older checkpoints while publishing newer ones.
Reclaiming an older batch preserves the committed input frontier and output ID uniqueness.
The first syscall primitive publishes a fixed operation tag and copied payload bytes.
It creates no heap root. The consumer uses an explicit authorized pin when it needs a guest
identity to remain available after restart.

Only the trusted consumer receives the durable records. Knowledge of a batch ID or raw heap identity grants no authority. PigIron provides the
local ordered batch and the checkpoint boundary.
The consumer is responsible for network delivery and coordination across vats.

## Alternatives

Store each outbound record in the checkpoint transaction, or publish an immutable reference to
already-durable content. The latter requires a validation and recovery rule for locating the
payload and proving its reachability before publication.
