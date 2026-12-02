---
id: base-classes-native-cost
kind: registry
target: rust
depends: [script-base-class-abi, sqlite]
affects: [AOT-RESTART-1, METER-SCHEDULE-1]
---

# Native SQLite work for public base classes

Run the [native fixture](../../tests/classes32_cost.rs) from the repository root.

```sh
cargo test -p pigiron --features native-sqlite --test classes32_cost -- --nocapture
```

The fixture compares independent SQLite checkpoints containing either 1 or 1,024 unrelated
guest-created classes, each with its own prototype, instance method, and static method.
A guest array keeps every class reachable, and SQLite counts the distinct constructor,
prototype, and member records after setup.
Each measured delivery uses a newly opened SQLite handle and the installed Script.
The detached method uses `super` after its original property has been deleted.

| Delivery | Profile 32 fuel | Class point reads | Class point writes | SQLite records read | SQLite VM steps |
| --- | ---: | ---: | ---: | ---: | ---: |
| Detached method | 63 | 2 | 0 | 94 | 3,240 |
| Ordinary function | 40 | 0 | 0 | 84 | 3,130 |
| Explicit Construct | 54 | 1 | 0 | 106 | 3,912 |
| Default Construct | 37 | 1 | 0 | 94 | 2,561 |
| Class Call rejection | 62 | 1 | 0 | 75 | 2,294 |
| Failed computed static prototype definition | 83 | 0 | 3 | 105 | 5,732 |

Each row matches across checkpoint sizes, including SQLite bytes and writes during delivery.
All rows report zero SQLite full-scan steps.
The detached method reads its member and constructor companions.
Construct and rejected Call read only the selected constructor companion.
The failed definition stages its constructor, its attempted member, and the abandonment
update to the same constructor.

The larger checkpoint retries every delivery with exactly the fuel measured on the smaller
checkpoint and verifies exhaustion with one unit less.
The failed property case commits the caught TypeError's output at exact fuel and verifies
the abandoned constructor in SQLite.
The later computed key does not run.
