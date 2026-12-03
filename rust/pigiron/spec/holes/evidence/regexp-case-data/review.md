# Unicode 16 native provider

The candidate and checks were independently generated from the same contract.
Six initial native Rust checks covered both full-domain fingerprints and reverse partitions.
The out-of-domain regression adds a seventh check. Review of the extractor confirmed
both archive and individual member digest checks and byte-identical regeneration in a
second directory under a different locale/hash seed.

A fresh independent parser of the three Unicode inputs derived canonical representatives and
reverse lists. A separate Rust 1.91.1 caller compared them with the linked provider for
65,536 Unit inputs and 1,114,112 Unicode inputs, plus six out-of-domain inputs per mode.
All comparisons passed. The half-open search reduces its interval on every probe, so the
1,484-row maximum gives at most 11 probes per lookup. The successful prefix copy writes
at most four entries. The Unicode License V3 notice is present in the package.
An independent adjudicator upheld the out-of-domain coverage ruling. It checked the public
contract, mirror digest, empty-feature native receipt, both mutation outcomes and the
recorded dependency identity. Guest use and other targets require integration qualification.
