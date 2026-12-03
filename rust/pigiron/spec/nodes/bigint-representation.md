---
id: bigint-representation
kind: behaviour
target: rust
world: closed
prefix: BIGINT-REPR
depends: [bigint-arithmetic]
upstream: [ecmascript:spec.html]
sources: [upstream:ecma262-bigint-arithmetic]
---

# Canonical BigInt primitive payload

## Contract

The pinned [BigInt type][type] supplies the mathematical domain.
The [arithmetic leaf](bigint-arithmetic.md) supplies the canonical limb representation.
The payload encoding and window interface are PigIron conventions.
This native contract defines the byte payload for one already-coerced integer.
It leaves record framing and type tags to the containing format.
It assigns no Script profile, Code constant tag, heap Value tag, heap schema,
intrinsic manifest, transfer tuple or guest fuel schedule.

The payload is one sign octet followed by the shortest unsigned big-endian magnitude.
Sign `00` denotes nonnegative and `01` denotes negative.
Zero is exactly `00`. Any other sign, empty input, negative zero, or nonempty
magnitude beginning with `00` is malformed.
All bits in a nonzero magnitude are significant and a leading high bit has no
sign meaning. The last byte may be zero. A containing region supplies the exact
byte length, so each complete region describes one value. Appending a byte to
a nonzero magnitude can describe a different integer. The enclosing format must
verify its own exact framing.

Use safe Rust with borrowed input and caller-owned output.
The standalone Cargo package and library are named `pigiron-bigint-representation`
and `pigiron_bigint_representation`, respectively.
The library uses `#![no_std]` with the declared, featureless arithmetic crate.
The Rust target includes that reviewed predecessor as a Cargo path dependency.
Its canonical limb view supplies the sign and word representation for the codec.
The codec performs no allocation and makes no store or VM calls.

```rust
pub struct Payload<'a> { /* private */ }
pub struct Limbs<'a> { /* private */ }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodecError { Malformed, SizeOverflow, InvalidRange }

pub fn view_payload(bytes: &[u8]) -> Result<Payload<'_>, CodecError>;
pub fn view_limbs(negative: bool, words: &[u32]) -> Result<Limbs<'_>, CodecError>;
pub fn export_width(word_count: u64, top_word: u32) -> Result<u64, CodecError>;

impl<'a> Payload<'a> {
    pub fn as_bytes(&self) -> &'a [u8];
    pub fn is_negative(&self) -> bool;
    pub fn limb_count(&self) -> u64;
    pub fn import_window(&self, start: u64, out: &mut [u32]) -> Result<(), CodecError>;
}

impl<'a> Limbs<'a> {
    pub fn as_limbs(&self) -> &'a [u32];
    pub fn is_negative(&self) -> bool;
    pub fn payload_len(&self) -> u64;
    pub fn export_window(&self, start: u64, out: &mut [u8]) -> Result<(), CodecError>;
}
```

Both accessors return the original borrowed slice without copying, including the
sign byte for a payload and the original empty slice for zero limbs.
A byte view is checked once, using the exact slice length, sign byte and first
magnitude byte. A limb view is checked once, using limb count, sign and the
highest limb. Zero has a nonnegative sign and no limbs. With a nonempty limb
slice the highest limb must be nonzero.

For a magnitude of `B` bytes, import width is `B / 4`, rounded up if there is a
remainder. For `N > 0` limbs, export width is
`1 + 4 * (N - 1) + T`, where `T` is the number of significant bytes of the
highest limb. Export width for zero is one. Widths, offsets, and endpoints are
checked `u64` quantities. Use machine indices only for positions bounded by the
corresponding actual slice. Neither width has a fixed format or guest quota cap.

Check canonical shape before calculating the view's output width, returning
`Malformed` for an invalid shape and `SizeOverflow` for an unrepresentable
logical length or width. The scalar `export_width` is the same width
calculation used by `view_limbs`. Its top word must be zero when the word
count is zero and nonzero otherwise. It returns `Malformed` for inconsistent
metadata and accepts synthetic counts independently of native address width.
The output slice length is the requested window length.
For either conversion, first compute `end = start + out.len()` with checked
logical arithmetic. A length conversion or sum overflow is `SizeOverflow`.
Otherwise `end > width` is `InvalidRange`. An empty output slice is valid at
any offset through the endpoint. The width remains logical even if it would
exceed the host's maximum single output slice.

For export offset zero, emit the sign. For export offset `i > 0`, the source
byte has magnitude significance `payload_len - 1 - i` counting from the least
significant byte at zero. Take the byte from the limb at that significance
divided by four, shifting by eight times the remainder. For import limb offset
`j`, read at most the four magnitude bytes with significances `4*j` through
`4*j + 3`, restricted to bytes within the magnitude. The magnitude byte with
significance `k` is at payload offset `bytes.len() - 1 - k`. Fill any missing
high octets in the top limb with zero. An empty window accesses no input units.

## Requirements

- **BIGINT-REPR-BYTES-1** — Canonical byte and limb views round-trip by mathematical
  value. Imported words use zero in any unused high octets of the top word.
  Export emits no padding, host byte order or magnitude narrowing.
- **BIGINT-REPR-BOUNDS-1** — Both checked views report the exact output width
  without walking the input. Support copying a requested contiguous output
  window from either view, indexed by payload octet on export (including sign)
  and by little-endian limb on import. A partial top word is read only from
  present magnitude bytes. Clip nothing implicitly. Check the full requested
  range before any write. Malformed input, arithmetic size
  overflow, and invalid output range are distinct outcomes. A failed checked
  view or window writes nothing. A successful window touches only its output
  slice and the source words or octets it needs. Work scales with the window
  width plus constant setup, including empty windows at the endpoint.
  Native callers can perform a full conversion as one window.
- **BIGINT-REPR-CHECK-1** — Qualify the byte and limb contract with native
  directed checks and independent expected bytes. Check that the accessors retain slice identity and both views
  represent zero canonically. Exercise all top-limb byte widths and independent
  window offsets, including invalid ranges with canaries. Exercise checked
  export sizing through `export_width` with synthetic limb counts. A native codec result supplies evidence about
  this leaf only.

## Vectors

These directed vectors are native red checks for the codec.

| Requirement | Input | Expected observation |
| --- | --- | --- |
| BIGINT-REPR-BYTES-1 | 0, 1, −1, 128, −128, 256, −256 | `00`, `00 01`, `01 01`, `00 80`, `01 80`, `00 01 00`, `01 01 00` respectively. |
| BIGINT-REPR-BYTES-1 | Nonnegative limbs `[0x11223344, 0x0000aabb]` | `00 aa bb 11 22 33 44`. Import recreates both full words. |
| BIGINT-REPR-BYTES-1 | Negative limbs `[0, 1]` and positive limbs `[0xffffffff]` | `01 01 00 00 00 00` and `00 ff ff ff ff`. |
| BIGINT-REPR-BYTES-1 | Empty input, `01`, `02 01`, `00 00`, `01 00 80`, `00 00 01` | Reject all. The limb view rejects negative empty input and `[1, 0]`. |
| BIGINT-REPR-BOUNDS-1 | Encode `00 aa bb 11 22 33 44` using windows `0..2`, `2..4`, `4..7`. Decode its limbs using windows in both orders. | Bytes concatenate identically. Each limb independently matches the full decode. Surrounding sentinels remain intact. |
| BIGINT-REPR-BOUNDS-1 | Start at the endpoint with empty output, beyond it with empty output, at `u64::MAX` with one output unit, or one unit before the endpoint with two output units. Repeat in both directions. | Success with zero writes, `InvalidRange`, `SizeOverflow`, and `InvalidRange` respectively. All output sentinels survive failure. |
| BIGINT-REPR-BOUNDS-1 | Synthetic export sizing with `N = 1 << 62` and top words `0x01`, `0x0100`, and `0x010000`. | The complete payload widths are `u64::MAX - 1`, `u64::MAX`, and `SizeOverflow`, respectively. |
| BIGINT-REPR-BOUNDS-1 | Export zero at offsets 0 and 1. Import zero at offsets 0 and 1. | Export emits `00` for a one-byte window at 0 and accepts an empty window at 1. Import accepts an empty window at 0 and returns `InvalidRange` for an empty window at 1. |
| BIGINT-REPR-BOUNDS-1 | 131,071 magnitude bytes, high byte `80`, final byte `01`, interior zero, and the same pattern with one more magnitude byte | Widths inclusive of sign are 131,072 and 131,073. Both need 32,768 limbs. Top limbs are `0x00800000` and `0x80000000`. The codec accepts both. |

## Decisions

The [primitive payload decision](../decisions/bigint-primitive-payload.md) records the byte
representation and qualification boundary.

## Open questions

The [guest integration roadmap](bigint-integration-roadmap.md) tracks guest adapter selection.

[type]: https://262.ecma-international.org/16.0/#sec-ecmascript-language-types-bigint-type
