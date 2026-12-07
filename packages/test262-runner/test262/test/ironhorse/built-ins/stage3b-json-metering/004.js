/*---
description: stage3b-json-metering corpus line 4 converted to a test262 case
flags: [noStrict]
features: [ironhorse-dual-run, ironhorse-meter-10-raw-7032792, ironhorse-meter-U1-raw-7032792, ironhorse-meter-determinism]
info: |
  Converted from corpora/stage3b-json-metering.js line 4.
  Source: JSON.stringify({a:1,b:2})
---*/
assert.sameValue((JSON.stringify({a:1,b:2})), "{\"a\":1,\"b\":2}");
