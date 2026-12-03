---
id: regexp-case-data
kind: behaviour
target: rust
world: closed
prefix: RECASE
depends: [regexp-matcher]
sources: [upstream:ecma262-regexp-compile]
---

# Unicode 16 case data for native RegExp

## Contract

```rust
use pigiron_regexp_matcher::{Canonicalize16, Mode};

#[derive(Clone, Copy, Debug, Default)]
pub struct Unicode16;

impl Canonicalize16 for Unicode16 {
    fn canonicalize(&self, mode: Mode, ch: u32) -> u32;
    fn variants(&self, mode: Mode, ch: u32, out: &mut [u32; 4]) -> usize;
}
```

The frontend and matcher can share this stateless provider.
The [Unicode registry](../registries/regexp-unicode-16.md) specifies all input digests,
domain rules, extraction steps, license, bounded work and exhaustive output fingerprints.
The provider consumes decoded characters in the supplied mode.

## Requirements

- **RECASE-UNIT-1** — Canonicalize every UTF-16 code unit with the registry's legacy
  uppercase rule. Greater input values canonicalize to themselves.
- **RECASE-UNICODE-1** — Canonicalize every value through U+10FFFF with the pinned C/S
  fold. Greater input values canonicalize to themselves.
- **RECASE-VARIANTS-1** — Return the strictly increasing, complete equivalence class,
  including its representative. Outside the domain return exactly the input as a singleton.
  Only the first returned-count elements of the output are specified.
- **RECASE-COST-1** — Use immutable data with no runtime initialization, allocation, I/O,
  locale query or host casing. Bound each lookup by the registry's two binary searches of
  at most 11 midpoint probes each and at most four output writes.
  Canonicalization needs at most one search.
- **RECASE-DATA-1** — Reproduce the compiled mappings from the three digest-verified
  Unicode 16 members by the registry extraction. Include the Unicode permission notice
  through the documented package-relative license reference.

## Vectors

Use the full-domain SHA-256 streams and individual examples from the registry.
For Unit, 0x10000 and u32::MAX have singleton classes. For Unicode, check 0x110000
and u32::MAX the same way. Every out-of-domain canonical value equals its input.
The Unicode Kelvin class is [004B, 006B, 212A]; the legacy Kelvin class is [212A].
The Unicode iota class has four members and every member produces the identical list.
Initialize output to different sentinels and compare its specified prefix in each run.
Observe the runtime component separately from the offline data extraction.

## Decisions

The [native matcher contract](regexp-matcher.md) accepts an injected case provider.
This implementation binds its Unicode semantics independently of guest syntax,
work accounting and execution of the RegExp protocol.

## Open questions

None for this data version.
