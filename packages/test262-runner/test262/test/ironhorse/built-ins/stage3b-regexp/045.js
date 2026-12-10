/*---
description: stage3b-regexp corpus line 45 converted to a test262 case
flags: [noStrict]
features: [ironhorse-dual-run, ironhorse-meter-10-raw-6745168, ironhorse-meter-U1-raw-6745168, ironhorse-meter-determinism]
info: |
  Converted from corpora/stage3b-regexp.js line 45.
  Source: /a/g.exec("banana").index
---*/
assert.sameValue((/a/g.exec("banana").index), 1);
