---
id: ses-compartment-construction
kind: upstream
source: endo-ses:packages/ses/src/compartment.js
section: Compartment construction and private state
lines: 341-474
sha256: d26bd8a7ce66af25c065c371a57aa8f9e0879f41cf97f6c6d318928cc93f6534
affects: [DERIVEDCLASS-NATIVE-1]
---

The ordinary constructor uses its receiver as the compartment and records the
private state through that identity. Its prototype property points to the shared
Compartment prototype.
Applying ordinary ECMAScript Construct supplies the allocation prototype from
the effective target before the constructor body reads options.
[Read the pinned primary source.](https://github.com/endojs/endo/blob/24125376b2410dac113299dc4d45efd3ce5fa131/packages/ses/src/compartment.js#L341-L474)
