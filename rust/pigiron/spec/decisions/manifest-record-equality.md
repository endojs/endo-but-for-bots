---
id: manifest-record-equality
kind: decision
status: decided
affects: [INTRINSIC-OBJENUM-EQUALITY-1]
---

# Equality of intrinsic metadata in Rust

## Decision

The owner requires every field to match when callers compare two manifest records.
Compare enum variants and their payloads and compare slices element by element in order.
Rust callers can use equality to detect a change in a descriptor flag even when its
property value is unchanged.

## Alternatives

A comparison defined only on selected fields would require callers to inspect the
remaining fields separately to establish that two records agree.
