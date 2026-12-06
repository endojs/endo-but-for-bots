# M5 native artifact and restart vectors

The driver publishes through the native consumer and reads complete durable tuples.
Record the exact engine build, artifact and compatibility tuple and raw receipt observations.
Compile fixtures outside the runtime process.
Keep source and compiler unavailable to the reopen process, apart from source strings encoded
as ordinary guest data for the admitted compartment mapping.
Use fresh stores for variants that compare commits.
Use the [wire packet](native-aot-trial-packet.md) and
[process harness](native-code-restart-harness.md).

## A1. Independent portable format

- Lower a strict constant Script, a captured-cell closure and an async function with a
  handler and two awaits. Check independently encoded golden bytes and entry metadata
  against two clean builds. Execute each with admitted imports and symbol linkage.
- Include negative zero, a canonical NaN where supported, and a string containing an
  isolated surrogate. Distinguish exact source strings differing only in line endings or
  UTF-16 units. Compare first and repeated linkage with different warm symbol tables.
- Independently vary envelope length, version, feature bit, canonical record encoding,
  table count, entry range, operand class, branch boundary, capture layout, stack join,
  handler depth and suspend cursor. Include an invalid callable that the good entry would
  never call. Accept exact verifier ceilings and refuse the next unit before excess work
  or allocation. Distinguish errors without running code or changing the live machine.

## A2. Source and compartment authority

- Prepare two guest-created compartments with different globals and a known strict Script
  that reads its home global. Grant it for the first compartment and expect its marker.
  Invoke from the second compartment with the same exact source and require refusal.
  Grant the second compartment separately and expect its own marker.
- Substitute one changed source unit, goal, strictness, lexical context, grant target,
  compatible-but-different artifact or entry. Copy the correct source digest into
  different verified bytes and require mapping mismatch. Reopen with a missing grant
  and repeat with the intended trusted authority.
- Probe all enabled source-string entry points and constructor aliases. Keep any guest
  argument-evaluation marker distinct from execution of the requested source.
  For a rejected trusted input require unchanged staged state and frontier.
  For refusal inside an admitted guest delivery, verify the specified error and ordinary
  surrounding completion effects. Check reflection against the selected policy.

## R1. Combined compartment, closure and await

- Create a child compartment with home marker 7 and keep a parent marker 90.
  In child code make two factory instances with initial cell zero.
  Export increment and read closures for the first cell and a read closure for the
  second. Retain the first increment under a second parent binding and check identity.
  Invoke from the parent, then check that the first cell reads 1, the second reads 0,
  and both retain child home marker 7. Invoke a parent observation afterward and
  require its marker 90.
- In the same child retain a pending Promise and both resolver functions.
  Start a child async function sharing the first cell and entering a try, catch and
  finally before suspension. Retain its original result Promise through two aliases.
  Register a reaction before publication. Confirm the pending await and result stay
  pending in the absence of a settlement input. Prove publication refuses at an active
  probe and at a between-job probe with more jobs pending.
- In a later input, queue a marker job before settlement and another after direct
  fulfillment or rejection. The resumed frame increments the first cell to 2.
  On fulfillment emit 11, then emit 13 in finally and return 21.
  On rejection emit 12 from catch, then emit 13 in finally and return 22.
  The preattached result reaction emits that result. For the chosen fixture with one
  settlement reaction and no adoption in this arm, expect [1, 11, 13, 2, 21] and
  [1, 12, 13, 2, 22], where 1 and 2 denote the surrounding job markers.
  Require the isolated cell to stay at 0 and both result aliases to remain identical.
  Add a nested reaction to the frame and derive its FIFO position from enqueue order.
- Compare uninterrupted and new-process SQLite runs with an in-process new-machine
  memory-store run as a reference. Perform another reopen and then a real guest read,
  rather than comparing serialized rows alone. In independently repaired-checksum
  fixtures corrupt exactly one artifact identity, callable entry, cursor, local
  shape, handler or Promise reference. Require a validation refusal and no writes.

## R2. Promise and Proxy edge cases

- Read a Promise constructor getter once for each applicable await. Include a getter
  that throws and check it reaches catch at the await. Retain its trace across a later
  suspension and repeat the corresponding inherited vectors cold and warm.
  Resolve a retained pending Promise with another pending Promise or thenable.
  Settle the adopted value in a separate delivery, including rejection and a second
  resolver call. Require the standard settlement guard, original result identity and
  exact reaction order. Compare against the cold and warm uninterrupted traces.
- Carry live callable and constructible proxies, a live nonconstructible proxy and a
  revoked callable/constructible proxy through the same checkpoint. Check typeof,
  call, construct, revocation by a prototype read, and a chain with a revoked target.
  Preserve brand and exception behavior from the inherited controls. Compare first
  touch and warmed capability lookups, restart receipts and logical checkpoint identity.

### R2-proxy-and-adoption cases

- In the child with home 7, use a callable-only arrow proxy whose apply trap emits 31.
  Parent call observes [31, 7]. Parent construct observes a TypeError marker 32 and
  no construct trap. Load the same callable cold and warm, with the parent home 90.
- Use a distinct callable/constructible proxy over an ordinary function returning home on
  call and setting an instance home on construction. Apply emits 33 and construct emits
  34. The construct trap uses the underlying target as newTarget to keep this trace
  independent of prototype reads. Parent observations are [33, 7] and [34, 7].
- Use a revoked callable/constructible proxy. Emit 35 if typeof is function, 36 on call
  TypeError and 37 on construction TypeError. Both cold and warm runs emit [35, 36, 37]
  with no trap. Apply the inherited revocation-during-prototype-read case separately
  and retain the same exact trap ordering and TypeError across process boundaries.
- Add an adoption arm for a Promise settled through an unresolved second Promise.
  Its first resolver invocation freezes settlement. A second invocation with an
  independent plain value cannot settle it. After independently fulfilling or rejecting
  the adopted Promise, the original reaction emits 41 or 42 exactly once. Before that
  delivery, require zero reaction effects. A separately resolved thenable emits 43 from
  its then job before the original fulfillment reaction emits 41. Derive the exact
  await, adoption and Promise job debit observations independently.

## F1. Accounting, recovery and compatibility

- Independently derive raw charges and debit checks for setup, mapped child execution,
  fulfillment, rejection, Promise adoption, callbacks and proxy operations.
  Use the same fixture with sufficient budget, the exact successful whole receipt,
  and one whole unit below it where the receipt is positive. Compare per-input raw
  debit, whole receipt, remaining fuel, first failed check, logical state and effects.
- Stage a successful input A ahead of B, where B settles an await and fails in a
  resumed job. Verify no output or settlement from B escapes and retry only B with a
  fresh budget. Compare private replay with the original budgets and effect suppression.
  Include cold and warm restore, memory and SQLite, altered physical I/O latency,
  and each declared maintenance schedule. Compare the uninterrupted successful B
  receipt with the rebuilt and resumed variants. Preserve the inherited M3 crash and
  ambiguity checks on the new tuple.
- Open a historical store on its declared path. Reject an unsupported tuple and a
  separately corrupted supported tuple before durable writes. If claiming migration,
  interrupt each conversion phase and reopen twice. Verify the original path remains
  readable and conversion never admits a partial format. Keep legacy source compiler
  and meter tests as controls.

## A0 and R3. Frozen trial cases

- **A0-literal-wire** uses the hand-authored fixture for one successful decode and canonical
  round trip. Refuse the separately supplied trailing-byte mutation. Use two independently
  compiled strict Script artifacts for compiler reproducibility.
- **A1-opts-and-early-error** compiles strict Script text
  `globalThis.sentinel = 42; function f(a, a) {}` and an independent excluded-goal case
  `globalThis.sentinel = 42; import("trial:missing");`.
  Require refusal by the offline compiler or its profile admission wrapper, zero artifact
  or mapping publication and zero guest writes. Start the trial loader digest and scope
  ledger from this closed set rather than treating an unknown opcode as accepted.
- **A1-frame-shapes** independently varies an in-range capture slot visible only in the
  wrong lexical scope, an instruction boundary with no suspension successor, a legal
  suspension cursor for the wrong pending reaction, and the correct suspension with an
  incompatible operand, handler or pending completion. Use the prospective true artifact
  bytes with internally consistent enclosing checksums for each single-field negative arm.
- **A2-loader-only** starts from the pinned dependency inventory, reopens in a source-free
  process, executes the exact authorized mapping and denies defaults, wrong grants and
  reflected source extraction. Preserve one test for each Function-family constructor
  alias, non-String eval pass-through, wrong-compartment same-source and no host fallback.
- **R3-pending-finally** uses the exact generated combined-inputs.json fixture.
  The seed emits one record [1, 1, 0, 7, 90, 1].
  The fulfillment branch returns 21 and the rejection branch throws 22 after the first
  gate. Before the completion leaves, finally emits 13 and suspends on its pending pause.
  Stage A with effect 41 before B. Compare the fulfillment delivery's single-byte records
  [1, 11, 13, 2, 14] and the rejection delivery's [1, 12, 13, 2, 14].
  Commit and reopen with the pending return or throw. The finish input emits
  [3, 15, 4, 21] or [3, 15, 4, 22] as separate records.
  Reopen again and expect one observation record [2, 0, 7, 90, 1, 1].
  After that reopen, the separately pregranted exact home probe emits [7, 1],
  measuring child 1's marker and child 2's EvalError respectively.
  Use R1 as a control without the second suspension.
- **R3-verified-bytes** compares absent optional executable cache (rebuild and succeed),
  absent required immutable bytes (refuse) and different cache bytes (refuse).
  Keep artifact and layout metadata unchanged while recomputing the enclosing row checksums
  for the cache substitution. No affected artifact or frame handle becomes usable.
- **R3-cold-body** inserts an unrelated cold artifact and durable Map entry body beside the
  relevant closure and frame. Prove no body fetch through close. Exercise each required
  edge of the integrated trace inventory, including capture aliasing and independent cell.
  Make the cold artifact missing or malformed, require open to succeed and first request
  for that artifact to refuse. Independently corrupt required metadata and require open
  to refuse before publishing a handle.
- **F1-inverse-compatibility** runs both wrong-reader directions with read-only comparison
  across unsupported version and known-format corruption. Reopen the unmodified store
  under its own reader and repeat a real guest observation. Identify legacy worker,
  store tuple and build digest explicitly.
- **F1-crash-matrix** covers process exit before commit, loss of the local commit reply,
  stable pending output IDs on repeated reopen, consumer-recorded disposition and the
  torn tuple control on the integrated new tuple.
  **F1-resume-job-short** uses the frozen 4,096-iteration loop
  with the independently derived interior check and verifies B-only retry from A's prefix.
