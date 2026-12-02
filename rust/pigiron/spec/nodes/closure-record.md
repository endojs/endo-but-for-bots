---
id: closure-record
kind: behaviour
target: rust
world: closed
prefix: CLOSURE-RECORD
depends: []
---

# Retained Script closure record

## Contract

Encode the value of an Execution-space `script-closure/` point as defined by
the [persistent Script registry](../registries/script-execution.md).
This codec covers the inherited closure-record schema used by profile 26.
The VM owns validation of the referenced artifact, function kind, realm, and
capture graph. The codec does not resolve references.

```rust
use core::num::{NonZeroU32, NonZeroU64};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClosureRecord {
    pub code: [u8; 32],
    pub function: NonZeroU32,
    pub compartment: u64,
    pub global: NonZeroU64,
    pub scopes: Vec<NonZeroU64>,
}

pub const MAX_CAPTURE_SCOPES: usize = 256;
pub const MAX_RECORD_BYTES: usize = 2100;

pub fn encode(record: &ClosureRecord) -> Option<Vec<u8>>;
pub fn decode(bytes: &[u8]) -> Option<ClosureRecord>;
```

The first 52 bytes contain the raw 32-byte artifact content address, four-byte function
index, eight-byte home compartment ID and eight-byte home global object ID.
The remaining bytes are zero or more eight-byte captured scope IDs from outermost
to innermost. All integers in the record are unsigned and big-endian.
There is no length word, record version byte, terminator or padding.
The enclosing profile tuple determines the schema.
An imported artifact is validated separately.

## Requirements

- **CLOSURE-RECORD-HEADER-1** Preserve the full code address and each integer field.
  Every code address byte pattern and compartment ID is representable.
  Reject function index zero, which denotes the Script entry, and a zero global
  object ID.
- **CLOSURE-RECORD-SCOPES-1** Preserve each nonzero capture ID and its position.
  Accept an empty list and up to 256 scopes.
  Reject a zero ID and any partial eight-byte scope record.
  Duplicate ID checking and scope kind checking belong to VM validation before invocation.
- **CLOSURE-RECORD-BOUNDS-1** Reject lengths below 52, lengths above 2100 and misaligned
  lengths before inspecting any fields or allocating.
  Reject encoding requests larger than 256 scopes before allocating.
  Use bounded allocation and only the supplied record or bytes.

## Vectors

- **CLOSURE-RECORD-HEADER-1** Decode and encode the following 68 bytes.
  The code contains bytes 00 through 1f, the function index is 0x01020304,
  and the compartment is zero. The home global is 0x1122334455667788.
  Require separate rejection of a zero function index and a zero global ID.
  Round trip the maximum function, compartment and global IDs.

  ```text
  000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f
  01020304 0000000000000000 1122334455667788
  0102030405060708 f0e0d0c0b0a09080
  ```

- **CLOSURE-RECORD-SCOPES-1** The two suffix words in the vector remain in that order.
  Swapping them swaps the decoded order. Keeping the header alone yields no captures.
  Replace either word with zero for separate rejections.
  Repeat the same nonzero word twice to show the codec retains both occurrences for
  subsequent VM validation.
- **CLOSURE-RECORD-BOUNDS-1** Check lengths 0, 51, 52, 53, 59, 60, 2099, 2100, 2101
  and 2108, with otherwise valid fields.
  At 2100 bytes the decoded record has exactly 256 scopes.
  Encoding 257 scopes fails even if every ID is nonzero.

## Integration boundary

The [closure checkpoint vectors](../registries/closure-checkpoint-vectors.md) check
the surrounding artifact, scope cells and delivery boundary using the native VM and
SQLite. Scope identities, capture graph validation and replay do not belong to this codec.

## Decisions

The [record format decision](../decisions/closure-record-format.md) defines the stable
wire boundary and separates byte validity from execution authority.

## Open questions

None for this record schema.
