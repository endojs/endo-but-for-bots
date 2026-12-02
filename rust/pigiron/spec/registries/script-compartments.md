---
id: script-compartments
kind: registry
affects: [REALM-COMPARTMENT-1, REALM-EVALUATE-1, REALM-CAPABILITY-1, REALM-REENTRY-1, REALM-DETERMINISM-1, INTRINSIC-AUTHORITY-1, HEAP-ROOTS-1, METER-NATIVE-1, TURN-QUIESCENCE-1, BROWSER-PARITY-1]
---

# Compartment operations in persistent Scripts

This registry integrates the [realm decision](../decisions/realm-capabilities.md),
[intrinsic manifest](../nodes/intrinsic-manifest.md), and
[Script execution](script-execution.md) contracts for `strict-core-v1`.
Guest code constructs compartments with `Compartment` and accesses a compartment through
its `globalThis` getter and `evaluate(source)` method.
The host installs exact source grants through trusted provisioning.
The guest surface includes no source grant management, module loader methods, constructor or
evaluation options, or runtime compilation.

## Construction

1. Dispatch through the approved constructor identity.
   Its ordinary call path throws `TypeError`.
   Its construction path accepts zero arguments or one argument, with `undefined` equivalent
   to omission.
2. Validate a supplied endowment bag as a non-callable ordinary object with null or shared
   `Object.prototype` as its prototype.
   Inspect its own descriptors, including nonenumerable descriptors, without invoking
   guest accessors, Proxy traps, coercions, or host callbacks.
   Validate each key against the admitted binding names and protected globals.
   Reject symbol keys, accessor descriptors, and values outside the crossing policy.
   Invalid input throws `TypeError` before allocating or installing a child.
3. Allocate a compartment object with the native compartment brand, its private global
   and global environment, its own constructor identity, and an empty grant table.
   Stage these together in the active delivery.
   Install the manifest recipes and copy the given descriptor values by identity into writable,
   enumerable, configurable own global data properties.
   Use definition semantics even for a name matching an inherited property.
   The host provisioning path uses its explicit name-value entries under the same name and
   authority checks, with configuration rejection for invalid inputs.

An obtained constructor can create a new compartment without access to the compartment that
originally exposed it.
Repeated reads of a compartment's initial constructor return the same frozen function.
Each fresh compartment receives a distinct constructor, with a shared `Compartment.prototype`.
The manifest specifies the shared descriptors and the absence of an own `constructor` there.
Native receiver checks examine the actual compartment object.
Inheriting the shared prototype or wrapping a compartment in a Proxy cannot create a branded
receiver.

## Evaluation

1. Check the receiver and exactly one primitive String argument.
   Failure throws `TypeError` before any source lookup or conversion.
   The getter checks the same receiver brand and returns that compartment's global object.
2. Compute the exact source key under the [artifact decision](../decisions/aot-artifact.md).
   Resolve the receiver's grant and verify that the entry resolves to its compiler-established
   artifact binding.
   A missing grant throws `SyntaxError` before declaration instantiation or execution.
   A corrupt persisted grant or its missing or invalid executable bytes uses the engine failure
   channel.
3. Enter an admitted strict Script activation with the receiver's global and global lexical
   environment, its global object as top-level `this`, and the admitted artifact as the active
   script.
   Return or throw its ECMAScript Script completion to the caller.
   When control returns to the caller, its prior environment and active script resume.
   Functions created by the evaluated script resolve globals and captured cells in their home
   environment even when invoked elsewhere.

The nested activation uses the current delivery's overlay, resource limits, fuel, and ordered
runnable queue.
Its synchronous completion does not drain the queue or publish a checkpoint.
Jobs queued by the evaluated script join the isolate queue with their enqueue-time active
script association.
Each job runs with its own callable or continuation authority as the delivery drains to
quiescence.
The [async](script-async.md) and [Promise](script-promises.md) registries specify suspension and
resumption.
The engine charges guest-scalable work for inspecting descriptors, processing names and source,
resolving admitted code, and installing or executing the child state through the versioned
[meter schedule](../nodes/meter.md).
Use logical work units independent of cache hits and adapter latency.
Fuel or resource exhaustion discards the failed delivery, including fresh compartment
identities, declaration writes, enqueued jobs and outputs from that delivery.
Earlier sealed deliveries in the group remain staged under the [turn contract](../nodes/turn.md).

At published quiescence, retain the identities and reachable state of the compartment, its
constructor and global, the bindings and crossed references, and its grants.
A grant keeps its artifact reachable even before the first evaluation.
The runtime-only host restores the exact target-scoped association and verifies the artifact
under the [heap](../nodes/heap.md) and [artifact](../nodes/aot.md) contracts.

## Integration vectors

| Requirements | Setup and action | Observation |
| --- | --- | --- |
| REALM-COMPARTMENT-1, REALM-CAPABILITY-1, INTRINSIC-AUTHORITY-1 | In A create a child B with a null-prototype bag containing a nonenumerable data property referencing an object from A. Create C using a saved B constructor. Read descriptors and try borrowing the getter and evaluator with an ordinary forged or Proxy receiver. | B's endowed property is writable, enumerable and configurable and its value is the original object. B and C have distinct globals, constructors and lexical state. They share the manifest prototypes. C has no copied endowment. A saved constructor and borrowed methods reveal no existing target without a genuine receiver. |
| REALM-CAPABILITY-1, REALM-EVALUATE-1 | Give a Proxy bag a trap that increments a counter. Attempt child construction with that bag, then call a genuine child's evaluator with an object whose string conversion increments the same counter. | Both operations throw `TypeError`. The counter is unchanged. Neither path creates a compartment or starts evaluation. |
| REALM-REENTRY-1, TURN-QUIESCENCE-1 | A evaluates an admitted B Script that writes an own global, then throws a previously endowed reference. A catches the exact value and evaluates a second admitted Script in B that reads the write. | The throw propagates as an ordinary guest completion and the write remains visible in the delivery. A resumes with its own lexical and global authority. |
| REALM-EVALUATE-1, HEAP-ROOTS-1, BROWSER-PARITY-1 | Publish B and a sibling C. Have the host grant B a never-run artifact with CRLF line endings that records its top-level receiver, declares a global lexical and returns a closure over it. Transfer or reopen the checkpoint in a fresh runtime-only browser instance. Call the saved shared method with B and then C as receiver. Try the LF variant for B. Call the returned closure from A. Repeat transfer in reverse and compare with an uninterrupted native control. | Only the exact grant in B executes. Its strict top-level receiver is B's global. Its lexical is absent from B's global object and the closure reads the B lexical from A. C and the variant throw `SyntaxError` before declaration instantiation. Reference probes, outputs, frontier and fuel agree across runs. |
| REALM-REENTRY-1, REALM-DETERMINISM-1, TURN-QUIESCENCE-1, METER-NATIVE-1, BROWSER-PARITY-1 | A queues a reaction, evaluates in B, then queues another reaction after the call returns. B queues a reaction and leaves an async function awaiting an unresolved explicitly granted Promise. The queued A and B callbacks use their home globals. With an earlier sealed delivery in the same group, delay a cold grant or artifact read during nested evaluation and use one unit less than the successful control requires. Retry with the control budget, publish, reopen and deliver the awaited settlement. | The delayed read permits no guest work to overtake it. On success the three runnable reactions run only after A's stack empties, in A/B/A order. Exhaustion preserves the earlier sealed input and discards the entire failed delivery's compartment changes, jobs and outputs. The retry and uninterrupted control produce the same logical outputs and fuel. The later continuation uses B's home and the settlement delivery's budget. |

## Persistent compartment records

The following additive points are defined in bindings checkpoint format 5.
All IDs in these points are eight-byte unsigned big-endian words.
The existing value encodings, root keys, and object kind encodings keep their meanings.

| Namespace | Key | Record |
| --- | --- | --- |
| Allocation | ASCII `script-compartment` | Last guest compartment number, with absence denoting no prior allocation |
| Root | ASCII `script-guest/` and the compartment number | The branded receiver object ID |
| Heap | Byte 14 and the receiver object ID | Version byte 1, compartment number, and global object ID |
| Heap | Byte 15 and the constructor object ID | Version byte 1 |
| Execution | ASCII `admit-guest:`, the compartment number, and the 32-byte exact source digest | The 32-byte admitted code identity |

A guest compartment uses the existing ordinary object kind, with its receiver brand stored
in the Heap point above.
Its constructor uses the existing Function kind and carries only the constructor marker.
The marker has no link to a compartment, a global, or an admission point.
The initial bindings use the existing descriptor points, including the frozen constructor
and its three own data properties.
The receiver record, guest root index, existing compartment global root, and existing global
identity flag must agree.
Malformed or inconsistent authority records fail through the engine channel.
The guest admission namespace is separate from legacy numeric admissions, including legacy
admissions written before a target with that number existed.

Guest compartment numbers descend from the maximum unsigned 64-bit number, skipping numbers
with an existing compartment global root.
The counter, receiver, constructor, global, and indexes are staged in the active delivery.
Each candidate probe consumes one fuel unit.
Construction also consumes one fuel unit per installed manifest binding, one unit per initial
constructor descriptor, and one unit each for the persistent receiver, constructor, and global
allocations.
Installing each copied endowment consumes one unit in addition to its validation cost.
The descriptor traversal and guest argument validation debit their own work before installation.

At a trusted administrative safe point, the host names an existing compartment and an own data
binding of its global containing the guest receiver.
An inherited property or accessor cannot supply the target.
The host checks the persisted receiver brand and its indexes before installing an exact grant.
The installed grant is scoped to that validated receiver's compartment.

New readers continue to accept existing format 5 checkpoints with none of these points.
Previously published host compartments retain their stored global descriptors.
Earlier readers can carry the added points in logical checkpoint transfer but lack their
execution semantics.
Use a reader implementing this registry for execution or provisioning of a checkpoint
containing these records.
