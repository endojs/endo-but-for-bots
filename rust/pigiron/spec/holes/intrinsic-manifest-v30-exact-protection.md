---
id: intrinsic-manifest-v30-exact-protection
kind: hole
about: [INTRINSIC-OBJENUM-PROTECT-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [intrinsic-manifest-v30]
evidence: [spec/holes/evidence/intrinsic-manifest-v30/original-mutation.json, gen/intrinsic-manifest-v30/check/adv-exact-inputs.rs, spec/holes/evidence/intrinsic-manifest-v30/fresh-faults.json, spec/holes/evidence/intrinsic-manifest-v30/fresh-classified-mutation.json, spec/holes/evidence/intrinsic-manifest-v30/neighbors-proof-mutation.json, gen/intrinsic-manifest-v30/check/adv-literal-query-neighbors.rs, spec/holes/evidence/intrinsic-manifest-v30/source-syntax-faults.json, spec/holes/evidence/intrinsic-manifest-v30/source-syntax-classified-mutation.json, spec/holes/evidence/intrinsic-manifest-v30/ported-source-mutation.txt, gen/intrinsic-manifest-v30/check/adv-source-syntax.rs, spec/holes/evidence/intrinsic-manifest-v30/round36-faults.json, spec/holes/evidence/intrinsic-manifest-v30/round36-ported.txt, gen/intrinsic-manifest-v30/check/adv-token-spellings.rs, gen/intrinsic-manifest-v30/check/adv-protection-token-boundaries.rs, spec/holes/evidence/intrinsic-manifest-v30/round42-faults.json, spec/holes/evidence/intrinsic-manifest-v30/round42-red.txt, gen/intrinsic-manifest-v30/check/adv-literal-path-domains.rs]
---

# Protected names use their full UTF-16 spelling

S47 treated a leading space before `Proxy` as insignificant. S48 treated an
unpaired low surrogate following `Proxy` as insignificant. Both contradict the
predecessor protection predicate.

## Resolution

The accepted check `protection_preserves_space_and_low_surrogate` compares the
exact and decorated spellings. It passed on the original and failed on each
changed implementation.

F03 treated `Proxy=` as the bare name `Proxy` by dropping the assignment separator.
The test `adv-literal-query-neighbors::protection_matches_predecessor_among_single_edits`
compares single-edit UTF-16 spellings with the predecessor predicate and kills F03.

R33S06 interpreted a comment suffix as source syntax and ignored it.
The check `adv-source-syntax::protection_preserves_comment_delimiters_and_contents`
compares spellings with comment suffixes against the predecessor predicate.

R36S12 stripped quotes, R36S39 stripped a double-hyphen prefix, and R36S40
removed CRLF code units.
The checks `adv-token-spellings::protection_preserves_quoted_name_spellings` and
`adv-protection-token-boundaries::protection_preserves_multicode_unit_token_boundaries`
compare the decorated names with the predecessor predicate.

R42S45 decoded escape sequences inside quoted input to the protected-name predicate.
The check `adv-literal-path-domains::protection_compares_quoted_source_escapes_literally`
keeps every supplied UTF-16 code unit in the predecessor comparison.
