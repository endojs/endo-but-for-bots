# Prototype depth in combined M3 conversion

Revision `3d7f47ad564d9cb07cbaa4dd61a853ded5c55b0a` compiled the same
`emit(new Uint8Array(source));` entry with `Program::compile_combined`.
The seed staged the length-two compact Array [7, 8].
Only the seed set the number of empty ordinary prototypes.
The fast control placed those prototypes between the source and Array.prototype.
The source case used an inherited accessor returning the intrinsic Array values method.
The next case installed the accessor on the source itself and moved the custom iterator's
`next` data method behind the variable chain.

Run `./run.sh /path/to/endo` from this evidence directory.
The script extracts the revision into a scratch directory and applies `observer.patch.gz`.
It uses the supplied checkout's Moddable submodule and four generated XS bundle files
read-only, and requires Rust 1.91.1 and the offline Cargo cache.
It leaves the generated log in the scratch directory.

| Extra owners | Fast receipt, raw | Far source accessor receipt, raw | Far source lookup reads | Far next lookup owners | Far next lookup reads | Far next receipt, raw |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 0 | 1,690,696 | 2,315,936 | 13 | 2 | 10 | 8,070,680 |
| 32 | 2,214,984 | 2,840,224 | 109 | 34 | 106 | 8,070,680 |
| 128 | 3,787,848 | 4,413,088 | 397 | 130 | 394 | 8,070,680 |
| 512 | 10,079,304 | 10,704,544 | 1,549 | 514 | 1,546 | 8,070,680 |

The fast and far source receipts each increase by 16,384 raw per added owner.
The D1 guard accounts for that increase.
The second source lookup performed by the fallback adds three slot reads and two
`find_property` requests per owner while keeping its 393,216 raw subtotal.
The custom iterator's `next` lookup has a zero raw subtotal at all depths.
Neither ordinary lookup entered the delivery meter check in the measured cases.
Both installer readiness scopes and the iterator-symbol lookup had settled keys
and produced zero tracked reads, requests, polls or raw debit across the depth range.
This measures an already settled installer, without testing the outstanding cost of
materializing pending names.

Reconstructed MemoryStore and reopened SQLite agreed for all three cases.
They emitted bytes 07 08 in the funded runs.
For the far next case, all eight one-short trials refused at attempted raw 8,070,680 and
last settled raw 7,939,608.
At 123 whole units the conversion completed, and a refused successor forced one
private replay at the same raw debit.
The lookup performed the same depth-dependent work during all three attempts.

The counters count calls to the slot reader, property lookup, ordinary owner visits,
D1 method-search owner visits, and entry into the delivery meter check.
Slot reader calls here are logical arena requests, including any cache hits.
These counters neither time physical I/O nor measure all internal map or cache work.
The instrumentation changes the source-derived catalog digest and keeps the selector
and execution schedule.
The fixture uses no Proxy crossings.
