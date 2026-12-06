# Array attribute check handoff

The [contract](../../../../spec/nodes/native-array-item-attributes.md) and
[interface](interface.md) were frozen in the [packet digest](packet.sha256).
Sol 6.2 author `attr_blind` received only those two files in a separate directory.
The [submission digest](submission.sha256) covers the unmodified [first submission](oracle.rs).
The shared machine provided no enforced filesystem isolation.
A separate author supplied the [runner](../../../../../endo/tests/ironhorse_delivery/array_attributes.rs).
The [gap](../../../../spec/holes/native-array-item-attributes-witness.md) tracks qualification.

Run the named case from the repository root.

```sh
cargo test --locked -p endo --features native-delivery --test ironhorse_delivery_boundaries \
  array_attributes::assignment_survives_publication -- --exact
```

Before the fix, input 1 of the ordinary memory run produced 0x0e at byte offset 2
where the oracle required 0x0f.
This is the first own descriptor of an array grown by assignment.
The writable bit was already absent before sort or reopen.

The [original packet](first-packet.sha256) corresponds to revision `3936e25f9`.
The live graph subsequently gained the required node headings, an explicit empty
dependency list and the separate `IH-ARR-SOURCE-1` requirement.
The original assignment vectors, interface and submitted oracle remain unchanged.
The additional source checks are supplemental and have separate provenance.
