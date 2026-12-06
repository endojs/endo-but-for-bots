# Full-selection Test262 own-method diagnostic

The [Test262 contract](../nodes/test262.md#requirements) requires the pinned, original
harness for release reporting.
The [prototype override decision](../decisions/prototype-overrides.md) keeps the inherited
`Object.prototype.toString` data property nonwritable and nonconfigurable.
The pinned `sta.js` assignment to `Test262Error.prototype.toString` therefore throws before
the ordinary test body starts.

The opt-in `--diagnose-own-method-all` mode checks the same pinned corpus digest, uses the
same profile selector, and executes each selected variant with the existing own-method
diagnostic replacement for `sta.js`.
That replacement defines an own `toString` with the same function body and the writable,
enumerable, and configurable attributes that an assignment would give a newly created
property.
The runner preserves harness order, raw sources, parse-only execution, and all original test
bodies.

Compare diagnostic case IDs with the original report's selected variants for the same
profile and target.
Use diagnostics to investigate body failures, unimplemented behavior, and any remaining
harness failures.
Only the original report supplies release counts.
The [runner instructions](../../conformance/README.md#full-selection-own-method-diagnostic)
describe invocation and exit status.
