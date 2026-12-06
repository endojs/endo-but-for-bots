# Independent Array attribute observations

Supply one Rust 2021 module named `oracle.rs`.
Use no engine imports, implementation data or unsafe code.
Export a constant with this exact type.

```rust
pub const STEPS: [(&str, &str, &[u8]); 3] = /* your three triples */;
```

Each triple supplies a unique short ASCII label, a complete strict JavaScript Script,
and the independently predicted bytes of exactly one call to `emit(new Uint8Array(...))`.
Use small, distinct observations of values, lengths, descriptor bits and exception classes.
Make a missing property distinguishable from all three attributes being false.
Pass error classes and values through explicit encodings and document the expected records.
Use only strict Script and standard JavaScript built-ins after lockdown, plus the global
`emit` endowment.
No return value or error message text reaches the harness.

The first input creates independent arrays and publishes observations before mutation.
The second observes the same arrays on reattachment, performs the operations and
publishes their observable results.
The third observes the final state after another reattachment.
Use properties on `globalThis` to retain receivers across scripts.
Use fresh lexical blocks for per-script helpers.
Ensure at least one assignment reads an uncaptured local `const` directly.
Test reassignment of a different constant so the first binding need never be captured.
Include both direct strict overwrite and mutating sort on separate receivers.
Use the accompanying contract for control cases and expectations.

A separate runner will execute these inputs on memory and SQLite with ample fuel,
publishing and reopening between inputs, both in the ordinary and S1 catalogs.
It will compare each ordered output with the supplied bytes and compare receipts
between backends within each catalog.
