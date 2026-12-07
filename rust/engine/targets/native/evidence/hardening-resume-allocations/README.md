# Allocation during the M3 harden-prefix delivery

The production Endo `harden_with_prefix` test at
`7bd9f54fa98b62ba07dc65d2c75b1662012e5a7f` exercised a full 100 MiB
Uint8Array and an eight-byte view at offset 4,096 in a 100 MiB backing.
The phase-local peak of temporary Rust allocations was **136 bytes** for every
measured harden call.
The full and shifted views gave identical counters at every matched phase.

| B delivery phase | Calls | New allocation requests | Total requested bytes | New-live peak bytes | Temporary peak bytes | New-live bytes at return |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Resident funded | 2 | 52 | 691 | 136 | 136 | 0 |
| Same-process retry sequence, one short | 2 | 53 | 707 | 152 | 136 | 16 |
| Same-process retry sequence, exact | 2 | 53 | 707 | 152 | 136 | 16 |
| Fresh-process retry sequence, one short | 2 | 53 | 707 | 152 | 136 | 16 |
| Fresh-process retry sequence, exact | 2 | 53 | 707 | 152 | 136 | 16 |

The funded control retained the original live machine after publishing the seed.
The same-process retry sequence followed its abort.
The fresh-process sequence opened a copy of the same committed seed.
The 16-byte difference from the funded call remained live at hardener return
in every retry-sequence call.
The probe identifies allocation lifetimes and does not attribute that difference
to a specific allocator or VM data structure.

Every B attempt entered the hardener once and produced one matched allocation sample.
Each hardener call returned successfully, including the four calls whose public
deliveries subsequently refused fuel.
The one-short budget was 69 whole computrons, with an attempted receipt of
4,626,648 raw and 70 whole, and 4,430,040 raw last settled.
The exact budget of 70 settled the same 4,626,648 raw as the funded control.
Every A prefix settled 2,658,448 raw and 40 whole and had zero hardener entries.
Allocation columns use a dash for input phases without a hardener call.
Both reopened observers settled 10,393,256 raw and 158 whole.
The instrumented runs matched the uninstrumented receipts and passed the same
unchanged-head, replay count, FIFO outbox, alias, identity and frozen-descendant
assertions.

Every hardener sample recorded zero indexed-key enumeration attempts, zero
numeric spelling attempts, zero reads overlapping the backing through the three
instrumented chunk range accessors, and zero net new u32-parseable symbol names.
These are independent of the allocator counters and of Endo's delivery receipt.
The allocation window covers only the actual native hardener call.
The measurement excludes allocations for store work, linkage, prefix replay,
the observer, and VM work before and after the call, as well as the
[PM probe exclusions](../hardening-allocations/README.md#what-the-peak-measures).
It exercises the public grouped prefix profile requested by
[IH-U8H-RESUME-1](../../../../spec/nodes/native-uint8array-harden-resume.md)
and the [resume witness gap](../../../../spec/holes/native-uint8array-harden-resume-witness.md).
The recorded cases use a fixed ordinary graph and sparse markers.

## Reproduce

The release build used Rust 1.91.1 on aarch64-apple-darwin with
`-p endo --features native-delivery --test ironhorse_delivery`.
The runner uses the same [tracker](../hardening-allocations/probe.rs),
[wrapper and hook sites](../hardening-allocations/instrument.py),
and pinned tracker dependency as the PM allocation packet.
The instrumented test executable had SHA-256
`24fc4a8e46d3ea6180e99edc8ad4a9ed53fc76d72c6fb9027b221a24ef8c8128`.
The uninstrumented replay used the test source byte-for-byte identical to the pin,
with executable SHA-256
`6889db9e309265e624b55182091cd2eaf08131a2190b060a3efd79d567790aa6`.
The M3 extension adds test-side phase labels, forwards the captured fresh-process
trace and reports hardener entry and return outside the allocation window.
The scripts instrument a disposable source archive and keep the production
workspace, lockfile and feature list independent of the temporary dependency.

From an Endo clone containing the source pin and initialized Moddable submodule,
supply the tracker crate and a directory with the four generated `xsnap` bundles.
The runner first executes the uninstrumented exact test, then runs the
instrumented exact test twice with the same test name and build feature.
It compares both sets of measurements byte-for-byte and checks the receipts
against the uninstrumented run.

```sh
packet=rust/engine/targets/native/evidence/hardening-resume-allocations
bash "$packet/run.sh" . /path/to/tracking-allocator-0.4.0.crate \
  /path/to/xsnap/src /path/to/new-scratch
cmp "$packet/measured.tsv" /path/to/new-scratch/first.tsv
```

The [event trace](trace.txt), [uninstrumented receipts](baseline.txt), and
[checked table](measured.tsv) retain the phase association for the 16 tagged
input attempts and 10 actual hardener calls.
