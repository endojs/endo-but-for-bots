# PigIron progress tracking

Read [ROADMAP.md](ROADMAP.md) when planning or reviewing PigIron milestones.
Keep the spec graph authoritative for behavior and acceptance criteria.
When a milestone, material scope change, blocker or qualification baseline changes,
update the roadmap in the same change.
Include the date, affected profile and backend, evidence links and remaining gaps.
Distinguish native from browser results and original Test262 runs from diagnostics.
For parallel work, the integrating agent reconciles the roadmap after verification.

## Integrated behavior

Follow the [integration protocol](spec/registries/native-integration-protocol.md)
and [native workflow](targets/native/README.md) when changing engine behavior.
Start from reviewed requirements and inspect their impact, including outer Cargo sources.
Maintain exact ownership and named witnesses as part of each change.
Keep experiments provisional until the affected checks and independent review are current.
Preserve existing code that meets the reviewed contract.
Run the native workflow audit and its negative controls before committing.
Report historical observations, leaf locks and integration acceptance separately.
