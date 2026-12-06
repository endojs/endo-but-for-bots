# M3 adjudication

**Disposition.** The implementation and controls support a useful provisional, opt-in
engineering milestone for the trusted single-owner fixture. Treat operational admission
and quantified recovery bounds as open engineering issues. Independent retained-code
qualification remains open. Keep graph holes and production format, price and release claims open.

## Four earlier findings

1. **Frontier and crank binding resolved for the trial stores.** The shared publication
   planner checks the successor manifest crank count, and MemoryStore and SQLite pair prior
   metadata with the manifest before transition. SQLite also checks the pair on reads and
   disposition. The controls cover a mismatched successor and a forged persisted crank count.
2. **RegExp uses per-input checks.** The match callback debits the delivery runtime and
   polls it at matcher checkpoints. The parser now selects its delivery path separately from
   lifetime raw. The named long-match witness checks mid-operation refusal. For qualification,
   retain cold/warm and preceding-input invariance plus overflow evidence at this seam.
3. **Replay protection improved, with a scope limit.** The adapter rejects a head already
   displaced at replay entry, avoids reading committed outbox rows, and checks the restored
   head again. It reserves gross work, dispatch count, arenas, logical journal, encoded heap,
   symbol relink and full allowable output. The implementation still reads full metadata
   before comparing the head. In the restore helper it separately fetches the restore
   manifest and validates its token after decoding the heap. If another writer may advance
   after the first guard, the attempt can decode a larger head under the old reserve. Keep
   the sole-writer scope explicit or pin and check the expected manifest before any body
   read, with a metadata size guard and an interposed-writer control. Current displaced-base
   coverage proves zero A replays, not zero heap-body reads. The cost formula is a fixture
   reservation model. Establish the worst-case work of restore, relink and native loops
   or instrument and cap them independently before calling it conservative across the profile.
4. **Charging-point compatibility now source-bound for the trial.** The Endo build script
   hashes sorted, length-delimited meter, regexp, VM and adapter Rust paths and contents.
   The profile additionally binds prices, policy, boot, codec version, artifact bytes and
   limits. Add a rebuild/restore negative control for a charging-point-only edit at unchanged
   weights. Before expanding the compatibility promise beyond this build configuration,
   review feature and dependency inputs that can affect schedule or admission.

## Engineering follow-up

- `rust/endo/src/ironhorse_delivery.rs` calls `relink_crank` outside the VM's resource
  fence. The linker can install pending intrinsics and allocate against the slot ceiling.
  Verify this path at the admission limit and preserve structured error and rollback
  semantics, or establish its allocation invariant for the admitted fixture catalog.
- Mark `spec/registries/native-delivery-review.md` explicitly historical or update its
  status. It currently says there is no M3 implementation and the gate covers only the
  hardening pilot. Keep the planning ledger and its cited release obligations.
- The M3 CI workflow records exact test commands, input and generated bundle digests,
  effective Cargo artifacts/features, logs and test executable hashes. Its verifier needs
  the original local binaries. Preserve a clean final run/verify artifact, the exact revision
  and enough provenance to retrieve or reproduce binaries if independent verification is
  required. This review did not execute the hosted workflow or the complete Rust matrix.

## Evidence still required for retained qualification

- A second execution against a frozen candidate and independent predeclared raw costs and
  progress markers for the actual P1/Q1/C1 script, jobs, nested calls and later-input fixtures.
  The simple throwing script and copy arithmetic add targeted controls. Funded probes followed
  by one-short runs cannot independently establish absolute work.
- Finish the vector-level observation matrix. Include the three intra-boundary quiescence
  probes, a replay comparison of guest private state and pending continuation orthogonal to
  output and receipt, and the full before/exact/after capacity and adverse identity/fault arms.
  Keep portable and combined compartment/restart, full cleanup, and release evidence in
  their assigned later milestones.
- Keep the SQLite child-process kill and torn-tuple sensitivity controls paired with the
  actual Endo adapter black-box outcome. Record which control owns each observation. Preserve
  the independent reviewer's final verdict and distinguish authored checks from an
  independently executed qualification run.

## Verification in this review

The five frozen packet hashes verify and the packet files match the current referenced graph
documents. The current separately authored checks file is byte-identical to the retained
first submission and matches the published digest. Native inventory audit and all 21 Python
gate tests passed. `git diff --check 82aa45fb6` passed for tracked files. The working tree
was changing during the review. Historical Rust logs are useful context, with final green
Rust gate provenance to come from a fresh unchanged candidate.
