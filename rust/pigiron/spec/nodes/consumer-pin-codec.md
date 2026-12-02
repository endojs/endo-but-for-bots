---
id: consumer-pin-codec
kind: behaviour
target: rust
world: closed
prefix: PIN-CODEC
depends: []
---

# Consumer resolver pin records

## Contract

Encode the fixed-width Root-space keys and values of the [consumer message registry](../registries/consumer-message-delivery.md).
The trusted integration separately owns the 64-byte consumer token and checks its authority.
These functions transform byte strings and typed fields. Authority checks, pin issuance,
storage access, transfer enrollment and validation of referenced heap objects belong to
the caller. The codec performs fixed work using bounded storage and calls no host services.
All integers occupy their specified widths in big-endian order.

```rust
use core::num::{NonZeroU64, NonZeroU128};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ResolverKind { Resolve, Reject }

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PinRecord {
    pub origin: u64,
    pub secret: [u8; 16],
    pub target: NonZeroU64,
    pub home: u64,
    pub kind: ResolverKind,
}

pub const LINEAGE_KEY: &[u8] = b"consumer-invoke-1/lineage";
pub const ISSUED_KEY: &[u8] = b"consumer-invoke-1/issued";

pub fn encode_pin(pin: &PinRecord) -> [u8; 42];
pub fn decode_pin(bytes: &[u8]) -> Option<PinRecord>;
pub fn pin_key(serial: NonZeroU128) -> [u8; 38];
pub fn decode_pin_key(bytes: &[u8]) -> Option<NonZeroU128>;
pub fn encode_lineage(lineage: &[u8; 32]) -> [u8; 33];
pub fn decode_lineage(bytes: &[u8]) -> Option<[u8; 32]>;
pub fn encode_issued(high_water: u128) -> [u8; 17];
pub fn decode_issued(bytes: &[u8]) -> Option<u128>;
```

## Requirements

- **PIN-CODEC-RECORD-1** — Encode the bytes of a pin consecutively: version 1,
  origin (8 bytes), secret (16), target (8), home (8), kind (one byte, 0 for Resolve and 1 for Reject).
  Decode exactly that layout and preserve every field. Return None for any other length,
  version or kind and for zero target. All origin, home and secret bit patterns are valid.
- **PIN-CODEC-KEY-1** — Encode the 22 literal ASCII bytes `consumer-invoke-1/pin/`
  followed by the 16 bytes of the nonzero serial. Decode only a full exact prefix
  and a nonzero serial at that exact length.
- **PIN-CODEC-META-1** — Expose the exact ASCII key constants in the contract.
  The lineage value is version byte 1 followed by the
  unmodified 32-byte lineage identifier. The issuance value is version byte 1
  followed by its 16-byte unsigned high-water mark, including zero and the maximum.
  Each decoder accepts exactly its own byte length and version.
- **PIN-CODEC-BOUNDS-1** — Reject wrong-sized slices without traversing or copying their
  content. Use constant-sized output, no heap allocation, recursion or host state, and
  return the same results after any earlier sequence of calls.

## Vectors

- **PIN-CODEC-RECORD-1** — The 42 bytes `01 0102030405060708
  101112131415161718191a1b1c1d1e1f 2122232425262728 f0e0d0c0b0a09080 01`
  (space-separated hexadecimal fields) describe a Reject resolver. Change the last byte to
  zero for Resolve and to two for an invalid record. Leave all other fields intact while
  replacing the target with eight zero bytes and require rejection. Round trip zero origin
  and home, the maximum target, and secrets containing zero and 255.
- **PIN-CODEC-KEY-1** — The key for serial one ends in fifteen zero bytes followed by
  01. For serial `0102030405060708090a0b0c0d0e0f10`, its suffix is those bytes in
  order. Reject the all-zero suffix, any changed prefix byte, extra bytes and truncation.
- **PIN-CODEC-META-1** — Encode the lineage bytes 00 through 1f, inclusive, after 01.
  Encode high-water zero as 01 followed by sixteen 00 bytes and the maximum as 01 followed
  by sixteen ff bytes. Round trip a high-water with different high and low words.
- **PIN-CODEC-BOUNDS-1** — Exercise each decoder with empty, short, exact, overlong and
  large inputs; compare a repeated valid decode before and after each rejected case.

## Decisions

The [pin format decision](../decisions/consumer-pin-format.md) records the key, metadata,
record and bounded-work conventions. The [consumer message registry](../registries/consumer-message-delivery.md)
defines how the embedding uses each field.

## Open questions

None for this record format.
