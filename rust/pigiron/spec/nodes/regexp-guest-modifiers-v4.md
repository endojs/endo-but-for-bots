---
id: regexp-guest-modifiers-v4
kind: behaviour
target: rust
world: open
prefix: REGUESTSCOPE
depends: [object-enumeration-guest-family, regexp-frontend-modifiers-v4, regexp-matcher-modifiers-v4, regexp-profile, intrinsic-manifest-v30]
sources: [upstream:ecma262-regexp-modifier-grammar, upstream:ecma262-regexp-modifier-early-errors, upstream:ecma262-regexp-compile, upstream:ecma262-regexp-construction, upstream:ecma262-regexp-execution, upstream:test262-interpretation]
---

# Native guest scoped RegExp

## Contract

Admit scoped `i`, `m` and `s` modifier groups in the opt-in native base
[Script profile 64](../registries/regexp-scoped-native64.md).
Use the [Script RegExp ABI](../registries/script-regexp.md), including its inherited
[Unicode property integration](../registries/script-regexp-unicode-properties.md).
The successor extends profile 63 only in RegExp admission and the corresponding
matcher behavior and work.
The profile selection applies equally to existing and newly admitted patterns.

## Requirements

- **REGUESTSCOPE-PROFILE-1** Explicitly provision the candidate on an empty native
  base lineage or reopen the exact persisted tuple.
  Authenticate the checkpoint format, fuel schedule, manifest and Script profile
  before accessing profile-sensitive state.
  Bind source authentication, grants and Code to the exact Script profile.
  Reject substitutions in either direction between the candidate and retained
  profiles, including artifacts without a RegExp.
  Retain the same v30 manifest, global recipes and canonical intrinsic identities as
  profile 63. Preserve default routing and every existing base and consumer route.
  Candidate consumer invocation, browser execution and typed transfer remain closed.
- **REGUESTSCOPE-SELECT-1** Route through the scoped frontend and scoped matcher
  together at every candidate admission or reconstruction boundary.
  Use the inherited Unicode 16 identifier, case and property providers.
  Keep each retained profile on its current pair.
  Feed original UTF-16 source and flags through admission, project terms once, and
  build the matching program before accepting the pattern.
  Keep the admitted data alive through the build.
  Use the inherited error classes for proven invalid syntax, unchecked or deferred
  syntax, administrative limits and internal invariant failures.
- **REGUESTSCOPE-LITERAL-1** Select the slash goal from Script grammar and use the
  scoped frontend's scanner on the exact source suffix.
  Keep exact UTF-16 literal body and flag slices and the inherited adjacent flag
  escape check. Admit and compile every reached literal during ingestion, including
  those in dead code and dormant functions.
  Keep opcode `8c`, immediate framing and existing Code bounds.
  During whole-artifact verification rescan the synthetic token and check the exact
  delimiter spans before admission, projection and build, including for unreachable
  instructions. Preserve verifier error classification and reject branch, handler
  and resume targets inside the immediate. Dispatch the verified instruction by
  allocating a fresh RegExp with inherited lastIndex state and original fields.
  Dispatch incurs allocation and staging work without any frontend or matcher event.
- **REGUESTSCOPE-CALL-1** Preserve inherited IsRegExp, branded existing source and
  flag selection, call versus construct, newTarget prototype selection, and ordered
  coercion. Admit the exact converted strings without literal scanning.
  A proven invalid modifier body throws guest SyntaxError where construction reaches
  admission. An unchecked or deferred result takes the established unsupported stop,
  and a resource or store failure takes the established delivery stop.
  A caught guest error keeps prior observable effects, including nested successful
  allocations, and the incomplete private RegExp remains unreachable.
- **REGUESTSCOPE-EXEC-1** Keep public source spelling and global flag getters,
  inherited exec/test dispatch, input conversion and lastIndex Get, ToLength and Set
  order. Reconstruct through the selected pair and use its prepared input and attempts
  in the inherited eligible probe order.
  Scope changes only lexical flags as specified by the leaves. The effective flag at
  a predicate, anchor, dot or numeric reference governs that operation.
  Retain original capture spans across scope changes and the inherited projection
  of full matches, captures and `d` indices into input UTF-16.
  Retain the incumbent handling of interior Unicode starts.
- **REGUESTSCOPE-STATE-1** Keep the three existing branded RegExp points and ordinary
  lastIndex descriptor, including the original source and original flag order.
  Keep compiled state and scope options in transient work.
  Confirm exact tuples at reopen and publication. Verify new or changed source/flag
  pairs through the authenticated profile before publication, with inherited
  descriptor, owner, companion and frontier checks.
  An unchanged pair on lastIndex-only publication needs no new trusted compile.
  Check the native validation proof in the head snapshot and retain bounded cold
  open and changed-owner work. The existing logical transfer admission rejects the
  unassigned candidate format. Retain validation through the originating profile
  for admitted historical images.
- **REGUESTSCOPE-WORK-1** Apply the [work schedule](../registries/regexp-scoped-native64.md#work-schedule).
  Settle each reached event once before its work, including when a later phase fails.
  Preserve the exact remaining grant and first stop for warm execution and replay.
  Use inherited atomic rollback for administrative stops, including guest mutations,
  lastIndex, allocation frontier, outputs and store validation state.
- **REGUESTSCOPE-QUAL-1** Qualify the exact selected leaves and exercise the native
  source, Code, constructor, exec and store entry points using the
  [qualification vectors](../registries/regexp-scoped-native64.md#qualification).
  Run and account for the pinned original scoped modifier cases and retained RegExp
  regressions before recording any support.

## Vectors

Use the [native base vectors](../registries/regexp-scoped-native64.md#qualification)
and the [shared scope witnesses](../registries/regexp-scoped-modifiers.md#integration-witnesses).

## Decisions

The [native integration decision](../decisions/regexp-scoped-native-integration.md)
fixes the profile and compatibility boundary.

## Open questions

None for the native development tuple.
