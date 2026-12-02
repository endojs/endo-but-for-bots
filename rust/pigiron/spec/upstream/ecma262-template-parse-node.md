---
id: ecma262-template-parse-node
kind: upstream
source: ecmascript:spec.html
section: Identity of syntactic Parse Nodes
lines: 707-723
sha256: eaf93b7891a4d11266e2b8fa5e6e861883d71d802eb9b10ccd72dcfe878d215f
affects: [LANG-PROFILE-1, AOT-EXECUTION-1]
---

Each syntactic parse constructs new Parse Nodes even when the same source text is
parsed twice. Re-evaluating the same compiled Script instance does not perform a
new syntactic parse.
[Read the pinned language edition.](https://262.ecma-international.org/16.0/#sec-syntactic-grammar)
