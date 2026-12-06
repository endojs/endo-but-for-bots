# Incremental spec-graph adoption

Start with one integrated IronHorse requirement set and retain the production paths that meet it.
Use IronHorse `bots/llm` at `372e6adc087e4ca66700caa6380001a5b6cffc73` as the
inventory baseline.
Historical IronHorse benchmark evidence in this roadmap comes from `017ebfbe42`.
Treat PigIron's [roadmap](../../pigiron/ROADMAP.md) as a source of candidate contracts,
workloads and known gaps.
Its generated-unit counts and profile results describe a different engine and evidence scope.

## Set up the graph and evidence gate

1. Propose `rust/engine/spec/` for nodes, registries, decisions, pinned sources and holes.
   Use `rust/engine/targets/native/` for the ownership map, recipes, runner and admission checks.
   Set `--root rust/engine` and register a Rust graph target in `spec/config.json`.
   Pin the workflow to `d7a1a7842c3399a7fb6becdf87901823d17ba258`, the revision in
   [PigIron's sources](../../pigiron/spec/sources.json).
   Read `workflow/ADOPTING.md` from the pinned distribution for a new project.
   Use `workflow/UPGRADING.md` when migrating an older checkout.
   See the [graph setup](../../pigiron/README.md#inspect-the-graph) for fetch and pin commands.
   Verify the distribution version and Node 22.18 or newer.
   The native integration runner is a separate layer beside the registered Rust target.
2. Reuse the graph's requirement IDs, contract and dependency links, source pins, holes,
   `status`, `trace` and `impact`.
   Start from [PigIron's Rust target](../../pigiron/targets/rust/README.md) for graph support
   and future generated Rust units, with IronHorse-specific paths and checks.
   Adapt [native integration](../../pigiron/targets/native/README.md), especially the
   ownership and recipe validation, exact test verdicts and evidence digests.
   Its existing runner binds PigIron's package, features and cold-Map recipe.
   Give IronHorse recipes explicit manifests, package names and test binaries.
3. Propose an IronHorse decision for **retained-code qualification**.
   Version it and obtain review before awarding this status.
   This extends the workflow locally and confers no PigIron qualification.
   Record its revision and existing witnesses as inherited.
   Freeze the authored contract, vectors and expected observations before writing new checks.
   Give an independent check writer only that packet and the approved harness interface, in
   an isolated environment with no repository, history, test bodies or implementation reports.
   Record the packet digest, distinct role identities and the check writer's first submission
   digest before revealing the implementation.
   After integration, have adversarial reviewers assess the mapping and semantic sensitivity
   of the checks, and a separate adjudicator review the findings and the scoped verdict.
   Record independent checks and the retained implementation's provenance on separate fields.
   This route can earn retained-code integration qualification after review.
   Blind-generation claims require both blind roles and their original submissions under the
   [integration protocol](../../pigiron/spec/registries/native-integration-protocol.md).
4. Record graph coverage, generated-unit freshness and integrated evidence separately.
   A path mapping assigns review ownership.
   An observation binds results to inputs and the executed binaries.
   Independent checks and reviewed adverse evidence support acceptance for the declared tuple.
   A generated lock covers the declared `gen/<id>/` files and dependencies under the target's
   rules.
   Keep existing sources in place and give integrated evidence its own manifest.
   Report absent generated artifacts separately from missing integrated witnesses.
   Baseline the pilot's covered surfaces first and enumerate all other existing sources
   as inherited and unmapped, with digests.
   Reject a new orphan or a change to an unmapped source until the affected behavior is
   mapped to a reviewed requirement, recipe and owner.
   Require an explicit review for a removed path or a narrower inventory.
   If a later self-contained component warrants generation, give it a separate behavior node
   and use the target's lock, red-first and dependant-recheck workflow.

## Pilot native large Uint8Array hardening

Propose `spec/nodes/native-uint8array-harden.md` for the semantics and work requirements,
`spec/nodes/native-uint8array-harden-resume.md` for the dependent restart requirement,
and `targets/native/recipes/uint8array-harden.json` for the shared integration recipe.
Pin the direct guest `harden(view)` entry point and one native SQLite checkpoint configuration.
Author links to the Indexed TypedArray and hardening contracts, and dependencies for the meter
and checkpoint path.
Use the [profile 68 workload][views] as a vector source and historical comparison.

[views]: ../../pigiron/spec/registries/native-uint8array-hardening.md#native-finalization-cell-profile-68

Choose the IronHorse meter schedule, checkpoint version and feature set from its checkout.
PigIron's 22 credits and zero backing-page operations are observations for its own profile.

| Proposed requirement | Contract and independent witness |
| --- | --- |
| `IH-U8H-SEM-1` | Hardening returns the same fixed, attached Uint8Array, makes it nonextensible and freezes ordinary descendants. Indexed bytes remain writable through overlapping views. Check descriptors, identity and writes in both directions at the first and last byte. Include pure-indexed and fixed expando-graph controls. |
| `IH-U8H-WORK-1` | With the ordinary descriptor graph held fixed, hardening work stays bounded across an 8 B view and a 100 MiB view. Preallocate and populate backing data, then meter only the hardening delivery. Count guest work and indexed key or payload operations. Take allocation, commit and reopen measurements separately. |
| `IH-U8H-RESUME-1` | The same guest-visible outcomes and hardening work hold after a committed seed is reopened in a fresh process. Check an under-budget attempt and exact-budget replay from the same seed against the selected embedding's publication contract. Compare reopened guest state with the successful uninterrupted control. |

For the size witness, cross a short and full view with sparse and densely populated backing
where the selected IronHorse representation supports both.
Separate metadata, logical backing access and physical SQLite I/O if measured.
Establish counters that see a key walk even when bytes stay cached.
Keep timing observational.
If the checkout cannot allocate the fixture, isolate delivery cost or expose the needed counters,
record the specific hole and keep that requirement provisional.

Map the guest dispatch and hardening walk to
[`natives/dispatch.rs`](../../engine/ironhorse-vm/src/interp/natives/dispatch.rs)
and [`property/integrity.rs`](../../engine/ironhorse-vm/src/interp/property/integrity.rs),
and trace own-key enumeration through
[`property.rs`](../../engine/ironhorse-vm/src/interp/property.rs).
The walk at the baseline calls own-key enumeration twice and meters keys in both loops.
This is the first code path to inspect if the work witness fails.
Map checkpoint and adapter dependencies through
[`ironhorse-snapshot`](../../engine/ironhorse-snapshot/) and
[`ironhorse-store-sqlite`](../../endo/ironhorse-store-sqlite/).
Inventory exact touched VM, meter, snapshot and adapter files before baselining the recipe.
Include cases, binaries and supporting files in the separate evidence inventory.

The following existing test names provide inherited smoke coverage from the repository root.
Record their exact verdicts.
Add independent witnesses for the table after freezing its contract.

```sh
cargo test --locked --manifest-path rust/engine/Cargo.toml -p ironhorse-262 \
  --test harden_exotics harden_skips_typed_array_elements_but_freezes_expandos -- --exact
cargo test --locked -p ironhorse-store-sqlite \
  --test engine_lifecycle harden_and_petrify_survive_sqlite_sleep_cycles -- --exact
```

## Review and promote

- For a change to `IH-U8H-WORK-1`, run the pinned graph CLI with
  `--root rust/engine impact IH-U8H-WORK-1` after adding the nodes.
  Build a wrapper over graph impact, ownership and recipes to list owned VM and meter
  paths, exact work witnesses, and the restart dependent and its reruns.
  A production-path edit must likewise resolve to affected requirements and witnesses.
- Add an inventory and smoke job, then a dedicated native job for required 100 MiB and
  fresh-process cases.
  Record graph, recipe, sources, tools, compiler, target,
  features, Cargo locks, test binaries and per-test verdicts.
  Exercise controls for an unowned file in the covered paths, a missing named test,
  a changed input digest, reused role identities, a missing adverse verdict and a missing
  or stale transitive prerequisite.
  For semantic sensitivity, require reviewer-confirmed assertion failures when the
  work path scans indexes or the semantic path omits ordinary descendant hardening.
- Start at mapped, advance through observed and independently checked, then require a current
  adjudication record and closed relevant blockers for scoped qualification.
  An omitted, filtered or ignored witness leaves its requirement open.
  Qualify additional slices as they earn their own coverage.
  Pin the concrete counters and store configuration and use the
  [delivery rollback rules](delivery-restart.md) when reviewing restart evidence.
