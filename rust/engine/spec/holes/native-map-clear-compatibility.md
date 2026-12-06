---
id: native-map-clear-compatibility
kind: hole
about: [IH-MAP-ITER-1, IH-MAP-FORMAT-1]
found-by: spec-author
class: check-gap
status: open
evidence: [ironhorse-snapshot/tests/iterator_carry.rs, spec/upstream/ecma262-map.md, spec/decisions/native-map-format.md]
---

# Schema 38 can encode an unfinished cleared cursor as completed

A snapshot with a done flag due to clearing does not by itself establish the guest
observed exhaustion. The trial leaves those histories on the historical path and refuses an ambiguous
conversion. A successor profile must distinguish a live cleared cursor from exhaustion.
Witness both outcomes under the successor profile and refuse conversion of the ambiguous
fixture without changing its source. Conversion of incompatible histories is future work.
