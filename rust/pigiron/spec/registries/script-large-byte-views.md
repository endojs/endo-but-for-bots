---
id: script-large-byte-views
kind: registry
target: rust
depends: [script-array-callback-methods, script-binary-views, script-wire-evolution, native-uint8array-hardening, browser, sqlite, consumer-message-delivery]
affects: [LANG-BINARY-1, HEAP-IDENTITY-1, METER-NATIVE-1, METER-BOUNDARY-1, METER-HARDEN-1, PERF-INPUT-1, BROWSER-EXECUTE-1, BROWSER-STORE-1, BROWSER-PARITY-1]
---

# Fixed byte views up to 100 MiB

Native Script profile 50 (`LargeByteViews50`) admits a guest fixed ArrayBuffer or
Uint8Array backing allocation of up to 104,857,600 bytes inclusive (100 MiB).
Inherit profile 49 with the following tuple.
The twelve bytes following the PIGIRON magic are `02 00 32 00 01 00 00 00 00 00 00 00`.
The checkpoint and schedule are `50` and `pigiron-script-work-50`, including their
paired `+consumer-invoke-1` forms. Select the reviewed `locked-realm-bootstrap-v21`
manifest. Admit both base and consumer SQLite typed transfer under their exact tuple.
Previously admitted Code and checkpoints retain their own versioned quotas on replay.

Every currently supported constructor path that allocates a fresh backing buffer
applies the new limit, including length, copy and supported initializer paths.
The existing coercion order, resource outcome `view-bytes` and allocation charge of
one credit per started 64 bytes continue to apply. An alias view of a valid range
retains its buffer identity. The backing-page size, syscall payload quota and other
resource budgets are independent of the backing allocation limit.
An initializer that collects guest values before conversion may retain up to 1,048,576
values. This includes iterator collection and the direct Array snapshot inherited from
the predecessor. An excess value or a known oversized snapshot reaches `initializer-values`.
Charge deterministic work for collection and preserve guest conversion order.
The numeric-length, fixed-buffer alias and Uint8Array copy paths consume no such slots.
Copy a Uint8Array in bounded page-sized pieces, including unaligned source views;
the copy has independent storage and zero-filled regions retain their values.
An operation that materializes a snapshot of a view's own keys debits the existing
per-index enumeration charge. If the view contains more than 65,536 indices,
it then reports `own-properties` before constructing any virtual index names.
This temporary key-list bound preserves the full index range previously admitted.
Indexed access, incremental iteration and hardening do not need that snapshot.

## Native qualification

- Exercise the previous 1 MiB qualification range, including 1,048,577 bytes.
  Accept 104,857,599 and 104,857,600 bytes and reject 104,857,601 on direct allocation.
  Check the preceding profile's 65,536 boundary.
  With sufficient execution budget, verify first, page-boundary and last-byte access,
  zero fill, independent copy and overlapping alias behavior through guest code.
  On resource exhaustion verify rollback of earlier writes and queued output.
- Keep the 1 MiB control and exercise an existing 100 MiB view both sparsely
  populated and with all 25,600 backing pages present for the
  [hardening workload](native-uint8array-hardening.md). Compare it with a small
  view on the same size buffer and a small view on a smaller buffer.
  Check fuel, backing-page reads and writes, ordinary descriptors, identity and
  alias visibility both warm and after fresh-process SQLite reopen.
- For each exact profile 50 tuple, transfer a native SQLite checkpoint with all
  25,600 backing pages present to a fresh SQLite store through the typed logical
  checkpoint API. Repeat with the same 100 MiB range and three populated pages.
  Reopen the destination and verify its committed head, retained output, every
  backing page's presence and contents, and guest byte range and alias behavior.
  The native handoff uses the typed object directly, without JSON serialization.

## Native observations

The [boundary tests](../../tests/large_byte_views.rs) measured 1,638,412 credits
for either length constructor at 100 MiB, including 12 credits of Script overhead.
An independent 100 MiB copy of a sparse view consumed 1,638,414 credits, probed
25,600 source pages and staged the three populated destination pages.
Both base and consumer checkpoints reopened in fresh processes after typed transfer.
The sparse transfer fixture occupied 131,072 and 135,168 database bytes respectively.
The [hardening observations](native-uint8array-hardening.md) separate populating
100 MiB of store pages from hardening its ordinary descriptor graph.

The [native typed handoff tests](../../tests/large_byte_views.rs) passed under
`50` and `50+consumer-invoke-1` on Darwin arm64 with Rust 1.91.1, using only the
`native-sqlite` and `checkpoint-transfer` features.
The reopened destination held all 25,600 dense backing pages (104,857,600 bytes)
and exactly three sparse backing pages (12,288 bytes) in each tuple.
Each populated page held a marker byte followed by zero-filled bytes.
The test checked every payload byte and confirmed the one-byte retained output
and original head survived adoption. Guest execution confirmed the full range
and wrote the last byte through the overlapping alias, reporting the change in
a three-byte reply. The resume consumed 129 dense and 124 sparse credits in
both tuples.
One unoptimized, standalone invocation of the two dense cases completed in
16.09 s and peaked at 136,642,560 resident bytes, as reported by Darwin `wait4`.
That process measurement includes guest setup, database publication, export,
import, reopen and verification.

```sh
cargo test --locked -p pigiron --no-default-features --features native-sqlite,checkpoint-transfer \
  --test large_byte_views native_sqlite_typed_transfer_preserves_sparse_large_views \
  -- --exact --nocapture
cargo test --locked -p pigiron --no-default-features --features native-sqlite,checkpoint-transfer \
  --test large_byte_views native_sqlite_typed_transfer_preserves_dense_large_views \
  -- --exact --ignored --nocapture
```

A release build for `wasm32-wasip1` also ran the
[100 MiB sparse guest regression](../../tests/binary_views.rs) using
MemoryStore under Node 22.23.4 WASI. Allocation, boundary and final-byte access,
and alias checks consumed 1,638,555 credits. A second delivery confirmed hardening
identity, nonextensibility, recursively frozen ordinary children and mutable aliased
bytes in 178 credits including the verification. Both reached quiescence.

The [15 focused strict Test262 cases](large-byte-views-test262.tsv) use revision
`380d42b73e4b386bdd4364655ca130b03c3ba735`. Run individual originals using
`--script-profile 50 --case PATH#strict` with the native conformance adapter.
All 15 stopped in the original `sta.js` setup. The separate own-method diagnostic
passed six, stopped eight in `testTypedArray.js`, and reached the VM byte quota
in the 7 PiB allocation case. The selected records matched their profile 49 controls.

## Browser qualification

Enroll profile 50 explicitly in the IndexedDB prototype after native qualification.
Use the same artifact header, realm manifest, profile-specific quotas and base and
consumer tuples as native.
The browser store and the Wasm verifier admit the exact base or consumer tuple and reject
incompatible formats before guest execution or destination publication.
This enrollment preserves each earlier profile's existing target admission and replay policy.
The [browser checkpoint registry](browser-checkpoint.md) governs quiescence, publication,
adapter response correlation and transfer authority.
A real Chrome run with SQLite disabled in Wasm is the browser witness.
The Node WASI observation above is a separate engine regression.

Use the [browser fixture driver](../../browser/test-vm.mjs) and an uninterrupted native
control with identical Code, logical checkpoint, ordered inputs, budget and publication
decisions.
Use typed SQLite export and import for both directions of each checkpoint format.
After a successfully submitted image reaches its authoritative destination, a new instance
must be able to resume it at the recorded frontier with zero source compilations.
Keep the source frozen and any conformance copy isolated with simulated dispatch.

| Fixture | Required comparisons |
| --- | --- |
| `large-byte-views` | Preserve an awaited continuation, its captured references, and a sparsely populated 104,857,600-byte buffer with overlapping views. Check length, shared buffer identity, indexed writes across a backing-page boundary and at the last byte, and an untouched zero. Observe restored values by executing guest Code. Compare uninterrupted native, fresh Chrome process with the same IndexedDB origin and browser profile, typed SQLite to IndexedDB, and typed IndexedDB to a fresh SQLite store. |
| `large-byte-views`, failure and retry | Run with a delayed committed point read during resume and compare it with the immediate-read path. With one credit less than the corresponding successful delivery, compare delivery failure and rollback of attempted writes and output. On publication, compare revision, frontier, retained batch IDs, ordered syscall tags and payload bytes, and consumed fuel with the native control. Reopen and retry with the successful budget. |
| `consumer-invoke-large-byte-views` | Persist a live resolver with access to the large view. Reopen and settle it in a fresh browser process. Exercise typed transfer both ways between SQLite and IndexedDB under `50+consumer-invoke-1`. Compare the guest's reply bytes, fuel, frontier and retained batch identity. Verify that subsequent reopen observes the resolver's disposition and cannot repeat its reply. |
| Transfer controls | Reject a profile or tuple mismatch before a head becomes visible. Keep the source authoritative until successful relinquishment. Keep undisposed retained output associated with its original revision and ordinal on both transfer paths. |

Build the native driver and Wasm module, then run both fixture selections from the repository root.

```sh
cargo build --locked -p pigiron --features browser-cli,native-sqlite --bin pigiron-browser
cargo build --locked -p pigiron --features browser-cli --bin pigiron-browser --target wasm32-wasip1
PIGIRON_VM_PROFILE=large-byte-views node rust/pigiron/browser/test-vm.mjs
PIGIRON_VM_PROFILE=consumer-invoke-large-byte-views node rust/pigiron/browser/test-vm.mjs
```

The sparse fixture represents unwritten pages implicitly and fits within the existing
64 MiB serialized JSON frame limit.
That limit is independent of the guest backing allocation quota.
Dense 100 MiB cross-target transfer requires a separate transport and qualification.

For a same-store browser restart, also exercise a guest view with every 4 KiB page
populated and an ordinary child property.
Commit the setup, close the browser process, and run `harden(view)` against the same
IndexedDB store in a fresh process.
Measure backing-page reads and writes for hardening separately from setup and verification.
Check nonextensibility, the frozen child and writes through a retained overlapping alias.
Report setup, hardening and verification separately so the cost of persisting 100 MiB
is visible alongside the work of hardening the existing view.

## Browser observations

Chrome 158.0.8127.37 resumed the sparse 100 MiB guest against IndexedDB.
Under the base tuple, setup used 1,639,690 credits and settlement used 1,156.
At 1,155 credits the same settlement rolled back.
The retry reached the same frontier and published the same ordered outputs as the
uninterrupted native control, including when the driver delayed a point read.
Restored guest code checked the overlapping views, retained BigInt property and
Map entry, and the identity of a saved Array prototype method.
Under the consumer tuple, both transfer directions produced the one-byte reply
`[96]` at frontier 3 using 3,303 credits.
Resumption and verification used previously compiled Code.

The real Chrome and native release conformance adapters also ran the same upstream
`test/built-ins/ArrayBuffer/zero-length.js#strict` at the Test262 revision above.
Both reported a `TypeError` in the original `sta.js` harness before execution of
the case body.
