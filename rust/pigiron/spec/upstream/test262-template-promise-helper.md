---
id: test262-template-promise-helper
kind: upstream
source: test262:harness/promiseHelper.js
section: Original Promise Test262 harness
lines: 1-75
sha256: 601e58cd59435f8c64aa150e383ddd47b3d7422ee34f081e1d016c4b0fecd246
affects: [TEST262-RUN-1]
---

The official harness uses untagged interpolated Strings in checkSettledPromises.
Retain the pinned harness as a source input so the official tests exercise that
language path before and during body execution.
[Read the pinned original harness.](https://github.com/tc39/test262/blob/380d42b73e4b386bdd4364655ca130b03c3ba735/harness/promiseHelper.js)
