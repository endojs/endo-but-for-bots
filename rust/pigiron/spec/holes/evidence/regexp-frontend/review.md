# Native pattern frontend review

The independent suite had eleven native tests.
Five held-out probes distinguish an escaped backslash before the closing slash, duplicate
disabled modifiers, a decimal digit after a zero escape, equal class endpoints, and the
largest paired surrogate escape.
All sixteen tests passed under Rust 1.91.1 with empty crate features.
The Cargo receipt identifies the test binaries and matcher dependency.

Of 71 recorded changes, 62 failed native checks, eight failed to build and one was
equivalent.
A fresh adjudicator upheld all five check-gap rulings and independently verified the
first-divergence argument for the class dash continuation.
Four additional public Rust probes exercised mixed raw and escaped surrogate forms,
Unicode flag boundaries, the braced escape resource guard and deferred patterns.
A grammar differential covered 83,716 distinct patterns against an independent runtime.
These observations concern the frontend.
Guest lexical-goal selection, literal verification and checkpoint execution have their
own integration requirements.
