---
id: ses-arguments-permits
kind: upstream
source: endo-ses:packages/ses/src/permits.js
section: Function prototype permits
lines: 551-566
sha256: 3239d04f7fd1062ea9e7243802758033c8f8519d7eecb30c4f20fdfa089c22c6
affects: [ARGUMENTS-SHAPE-1, ARGUMENTS-QUAL-1]
---

Pinned SES has its own Function.prototype permit policy. The Pigiron locked manifest already specifies the inherited restricted accessors and is the authority for their availability in this lineage.
[Read the pinned primary source.](https://github.com/endojs/endo/blob/24125376b2410dac113299dc4d45efd3ce5fa131/packages/ses/src/permits.js#L551-L566)
