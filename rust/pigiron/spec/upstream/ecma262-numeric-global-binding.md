---
id: ecma262-numeric-global-binding
kind: upstream
source: ecmascript:spec.html
section: Global Environment Record SetMutableBinding and GetBindingValue
lines: 11129-11178
sha256: 593f10eefdcfb07c3aed7c82961ee5d5d2c4482b048431fee0937b5715a071f3
affects: [BIGINT-OPS-REFERENCE-1]
---

GetBindingValue and SetMutableBinding delegate to the declarative record if
it has the name and otherwise to the object record.
The held Reference identifies the Global Environment Record across the
operator's right operand and coercion.
