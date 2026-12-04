---
id: regexp-modifier-prefix
kind: behaviour
target: rust
world: closed
prefix: REMOD
depends: []
sources: [upstream:ecma262-regexp-modifier-grammar, upstream:ecma262-regexp-modifier-early-errors, upstream:ecma262-regexp-compile]
---

# Native RegExp scoped modifier prefix

## Contract

The safe Rust library `pigiron-regexp-modifier-prefix` recognizes the modifier
suffix at a RegExp group opener and supplies the lexical flag update for a
compiled child.
The caller passes the decoded pattern suffix immediately after consuming
`(?` in group-opener position, outside escapes and classes.
Offsets count elements in that supplied slice, beginning at zero.
The Rust build uses the default featureless profile and the canonical
`rust-manifest regexp-modifier-prefix` with no dependencies.

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScopedFlags {
    pub i: bool,
    pub m: bool,
    pub s: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Modifiers { /* private */ }

impl Modifiers {
    pub fn apply(self, inherited: ScopedFlags) -> ScopedFlags;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Prefix {
    pub body_start: usize,
    pub modifiers: Modifiers,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrefixError<E> {
    Pattern,
    Charge(E),
}

pub fn parse_prefix<E>(
    after_question: &[u32],
    charge_consume: impl FnMut() -> Result<(), E>,
) -> Result<Option<Prefix>, PrefixError<E>>;
```

The elements may be any `u32`. Only the exact ASCII terminals named below
have syntactic significance to this unit.
A successful prefix describes only the opener.
The caller parses the child disjunction and the closing parenthesis.
The callback pays the caller's existing Consume event.
The input slice is borrowed for the call and the result owns its values.

## Requirements

- **REMOD-DISPATCH-1** — On an empty slice or when its first element is outside
  ASCII `i`, `m`, `s`, and `-`, return `Ok(None)` with zero callback calls.
  This leaves the caller to handle ordinary `(?:`, assertions, named group
  dispatch and invalid group syntax.
- **REMOD-SYNTAX-1** — Once dispatched, recognize the maximal initial run of
  ASCII `i`, `m`, `s` as the additions, then an optional ASCII minus
  followed by the maximal run of those same letters as the removals.
  In the absence of a minus, the removal list is empty.
  Require an immediate ASCII colon after these runs.
  Return `Pattern` on EOF or a different element at the colon test.
  Charge for each letter, the optional minus and the colon when present.
  A mismatching element at the colon test is left unconsumed.
- **REMOD-EARLY-1** — After charging and consuming the colon, return `Pattern`
  if either list repeats a letter, the two lists intersect, or both lists are
  empty in the minus form.
  An empty addition list with nonempty removals and a nonempty addition list
  with empty removals are valid.
  Otherwise return `Some(Prefix)` with `body_start` immediately after the
  colon and a `Modifiers` value for those lists.
- **REMOD-CHARGE-1** — Call `charge_consume` immediately before accepting each
  constituent in slice order.
  If the callback returns `Err(e)`, return `Charge(e)` immediately, with no
  subsequent callback or prefix.
  In particular, charging the colon precedes any list early error.
  Returning or applying a successful update incurs no callback.
- **REMOD-SCOPE-1** — `apply` returns a new flag value.
  For each of `i`, `m`, and `s`, use true if the letter occurs in additions,
  false if it occurs in removals, and the inherited value otherwise.
  Applying a delta to a child leaves the parent flag value intact for siblings
  and following terms.
  Equivalent authored list orders and an optional trailing minus with no
  removals produce equal `Modifiers` values.
- **REMOD-WORK-1** — The prefix operation examines at most one unconsumed
  element beyond the constituents for which it calls the callback.
  Work internal to the unit is linear in those constituents plus one, with
  bounded work per constituent and constant auxiliary storage.
  No allocation or recursion is used by either operation, excluding execution
  of the supplied callback.
  Work is independent of the length of text after a colon.

## Vectors

The slice is given in literal ASCII or in hexadecimal elements in brackets.
`N` is `Ok(None)`, `P` is `Pattern`, and `S(n)` is success with
`body_start == n`.
The callback count includes all successful calls when unrestricted.
For each unrestricted row with count `c`, run budgets `b = 0..c` inclusive.
For V19, use only 0, 1, 65,535, 65,536 and 65,537.
At each budget use a fresh callback that pays its first `b` calls and then returns
`Err(17)`.
If `b < c`, expect `Charge(17)` with exactly `b + 1` calls.
At `b == c`, expect the unrestricted result and no failing call.
Flag triples in application vectors are in `i m s` order, with `1` true.

| Vector | Slice | Calls | Result | Requirements |
| --- | --- | --- | --- | --- |
| V1 | empty | 0 | N | REMOD-DISPATCH-1, REMOD-CHARGE-1 |
| V2 | `:i)` | 0 | N | REMOD-DISPATCH-1 |
| V3 | `<=m` | 0 | N | REMOD-DISPATCH-1 |
| V4 | `m-s:i)` | 4 | S(4) | REMOD-SYNTAX-1, REMOD-EARLY-1, REMOD-CHARGE-1 |
| V5 | `-si:` | 4 | S(4) | REMOD-SYNTAX-1, REMOD-EARLY-1 |
| V6 | `s-:)` | 3 | S(3) | REMOD-SYNTAX-1, REMOD-EARLY-1 |
| V7 | `-:` | 2 | P | REMOD-EARLY-1, REMOD-CHARGE-1 |
| V8 | `is-mms:` | 7 | P | REMOD-EARLY-1, REMOD-CHARGE-1 |
| V9 | `imi:` | 4 | P | REMOD-EARLY-1, REMOD-CHARGE-1 |
| V10 | `s-ms:` | 5 | P | REMOD-EARLY-1 |
| V11 | `ii-x:` | 3 | P | REMOD-SYNTAX-1, REMOD-CHARGE-1 |
| V12 | `i--m:` | 2 | P | REMOD-SYNTAX-1 |
| V13 | `ms-` | 3 | P | REMOD-SYNTAX-1 |
| V14 | `iu:` | 1 | P | REMOD-SYNTAX-1 |
| V15 | `[0069 005C 0075 0030 0030 0036 0064 003A]` | 1 | P | REMOD-SYNTAX-1 |
| V16 | `iM:` | 1 | P | REMOD-SYNTAX-1 |
| V17 | [0069 017F 003A] | 1 | P | REMOD-SYNTAX-1 |
| V18 | [0069 003A FFFFFFFF] | 2 | S(2) | REMOD-SYNTAX-1, REMOD-WORK-1 |
| V19 | 65,536 copies of `m` followed by `:` | 65,537 | P | REMOD-EARLY-1, REMOD-CHARGE-1, REMOD-WORK-1 |
| V20 | `i:` followed by 65,536 copies of `m` | 2 | S(2) | REMOD-CHARGE-1, REMOD-WORK-1 |

| Vector | Operation | Outcome | Requirements |
| --- | --- | --- | --- |
| V21 | Start at 101. Apply V4 to enter outer, then V5 to enter inner. After inner use saved outer and after outer use saved root. | 101, 110, 010, 110, 101 | REMOD-SCOPE-1 |
| V22 | Compare updates from `mis:` and `ism-:`. Apply both to 000 and 111. | Equal updates. Both return 111 in either case. | REMOD-SCOPE-1 |
| V23 | Apply the update from `-m:` to 111 and 000. | 101 and 000 | REMOD-SCOPE-1 |
| V24 | Apply the update from `-s:` to 111 and 001. | 110 and 000 | REMOD-SCOPE-1 |

## Decisions

- The [prefix boundary](../decisions/regexp-modifier-prefix-boundary.md) uses the
  frontend's consume callback and an owned update for lexical flag inheritance
  (REMOD-DISPATCH-1, REMOD-CHARGE-1, REMOD-SCOPE-1, REMOD-WORK-1).

## Open questions

None.
