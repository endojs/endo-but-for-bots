# Frozen profile 36 SQLite checkpoints

The checkpoints were produced with the frozen profile 36 native library from the
release source overlay on revision `582cadf1d7c1acdda14608fc2fc4be70a9e12fc5`.
All 421 files in the frozen engine-input manifest matched their recorded SHA-256.
The manifest hash is `754a22fc1a93dea1a39c9a07bbe2206e15a86900ec84effcb18df3ebd577f298`.
The native SQLite `libpigiron.rlib` used by the writer has SHA-256
`b8e3d86865c63985552230a8f0a0be4d680bf551142f646b928b02a9deabe4da`.

The standalone [writer](write-v36.rs) links only to that predecessor library.
It installs and runs [v36-seed.js](v36-seed.js) in compartment 1 with the byte output
endowment `out` at tag 37.
The Script parks an async activation in the second computed method name of a derived
class, after the first method was defined.
A profile 36 arguments object remains captured in the parked activation.
The bare fixture admits a Script to emit `[42]` and resolve the promise with `29`.
The retained fixture enrolls lineage `[37; 32]` and retains the resolver at origin 1
with entropy `[37; 16]`, then clears the guest's reference to it.
Both files were closed at revision `parked`.

The same standalone writer reopens copies of the parked files and verifies settlement
through the predecessor engine.
The settled class emits `[1, 6, 19, 1]` from the original key evaluation count, both
computed methods, and the initialized class binding.
The profile 37 acceptance test replays these frozen bytes without readmitting the seed
or settlement Scripts.

| SHA-256 or fuel | Bare | Retained |
| --- | --- | --- |
| Parked SQLite file | `713eaf91fa6c4ef559a7dd41eca2af9a95bba5ffd5b6fe315566ec737f3f657d` | `a4a9b78432ee19dc3724a8040e5a821bc6849a030bfa1ebb0b223621f029da57` |
| Parked points | `e03a13cf4c966c3b8d4a2e88bd9e2d386c63cd7276e578e8be8dbd5363bda975` | `492d185ff8b0cfac933c6a9493cf6215232670532484ae5fdad26db9d16183ba` |
| Settled points | `33315c49f19243ac4a917b4c2339ef532a5413d86ccda217c808e50b5ce17b9a` | `03ef402d905ec14f0806e77ff89866720078437631bb4d8925f7b685dd8b61af` |
| Seed Script work | 177 | 177 |
| Settlement work | 302 | 1437 |

The point digest sorts rows by space and key.
Each row contributes one space byte, the key length as a big-endian unsigned 64-bit
integer and its key, then the value length in the same form and its value.
