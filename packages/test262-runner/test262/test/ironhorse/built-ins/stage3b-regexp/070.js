/*---
description: stage3b-regexp corpus line 70 converted to a test262 case
flags: [noStrict]
features: [ironhorse-dual-run, ironhorse-meter-10-raw-8322488, ironhorse-meter-U1-raw-8322488, ironhorse-meter-determinism]
info: |
  Converted from corpora/stage3b-regexp.js line 70.
  Source: "x".replace(/(x)/, "y")
---*/
assert.sameValue(("x".replace(/(x)/, "y")), "y");
