---
id: browser
kind: behaviour
depends: [aot, heap, realm, store, turn]
---

# Browser WebAssembly execution

## Contract

A browser embedding loads the Rust VM compiled to WebAssembly, installs verified portable
artifacts, supplies ordered deliveries and provides a backing store.
The host may implement storage asynchronously.
The dispatcher resumes the same pending engine operation when its storage result arrives.
Guest Promise scheduling follows the delivery queue.

```ts
export interface BrowserParityObservation {
  readonly orderedSyscalls: readonly string[];
  readonly consumedFuel: bigint;
  readonly frontier: string;
}
```

The strings in a parity observation identify canonical test records.
Compare guest-observable identity, descriptors and continuation state by executing guest probes.

## Requirements

- **BROWSER-EXECUTE-1** — Run the core and portable artifact verifier in a browser WebAssembly
  instance with the native SQLite feature disabled.
  Guest code obtains authority through its compartment and explicit endowments.
  Browser globals, the host clock, network, and storage callbacks are outside that authority.
- **BROWSER-STORE-1** — A browser store supports point access, private staging, rollback and
  atomic publication through the same logical interface as the native store.
  Delaying an adapter response can delay execution in real time.
  It preserves guest job order, quiescence, syscall order, charged fuel and rollback behavior.
- **BROWSER-PARITY-1** — Given identical versioned artifacts, logical checkpoint, inputs,
  budgets and checkpoint publication decisions, native and browser instances produce the same guest observations and logical outputs.
  An embedding can transfer a compatible logical checkpoint between the two targets.
  Transport and physical store layout belong to the adapter.

## Vectors

- **BROWSER-EXECUTE-1** — Instantiate the compiled module in a real browser with a clean
  compartment and execute an admitted artifact.
  Probe for ambient browser authority and observe the same absent bindings as on native.
- **BROWSER-STORE-1** — Suspend a browser storage read while a guest reaction is queued.
  Complete the read and compare the trace with an immediately satisfied read.
  Repeat with one unit too little fuel and confirm both discard precisely the active delivery.
- **BROWSER-PARITY-1** — Persist a pending await, two overlapping views and a shared closure.
  Reopen the logical checkpoint in a fresh browser instance, deliver the settlement and
  compare reference equality, indexed byte writes, syscall sequence and fuel with an uninterrupted
  native control. Repeat with the direction of checkpoint transfer reversed.

The [persistent Script compartment vectors](../registries/script-compartments.md#integration-vectors)
exercise guest-created compartments and target-scoped grants after browser checkpoint transfer.

## Decisions

- [Native and browser execution](../decisions/project-charter.md)
- [SQLite dependency boundary](../decisions/dependency-safety.md)
- [Atomic publication](../decisions/commit-boundary.md)

## Open questions

The embedding selects its storage implementation.
Its crash guarantees and the fixture used to demonstrate them must be recorded with the evidence.
The [browser checkpoint registry](../registries/browser-checkpoint.md) specifies the
IndexedDB prototype and its ordinary wake, delayed read, publication and transfer fixtures.
