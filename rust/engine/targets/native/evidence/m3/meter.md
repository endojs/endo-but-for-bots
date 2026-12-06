# Native delivery accounting

The VM entry runs trusted prelinked strict code in the standalone consensus Math profile.
The existing U1 execution schedule accounts for program setup, operations, synchronous calls and
runnable promise jobs.
Each input starts with zero raw 16.16 work and its own dispatch phase.
An independent gross counter records positive debits for recovery accounting.
Existing legacy invocation metering and completion rendering are separate entry points.

Fuel checks use the input's settled raw debit shifted right by 16 bits.
Equality fits.
The check that first refuses fuel records its full representable debit.
An overflow leaves the attempted debit absent and keeps the last representable settled total.
Delivery checks happen at the U1 branch, call, native admission and RegExp checkpoints, every
4,096 dispatches measured from input entry, between runnable jobs, before copying an effect, and
before accepting quiescence.
The RegExp matcher uses its incremental work stride rather than the machine's lifetime meter.
Operational cancellation and timeout are polled at these checks without calling an embedding closure.
Private replay may also supply a pre-dispatch allowance.

The provisional-credit sites are async function definition and await, caught native fence throws,
RegExp split, array-iterator wide arguments, proxy prototype validation and nullish object
`valueOf`.
Credit amounts that can span nested guest execution are held at the relevant checks until their
native operation settles.
The async definition reserves its fixed credit before the function allocation.
The caught throw and nullish value paths settle around internal error and frame operations without
an intervening guest call.
Ordinary delivery drains FIFO after a script throw, then clears activation roots at quiescence
without rendering the completion or invoking finalizers.

The fixed-tag `emit` adds `16,384n + 16 + 8 ceil(n/8)` raw units for a validated view of
`n` bytes.
Checks run in fuel, record count, then byte quota order before reservation or copy.
The output quotas are delivery-local and the adapter supplies the remaining group capacity.
The slot ceiling is measured in slots and the chunk ceiling includes its side-storage reservations.
The value stack and weighted reentry depth use their existing VM geometry.
Physical allocation failure has a separate operational result.
The endowment is represented by one sealed global and one internal host row using the existing
snapshot codec.
A lazily attached arena is refused at admission to keep storage faults outside guest execution.

The controls in `ironhorse-vm/tests/native_delivery.rs` cover the straight-line dispatch phase,
the final check, exact-budget acceptance, a long matcher, real credit paths, copy validation,
quota priority, an uncaught throw followed by FIFO jobs, and pending await and finalization states.
The standalone endowment admission currently scans function metadata for incompatible native
endowments.
That scan, linking, heap restoration, and receipt and output validation are outside guest fuel and
need independent recovery bounds.
The trial establishes evidence for these targeted paths.
A release-wide upper bound on the physical work between native checkpoints remains open.
