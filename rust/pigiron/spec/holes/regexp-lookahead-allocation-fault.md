---
id: regexp-lookahead-allocation-fault
kind: hole
about: [RELOOK-BUILD-1, RELOOK-UTF16-1, RELOOK-CAPTURE-1, RELOOK-WORK-1, RELOOK-STORAGE-1, RELOOK-TERMINATE-1]
found-by: adversary-checks
class: check-gap
status: open
applied: [regexp-matcher-lookahead-v2]
---

# Allocation refusal at explicit reservation sites

The frozen public integration suite leaves four live gaps in fallible reservation.
Each comparison mutation bypasses the first explicit reservation for a small,
nonempty vector, leaving an initially infallible push to grow it.

| Public survivor | Reservation | Expected paid prefix through refusal |
| --- | --- | --- |
| `219e67dc83b434b1` | Program nodes | ValidateTerm, BuildTerm |
| `569327ace251ff5f` | Class members | ValidateTerm, ValidateMember, BuildTerm, BuildMember |
| `e578bf99b175b951` | Prepared input characters | Decode |
| `de1e74b96800b022` | Returned captures | Start, Init, Visit, Visit, Save, Accept, Emit |

## Auxiliary native evidence

[The probe](evidence/regexp-matcher-lookahead-v2/probe.rs) tests the four initial reservations, a second
class member reservation, and a second continuation stack growth as a control.
A test-only, thread-local selector substitutes `usize::MAX` at one named call
site and occurrence in a temporary crate.
The real safe Rust `Vec::try_reserve_exact` returns a capacity error, and the
matcher maps that error through its production path.
The test checks Resource(Allocation), exact spent and remaining fuel, and an
untouched trace suffix.
Fuel one debit short gives Resource(Fuel) before the selected reservation.
Disabling the selector allows the normal computation to succeed.

Use `python3 spec/holes/evidence/regexp-matcher-lookahead-v2/run.py` from the graph root.
The driver uses the pinned Rust 1.91.1 toolchain and Cargo offline with
`--locked`, using the exact replacements in the [mutation ledger](evidence/regexp-matcher-lookahead-v2/mutations.json).
The [native transcript](evidence/regexp-matcher-lookahead-v2/results.txt) records six passing probes on
the original and a targeted failure on each mutant. The member mutant fails
both class probes.
The driver edits only isolated copies of the crates and enables the library
test target there.
This is an injected capacity error with no real memory exhaustion.
The [public results](evidence/regexp-matcher-lookahead-v2/ported-mutation.txt) retain all four as gaps.
