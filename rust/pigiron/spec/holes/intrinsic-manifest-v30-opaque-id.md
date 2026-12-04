---
id: intrinsic-manifest-v30-opaque-id
kind: hole
about: [INTRINSIC-OBJENUM-ID-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [intrinsic-manifest-v30]
evidence: [spec/holes/evidence/intrinsic-manifest-v30/source-syntax-faults.json, spec/holes/evidence/intrinsic-manifest-v30/source-syntax-classified-mutation.json, spec/holes/evidence/intrinsic-manifest-v30/id-opacity-graph-green.txt, spec/holes/evidence/intrinsic-manifest-v30/id-opacity-graph-red.txt, spec/holes/evidence/intrinsic-manifest-v30/id-opacity-multiple-rlibs.txt, gen/intrinsic-manifest-v30/check/adv-id-opacity.rs]
---

# Opaque Rust intrinsic IDs

R33S01 made the tuple field of the revision-local `Id` public.
This lets downstream Rust destructure `Id(..)` even though the field's type remains private.
The Contract's Public declarations require an opaque `Id`.

## Resolution

`adv-id-opacity::downstream_rust_cannot_destructure_id` first compiles a downstream use
of `Id::name` to establish that the dependency and compiler are available.
It then checks that rustc rejects the downstream tuple pattern with E0532.
Both builds use the pinned offline Cargo toolchain, depend on the specific checked crate
path and build into a private target directory.
