---
affects:
  - IH-RECOVERY-IDLE-1
---

# Writes caused by observing supervisor status

For [IH-RECOVERY-IDLE-1](../nodes/worker-checkpoint-recovery.md), distinguish
the daemon's local inspection from the cost of reaching it through the control
socket.
Each endpoint of a [passive observation](worker-device-write-vectors.md#passive-service-windows)
uses two cached status requests around a file metadata lookup.
A gap between two windows therefore includes four status requests.
A worker can stay asleep while the hub persists routing changes.

## Controlled comparison

Start the normal supervisor with the native control adapter, filesystem store,
release worker and ordinary bundles on a fresh Linux guest volume.
Wait for all workers to sleep and all pending operations to settle.
Use the same default workspace and local control client as the command line.
In one trial, obtain four status responses with four separate connections.
In the other, use one new connection for all four requests.
Close every client and wait for closure inside the trial.
Run both orders on the same supervisor, with a no-request control at each end.
Leave a common interval for work triggered by closing the connection.
Reject activity during the final settling interval.
Verify the same sleeping workers, journal positions, publication metadata and
timings on every status response, including a final check outside the trials.
Do not emit the raw response.

Count successful atomic replacements and appends by destination, with the
UTF-8 bytes submitted to the store.
Separate the hub, worker journals, worker metadata and remaining paths.
Report writes outside the measured calls separately.
Use the [guest counter protocol](worker-device-write-vectors.md#accounting)
to record sectors, writes, flushes and elapsed time.
The guest may drain writes at the measurement boundaries.
A passive sampler on the target service must never do this.
Report the change in actual volume writes separately from the change in hub
submissions.
Do not treat the entire volume delta as hub file contents.

A measurement change must preserve the two status responses bracketing each
lookup, the original order of observations, the generation and device checks,
and the ability to omit an uncertain size.
A reduction in connection overhead does not justify changing when the hub saves
routing state or which messages survive a crash.
This comparison cannot quantify writes on a deployment with a different store.

## Connection lifetime in the passive sampler

When the local comparison shows fewer hub saves and fewer volume writes in both
orders, use one control connection per passive window for the four status calls.
Connect only after identifying the listening supervisor.
Make the same default-workspace status request as the local CLI.
Open before the first pair of status reads and close after the last pair.
Preserve the existing per-operation deadline.
Release the connection on rejection, timeout, or a changed supervisor.
Do not reconnect mid-window or send a guest request to keep the connection open.

Exercise this path in the isolated workspace wake and sleep comparison.
Require the same four observations and the same worker and journal transitions.
Keep the change to observed writes in the gaps separate from any effect on the
windows themselves.
Connection reuse cannot eliminate the hub's per-request work.
