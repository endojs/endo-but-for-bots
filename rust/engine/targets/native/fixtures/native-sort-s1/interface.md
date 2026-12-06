# S1 independent observation interface

Supply a single Rust 2021 module with two functions.
Use the standard library alone and forbid unsafe Rust.
Do not import the engine or depend on its constants.

```rust
pub fn added_raw(count: usize, units: usize) -> u64
pub fn controls(method: &str) -> Vec<(&'static str, String, Vec<u8>)>
```

The first function computes the full new debit above the unchanged schedule
for dense arrays of 64 or 256 primitive Strings, lengths 1, 64 and 4,096.
At each length use two equal-length keys whose last units are 'a' and 'b'.
Repeat b,a starting at index zero.
Use a stable bottom-up binary merge, doubling run width from one.
Derive expected counts independently of any implementation results.
A shorter common prefix with the same lengths and ranks must cost the same.

The second returns a unique short ASCII label, a complete strict Script and
the exact expected byte sequence of one call to the global `emit(new Uint8Array(...))`.
The method parameter is "sort" or "toSorted".
Each control runs in a separate delivery after lockdown in a fresh machine.
Use isolated local bindings and no implicit return-value observations.
Require observable left-to-right String coercion, getter and method order,
stateful repeated conversions, stable equal keys, ordinary coercion fallback,
throwing left and right conversions (including absence of writeback),
a supplied numeric comparator whose result is an object with a coercion hook,
a throwing result conversion, and undefined operands.
Use a small, manually derivable comparison trace per control.
Avoid other assumptions about the host.
A top-level throw that prevents emission fails that control.

## Differential price

S1 adds 16,384 raw units for each comparison dispatch, for each slot moved
(including copying the original values into the second merge buffer and writing
the whole array once per pass), for each UTF-16 unit decoded on either side,
and for each unit pair up to the length of the shorter operand.
There are no other additional charges for these inputs.
The strings already exist before the measurement.
Undefined sorts last without calling a user comparator or coercing an operand.
Check only this differential price, independent of script setup or legacy costs.
