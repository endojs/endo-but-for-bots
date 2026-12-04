---
id: weak-profile-admission
kind: hole
about: [LANG-WEAK-1, WEAK-SURFACE-1, WEAK-METER-1, WEAK-STATE-1, WEAK-COMPAT-1, WEAK67-TUPLE-1, WEAK67-LAYOUT-1]
found-by: spec-author
class: clarification
status: resolved
---

# Weak collections need an admitted profile and owned point formats

A release target and current Symbol registry policy establish behavior but
do not give an engine a tuple, branded wrappers, canonical native dispatch,
or index codecs for weak collection records.

## Resolution

Private native base admission is specified by WEAK67-TUPLE-1, WEAK67-REALM-1,
WEAK67-WRAPPER-1, WEAK67-KEY-1, WEAK67-POINT-1, WEAK67-LAYOUT-1 and
WEAK67-FUEL-1. Vectors T1, R1, K1–K3, P1 and F1–F3 specify the distinguishing
cases. Browser, consumer and typed transfer admission remain open in
weak-native67-release. Destructive maintenance is independently gated by
weak-reclamation-certification.
