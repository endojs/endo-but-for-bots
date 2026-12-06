# Native delivery controls

At `82aa45fb6` the paired rollback driver against the original interface reproduced
[the loss of A](prefix-baseline.txt).
A writes 41 over the durable 7, B exhausts its allowance, and the old path restores 7.
The retry arm explicitly resubmits both inputs.
See [the original paired controls](../paired/README.md) for the driver and invocation.
The 15 meter bounds and 13 store worker tests passed on the same baseline.
The opt-in delivery feature, VM delivery API and publication API were absent.
The new checks initially failed to build against that baseline.

A fresh Sol 6.2 agent wrote the [guest and black-box checks][checks] using only
[the packet](packet.sha256) as assigned input, before seeing a build or candidate results.
The packet contains the four named graph documents and
[the harness interface](../../../../spec/registries/native-delivery-harness.md) as `harness.md`.
The SHA-256 of the first submitted checks file was
`b5f06db0af3165085d425d7ad4f3d24769d0e980641511431ba792b3a4cb4624`.
The check author had a separate context and a shared filesystem.
The run supplies integration evidence only.
The one-short tests measure a funded probe and therefore cannot establish the absolute
cost of a guest computation independently.

[checks]: ../../../../../endo/tests/ironhorse_delivery/checks.rs
