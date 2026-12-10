/*---
description: stage3b-json-metering corpus line 42 converted to a test262 case
flags: [noStrict]
features: [ironhorse-dual-run, ironhorse-meter-10-raw-6014304, ironhorse-meter-U1-raw-6014304, ironhorse-meter-determinism]
info: |
  Converted from corpora/stage3b-json-metering.js line 42.
  Source: JSON.parse("\"hello\"")
---*/
assert.sameValue((JSON.parse("\"hello\"")), "hello");
