---
id: json-parse-native
kind: registry
target: rust
depends: [json-guest-family, json-text-parser, json-stringify-native]
affects: [JSON-PARSE-1, JSON-REVIVER-1, JSON-WORK-1, JSON-RESTART-1]
---

# Native JSON.parse work

Profile 61 uses the [UTF-16 text parser](../nodes/json-text-parser.md) twice.
Coerce the input to String once with guest semantics.
Validate the entire String before allocating any guest container, defining any property,
or running a reviver. This keeps a caught syntax error from leaving unreachable partial
containers in the persistent heap. The second pass materializes directly from the same
immutable text. No decoded tree or Script artifact is needed.

## Parsing and materialization

Both passes debit the text parser's exact work from the active delivery.
Each opened container counts once against the [shared native limits](json-stringify-native.md)
and costs one frame debit on opening and one on closing in each pass.
In the validation pass, available framing is the lesser of the remaining 256-frame
allowance and the number of 128-byte frame records that fit the remaining live bytes.
Count opens and closes to find the exact maximum active depth of this valid input.
If either allowance prevents the next open, report the frame limit first if both bind.
EOF, separators and root bookkeeping use no extra frame slots.
A standalone valid text nested 256 containers deep fits a fresh VM.

Allocate the second-pass stack against that known maximum before materialization.
Reserve 128 logical bytes per such slot, including the parser and materializer frame
bookkeeping. There is no guest reentry during materialization.
Release these reservations before looking up whether the reviver is callable.
A pending decoded member name additionally retains its two bytes per unit and its
32-byte key entry until its value is attached.
Check the String limit, aggregate byte limit and key allowances before copying a token.
Debit the leaf's escape decoding charge when required. Debit ceil(units / 64) for a
separate copy, including copying a borrowed unescaped token into a guest String.
Transfer an already decoded owned buffer by move.
An input String or materialized String result held outside a frame's fixed bookkeeping
counts its full canonical encoded width. Release the input before walking the reviver.

For each Number use the exact validated ASCII decimal lexeme and the runtime's
deterministic decimal-to-binary64 conversion. Reserve one scratch byte per input unit
and debit its width once before copying to ASCII and once before parsing the digits.
Use signed overflow, underflow and zero from that conversion.
Debit one for each guest Object or Array allocation, and one before each own
data-property definition. Use the ordinary creation path, including its String and
BigInt write charges, without invoking an inherited setter.
For an Array, debit one before synthesizing its decimal index key.
For a repeated decoded object name, replace its value in its original position.
The same work and byte allowances govern every occurrence.

## Reviver walk

Run the callable check after materialization, debiting one before the ordinary test.
A callable reviver gets a new root holder and its empty-string data property, one
credit each plus ordinary definition costs. For each visited property debit one for
the visit and use the same metered live Get and result transfer as stringify.
Hold the value captured at this Get through the completion of its descendants.
The visit key remains accounted through the callback and the parent write-back.
Enumerate an object's enumerable own String keys once at entry using the shared
pre-copy snapshot and tariffs. Release each finished key. For an Array capture length
once, debit one before synthesizing each decimal key, and select even absent indices.
Use one frame open and one frame close credit per visited container and the normal
JSON call debit before invoking a reviver. The callback receives its original captured
value even when an earlier callback has changed its holder's property.

For each completed child debit one before attempting Delete or CreateDataProperty,
including when the operation returns false. A conversion or getter that throws
propagates its actual exception. Hold the captured keys, values and remaining frames
across guest reentry. The root return value transfers out when the activation completes.
Repeated object identities introduced by a reviver follow the newly observed properties
and run up against the same shared frame, fuel and byte bounds as any other traversal.

## Qualification

Compare an invalid trailing token with a valid prefix using a counting backing store.
Check syntax and zero materializer writes after coercion, no reviver calls and the
same published state after discard. Exercise the depth and String boundaries, duplicate
decoded names, lone surrogate keys and values, decimal halfway cases, negative zero,
a sparse Array produced by deleting during revival, and a callback installing a getter
on a sibling. Exercise both ordinary write rejection and a throwing numeric conversion
on a typed view introduced during the walk. Compare exact and one-short native replay
and the return value and effect order on both sides of a checkpoint restart.
