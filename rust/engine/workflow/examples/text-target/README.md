# The text target (an example)

A target small enough to read in one sitting: units whose implementation is plain
text, checked line by line. It is the worked example of `../../WRITING-TARGETS.md`
and the target the tool's own tests (`../../tools/check/`) drive the core with, so
the core's tests run with no other target present.

- `target.ts`: the module a project names in `spec/config.json`
  (`"targets": { "text": "<path>/target.ts" }`). Its default export is the factory
  of `../../tools/target-api.ts`; it imports nothing of the tool at run time (only
  types) and receives the services it needs through `host`.
- `run.ts`: the checker, run in a process of its own under the tool's supervisor.
- `constraints/text.md`: its constraint library (TXT-1).

A unit of this target:

| Part | Form |
|---|---|
| implementation | `gen/<id>/*.txt` (outside `check/`) |
| implementation citation | a line `req: ID, ID` |
| none-citation | a line `req-none: ID — why`, in `main.txt` only |
| checks | `gen/<id>/check/*.checks`, one per line: `ID[, ID]: contains <text>`, `ID[, ID]: lacks <text>`, `ID[, ID]: has <text>` (a line equal to it) or `ID[, ID]: agrees <text>` (at least two lines start with it, all the same), over the unit's implementation and that of the units it depends on |
| skipped check | `skip ID: ...` |
| `stop` line | the checks after it never run (`not-run`) |

An in-place unit (a node with `code:`, `../../README.md`, "Behaviour node format"):

| Part | Form |
|---|---|
| implementation | the `*.txt` files among those its node's `code:` names |
| none-citation | `req-none: ID — why`, in any of them |
| checks | the `*.checks` files among those its node's `checks:` names, run from the spec root |

A check line that is malformed or names another verb errors. Citation lines are not
implementation text. Capabilities: a tree (nothing to copy besides `gen/`), mutation
with one operator (`drop`, which deletes one implementation line), in-place units; no
comparison, no contract parsing (the contract is prose), no node keys, no commands.
