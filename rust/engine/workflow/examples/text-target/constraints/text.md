---
id: text
kind: constraint
scope: all
targets: [text]
check: text
---
# Text units

> Library entry of the example text target. A project copies this file into
> its own `spec/constraints/` and may narrow `scope` (to a list of node ids)
> there; `targets:` names the target as the project's spec/config.json does.
> The target mechanises the requirement ID below, so keep it unchanged.

- **TXT-1** Every line of a unit's implementation (its `*.txt` files outside
  `check/`) is at most 80 characters long.
