# Switch-plan bounded-memory mutation witnesses

Run from any directory with Rust 1.88.0, its `wasm32-unknown-unknown` standard library, and Node 22.

```sh
sh /private/tmp/switch-resource.7uXqAB/resource-evidence/run.sh /private/tmp/switch-resource.7uXqAB
```

The argument points to the private copy containing the original `pigiron/` and materialized
`m-Sxx/` sources.
The script compiles each library unchanged and links the same external safe Rust driver.
The host imports fresh linear memory with an initial size of 18 WebAssembly pages and the
specified maximum for every call.
Each page is 65,536 bytes.
The driver calls only the public planner API and scopes an optional padding allocation across
that call.
It checks the successful step count and the duplicate index.
The host verifies that a trap passes through Rust's allocation error handler.
The 256-page control verifies the same test input and driver can complete with more memory.
Fixed page budgets are calibrated to the recorded Rust/WebAssembly toolchain and may require
recalibration if the linker or allocator changes.

| Mutation | Requirement | Input | Maximum pages | Original | Mutant |
| --- | --- | --- | --- | --- | --- |
| S12 | SWITCH-PLAN-WORK-1 | 2,614 tags, leading default, 72 live padding bytes | 19 | Success | Capacity |
| S13 | SWITCH-PLAN-WORK-1 | 65,536 cases | 20 | Capacity | Allocation trap |
| S14 | SWITCH-PLAN-INPUT-1 | 65,536 tags, two leading defaults | 20 | DuplicateDefault(1) | Capacity |
| S15 | SWITCH-PLAN-WORK-1 | 131,072 cases | 70 | Success | Allocation trap |
| S16 | SWITCH-PLAN-WORK-1 | 65,536 cases | 45 | Success | Allocation trap |
| S43 | SWITCH-PLAN-WORK-1 | Empty input | 18 | Capacity | Allocation trap |

S12 crosses an allocation boundary because its reservation uses one extra step when a default is present.
S13 crosses a growth boundary while pushing without the required fallible reservation.
S14 attempts a full staging reservation before discovering the duplicate and reports the wrong error.
S15 adds an input clone, and S16 builds a separate collection of case indices.
S43's pre-reservation push attempts the first heap allocation on empty input and traps instead of
returning Capacity from the fallible reservation.
These behavioral witnesses distinguish the six concrete mutations.
The general work and storage guarantees still require source review.
