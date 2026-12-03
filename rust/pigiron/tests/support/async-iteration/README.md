# Frozen profile 39 SQLite checkpoints

The [fixture writer](write-v39.rs) linked against the native profile 39 library from
`32ff09b08`, SHA-256 `f58817de0009fd263071833f4b0b6c1c66f79462f3b5994cf917262a54c02508`.
The [seed](v39-seed.js) parks a computed logical assignment and replaces the global
holding its receiver before settling.
Settlement writes the original object, preserves the converted key and emits
`[29, 29, 1, 1]`. The bare fixture emits `[42]` before settlement.

| Native observation | Bare | Retained |
| --- | --- | --- |
| Seed fuel | 169 | 169 |
| Settlement fuel | 106 | 1,064 |
| Parked file SHA-256 | `e38b39cdda6c0b54a696d1e379458b9e2a491d2e57bcf0690ac5e66874bd4c79` | `19a63410b254be19c4c5874c0c78f0287650e1a647c776f226b71624282f8306` |
| Parked points SHA-256 | `bc2d983079df60f13c17a4c53edcb8ae1416dd066b75330dc9f5b5480f73448e` | `47155d867d0f1c74b47659116386b158fa8823df76941e89c41384eae211cbc8` |
| Settled points SHA-256 | `14f2ec53fb75c008a3304a01caafc0ac78da112d1f649e1d606c570a9281d23f` | `72ac78d0e4865d87432823980933ea2cadc0089b02785974d2f1c319a9abe350` |

The point digest processes space and key order. Each entry contributes its one-byte
space and its key and value, each prefixed by a big-endian u64 byte length.
