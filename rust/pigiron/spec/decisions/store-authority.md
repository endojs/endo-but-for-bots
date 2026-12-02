---
id: store-authority
kind: decision
status: decided
affects: [STORE-SNAPSHOT-1, STORE-COMPATIBILITY-1, HEAP-ROOTS-1, TURN-DELIVERY-1, AOT-EXECUTION-1]
---

# One authoritative store head and executor per vat

## Decision

The first profile has one trusted consumer that exclusively drives each vat.
The embedding protects the store, recovery files, backups and admission records from unauthorized
writers. Guests receive capabilities through the embedding.
Submitted artifacts, source strings and guest values cross their documented validation
boundaries. A malformed record discovered on a point read fails that operation.

The embedding designates one authoritative checkpoint history for each lineage.
A stale-head comparison guards publication.
The embedding maintains exclusive ownership through execution, publication, reconciliation and
dispatch. A replacement driver acquires that ownership before reopening.
The crash contract assumes fail-stop execution and functioning durable local storage.
Restore a backup as the same lineage only when it is consistent with the consumer's acknowledged
input frontier and output history. Independent histories require distinct lineages and a policy
for handles and committed output authority.

A privileged storage writer falls outside the integrity guarantee. A content digest alone
cannot authenticate which admission was authorized or establish the freshest checkpoint.

## Alternatives

Support storage supplied by an untrusted host. This would require an independently trusted
checkpoint commitment, authenticated point records, and freshness or rollback protection.
Replacement capability records and older valid heads would need to be rejected while
preserving cold lookup bounds.
