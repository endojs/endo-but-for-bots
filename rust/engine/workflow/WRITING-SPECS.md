# Writing spec text

*About this document: it is written for the agents, and the people directing them, who use the spec-graph method. Its instructions are the method's own, addressed to a reader who has chosen to follow it.*

How to write the text of a spec graph: behaviour nodes, decisions, upstream
records and holes. For a spec author, agent or person, who has read
`ADOPTING.md`. Keep it open while writing, and review with the checklist in
section 11. The README gives formats and commands (its section names are
quoted below); this guide says what to put in them.

## 1. What the text is for

The **spec graph** is a linked graph of **spec items**: requirements (grouped
in behaviour nodes), constraints, decisions, upstream records and holes. Each
item has an id; items link to each other through typed frontmatter fields the
tool checks and follows; every requirement links to the code and tests that
realise it. The spec is the product people edit, and the code is linked to
it: a spec edit flags the code that cites the changed items, for review or
regeneration (README, "The core loop"). Reviewers and agents act on the text
alone, so a passage is good spec text when:

1. **It is self-contained.** A reader with no access to the owner, to any
   conversation or to any other implementation can tell from the text alone
   what happens for every input the contract admits.
2. **It is exact.** Every value, unit, bound, order and error is stated.
3. **Two authors working blind would agree.** An implementer and a test
   writer, each seeing only the node, the contracts it uses and the
   constraints, and not each other's work, would agree on every input.
4. **Every statement is checkable or explicitly outside the contract**: a
   test, property check or vector would fail if it were false, or the text
   says the behaviour is not promised.

Three kinds of sentence fail whatever else they say. *Who chose* ("the owner
said", "the lead's call", "agreed in review") says nothing about behaviour.
*A pointer elsewhere* ("as implementation X does", "same as before", "see the
discussion", "item 23", "research note §2") sends the reader somewhere they
cannot follow or that nothing keeps current. *History* ("previously",
"generation 2", "the second review found", "now") describes the spec's past,
not its content. None is spec text, as content or as reason. Who may change a
choice is a decision's `status` (section 4); an outside source is a pinned
upstream record (section 5); who said what, and when, is in git history.
What was *observed* is content: the output a named version of some code gave,
what another program sends or accepts (where one matters), the counterexample
a model checker found (sections 4 and 6).

## 2. The items and their links

- **Requirement**: a bullet with a bold ID (`**SLUG-LEN-1**`) in a node's
  `## Requirements`; one rule. The lock hashes each one's text separately.
- **Behaviour node** (`spec/nodes/<id>.md`): what one **unit**, the code in
  `gen/<id>/` or, for an in-place unit, the existing files its `code:`
  names, does: its **contract** (the declarations callers use, in the
  form the unit's target defines, and prose for what they cannot say),
  requirements, **vectors** (worked examples) and the decisions it follows.
  Links: `depends`, `upstream`.
- **Constraint node** (`spec/constraints/<id>.md`): requirements on all code
  in its `scope`, checked by the tool.
- **Decision** (`spec/decisions/<id>.md`): one choice between legitimate
  behaviours. Links: `affects` (requirement IDs, or a node id for all its
  requirements), `sources` (`upstream:<id>` only: nothing checks other
  entries, such as a node's decision number or a note's item, so they rot).
- **Upstream record** (`spec/upstream/<id>.md`): one section of a pinned
  external document, by lines and hash. Links: `source` (a repository named in
  `spec/sources.json`, and a path), `affects`.
- **Hole** (`spec/holes/<id>.md`): a finding against the spec, code or
  checks. Links: `about` (requirement or node ids), `applied`, `evidence`.
- **Links to code**: citations, in the forms the unit's target defines: one
  on the code that exists because of a requirement (or, where none does, a
  citation that says why, in the place the target names), and check names
  that start with the IDs they check. The `traceability` constraint
  requires them in both directions. Each target's README gives its forms.

Illustration (target `ts`):

```ts
// gen/slug/index.ts
const cut = slug.slice(0, maxLength); // req: SLUG-LEN-1
// req-none: SLUG-ERR-3 — holds by SLUG-MAP-1, SLUG-LEN-1 and the errors together
// gen/slug/check/slug.test.ts
test('SLUG-LEN-1: a slug is cut at maxLength code units', () => { /* ... */ });
```

`trace`, `impact <id>` and `holes --owner` follow these links ("Commands");
`status` validates them and warns about requirements no decision or upstream
record affects. The tool follows frontmatter only: an id mentioned in prose
is not a link. Write every ID in full wherever it appears, so that a search
finds it: "SLUG-LEN-1 to SLUG-LEN-3", never "SLUG-LEN-1..3" or "SLUG-LEN-1/3".

Besides the items, `spec/` holds only what the tool reads or writes
(`sources.json`, `config.json`, hole evidence, generated views). A research
note or review report kept there gets cited as if it were a source, and
nothing pins or checks it: carry what a requirement rests on into an
upstream record or a decision, and keep the note elsewhere.

## 3. Writing a requirement

**One checkable statement per ID.** A bullet saying two things that could
change separately is two requirements. IDs are never renumbered or reused; a
void requirement becomes a one-line "Withdrawn: …" bullet.

**State everything a caller can observe**: *inputs*, with their domain, edge
values (empty, zero, the maximum) and whether bounds are inclusive;
*outputs*, exactly; *errors*, with what identifies them to a caller (an
error code, a kind, a status: whatever the unit's target lets a caller
tell apart), and which is reported when faults coincide; the *order of
checks*, which decides that; *limits*, when they are checked and what
exceeding one does; the *unit* of every number ("64 UTF-16 code units", not
"64"). Write invisible or ambiguous characters by code point (U+00A0), or
as escapes in one notation the node names.

**Quantifiers have domains.** "Every", "any", "no" and "always" claim
something of a set: name it ("for every `title` of type `string`").

**Absolute claims** ("never", "no other error is reported", "does not affect
the output") were the commonest defect review found in node prose on the
project the method was developed with: each was false for some input nobody
listed. Write each one *backed by a property* (a requirement quantifying over
a named domain, so a property check can draw inputs from it: SLUG-ERR-3
below) or *bounded by listed cases* ("fails only as SLUG-ERR-1 and
SLUG-ERR-2 state"). If you can do neither, delete it.

**Contract, requirements or vectors.** The place decides what a later change
costs. `## Contract` holds declarations, and prose only for what they cannot
say: any edit there, prose included, closes the selective path, forces a full
regeneration and marks every dependant `stale-dep`; keep numbers, defaults,
limits and codes out of it. `## Requirements` holds the rules; changing one
costs, at best, only the code and tests citing it. `## Vectors` holds
examples, each produced or checked by code the author ran and citing its IDs;
they pin edge cases and never replace a rule. What a node does not state is
not promised ("Closed world"); say "outside the contract" only where a reader
would otherwise assume a promise.

The example node below is for a unit of the `ts` target: its contract is a
declaration in that target's form, and its contract prose says how a caller
of such a unit tells the errors apart. The requirements, vectors and
decisions name errors by code only, as any node can.

Illustration (target `ts`):

````
---
id: slug
kind: behaviour
depends: []
---
# Slug

Turns a title into a short lowercase ASCII string for use in a URL path.

## Contract

```ts
export function toSlug(title: string, maxLength?: number): string;
```

`toSlug` fails with error `<CODE>` by throwing a `RangeError` whose `code`
property is the string `'<CODE>'`.

## Requirements

- **SLUG-MAP-1** The slug of `title` is made in three steps: every maximal
  run of UTF-16 code units other than `0`-`9`, `A`-`Z` and `a`-`z` becomes
  one `-`; `A`-`Z` become `a`-`z`; a leading and a trailing `-` are removed.
- **SLUG-LEN-1** `maxLength` counts UTF-16 code units; `undefined` means 64.
  A slug longer than `maxLength` is cut to its first `maxLength` code units,
  then a trailing `-` is removed.
- **SLUG-ERR-1** `maxLength` is checked before `title` is read: unless it is
  `undefined` or an integer from 1 to 256 inclusive, `toSlug` fails with
  error `SLUG_LIMIT`.
- **SLUG-ERR-2** When the slug of SLUG-MAP-1 is empty, `toSlug` fails with
  error `SLUG_EMPTY`.
- **SLUG-ERR-3** For every `title` of type `string` and every `maxLength` of
  type `number` or `undefined`, `toSlug` returns 1 to `maxLength` (or 64)
  characters from `0`-`9`, `a`-`z` and `-`, or fails as SLUG-ERR-1 or
  SLUG-ERR-2 states.

## Vectors

`toSlug(title, maxLength)`; `-` in the maxLength column: omitted.

| ID | title | maxLength | outcome | IDs |
|---|---|---|---|---|
| V1 | `"  --Tea & Cake--  "` | - | `"tea-cake"` | SLUG-MAP-1 |
| V2 | `"Caf\u00e9 au lait"` | - | `"caf-au-lait"` | SLUG-MAP-1 |
| V3 | `"alpha beta gamma"` | 12 | `"alpha-beta-g"` | SLUG-LEN-1 |
| V4 | `"alpha beta gamma"` | 11 | `"alpha-beta"` | SLUG-LEN-1 |
| V5 | `"!!!"` | 2.5 | fails `SLUG_LIMIT` | SLUG-ERR-1 |
| V6 | `"!!!"` | - | fails `SLUG_EMPTY` | SLUG-ERR-2 |

## Decisions

- No ASCII letter or digit is an error (SLUG-ERR-2; `slug-empty-title`).
- A long slug is cut at exactly `maxLength` (SLUG-LEN-1; `slug-cut-point`).

## Open questions

- Whether letters outside ASCII are transliterated: hole `slug-0001`.
````

## 4. Writing a decision

A decision lets a reader who was not there understand a choice, its reason
and what reversing it would change. It has a title, `## Decision` and
`## Alternatives`, and nothing else: no survey section, no `Triage:` or
`Ruling:` lines, no dates, no instructions for later ("confirm against X"),
which are holes. Who ruled, and when, goes in the commit message that sets
the status.

- **`id`**: names the question (`slug-empty-title`), not the answer
  (`slug-empty-is-error`), which misleads after a reversal. When rewriting a
  record whose id states the losing answer, rename it and every mention
  (`grep -rn <old-id> spec/`; the one frontmatter link to a decision is
  another decision's `superseded-by`), then review the renamed record: its
  stamps were kept under the old id (section 7).
- **Title**: the choice, as a sentence about behaviour, numbers with units.
  `holes --owner` shows titles alone; a title naming a topic, or an old
  choice, misleads: reread it whenever the text or a limit changes.
- **`## Decision`**: the behaviour chosen, in full, so the requirements could
  be rewritten from it; then the reason, as consequences for callers, stored
  data, other parties or limits ("callers can size storage for it", never "the
  owner preferred it"). The reason includes the consequences that decide the
  status: who can observe the choice, whether untrusted input reaches it,
  and any upstream text it departs from (quoted).
- **`## Alternatives`**: each legitimate alternative, with what would change
  (requirement IDs, vectors and their new outcomes, the contract) and the
  consequence that made it lose. "Not chosen." alone, or a reason such as "no
  data", says nothing.
- **`affects`**: every requirement whose text would change if the choice were
  reversed, and no other, so `impact <id>` shows what reversing it touches.
- **`status`** says who may change the choice; the text never repeats it.
  `decided`: settled by the owner; only the owner changes it. `convention`:
  internal shape or style with no credible alternative; an agent may change
  it. `needs-owner`: a working default the requirements follow until the owner
  rules; required when the choice departs from or goes beyond an upstream
  source, affects compatibility with other programs (clients, other
  implementations) or stored data, is security-relevant, or sets a limit
  untrusted input can reach. `open`: no working choice; the behaviour is
  outside the contract until there is one. `superseded` (with
  `superseded-by`) and `withdrawn`: the record no longer stands (section 7).

**Delegated choices.** A choice the owner delegated ("decide it yourself") is
an agent's choice, classed by the rules above. A rule the owner states for
many choices ("every time the API returns is an ISO 8601 string in UTC") is
a `decided` record of its own, worded as behaviour, whose `affects` lists
what it shapes; a choice that two agents applying it would make identically
is `decided` too, its reason stating what the rule yields here and naming
the rule's record. What the rule leaves open, such as a numeric limit, is
classed above.

**Other programs.** If other programs read or write what the unit does
(clients, other implementations, files an earlier version wrote), what one
sends and accepts is content when it is a consequence of this choice: what
then happens between the two under this choice and under each alternative
("the exact-length alternative rejects every file an earlier version wrote
with a 16-byte key"). Name its version, say whether the behaviour was seen
running or read from source, and pin it (section 5) if a requirement rests
on it. That it "does the same" is never the reason, and a code survey
(files, lines, verdicts) is not decision text: carry its findings into the
reason and alternatives, and make a difference this record does not decide
a hole.

**When the owner rules**, rewrite the record: `## Decision` states the ruled
choice in full, the losing choice moves to `## Alternatives`, the title
follows, the status changes. Never append a ruling under text it contradicts;
apply a ruling that settles several records to each of them.

**An unsettled choice** is a `needs-owner` or `open` record, which
`holes --owner` lists; a question kept only in a node's `## Open questions` is
listed and hashed by nothing, so that section names records and holes, no
more. Part of a choice still unsettled is a record of its own.
`status` warns about requirements no record affects: answer with a record
stating a real choice, or leave the warning; a record that says only who
chose adds nothing. A working default is written as firmly as a settled one:

```
---
id: slug-empty-title
kind: decision
status: needs-owner
affects: [SLUG-ERR-2]
---
# A title with no ASCII letter or digit is an error, not an empty slug

## Decision

When SLUG-MAP-1 leaves nothing (`"!!!"`, `""`), `toSlug` fails with error
`SLUG_EMPTY`.

Reason: an empty slug gives a page its parent's path; an error makes the
caller choose a fallback. Every caller observes the difference.

## Alternatives

- **Return `""`**: SLUG-ERR-2 is withdrawn, SLUG-ERR-3 admits `""`, V6
  returns `""`; every caller building a path must check for it.
```

## 5. Sources: upstream records and existing code

Only a project whose requirements rest on external documents (a standard,
an API reference) has upstream records. One is evidence that the
requirements it `affects` agree with one section of a pinned document;
`status` reports `upstream-changed` when those lines change.

- **The requirement restates; it never points.** "As the guide's section on
  rounding says" sends the reader to interpret a document. State the rule in
  full: the requirement must read the same with the record deleted.
- **One version.** `lines`, `sha256` and the summary describe the text at the
  commit `spec/sources.json` pins, and the requirements follow that text; a
  summary quoting another version contradicts the requirement it is linked to.
  A requirement departing from the pinned text has a decision with
  `sources: [upstream:<id>]` saying what it does instead.
- **When the pin moves**: change `commit`, run `fetch-upstream`; for each
  record `status` reports, re-cite the lines (`upstream-hash`), rewrite the
  summary, and bring the requirements into line or record a departure.
- **The summary describes the source and nothing else**: not what this spec
  does with it ("not supported here"), and not the commit, which `sources.json`
  holds; both go stale when a decision or the pin moves.
- **Cite pinned text by record and quotation**: a decision or hole quotes the
  words it relies on and names the record. A bare `rounding.md:512` in prose is
  checked by nothing and points at other text once the pin moves.
- **Another implementation** used as a source is pinned in `sources.json` and
  recorded the same way: evidence for a requirement, never its definition.
  One consulted only in a note is not a source.

```
---
id: taxguide-line-rounding
kind: upstream
source: taxguide:rounding.md
section: Rounding per line
lines: 3-6
sha256: bdfadd812c1d1e7977338ca3a96b9da6d4d084bb04490b1dc03c74841b32fe5e
affects: [PRICE-TAX-3]
---
Tax is computed on each order line and rounded to a whole cent, halves away
from zero.
```

**Existing code.** A node written for code that already exists (an in-place
unit, or code about to be regenerated) treats that code and its tests as
evidence, as it would another implementation: each requirement states the
behaviour in full, never "as the code does". Sort every behaviour the code
shows into one of three kinds:

- **pinned** by an existing test or document: a requirement, with a vector
  row for each test case that bears on it;
- **not pinned, but a caller could depend on it** (accidental behaviour): a
  requirement backed by a `needs-owner` decision, with the code's behaviour
  as the working default and the alternatives listed; never `decided` until
  the owner settles it (section 4);
- **nothing could reasonably depend on it**: left outside the contract
  (README, "Closed world").

Where the owner wants other behaviour than the code's, the requirement
states what is wanted, and the code is changed in the review before the
unit's first lock.

## 6. Holes

A hole records a finding and what was done about it, so that someone who was
not there can apply the resolution and check that it was applied. It is the
one item about the past: it quotes the text it was found against.

- **One finding per hole.** **Title**: the finding, not the fix; a
  `decision` or `upstream-gap` hole may ask its question if the title names
  both readings ("Does a discount apply before or after tax?"). **Body**: the
  readings, each as behaviour, and an input that tells them apart with its
  outcome under each; or the failing test or surviving mutant, its file in
  `evidence`.
- **`about`**: the requirement IDs (`impact <hole>` lists code and tests).
  **`class`** decides whether it blocks; `decision` and `upstream-gap` wait
  for the owner and appear in `holes --owner`.
- **Who found it is `found-by`**, and nothing more: no review round,
  generation or reviewer in the body. What they observed is the content.
  Name the code it was observed on by commit, or put the test in `evidence`;
  a result from a prototype or a run that is not saved there is a claim no
  one can repeat, so save its input (a script, a recorded request, a model
  and its configuration) with the command that reproduces it.
- **`## Resolution`**, proposed while open: the requirement IDs to change, the
  new rule, and the vector that will tell the readings apart. Once resolved,
  rewrite it as what was done, by requirement and vector ID; do not append
  "Resolved" under the proposal, whose values may no longer hold. It is
  verified when that vector is in the node and a test citing it passes.
- **A ruling** (outside the contract, not promised, not a fault) is stated
  with the text it rests on ("outside the contract: the parameter is typed
  `number`, and the node is closed-world"), never by who ruled.
- A node that disagrees with a decision is a `contradiction` hole about the
  requirement, open (and blocking the lock) until the node is fixed.
- **A resolved hole is history.** It says what was found and done at the
  time, in the requirement text of that time; when the requirement changes
  later it is not rewritten, and the tool does not flag it (section 7).

```
---
id: slug-0001
kind: hole
about: [SLUG-MAP-1]
found-by: checker
class: decision
status: open
---
# Letters outside ASCII are replaced where a caller may expect transliteration

On `"Café au lait"` SLUG-MAP-1 gives `"caf-au-lait"` (V2);
transliteration would give `"cafe-au-lait"`. Both are legitimate.

## Resolution

Proposed: keep SLUG-MAP-1 and record the choice in a decision affecting it,
V2 telling the readings apart; or add a requirement with a table of code units
and their ASCII letters, applied before SLUG-MAP-1, change V2 to
`"cafe-au-lait"`, and add a vector for a letter not in the table.
```

## 7. Keeping the graph true

Decisions, upstream records and holes are never hashed into a lock: correcting
one costs no regeneration, so correct it as soon as it is wrong.

- **The tool flags a record behind its targets.** Each link of a decision,
  an upstream record or an open hole (`affects`, `about`, `applied`, a
  decision's `sources`) is stamped with its target's hash when the record is
  reviewed; when the target changes (a requirement reworded or reversed, a
  node edited where the link names the whole node, an upstream record's
  lines or summary changed), the link is suspect. After every node edit, run
  `suspect`; for each record it lists, read the record against the current
  text of each target and bring it up to date: its title, its
  `## Decision`, every number and limit it quotes, its `affects`; or
  supersede or withdraw it (below). Then stamp it:
  `review <record-id> --by <role> --reason "<what was checked>"`. A review
  is rewriting the record if needed and then stamping it, one record at a
  time; a stamp without the reading hides exactly the drift it exists to
  show. `status` prints the count of suspect links on every run; a project
  adopting the stamps runs `review --baseline` once, which never clears a
  suspect link.
- **Supersede in place**: rewrite the record (section 4). Two records on one
  question, both standing, leave the reader to guess which wins. A choice
  that narrows another record is applied there too: that record states the
  exception, and its `affects` loses the requirements now decided elsewhere.
- **Say in the status what no longer stands, never in the text.** When
  another record now answers the question (a broader rule, a merged record)
  and the old one is kept, it is `status: superseded` with
  `superseded-by: <decision id>`, which must name a decision. When the
  question no longer exists, delete the record and its line in the node's
  `## Decisions` (git keeps it), or keep it as `status: withdrawn` when
  having asked it is worth keeping; an upstream record that no longer bears
  on the spec is withdrawn the same way. Either may let go of its `affects`.
  The tool leaves such a record out of coverage, `impact` and
  `holes --owner`, stops checking its links, and reports a link to it from
  what stands (a decision's `sources`, a node's `## Decisions` line naming
  it): point those at the record that stands. A record marked in its text
  ("VOID", "superseded by", a struck-out title) still reads as live to the
  tool and to every reader of its title.
- **One choice per record**: when part of a choice is reversed, split the
  record or cut it to the part that stands.
- **No statements about the current state of other items.** "The node still
  says 30 seconds", "awaiting the owner", "until upstream replaces X" are true
  the day they are written. Link instead (`affects`, `about`, an open hole);
  read the state from the item and from `status`, `holes` and `impact`.
- **Each fact in one place.** The rule is in its requirement; the choice's
  reason, alternatives, status and the behaviour of other programs are in its
  record. A node's `## Decisions` line says in one sentence what the
  node does and names the record and the requirement IDs; a number, status
  or reason repeated there drifts from the record. A line whose fact has no
  record gets one.
- **Settled questions leave `## Open questions`**: delete the line (its
  number is not reused). The section is outside every hash, so editing it
  leaves the unit fresh.
- **Search before committing** for text that fails section 1 or the rules
  above. A hit is a place to read, not proof of a defect; the last line drops
  table rows (vectors) and frontmatter:

```sh
grep -rnE --include='*.md' \
  -e '[Oo]wner\b|\bPM\b|[Tt]he (lead|reviewer)\b|([Cc]hosen|[Pp]roposed|[Aa]dopted|[Dd]ecided|[Ss]aid|[Rr]uled|[Cc]onfirmed|[Aa]sked) by|[Jj]udge?ment' \
  -e '^(Ruling|Triage|History)\b|[Vv]erdict:|\b[Ii]tems? [0-9]|research note|the (thread|discussion|chat)|[Ss]cratch' \
  -e '[Ss]ame as|(does|do) the same|as before|[Pp]reviously|[Gg]eneration [0-9]|[Rr]evision [0-9]|(19|20)[0-9]{2}-[0-9]{2}-[0-9]{2}' \
  -e '[Ss]upersede|VOID|REVERSED|[Rr]evers(ed|es) the|still says|(does|do|is|are) not yet|NOT yet|[Aa]waiting' \
  -e 'as [A-Z][a-z]+ (does|do)\b|(as in|like|match(es|ing)?) [A-Z][a-z]+\b|(Not chosen|Rejected)\.$' \
  -e '\((decided|convention|needs-owner|open)[:;,)]|, (decided|convention|needs-owner)[;)]' \
  spec/ | grep -vE '^[^:]+:[0-9]+:(\||[a-z-]+: )'
```

## 8. Granularity and size

A node is the unit of regeneration: an edit marks its unit stale, a contract
edit marks its dependants, and the selective path's thresholds count changed
requirements as a share of the node's.

- **Split a node** when its parts change independently, or when it runs past
  a few hundred lines. A split costs a contract between the parts, precise
  enough to build against, and a `stale-dep` dependant whenever it changes;
  it saves the other parts from each change (compare `impact <id>`).
- **Do not write a second implementation.** State what a caller observes:
  rules over inputs and outputs, invariants, limits, which error wins. Where
  exactness seems to need pseudocode, state the property it would guarantee
  and pin the hard cases with vectors. A node that must describe every state
  transition is a model in prose: make it a unit of a model-checking target,
  if the project has one ("Targets"), or split.
- **At equal precision, shorter is better**: drop restatements, history, and
  reasons that belong in a decision.

## 9. Writing a change so that code survives it

The tier that follows an edit ("Changing a requirement") depends on where the
edit lands and how it is worded. From the cheapest: a **clarification** (no
code changes), a **selective patch** (only code and tests citing the changed
IDs), a **blind reimplementation** (all code; unchanged tests kept), a **full
regeneration**. To keep the cheapest tier open for a small change:

- **Leave `## Contract` alone** unless the exported surface changes.
- **Edit only the requirements whose behaviour changes.** Trailing spaces and
  blank lines do not count; rewrapping or rewording a bullet does. Tidy
  neighbouring bullets in a separate clarification.
- **Add rather than rewrite** when the change is a new case: a new ID at the
  end of its topic changes nothing else.
- **Declare** the edit a clarification (text changes, promised behaviour does
  not) or a behaviour change, with a vector that tells old from new.
- **Word a small change as the cases it changes.** A change to a property over
  all inputs or to a resource bound, or a removal of behaviour, takes a blind
  reimplementation whatever `plan` says.
- **Changes accumulate** since the last full lock: by default `plan` advises
  rebuilding at 25% of the node's requirements and refuses patching above 40%.
- Edits to the introduction or `## Decisions` alone are clarifications;
  `## Open questions` is not hashed at all. Run `plan <id>` after an edit; if
  it reports more than you meant, find the stray edit.

## 10. Before and after

Invented examples of defects review finds, each followed by its rewrite.

- **A survey and a ruling instead of a reason.** Before, under the decision:
  "## Survey: the reference reader (`reader.c:88`) rejects it too. Verdict:
  same. Ruling: confirmed at the lead's request; keep." After, titled "A
  duplicate key in a table is a parse error": "`parseConfig` fails with error
  `CONFIG_DUP_KEY` when a key occurs twice in one table, naming the line of
  the second occurrence. Reason: under 'first wins'
  or 'last wins', readers that choose differently disagree silently; an error
  shows the problem where the file is written, and a file the pinned
  reference reader accepts is accepted here."
- **A title left behind by a reversal.** Before: id `time-in-seconds`, title
  "Timestamps are written as seconds since the epoch", then "Ruling:
  reversed; use milliseconds." After: id `time-unit`; title and `## Decision`
  both say integer milliseconds since 1970-01-01T00:00:00Z; seconds are an
  alternative ("LOG-TIME-1 and vectors T1 to T4 change; two events in one
  second sort as equal").
- **A stale statement about another item.** Before: "Idle timeout raised to
  2 minutes. The node still says 30 seconds; awaiting the owner on the cap."
  After: the decision states the default (120000 ms) and the cap, its title
  names both, and the node's disagreement is an open `contradiction` hole
  about POOL-OPT-1, titled "POOL-OPT-1 states an idle timeout of 30000 ms;
  pool-idle-timeout chooses 120000 ms".
- **A loose statement.** Before: "Whitespace around keys is ignored." The
  implementer used the platform's trim function, which also removes U+00A0;
  the tests did not. After: "Leading and trailing U+0020 and U+0009 are
  removed from a key before it is compared or stored, and no other character
  is; a key then empty is a parse error (CONFIG-ERR-3)", with a vector: the
  line U+00A0 followed by `port = 1` has the key U+00A0 followed by `port`.
- **A hole that narrates its discovery.** Before: "Found by the second review
  round: generation 3 hangs on an empty file (checked in a scratch script)."
  After: "`importCsv("")` never completes, on the code at commit `1a2b3c4`",
  with `evidence` naming the test that times out.
- **An open question with no record; a status in two places.** Before,
  closing a node: "Should an empty document be an error? It returns `{}` for
  now", and "D3: duplicate keys are an error (`config-dup-keys`,
  needs-owner)" while that record is `decided`. After: a `needs-owner` record
  "An empty document parses to an empty table" that `## Open questions`
  names, and "D3: a duplicate key is a parse error (CONFIG-PARSE-4;
  `config-dup-keys`)."
- **An upstream summary of another version, with a stance.** Before: "half
  to even (not supported here)", quoting a later edition, where the pinned
  lines say halves away from zero. After: the pinned lines' content alone.

## 11. Checklist

- [ ] No attribution, history, dates, pointers to notes or conversations, or
      state of other items; another program appears only as what it sends or
      accepts, at a named version, as a consequence.
- [ ] Every link is in frontmatter; every ID is written in full; `status`
      shows no errors; no note or report sits in `spec/`.
- [ ] One checkable statement per requirement ID; no ID renumbered or reused.
- [ ] Inputs with domains, outputs, errors with what identifies them, order
      of checks, limits with units and when they are checked.
- [ ] Every quantifier names its domain; every absolute claim is a property
      over a named domain or a list of cases.
- [ ] Numbers and limits are in requirements, not contract prose.
- [ ] Each vector was produced or checked by code, cites its IDs and escapes
      invisible characters.
- [ ] Each decision has only its title, `## Decision` and `## Alternatives`;
      its id names the question; the title states the current choice; the
      reason is consequences, including those that decide the status; each
      alternative says what would change and why it lost.
- [ ] `affects` names exactly the requirements a reversal would change;
      `status` alone says who may change it; rulings were applied by
      rewriting, not appending, in every record they touch.
- [ ] Every unsettled choice, and every instruction for later, is a record
      or a hole; settled lines are gone from `## Open questions`.
- [ ] Each requirement reads the same with its upstream records deleted;
      upstream summaries describe only the pinned text; departures are
      decisions.
- [ ] One finding per hole, with readings and a distinguishing input, or
      evidence anyone can re-run; each resolution, rewritten once resolved,
      names the requirement and vector IDs it adds or changes.
- [ ] No record that no longer holds reads as live: it is rewritten, or
      `superseded` (naming its successor) or `withdrawn`, never marked in its
      text; no two standing records answer one question; a node's
      `## Decisions` lines name only records that stand, and repeat no
      number, status or reason.
- [ ] `suspect` lists nothing: each record it listed was read against its
      targets' current text, rewritten where it no longer held, and then
      stamped with `review`, with a reason that says what was checked.
- [ ] The node is not a second implementation, and is split where its parts
      change independently.
- [ ] The edit touches only what changes; `## Contract` is untouched unless
      the surface changed; `plan <id>` reports what you meant.
