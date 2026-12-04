---
id: array-search-native65-admission
kind: decision
status: convention
affects: [ARRSEARCH65-PROFILE-1, ARRSEARCH65-SHAPE-1, ARRSEARCH65-CALL-1, ARRSEARCH65-WORK-1, ARRSEARCH65-STATE-1, ARRSEARCH65-QUAL-1, INTRINSIC-ARRSEARCH-ID-1, INTRINSIC-ARRSEARCH-LIFT-1, INTRINSIC-ARRSEARCH-GRAPH-1, INTRINSIC-ARRSEARCH-ARRAY-1, INTRINSIC-ARRSEARCH-METHOD-1, INTRINSIC-ARRSEARCH-QUERY-1, INTRINSIC-ARRSEARCH-GLOBALS-1, INTRINSIC-ARRSEARCH-PROTECT-1]
sources: [upstream:ecma262-array-forward-search, upstream:ecma262-array-backward-search, upstream:hardenedjs]
---

# Explicit native tuple for Array search

## Decision

Reserve profile 65 as an opt-in native base successor to profile 64. Open guest
access extends the locked Array prototype through a separately generated v31
manifest and the existing ordinary call boundary. Insert the new String keys
within the ordered method segment of Array.prototype and retain every prior
relative key order. All earlier equivalence classes of intrinsic references,
including aliases, survive the revision.

Use the accepted Array search requirement set, with profile 64 as the immediate
control and profile 63 as a historical accounting control. Select the same
scoped RegExp integration as 64. Qualify the candidate only on explicit native
memory and base SQLite, including fresh-process reopen. The [profile node](../nodes/array-search-native65.md) fixes tuple authentication
and qualification.

## Alternatives

Reusing 64 would give previously authenticated artifacts and lineages new
observable methods and a different set of legal persistent native references.
An ambient change to the default would broaden deployment without qualification.
