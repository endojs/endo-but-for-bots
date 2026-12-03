---
id: ecma262-private-environment
kind: upstream
source: ecmascript:spec.html
section: Private Names and lexical private environments
lines: 11623-11705
sha256: 8b3350f1ddcdddcdc661d2bfe93ad63113f1ed9a9122dfa645be0b5f8a3003df
affects: [LANG-PROFILE-1, LANG-FUNCTIONS-1, LANG-OBJECTS-1, AOT-LOWERING-1]
---

A private environment binds identities by private identifier description. Lookup
selects the nearest lexical environment declaring that description.
[Read the pinned language edition.](https://262.ecma-international.org/16.0/#sec-privateenvironment-records)
