/*---
description: stage3b-object-statics corpus line 50 converted to a test262 case
flags: [raw]
features: [ironhorse-dual-run, ironhorse-meter-10-raw-4692528, ironhorse-meter-U1-raw-4692528, ironhorse-meter-determinism]
info: |
  Converted from corpora/stage3b-object-statics.js line 50.
  Source: var o={a:1}; Object.defineProperty(o,"h",{value:9,writable:true,enumerable:false,configurable:true}); Object.keys(o).length;
---*/
var o={a:1}; Object.defineProperty(o,"h",{value:9,writable:true,enumerable:false,configurable:true}); Object.keys(o).length;
