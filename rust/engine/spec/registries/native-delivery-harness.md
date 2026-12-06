# Experimental native delivery check interface

Write a standalone Rust module checks.rs comprising strict JS fixture strings and
independent black-box assertions using this exact trait (include it and types in your file).
The harness supplies a fresh backend seeded at frontier 0 with no committed output.
It precompiles the full set of named script entries from your list before any execution.
Limit to ASCII entry names. JS syntax is strict Script, one global per machine.
The only endowed primitive is emit with tag 7.
No exceptions cross the interface. Observe guest state by emitting bytes on later inputs.
Use globalThis fields for durable state. As a failed assertion via JS throw is itself
a successful input, use explicit markers to witness bad observations.
Return only the Rust module. No dependencies beyond std.
Use these public types with Debug, Clone, PartialEq, Eq.
```rust
pub type Scripts = Vec<(&'static str, &'static str)>;
pub struct State { pub frontier:u64, pub transaction:Vec<u8>, pub pending: Vec<(String,u32,Vec<u8>)> }
pub enum ResultOfInput { Staged {raw:u64, whole:u64, remaining:u64}, Fuel, Quota, Rejected }
pub trait Harness {
 fn input(&mut self, ordinal:u64, name:&str, fuel:u64) -> ResultOfInput;
 fn publish(&mut self, transaction:&[u8]);
 fn abort(&mut self);
 fn reopen(&mut self);
 fn state(&mut self) -> State; // durable only
}
pub fn scripts() -> Scripts;
pub fn prefix_rollback(h: &mut impl Harness);
pub fn jobs_and_effects(h: &mut impl Harness);
```
Use P1 prefix, B-only retry, Q1, E1, and C1 as applicable for these functions.
Each function gets a fresh backend; use a funded probe followed by abort to measure a
finite receipt for one-short replay and test exact success. Derive expected logical
outputs independently. Ordinary quotas are ample. Do not assume dynamic evaluation,
shared memory, additional diagnostics or access to provisional records.
Separate checks will handle internal fuel pins, store fault injection and limits.
