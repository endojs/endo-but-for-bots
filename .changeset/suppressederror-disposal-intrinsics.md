---
'ses': patch
'@endo/pass-style': patch
'@endo/marshal': patch
---

`lockdown` now permits, freezes and shares the explicit resource management intrinsics: `SuppressedError`, `DisposableStack`, `AsyncDisposableStack`, `Symbol.dispose`, `Symbol.asyncDispose` and the iterator dispose methods. Before, on an engine with explicit resource management (such as Node 24), an engine-made `SuppressedError`, thrown by a `using` block or `DisposableStack` when two disposers throw, carried an unfrozen constructor whose prototype was the platform's original `Error`, so code in any compartment that caught one could reach `Error.captureStackTrace` and a writable `Error.stackTraceLimit`. Fixes #2428.

`makeError` accepts `error` and `suppressed`, makes a `SuppressedError`, and keeps `cause`, `errors`, `error` and `suppressed` on any error the constructor does not set them on. The causal console shows a `SuppressedError`'s `error` and `suppressed`. `@endo/pass-style` passes a `SuppressedError` with its `error` and `suppressed`, each a passable error or `undefined` (as a `SuppressedError` made or unmarshalled without them has), and `@endo/marshal` unmarshals them; it does not yet marshal them, nor `cause` and `errors`, until every counterparty tolerates them.
