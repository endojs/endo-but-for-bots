# Native lookahead and backreference review

The public suite passed 30 tests on Rust 1.91.1.
The [receipt](native-cargo-receipt.json) binds the original implementation,
the check binaries and the [reviewed predecessor lock](dependency-lock.json).
A separate native reviewer compared 500,000 deterministic programs and inputs with a
recursive continuation model. The reviewer checked match and capture spans, every event
at exact fuel, ordered case-provider calls, and every budget cut in the first 1,000 cases.
The scratch-limit probe returned Fuel at 28,679 credits and Scratch at 28,680 credits.

The [mutation results](classified-mutation.txt) cover 17 mechanical and 52 semantic
mutations. The public suite killed 43, timed out on one and classified 12 as invalid.
Nine were equivalent under the deterministic observations.
Four skipped initial fallible reservations and escaped the public checks.
The independent [native refusal probes](run.py) detect all four, including remaining
fuel and event prefixes. Their capacity-error injection runs in isolated test crates.
The public-suite allocation gap remains recorded alongside this supplementary evidence.

A fresh adjudicator reviewed the rulings, reproduced the allocation controls and
reconciled the dependency digest with the native receipt.
The generated matcher operates on normalized trees and prepared UTF-16 input.
Guest literal admission, constructor dispatch and successor-profile qualification
continue under the frontend and integration roadmap.
