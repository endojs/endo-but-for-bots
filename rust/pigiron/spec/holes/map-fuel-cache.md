---
id: map-fuel-cache
kind: hole
about: [METER-NATIVE-1, MAP-INDEX-1]
found-by: spec-author
class: contradiction
status: resolved
applied: [meter, persistent-map]
---

# The same Map value can be represented differently across a restart

A warm host could return a cached string from a Map while a cold host had to decode its
body. Charging only the cold host for this physical work would change the outcome of an
exact-budget delivery.

## Resolution

Charge the same logical lookup and consumption events on both paths.
Measure physical reads separately against the cold lookup contract.
The long-string vector separates the lookup from later guest use of the contents.
The remaining schedule registry specifies the individual debits before profile lock.
