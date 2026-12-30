# Immutable ArrayBuffer Hardening Cost

| | |
|---|---|
| **Created** | 2026-12-26 |
| **Author** | Kris Kowal (prompted) |
| **Status** | Reference |

## Result

IronHorse makes hardening and integrity checks constant-time for immutable
ArrayBuffers and their views. The pinned XS implementation is constant-time for
the buffer itself but linear in the view's indexed elements. On a 3 MiB
immutable buffer, the difference is already tens of milliseconds:

| Target | Operation | IronHorse | XS |
|---|---:|---:|---:|
| immutable ArrayBuffer | `harden` | 0 ms | 0 ms |
| immutable ArrayBuffer | `Object.freeze` | 0 ms | 0 ms |
| frozen immutable ArrayBuffer | `Object.isFrozen` | 0 ms | 0 ms |
| `Uint8Array` view | `harden` | 0 ms | 59 ms |
| `Uint8Array` view | `Object.freeze` | 0 ms | 49 ms |
| frozen `Uint8Array` view | `Object.isFrozen` | 0 ms | 37 ms |

The resolution is 1 ms, so `0 ms` means below that resolution rather than
literally no work. XS medians are from nine samples; its view sample ranges
were 52–115 ms, 42–59 ms, and 32–42 ms respectively. IronHorse was run five
times per cell and every sample was below 1 ms.

## Method

Each timed operation received a fresh 3 MiB buffer made immutable with
`transferToImmutable()`. View cases used a full-span `Uint8Array`. The
`Object.isFrozen` target was frozen before its timed call, and the hardener was
warmed on an eight-byte immutable view. Allocation, transfer, and view
construction were outside the timed interval.

The comparison used release builds of IronHorse from branch
`ironhorse/immutable-arraybuffer` and `xst` from Moddable gitlink
`23b4d6b0a65f35209d9118c4c13c6c9b3e68784d`, whose `xst.h` enables
`mxImmutableArrayBuffers`. Measurements ran on Linux 7.0.0-44-generic on an
AMD Ryzen AI Max+ 395. `Date.now()` supplied the common millisecond clock.

XS's linear result follows its implementation: hardening and integrity-level
operations ask the typed-array behavior for own keys, which enumerates every
index. IronHorse instead recognizes a view backed by immutable bytes and
records or checks the integrity state without walking those indices.

## Prompt

> Time `harden`, `Object.freeze`, and `Object.isFrozen` on a 3 MB immutable
> buffer and a view over it on pinned XS, compare the result with IronHorse,
> and record the numbers in `designs/`.
