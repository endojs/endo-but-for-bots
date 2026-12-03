---
id: script-binary-views
kind: registry
depends: [language, script-execution, heap-point-records]
affects: [LANG-BINARY-1, HEAP-IDENTITY-1, HEAP-RECORDS-1, METER-NATIVE-1, METER-BOUNDARY-1]
---

# Fixed ArrayBuffer and Uint8Array views

Profile 6 admits fixed, unshared [ArrayBuffer construction][buffer] and
[Uint8Array construction over an existing buffer][view].
The [intrinsic manifest](../nodes/intrinsic-manifest.md) supplies the
shared constructor, prototypes and accessors.
The existing indexed descriptor and byte-output contracts apply to every view.

## Construction and failure order

- `new ArrayBuffer(length, options)` applies ECMAScript `ToIndex` to length.
  For an object options argument, get `maxByteLength` and apply `ToIndex`
  if the result is defined.
  A defined maximum below length throws RangeError.
  A valid resizable request reaches the profile's unsupported-operation boundary.
  Omitted options, primitive options and an undefined maximum select fixed storage.
  Calling the constructor without `new` throws TypeError before conversion.
- `new Uint8Array(buffer, byteOffset, length)` selects the aliasing
  overload by the buffer's internal brand.
  Apply `ToIndex` to byteOffset, then to length if it is defined.
  Perform the range check after both conversions.
  Omitted or undefined length spans the remaining bytes.
  An offset past the end or an explicit extent past the end throws RangeError.
  An empty view at the end is valid.
  The view stores the original buffer identity, byte offset and byte length.
- `ToIndex` truncates toward zero, maps undefined and NaN to zero,
  propagates coercion exceptions, and rejects infinities, negative integers
  and integers above 2^53−1 with RangeError.
  Constructor range errors precede the profile allocation quota.
- The established number, Array and Uint8Array overloads keep their behavior
  and charges, including the independent backing copy for a Uint8Array input.
  The existing Array initializer snapshots the length, reads all selected
  elements and then converts them. An Array getter that shrinks the source
  therefore leaves the resulting view at the original length in profile 6.
  General iterable and array-like initialization, including live standard Array
  iteration and custom iterator dispatch, requires a versioned profile change.
  Profiles 1 through 5 retain their previous constructor surface.

## Work and records

The native constructor charge remains one work credit.
After conversions and semantic validation, a fixed allocation checks the
65,536-byte per-backing-store limit and debits one work credit per started group
of 64 bytes before allocating.
Exceeding the limit produces the `view-bytes` resource outcome.
The charge applies to virtual zero bytes and is independent of storage contents.
An alias constructor creates one view record with no per-byte charge.
It reads the bounded buffer header for bounds and touches no page records.
Indexed access resolves the bounded view and buffer headers and then at most
one 4,096-byte page point for the byte address.
Missing pages represent zeros, and clearing the final nonzero byte deletes the page.
Each independently allocated buffer owns its own page keys.
Page and header encodings remain those of the [point record registry](heap-point-records.md).
The delivery overlay rolls back allocations and writes together with any output
on fuel or resource exhaustion.

## Iterator integration

The [large byte view profile](script-large-byte-views.md) raises the per-backing
allocation limit for newly admitted profile 50 Code.

The [Uint8Array Iteration profile](script-uint8array-iteration.md) applies
the existing fixed-view and live byte semantics to the typed native iterator
providers. Length-tracking views, resizable backing, transfers and detachment
remain open parts of the binary release contract.

## Vectors

- Construct buffers of 64 and 65 bytes from equivalent Scripts.
  The 65-byte case consumes one additional work credit.
  Construct 1-byte and 65,536-byte views over the same buffer and compare fuel.
  Both consume equal work.
  A 65,537-byte allocation reaches the resource outcome.
- Supply an offset greater than the buffer length and a length coercion that throws.
  Observe the original throw.
  Repeat with a negative offset and observe RangeError before the length coercion.
- Keep two overlapping views that cross a page boundary, a copy, and an
  independent zero buffer across a cold checkpoint.
  Mutate through each view and observe the aliases, offsets, copy isolation
  and the untouched zero buffer.
  Compare the resulting bytes and work against native and browser-backed
  checkpoints transferred in both directions.

[buffer]: https://262.ecma-international.org/16.0/index.html#sec-arraybuffer-constructor
[view]: https://262.ecma-international.org/16.0/index.html#sec-initialize-typedarray-from-arraybuffer
