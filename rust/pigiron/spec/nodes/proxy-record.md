---
id: proxy-record
kind: behaviour
target: rust
world: closed
prefix: PROXY-RECORD
depends: [proxy-slots]
---

# Proxy and revoker point records

## Contract

Encode the complete value of a Heap object header for a Proxy or its revoker.
The containing key is `01` followed by the owner's eight-byte nonzero
big-endian object identity.
Use the actual slot types from [proxy-slots](proxy-slots.md).

```rust
use core::num::NonZeroU64;
use pigiron_proxy_slots::{ProxySlots, RevokerSlot};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ObjectReference<'a> {
    Heap(NonZeroU64),
    Intrinsic(&'a str),
    ByteOut { identity: NonZeroU64, tag: u32 },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ProxyRecord<'a> {
    Proxy(ProxySlots<ObjectReference<'a>>),
    Revoker(RevokerSlot<NonZeroU64>),
}

pub const PROXY_TAG: u8 = 0x23;
pub const REVOKER_TAG: u8 = 0x24;
pub const MAX_INTRINSIC_NAME_BYTES: usize = 128;
pub const MAX_REFERENCE_BYTES: usize = 130;
pub const MAX_RECORD_BYTES: usize = 265;

pub fn encode(record: &ProxyRecord<'_>, out: &mut [u8]) -> Option<usize>;
pub fn decode(bytes: &[u8]) -> Option<ProxyRecord<'_>>;
```

All integers are unsigned and big-endian.
The bytes below are hexadecimal unless describing a length.

| Record | Header | Remainder |
| --- | --- | --- |
| Revoked Proxy | `23 kind 00` | Empty |
| Live Proxy | `23 kind 01` | Target width u8, target bytes, handler width u8, handler bytes |
| Inactive revoker | `24 00` | Empty |
| Active revoker | `24 01` | Nonzero Proxy identity u64 |

The kind bytes `00`, `01`, and `02` respectively represent `NonCallable`,
`Callable`, and `Constructor`.
An embedded reference has one of these forms.

| Reference | Bytes | Width in bytes |
| --- | --- | --- |
| Heap object | `06`, nonzero object identity u64 | 9 |
| Byte-output endowment | `07 08`, nonzero endowment identity u64, output tag u32 | 14 |
| Intrinsic | `07 11`, 1 through 128 bytes of UTF-8 name | 3 through 130 |

## Requirements

- **PROXY-RECORD-HEADER-1** Use the exact header and kind bytes above.
  Preserve the kind in both Proxy states.
  Reject unknown header, kind and state bytes, including a construct-only kind.
  Require zero remainder for revoked Proxy and inactive revoker states.
- **PROXY-RECORD-LIVE-1** Decode a live Proxy only with both length-prefixed references
  present, valid and in target/handler order, consuming the entire record.
  Accept equal references in both roles and preserve both occurrences.
  Require each declared width in 3 through 130, fit each slice inside the
  supplied bytes using checked bounds, and reject surplus bytes.
- **PROXY-RECORD-REFERENCE-1** Require the exact width and nonzero identity for a
  heap or ByteOut reference.
  Preserve all 32 bits of the ByteOut tag, including zero.
  Require valid UTF-8 of the specified byte width for an intrinsic name and
  preserve its exact bytes.
  Reject every other reference tag or selector, including compact intrinsic aliases,
  primitive Values and empty or malformed names.
  Resolving the name against an admitted manifest belongs to the embedding.
- **PROXY-RECORD-REVOKER-1** Decode an active revoker only with exactly eight
  remainder bytes and a nonzero Proxy identity.
  The slot preserves the full identity through encode and decode.
- **PROXY-RECORD-BOUNDS-1** Reject lengths outside 2 through 265 before reading fields.
  Return borrowed names tied to the input on success.
  Decode without allocation, cloning or resolving references.
  On encode, validate both names and compute the exact bounded length, then
  check the destination capacity before writing any bytes.
  Return the written length, leaving the remaining destination bytes untouched.
  On any encode failure, leave the entire destination untouched.
  Every successfully decoded record re-encodes to its original bytes.

## Vectors

- **PROXY-RECORD-HEADER-1** Round trip revoked records `23 00 00`, `23 01 00`
  and `23 02 00`, representing the three respective kinds.
  Reject the same shape with header `22`, kind `03` or state `02`.
  Reject a revoked record with either or both live links appended.
- **PROXY-RECORD-LIVE-1**, **PROXY-RECORD-REFERENCE-1** Round trip a live
  constructor with target intrinsic `Array` and handler heap object 9.

  ```text
  23 02 01 07 07 11 4172726179 09 06 0000000000000009
  ```

  Swap the complete length-prefixed references, and separately repeat the
  heap reference twice, to see that order and aliases survive the codec.
  Replace either length with zero, 2, 131 or 255.
  Truncate before the handler width, truncate successively within each
  reference, and append one extra byte after the handler for separate failures.
- **PROXY-RECORD-REFERENCE-1** Round trip a reference
  `07 08 1122334455667788 aabbccdd` at width 14, then with tag zero.
  Separately reject zero heap or endowment identity, a wrong width on either
  binary form, a primitive, the compact Map reference `07 01`, the compact
  TypeError reference `07 0f 01` at width 3, an empty intrinsic name and a name
  containing byte `ff`.
  A valid UTF-8 name that the embedding will reject can pass local syntax,
  including a name whose byte length differs from its character count.
- **PROXY-RECORD-REVOKER-1** Round trip `24 00` and
  `24 01 fedcba9876543210`.
  Reject active records with absent, zero, partial or extended identities.
  Reject inactive records with trailing bytes, and any unknown revoker state.
- **PROXY-RECORD-BOUNDS-1** Round trip two separate names of 128 ASCII bytes
  in one live record of exactly 265 bytes.
  Check that decoded name slices borrow the corresponding regions of the input.
  Reject the 266-byte extended record and encoding with a 129-byte or empty name.
  Encoding with 264 available bytes fails with the caller's sentinel bytes intact.
  With 266 available bytes, exactly 265 bytes are written and the final sentinel
  is intact.

## Integration boundary

An admitting [profile and heap adapter](../decisions/proxy-record-layout.md)
owns validation of the key and owner, manifest membership and target roles,
authorized ByteOut identity/tag associations, and live record references.
It validates these through bounded raw reads and the checkpoint's exact profile.
It maps malformed or unadmitted data to the applicable storage or transfer error.
The codec takes a single point value and performs no guest operations.

## Decisions

The [layout decision](../decisions/proxy-record-layout.md) registers the header tags,
admission and shared use of the point format.

## Open questions

The release profile that first admits these bytes is assigned with guest dispatch.
