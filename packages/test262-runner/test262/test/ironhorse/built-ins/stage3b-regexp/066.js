/*---
description: stage3b-regexp corpus line 66 converted to a test262 case
flags: [noStrict]
features: [ironhorse-dual-run, ironhorse-meter-10-raw-8154208, ironhorse-meter-U1-raw-8154208, ironhorse-meter-determinism]
info: |
  Converted from corpora/stage3b-regexp.js line 66.
  Source: "abc".replace(/a/, "XY")
---*/
assert.sameValue(("abc".replace(/a/, "XY")), "XYbc");
