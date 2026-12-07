# Peak temporary allocation during native Uint8Array hardening

At `541abc303d96f09ea3c7446183e76305d7b62ae9`, native hardening had the same
peak temporary Rust allocation for a fixed ordinary graph before and after SQLite restart.
The sixteen U1 cases covered 8 bytes, 1 MiB and 100 MiB, an eight-byte view at offset
4,096 in a 100 MiB backing, sparse and dense population, and both ordinary graph shapes.
The existing guest assertions checked identity, descriptors, cycles, alias writes, refusal,
exact retry and a further fresh-process reopen.
[Vector packet](../../../../spec/registries/native-uint8array-harden-vectors.md) and
[per-call measurements](measured.tsv).

| Graph on the view | Peak temporary bytes, resident | Peak temporary bytes, restored | Successful raw fuel |
| --- | ---: | ---: | ---: |
| Indexed properties only | 24,255 | 24,255 | 23,742,496 |
| Fixed ordinary graph with descriptors and shared descendants | 24,287 | 24,287 | 25,033,472 |
| 1,024-edge control on an eight-byte view | 75,840 | 185,237 | 262,189,808 |

The one-short attempts on the fixed graphs reached the same temporary peak as their exact
retries. The larger control interrupted traversal in the VM, preserved the predecessor and
completed on retry. Across all U1 hardening calls the typed-array index enumeration and
numeric key spelling probes recorded zero attempts, the three chunk read hooks recorded
zero requests overlapping the backing, and the symbol table grew by zero u32-parseable names.
The eight-byte meter-10 controls made 16 index enumeration attempts, 16 spelling attempts
and eight overlapping read requests per call. The symbol table also stayed flat there.

## What the peak measures

The instrument brackets the actual call to the native hardener.
For each Rust global allocation made on that thread, it records the requested size and
the lifetime through return. The temporary peak counts the maximum simultaneous bytes in
blocks both allocated and freed inside the call. A reverse walk pairs each free with its
allocation even when the allocator reuses an address.
A calibration frees an older 512-byte block in the window and overlaps allocations of 31
and 47 bytes, returning the first. The probe must report 78 peak bytes in all new blocks,
47 temporary peak bytes and 31 live bytes at return.
[Probe](probe.rs) and [instrumented sites](instrument.py).

The ledger also records all newly allocated live blocks, including capacity the VM retains.
For the full, densely populated 100 MiB view with the fixed ordinary graph, that peak was
41,696 bytes resident and 119,518 bytes after restart, with 18,655 and 96,515 bytes
respectively still live at return.
The wrapper tracks global allocation requests and can implement growth as allocate-copy-free.
Allocator headers, preexisting VM capacity, within-capacity guest arena use, stack storage,
C allocations and physical memory fall outside the byte totals.
The read hooks cover the shared view, copy-out and range-visitor accessors at the
instrumented call sites. Numeric name growth is a net symbol-table measurement.
The profile has a positive sensitivity control for index enumeration, spelling and reads.

## Reproduction

The recorded build used Rust 1.91.1 on aarch64-apple-darwin with software Math.
The harness identifies snapshot container 27, row schema 7, store schema 39 and SQLite
3.45.0. The two release test executables had SHA-256
`c47943ee952b15fe27e985233359fdb14da3831af481802dd79b7c0ff2a01ca7` for U1 and
`d71a4a3575934d7852c2aab8abe1df7d9d4684655e7631878e2d1c01e592b061` for meter 10.
The production builds and dependency manifests stay on their original paths.
The runner creates a disposable source archive, instruments it and uses a path dependency
on the profiler with default features disabled.
[Profiler source archive](https://static.crates.io/crates/tracking-allocator/tracking-allocator-0.4.0.crate)
and [allocation and deallocation interface](https://docs.rs/tracking-allocator/0.4.0/tracking_allocator/trait.AllocationTracker.html).

Run the following from the repository root with cached Cargo dependencies and a new output
directory. The runner verifies the downloaded archive and generated lockfile.
Two runs of the original binaries and a separate clean archive build produced identical
tables for 91 calls.
The [captured logs](observations.tar.gz) also retain the native test results and host
phase diagnostics. The [checker](check.py) verifies their case roster and meter identity.
Independent qualification of the author and adjudication of the full pilot remain open.

```sh
packet=rust/engine/targets/native/evidence/hardening-allocations
bash "$packet/run.sh" . /path/to/tracking-allocator-0.4.0.crate /path/to/new-run
cmp "$packet/measured.tsv" /path/to/new-run/measured.tsv
```
