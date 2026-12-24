/*---
description: stage3b-json-metering corpus line 61 converted to a test262 case
flags: [noStrict]
features: [ironhorse-dual-run, ironhorse-meter-10-raw-6228648, ironhorse-meter-U1-raw-6228648, ironhorse-meter-determinism]
info: |
  Converted from corpora/stage3b-json-metering.js line 61.
  Source: JSON.parse("[10,20,30]").length
---*/
assert.sameValue((JSON.parse("[10,20,30]").length), 3);
