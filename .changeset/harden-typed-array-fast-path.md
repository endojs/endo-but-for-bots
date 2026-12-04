---
'ses': patch
'@endo/harden': patch
---

`harden` now hardens a purely indexed TypedArray (dense, with no property
beyond its elements) without reading a property descriptor per element.
It still lists the view's own keys once, and still makes the view
non-extensible and hardens its prototype; any expando sends the view down the
unchanged per-key path.
Hardening a large byte array is several times faster as a result, and on
engines that allocate a descriptor object per element it no longer runs out of
heap for messages of a few hundred kilobytes.
`@endo/harden/make-hardener.js` also exports
`getFreezeTypedArrayFastPathCount`, a test seam that is not part of the
supported interface.
