//! `endot-ih`: the xst-analogue test262 runner for the Rust engine
//! (design [`designs/ironhorse-test262-convergence.md`] § Part 2,
//! "Harness -> `endot-ih`"). It plays for ironhorse exactly the role
//! `xs/tools/xst.c` + `xst262.c` (@ `48ee02d8cfe0`) play for XS, plus the
//! one thing `xst` never had: a differential oracle.
//!
//! This module is the runner core (rollout step 1): full YAML frontmatter
//! ([`crate::frontmatter`]), the ironhorse not-yet-implemented feature skip list
//! + `--features-include`, sloppy+strict double-run mode selection, negative
//! verdicts (constructor name vs `negative.type`, stack/memory aborts accepted for an expected
//! `RangeError`), the dual-run oracle wiring (verdict + observable agreement
//! gating, computron advisory, `--gate-meter-exact`, `--repeat N`
//! determinism), and the xst-shaped YAML report (`mode:` / `skip:` /
//! `fail:` plus the ironhorse `advisory:` and `skip-detail:` extensions).
//!
//! It subsumes the dual-run harness rather than sitting beside it: the same
//! `assemble()` order (`sta.js`, `assert.js`, includes, body) and the same
//! [`crate::dual_run`] differential, with the verdict layer grown on top.
//! The oracle and Ironhorse both execute source-level programs. Parse-phase
//! negatives therefore compare the two front ends directly.

use crate::expectations::{Mode, Outcome};
use crate::frontmatter::{self, Frontmatter, Negative};
use crate::report::CaseRecord;
use crate::{Agreement, AsyncDualRun, DualRun, IronhorseCompile};
use ironhorse_vm::halt_labels::{is_not_implemented_label, is_refused_label};
use ironhorse_vm::{Halt, RunOutcome};
use std::collections::{BTreeMap, HashSet};
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// The ironhorse not-yet-implemented feature skip list — the analogue of
/// `xst262.c`'s 13-entry `gxFeatures`. A test whose frontmatter `features:`
/// names any of these is skipped before it runs, reported in the report's
/// `skip:` section by feature name (design § Part 2, "ironhorse skip list").
///
/// This is deliberately the coarse, well-known not-landed surface, not an
/// exhaustive enumeration of every unimplemented feature: the honest split
/// still names everything else at the exact unsupported opcode when a run
/// reaches it (`skip-detail:`), so an under-inclusive list only moves a skip
/// from `feature:` to `unsupported-opcode:`, never hides it. Trimmed as the
/// stage ladder lands each surface; `--features-include <feature>` opts a
/// set back in (e.g. `ses-xs-parity` once stage-4 lockdown/Compartment
/// lands), matching the npm `test262-harness` idiom the repo drives `xst`
/// with.
pub const DEFAULT_ENDOR_SKIP_FEATURES: &[&str] = &[
    // xst `gxFeatures` analogues — surfaces ironhorse does not implement.
    "ShadowRealm",
    // `Atomics`/`SharedArrayBuffer` are now implemented single-agent
    // (`ironhorse-vm::interp` `create_atomics` + the `SharedArrayBuffer`
    // constructor). The truly multi-agent slice (`$262.agent`) is a structural
    // host exclusion below, not a feature pre-skip.
    "tail-call-optimization",
    "IsHTMLDDA",
    // `lockdown` LEFT this list: `create_hardened_globals` binds it alongside
    // `harden` and `petrify` (`designs/ironhorse-native-lockdown.md`).
    // `Compartment` left it too: `Native::Compartment` is a guest intrinsic
    // (`designs/ironhorse-guest-compartment.md`), so a case declaring
    // `features: [Compartment]` now RUNS rather than pre-skipping, and the two
    // `ses-xs-parity` cases that declare it are covered.
    // `mutabilities` was never on it and is still unbound; nothing in the
    // corpus declares it as a feature.
    //
    // A note kept from when `Compartment` was listed, because the file's own
    // history is misleading on it: an earlier revision of this comment called
    // these a "named scope fold" that self-names an honest
    // `Halt::NotImplemented`. Measured 2026-09-16, an unbound global was a
    // plain `ReferenceError` with no dispatch behind it at all. Do not infer
    // a halt from an absence.
    //
    // Hardened-JavaScript / SES parity opt-in set: selects a corpus rather
    // than naming a surface, so it stays opt-in through `--features-include`
    // however much of that surface has landed.
    "ses-xs-parity",
];

/// The SES lockdown/compartment mode — endot-ih's analogue of `xst262.c`'s
/// `-l` / `-lc` / `-c` (design § Part 2, the lockdown/compartment row). It
/// selects the Hardened-JavaScript setup applied to every case before it
/// runs, exactly as `xst` calls `lockdown()` and/or evaluates the body in a
/// `Compartment`. This is the engine-side entry point of the "ironhorse as a
/// third `packages/test262-runner` host alongside `xst` and `node`" the
/// engine design promises: the `ses-xs-parity` axis runs `xst -l`, `node`
/// with the SES prelude, and `endot-ih -l`.
///
/// `lockdown()` is a guest-callable native. [`SesMode::Lockdown`] runs it in
/// a setup Script after the harness and before compiling/evaluating the case.
/// It must be a separate phase: prepending a call to the case would let case
/// declarations shadow it and would disable raw directive prologues/hashbangs.
/// The executable regressions live in `tests/lockdown_setup.rs`.
///
/// `Compartment` has landed too (`Native::Compartment`,
/// `designs/ironhorse-guest-compartment.md`), so a corpus case that reads
/// `Compartment.prototype` RUNS under `-l` rather than pre-skipping on
/// `feature:Compartment`. The `-c`/`-lc` wraps are still whole-case *named*
/// pre-skips ([`SesMode::unimplemented_skip`]) — not because the constructor
/// is missing, but because nobody has yet run the corpus under a compartment
/// wrap and read the result. See that function.
///
/// The three remain independent: `lockdown()` landing did nothing for
/// `-c`/`-lc`, and neither did `Compartment`'s.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SesMode {
    /// No lockdown/compartment setup (the default; `xst` with no `-l`/`-c`).
    #[default]
    None,
    /// `-l`: `lockdown()` before the case (freeze the shared intrinsics).
    Lockdown,
    /// `-c`: evaluate the case body in a fresh `Compartment`.
    Compartment,
    /// `-lc`: `lockdown()`, then evaluate the body in a `Compartment`.
    LockdownCompartment,
}

impl SesMode {
    /// Parse the `xst`-shaped mode token (`l` / `lc` / `c`), as it appears
    /// after the `-` on the CLI or as the `--ses-mode` value.
    pub fn parse(token: &str) -> Option<SesMode> {
        match token {
            "l" => Some(SesMode::Lockdown),
            "c" => Some(SesMode::Compartment),
            "lc" | "cl" => Some(SesMode::LockdownCompartment),
            _ => None,
        }
    }

    /// The short `xst` name of the mode (`l` / `lc` / `c`), for the report's
    /// `mode:` section; `none` for [`SesMode::None`].
    pub fn short(self) -> &'static str {
        match self {
            SesMode::None => "none",
            SesMode::Lockdown => "l",
            SesMode::Compartment => "c",
            SesMode::LockdownCompartment => "lc",
        }
    }

    // **There is deliberately no `prelude()` here.** There was: a
    // `"lockdown();\n{body}"` template whose only callers were its own unit
    // tests, which is how `-l` came to run a whole corpus unlocked while a
    // green test asserted on the template (§ Status of
    // `designs/ironhorse-native-lockdown.md`). What the mode contributes now
    // is written once, in `assemble`, where the setup Script is built, and
    // `a_lockdown_mode_actually_splices_the_call` asserts on what that
    // PRODUCES. A second description of the same thing is what there is no
    // room for.

    /// The honest named skip a mode incurs while its guest surface is a scope
    /// fold, or `None` once ironhorse exposes the guest `lockdown`/`Compartment`
    /// surface. This is the single seam that flips these modes from
    /// whole-case named skips to real runs when the surface lands — remove a
    /// match arm (and the matching entry in [`DEFAULT_ENDOR_SKIP_FEATURES`])
    /// as each guest builtin is implemented.
    ///
    /// `Some` has two consumers, and they want different things from it. The
    /// per-case gate below records the skip for a library caller. The
    /// `endot-ih` binary instead REFUSES to start, because a run in which
    /// every case pre-skips exits 0 and reads as a pass — see
    /// `bin/endot_ih.rs::refuse_unimplemented_ses_mode`.
    pub fn unimplemented_skip(self) -> Option<&'static str> {
        match self {
            SesMode::None => None,
            // `lockdown()` is a guest-callable native
            // (`ironhorse-vm::Interp::do_lockdown`), so `-l` runs the corpus
            // rather than pre-skipping it.
            SesMode::Lockdown => None,
            // Still folded, but NOT for the reason recorded here until the
            // guest `Compartment` landed. `new Compartment()` exists now
            // (`designs/ironhorse-guest-compartment.md`), so the wrap is
            // expressible; what has not happened is measuring the corpus
            // under it. Turning these on means running 35891 files in a
            // compartment against the oracle in both modes and reading the
            // result, which is its own change and its own number.
            //
            // The skip reasons keep their names so `report.rs`'s
            // classification and the expectation files that quote them do not
            // churn ahead of that measurement.
            SesMode::Compartment => Some("ses-mode:compartment-unimplemented"),
            SesMode::LockdownCompartment => Some("ses-mode:lockdown-compartment-unimplemented"),
        }
    }
}

/// Runner configuration, derived from the CLI (design § Part 2, "dual-run
/// oracle wiring").
#[derive(Debug, Clone)]
pub struct Config {
    /// `--oracle` (default on) / `--no-oracle`: gate on verdict + observable
    /// agreement with the XS oracle. With it off, ironhorse's own verdict
    /// stands and an oracle disagreement cannot fail the build (it is
    /// demoted to a named skip).
    pub oracle: bool,
    /// `--prelude <file>`: source evaluated after the harness includes and
    /// before the case body, the way `test262-harness --prelude` does it for
    /// the xs and node hosts.
    ///
    /// This is the SHIM route to Hardened JavaScript, and it is how the other
    /// two hosts in the `ses-xs-parity` axis actually run: `test262:xs` passes
    /// `--prelude prelude/xs.js` and no `-l`, so XS's native `lockdown` is
    /// overwritten by the shim's while its native `harden` stays -- `xst.c`
    /// installs both. Ironhorse with `prelude/ironhorse.js` takes the same
    /// shape: its own `harden`, the shim's `lockdown`.
    ///
    /// [`SesMode`] is the separate, NATIVE route. Its `-l` half is now
    /// implemented, so the two routes to a locked-down realm coexist and a
    /// caller picks one: `--prelude prelude/ironhorse.js` runs SES's
    /// `lockdown()` (which overwrites the native binding, exactly as it
    /// overwrites XS's), while `-l` alone runs the engine's. `-c`/`-lc` still
    /// need a guest `Compartment` and a prelude is still the only way to get
    /// one.
    pub prelude: Option<String>,
    /// Compatibility flag: XS cost drift is always advisory.
    /// Ironhorse's release corpus, not oracle cost parity, gates metering.
    pub gate_meter_exact: bool,
    /// `--repeat N`: re-run ironhorse N times and require identical execution observations
    /// across runs — the unconditional determinism gate. Default 1 (no
    /// extra runs).
    pub repeat: u32,
    /// `--features-include <feature>`: features to remove from the skip set
    /// (opt them into the run).
    pub features_include: Vec<String>,
    /// `-l` / `-lc` / `-c` / `--ses-mode <l|lc|c>`: the SES lockdown/
    /// compartment mode applied to every case (the third-host `ses-xs-parity`
    /// axis runs `-l`). Default [`SesMode::None`].
    pub ses_mode: SesMode,
    /// `--feature-filter <feature>`: run **only** cases whose frontmatter
    /// `features:` lists this (the `test262-harness --features-include`
    /// semantics the repo drives `xst`/`node` with — distinct from
    /// endot-ih's skip-list `--features-include`). Empty = no filter. Used
    /// to restrict a whole-tree walk to the `ses-xs-parity` axis.
    pub feature_filter: Vec<String>,
    /// `--case-timeout SECS`: the hard wall-clock bound on each mode a case
    /// runs, so a default two-mode case gets twice it. Both the XS
    /// oracle and the ironhorse VM can non-terminate on a pathological source
    /// (e.g. `for (const i = 0; i < 1; i++) {}`, where a missing
    /// assign-to-const `TypeError` spins the loop), so each case is dispatched
    /// under this deadline. An Ironhorse-only non-terminator is an
    /// `ironhorse-hang` failure; an oracle-only one is an infrastructure skip.
    /// Either outcome avoids wedging the whole per-directory batch process. `0`
    /// disables the bound (an unbounded inline run), which is the **library
    /// default**: an in-process caller runs exactly as it did before this field
    /// existed. The
    /// bound is CLI *policy* — `ironhorse-xst` (and the sweep it drives) opts in
    /// to [`DEFAULT_CASE_TIMEOUT_SECONDS`], so a bound is never imposed on a
    /// caller that did not ask for one and a case's verdict never becomes
    /// load-dependent behind its back.
    pub per_case_timeout_seconds: u64,
}

/// The `ironhorse-xst` CLI's default per-case wall-clock bound (seconds).
/// Comfortably above the millisecond a normal dual-run takes — a case that needs
/// longer is non-terminating, not slow. This is CLI policy only; the library
/// [`Config::default`] leaves the bound off (see [`Config::per_case_timeout_seconds`]).
pub const DEFAULT_CASE_TIMEOUT_SECONDS: u64 = 10;

/// The native stack pinned on each bounded per-case worker thread. Matches the
/// repo's engine-thread convention (`rust/endo/src/endo.rs`, `inproc.rs`): 32
/// MiB, comfortably above the main thread's ~8 MiB, so relocating a case onto a
/// spawned thread never shrinks the stack the recursive-descent parser and the
/// XS oracle's C parser recurse on.
const CASE_THREAD_STACK_BYTES: usize = 32 * 1024 * 1024;

impl Default for Config {
    fn default() -> Self {
        Config {
            oracle: true,
            gate_meter_exact: false,
            repeat: 1,
            features_include: Vec::new(),
            ses_mode: SesMode::None,
            prelude: None,
            feature_filter: Vec::new(),
            // Off by default: the library imposes no bound on a caller that did
            // not ask for one. The CLI opts in to DEFAULT_CASE_TIMEOUT_SECONDS.
            per_case_timeout_seconds: 0,
        }
    }
}

/// One case's verdict — the section of the xst-shaped report it lands in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// Ran end-to-end and met the bar (positive: completion and observable agreement with
    /// the oracle; negative: the expected-type abort). The report's covered
    /// tally.
    Covered,
    /// Skipped before running — a declared-unimplemented feature, an
    /// unavailable host shape, or an unavailable SES mode. The report's
    /// `skip:` section (xst's feature/flag skips).
    PreSkip(String),
    /// Skipped after attempting the run, named by the exact opcode / value /
    /// structural reason that stopped it — the honest split the port's
    /// progress instrument. The report's `skip-detail:` section (an ironhorse
    /// extension over `xst`).
    RunSkip(String),
    /// A real failure the bar forbids: a divergence from the oracle verdict
    /// or observable, an over-acceptance, a stale engine-versioned raw meter
    /// pin (Iron Horse's OWN frozen cost — never XS's), or a determinism
    /// failure. The report's `fail:` section.
    Fail(String),
}

/// The outcome of running one case through the mode/verdict machinery.
#[derive(Debug, Clone)]
pub struct CaseResult {
    pub verdict: Verdict,
    /// A strict variant was selected but deliberately omitted by a mode policy
    /// (currently the exact-metering corpus or an unavailable SES mode).
    pub strict_skipped: bool,
    /// The case was covered but ironhorse's computrons differed from the
    /// oracle's — advisory telemetry, never a failure by itself (design §
    /// Metering, accuracy-over-parity). Feeds the `advisory:` section.
    pub computron_gap: bool,
    /// Outcomes retained before the sloppy/strict pair is folded into the
    /// file-level verdict. Empty for legacy/single-mode callers, for which the
    /// report keeps its historical inference.
    pub mode_outcomes: Vec<(Mode, Outcome)>,
    /// The modes in which ironhorse, judged alone against the test's own
    /// assertions, passed: a positive case whose run returned normally (and,
    /// for an async case, signaled `$DONE` success with no unhandled
    /// rejection). The oracle has no vote here. This is the spec grade's
    /// observation; [`Self::mode_outcomes`] stays the oracle-relative record
    /// the observation lists keep. Empty where a path makes no such claim,
    /// which credits nothing beyond a covered pass.
    pub spec_pass_modes: Vec<Mode>,
}

fn expectation_outcome(verdict: &Verdict) -> Outcome {
    match verdict {
        Verdict::Covered => Outcome::Pass,
        Verdict::Fail(reason) => Outcome::Fail(reason.clone()),
        Verdict::PreSkip(reason) | Verdict::RunSkip(reason) => Outcome::Skip(reason.clone()),
    }
}

fn preskip(reason: &str) -> CaseResult {
    CaseResult {
        verdict: Verdict::PreSkip(reason.to_string()),
        strict_skipped: false,
        computron_gap: false,
        mode_outcomes: Vec::new(),
        spec_pass_modes: Vec::new(),
    }
}

/// The guest Hardened-JavaScript surface a `--prelude` supplies, and which is
/// therefore no longer missing once one is given.
///
/// These are in [`DEFAULT_ENDOR_SKIP_FEATURES`] because the ENGINE does not
/// implement them. A prelude does not change that -- it is the shim route, not
/// the native one -- but it does make them present for the run, and a
/// `feature:Compartment` skip on a run whose prelude defines `Compartment` is
/// no longer an honest name for what happened.
///
/// `ses-xs-parity` is deliberately NOT here: it selects a corpus rather than
/// naming a surface, and stays opt-in through `--features-include`.
///
/// **Both names are now inert**, and the list is kept for what it says rather
/// than for what it does. The filter below is an intersection with
/// [`DEFAULT_ENDOR_SKIP_FEATURES`], and neither `lockdown` nor `Compartment`
/// is on that list any more -- the engine binds both
/// (`designs/ironhorse-native-lockdown.md`,
/// `designs/ironhorse-guest-compartment.md`). Keeping them makes the pair
/// readable as "the surface a prelude supplies" rather than as "the surface
/// the engine lacks", which are now disjoint: a prelude still supplies both,
/// it is simply no longer the only way to get either.
const FEATURES_SUPPLIED_BY_PRELUDE: &[&str] = &["lockdown", "Compartment"];

/// The effective feature skip set: the default not-implemented list minus
/// anything `--features-include` opted back in, and minus anything a
/// `--prelude` supplies.
fn effective_skip_features(cfg: &Config) -> HashSet<String> {
    let opted: HashSet<&str> = cfg.features_include.iter().map(|s| s.as_str()).collect();
    let prelude_supplies =
        |f: &str| cfg.prelude.is_some() && FEATURES_SUPPLIED_BY_PRELUDE.contains(&f);
    DEFAULT_ENDOR_SKIP_FEATURES
        .iter()
        .filter(|f| !opted.contains(**f) && !prelude_supplies(f))
        .map(|f| f.to_string())
        .collect()
}

/// Strict-mode selection from a case's `flags` — ironhorse's mirror of
/// `xst262.c`'s default two-run (sloppy then strict) with the `onlyStrict` /
/// `noStrict` / `raw` selectors. Returns `(run_sloppy, run_strict,
/// only_strict)`. Module-goal cases use their own single execution mode before
/// this is consulted.
pub fn strict_mode_status(flags: &[String]) -> (bool, bool, bool) {
    let has = |name: &str| flags.iter().any(|f| f == name);
    if has("onlyStrict") {
        return (false, true, true);
    }
    // `raw` runs the body verbatim (no harness, no "use strict" prologue);
    // `noStrict` selects the single sloppy run.
    if has("noStrict") || has("raw") {
        return (true, false, false);
    }
    // The test262 default: two runs, sloppy then strict.
    (true, true, false)
}

/// The constructor name carried by a stringified thrown value —
/// `String(new TypeError("m"))` is `"TypeError: m"`, so the constructor is
/// the text before the first `:`; a bare `"RangeError"` (empty message) is
/// itself. This is the same shape `xst262.c`'s verdict compares against
/// `negative.type`.
pub fn constructor_name(err: &str) -> &str {
    match err.find(':') {
        Some(i) => err[..i].trim(),
        None => err.trim(),
    }
}

fn ironhorse_completed(a: Agreement) -> bool {
    matches!(
        a,
        Agreement::BothComplete | Agreement::IronhorseOnlyComplete
    )
}

pub(crate) fn oracle_completed(a: Agreement) -> bool {
    matches!(a, Agreement::BothComplete | Agreement::OracleOnlyComplete)
}

/// Does the oracle's run satisfy an expected runtime negative of type `ty`?
/// The oracle must have aborted with a thrown value whose constructor name
/// is `ty`, or — for an expected `RangeError` — exited on a memory/stack
/// abort (`xst262.c` accepts a machine memory/stack exit for a `RangeError`).
pub fn oracle_negative_ok(ty: &str, run: &DualRun) -> bool {
    if oracle_completed(run.agreement) {
        return false;
    }
    if xs_oracle::is_resource_abort(run.oracle_exit_status) {
        return ty == "RangeError";
    }
    constructor_name(&run.oracle_error) == ty
}

/// Does ironhorse's run satisfy an expected runtime negative of type `ty`? A
/// JS-level `Throw` whose constructor name is `ty`, or — for an expected
/// `RangeError` — ironhorse's fixed-geometry stack overflow or meter abort,
/// which map to XS's memory/stack-exit acceptance (design § Part 2,
/// "Negative verdict").
pub fn ironhorse_negative_ok(ty: &str, run: &DualRun) -> bool {
    match &run.ironhorse_halt {
        Halt::Throw { rendered: s, .. } => constructor_name(s) == ty,
        Halt::StackOverflow(_) | Halt::MeterAbort => ty == "RangeError",
        _ => false,
    }
}

/// Separately compiled test setup and subject. Harness includes and optional
/// SES prelude run before native lockdown. Raw subjects omit the harness and
/// optional prelude, while still receiving the host-selected native lockdown.
#[derive(Debug)]
struct Assembly {
    setup: String,
    body: String,
}

/// Test setup and subject are different scripts, as in xst262.c. Concatenating
/// them lets case declarations hijack lockdown and destroys raw directive
/// prologues/hashbangs. Setup ends with an inert completion value so capturing
/// it cannot run guest coercion between phases.
///
/// This is also where the `ironhorse-meter-5-raw-N` pins changed meaning: the
/// subject's raw cost is now its own, where a concatenated source charged it
/// for the harness as well. The 66 harness-using pins in `test/ironhorse/`
/// were regenerated against the case script alone, each dropping the same
/// 9,182,752 raw units; the `raw`-flagged pins, which never carried a harness,
/// are unchanged. `corpus_conversion_equivalence` is the gate that reads them.
fn assemble(
    harness_dir: &Path,
    src: &str,
    fm: &Frontmatter,
    prelude: Option<&str>,
    ses_mode: SesMode,
) -> Result<Assembly, String> {
    let mut setup = String::new();
    if !fm.flags.iter().any(|f| f == "raw") {
        let read = |name: &str| -> Result<String, String> {
            std::fs::read_to_string(harness_dir.join(name))
                .map_err(|e| format!("structural:missing-harness:{name}:{e}"))
        };
        setup.push_str(&read("sta.js")?);
        setup.push_str("\n;\n");
        setup.push_str(&read("assert.js")?);
        setup.push_str("\n;\n");
        for inc in &fm.includes {
            setup.push_str(&read(inc)?);
            setup.push_str("\n;\n");
        }
        if let Some(prelude) = prelude {
            setup.push_str(prelude);
            setup.push_str("\n;\n");
        }
    }
    match ses_mode {
        SesMode::None => {}
        SesMode::Lockdown => setup.push_str("lockdown();\n"),
        _ => return Err(ses_mode.unimplemented_skip().unwrap().into()),
    }
    setup.push_str("void 0;\n");
    Ok(Assembly {
        setup,
        body: src.into(),
    })
}

fn assemble_strict(
    harness_dir: &Path,
    src: &str,
    fm: &Frontmatter,
    prelude: Option<&str>,
    ses_mode: SesMode,
) -> Result<Assembly, String> {
    let mut assembly = assemble(harness_dir, src, fm, prelude, ses_mode)?;
    // A hashbang must remain the first line even when the host requests strict
    // execution; the directive belongs immediately after that comment.
    assembly.body = if src.starts_with("#!") {
        let line_end = src.find('\n').map_or(src.len(), |i| i + 1);
        format!(
            "{}\n\"use strict\";\n{}",
            &src[..line_end],
            &src[line_end..]
        )
    } else {
        format!("\"use strict\";\n{src}")
    };
    Ok(assembly)
}

fn run_assembly(assembly: &Assembly, signal: Option<&str>) -> Option<Vec<AsyncDualRun>> {
    crate::dual_run_scripts(&[&assembly.setup, &assembly.body], signal)
}

fn phase_fingerprint(runs: &[AsyncDualRun]) -> Vec<Fingerprint> {
    runs.iter().map(Fingerprint::asynchronous).collect()
}

/// Classify a setup phase that did not complete.
///
/// A structural stop IronHorse names in setup is the same honest named skip it
/// would be in the body: a harness include that reaches an unimplemented
/// opcode, or a profile refusal, means the case never ran, and reporting that
/// as a conformance failure counts a case IronHorse declined as a case
/// IronHorse got wrong. Concatenation used to give those cases the body's
/// classification for free, because there was only one script.
///
/// Everything else stays a failure, and deliberately: a harness or `--prelude`
/// that THROWS is a broken lane rather than a property of the case, and a
/// setup error must never be able to satisfy a negative case's expectation
/// (`lockdown_setup.rs::setup_errors_cannot_satisfy_a_negative_case`).
fn setup_halt_verdict(halt: &Halt) -> Verdict {
    match halt {
        // One refusal is never the case's business: the mode's own
        // `lockdown()` giving up means `-l` did not lock anything down, and a
        // named skip would turn that into a quiet wave of unrun cases. The
        // lane has been mis-read that way once already (§ Status of
        // `designs/ironhorse-native-lockdown.md`).
        Halt::Refused(op) if op.starts_with("lockdown:") => {
            Verdict::Fail(format!("setup failed: the mode's lockdown refused: {op}"))
        }
        Halt::NotImplemented(op) => declined_verdict(op),
        Halt::Refused(op) => refused_verdict(op),
        Halt::Decode(_) => Verdict::RunSkip("parse-or-decode".into()),
        other => Verdict::Fail(format!("setup failed: ironhorse={other:?}")),
    }
}

fn setup_failure(runs: &[AsyncDualRun]) -> Option<Verdict> {
    if runs.len() == 2 {
        return None;
    }
    let Some(phase) = runs.first() else {
        return Some(Verdict::Fail("setup did not execute".into()));
    };
    Some(match setup_halt_verdict(&phase.run.ironhorse_halt) {
        // The oracle's side belongs in the message only when this is a
        // failure; a named skip is IronHorse's own classification.
        Verdict::Fail(_) => Verdict::Fail(format!(
            "setup failed: oracle={:?} ironhorse={:?}",
            phase.run.oracle_error, phase.run.ironhorse_halt
        )),
        named => named,
    })
}

struct Eval {
    outcome: Verdict,
    computron_gap: bool,
    /// Ironhorse alone met the test's own expectation ([`ironhorse_alone_passes`]).
    spec_pass: bool,
}

/// The spec grade's verdict on one run, judged on ironhorse alone (design
/// `designs/ironhorse-test262-grading-discipline.md`, § Two axes in one run):
/// a covered pass, or what the runner would call covered with the oracle's
/// vote removed. A positive case passes when ironhorse ran it to a normal
/// return; an async case must also have called `$DONE` without error and left
/// no rejection unobserved. A parse- or resolution-phase negative passes when
/// ironhorse's own front end rejected the source, and a runtime negative when
/// ironhorse threw the expected type ([`ironhorse_negative_ok`]). A
/// nondeterministic run never passes.
fn ironhorse_alone_passes(
    outcome: &Verdict,
    run: &DualRun,
    fm: &Frontmatter,
    async_run: Option<&AsyncDualRun>,
) -> bool {
    if let Some(async_run) = async_run {
        if async_run.ironhorse_unhandled_rejection
            || async_run.ironhorse_signal.as_deref() != Some("Test262:AsyncTestComplete")
        {
            return false;
        }
    }
    if matches!(outcome, Verdict::Covered) {
        return true;
    }
    if matches!(outcome, Verdict::Fail(reason) if reason.starts_with("nondeterministic")) {
        return false;
    }
    match &fm.negative {
        None => matches!(run.ironhorse_halt, Halt::Return),
        Some(neg) if neg.phase == "parse" || neg.phase == "resolution" => {
            matches!(run.ironhorse_compile, IronhorseCompile::Rejected(_))
        }
        Some(neg) => !ironhorse_completed(run.agreement) && ironhorse_negative_ok(&neg.ty, run),
    }
}

/// Compute one case's verdict from a dual-run record already in hand and its
/// frontmatter (the negative/positive split). Shared by the synchronous
/// [`evaluate`] path and the async path ([`run_async_case`]), which supplies
/// its own dual-run so it can additionally read the completion latch.
// Proprietary corpus cases may pin an engine-versioned raw total, for example
// `ironhorse-meter-10-raw-N`: Iron Horse's own frozen cost, the only meter
// value the gate can fail on. The historical `ironhorse-meter-exact` tag
// (XS-computron evidence) also matches this predicate but activates no gate:
// XS cost drift is always advisory (XS-computron parity is a non-goal), and
// the generator no longer emits that tag. Keep semantics and strict-mode
// rules identical, and reject malformed/conflicting pins when the gate is
// enabled.
fn is_exact_meter_feature(feature: &str) -> bool {
    feature.starts_with("ironhorse-meter-") && feature != "ironhorse-meter-determinism"
}

fn verdict_for(cfg: &Config, run: &DualRun, fm: &Frontmatter, meter_exact_gate: bool) -> Verdict {
    let pins: Vec<_> = fm
        .features
        .iter()
        .filter(|feature| {
            is_exact_meter_feature(feature) && feature.as_str() != "ironhorse-meter-exact"
        })
        .collect();
    let outcome = match &fm.negative {
        Some(neg) => evaluate_negative(cfg, run, neg),
        None => evaluate_positive(cfg, run, &fm.features, meter_exact_gate && pins.is_empty()),
    };
    if meter_exact_gate && !pins.is_empty() {
        let active = ironhorse_vm::meter::COST_TABLE_VERSION;
        let mut releases = BTreeMap::new();
        for pin in pins {
            let parsed = pin
                .split_once("-raw-")
                .and_then(|(release, raw)| Some((release, raw.parse::<u64>().ok()?)));
            let Some((release, raw)) = parsed else {
                return Verdict::Fail(format!("invalid raw meter pin: {pin}"));
            };
            // Meter 10 is the retained corpus baseline. Every exact case
            // also needs a pin for the engine actually running the case.
            if (release != active && release != "ironhorse-meter-10")
                || releases.insert(release, raw).is_some()
            {
                return Verdict::Fail(format!("invalid or duplicate meter release: {release}"));
            }
        }
        if fm.features.iter().any(|f| f == "ironhorse-meter-exact") {
            return Verdict::Fail("conflicting legacy and release-specific meter pins".into());
        }
        let Some(&expected) = releases.get(active) else {
            return Verdict::Fail(format!("missing raw meter pin for {active}"));
        };
        if matches!(outcome, Verdict::Covered) && run.ironhorse_meter_raw != expected {
            return Verdict::Fail(format!(
                "{active} meter violation: expected={expected} actual={} raw",
                run.ironhorse_meter_raw
            ));
        }
    }
    outcome
}

/// Evaluate one assembled sloppy source against the oracle differential.
fn evaluate(cfg: &Config, assembly: &Assembly, fm: &Frontmatter, meter_exact_gate: bool) -> Eval {
    let Some(runs) = run_assembly(assembly, None) else {
        return Eval {
            outcome: Verdict::RunSkip("oracle-machine-error".into()),
            computron_gap: false,
            spec_pass: false,
        };
    };
    if let Some(outcome) = setup_failure(&runs) {
        return Eval {
            outcome,
            computron_gap: false,
            spec_pass: false,
        };
    }
    let run = &runs.last().unwrap().run;
    let outcome = if determinism_violation(cfg.repeat, &phase_fingerprint(&runs), || {
        run_assembly(assembly, None).map(|runs| phase_fingerprint(&runs))
    }) {
        nondeterministic(cfg.repeat)
    } else {
        verdict_for(cfg, run, fm, meter_exact_gate)
    };
    let computron_gap =
        matches!(outcome, Verdict::Covered) && run.oracle_computrons != run.ironhorse_computrons;
    let spec_pass = ironhorse_alone_passes(&outcome, run, fm, None);
    Eval {
        outcome,
        computron_gap,
        spec_pass,
    }
}

fn evaluate_positive(
    cfg: &Config,
    run: &DualRun,
    features: &[String],
    meter_exact_gate: bool,
) -> Verdict {
    // Structural ironhorse stops name themselves — the honest skip. An
    // engine-invariant halt is the opposite and is decided first: the engine
    // reports its own state as wrong, which no agreement shape can excuse.
    match &run.ironhorse_halt {
        Halt::NotImplemented(op) => return declined_verdict(op),
        Halt::Refused(op) => return refused_verdict(op),
        Halt::EngineInvariant(label) => return engine_invariant_failure(label),
        Halt::Panic(ironhorse_vm::PanicKind::EngineFault { message, .. }) => {
            return Verdict::Fail(format!("engine-fault:{message}"));
        }
        Halt::Decode(_) => return Verdict::RunSkip("parse-or-decode".into()),
        _ => {}
    }
    let _ = meter_exact_gate; // Legacy CLI flag retained; cost drift is advisory.
    match run.agreement {
        Agreement::BothComplete => {
            if run.result_agrees {
                Verdict::Covered
            } else if run.ironhorse_result == "[object Object]" {
                // A non-primitive completion ironhorse renders as its Reference
                // stub where the oracle's `String()` differs — a built-in
                // coercion gap, honestly named, not a covered-grammar error.
                Verdict::RunSkip("non-primitive-completion".into())
            } else {
                Verdict::Fail(format!(
                    "result divergence: oracle={:?} ironhorse={:?}",
                    run.oracle_result, run.ironhorse_result
                ))
            }
        }
        Agreement::BothAbort => {
            match &run.ironhorse_halt {
                Halt::Throw {
                    rendered: thrown, ..
                } => {
                    if run.error_agrees {
                        if constructor_name(&run.oracle_error) == "Test262Error" {
                            // Both engines threw the harness's own assertion error:
                            // the test's assertions failed identically in XS and in
                            // ironhorse. That is a *shared* conformance gap ironhorse
                            // must still close (the harness ran ironhorse far enough
                            // to assert and it lost), never a covered pass.
                            Verdict::RunSkip("shared-test262-failure".into())
                        } else {
                            // Positive tests must complete, including raw tests.
                            // Identical uncaught native errors or primitive throws
                            // can stop both engines before the assertions run.
                            Verdict::RunSkip("shared-positive-test-failure".into())
                        }
                    } else if let Some(skip) = oracle_unresolved_name_skip(run) {
                        skip
                    } else if let Some(skip) = oracle_assertion_wrapped_host_skip(run, features) {
                        skip
                    } else {
                        let oracle_ctor = constructor_name(&run.oracle_error);
                        let ironhorse_ctor = constructor_name(thrown);
                        if is_native_error_constructor(oracle_ctor) && oracle_ctor != ironhorse_ctor
                        {
                            // The oracle threw a native error constructor ironhorse
                            // claims to implement, and ironhorse threw a different
                            // one (or the harness's `Test262Error`): the error
                            // model diverged, which is a wrong answer the bar
                            // forbids, not a built-in gap.
                            oracle_disagreement(
                                cfg,
                                "abort-type-differs",
                                format!(
                                    "abort-type divergence: oracle threw {:?} ironhorse threw {:?}",
                                    run.oracle_error, thrown
                                ),
                            )
                        } else if is_native_error_constructor(oracle_ctor)
                            && oracle_ctor == ironhorse_ctor
                        {
                            // Preserve the constructor subgroup and both rendered
                            // values so expectations gate changes to message fidelity.
                            oracle_disagreement(
                            cfg,
                            "error-message-differs",
                            format!("error-message-differs:{oracle_ctor}: oracle={:?} ironhorse={:?}", run.oracle_error, thrown),
                        )
                        } else {
                            oracle_disagreement(
                                cfg,
                                "abort-value-differs",
                                format!(
                                    "abort-value-differs: oracle={:?} ironhorse={:?}",
                                    run.oracle_error, thrown
                                ),
                            )
                        }
                    }
                }
                // ironhorse aborted for a limit reason (stack/meter) the oracle
                // cannot share: an ironhorse limitation, not a semantic lie.
                _ => Verdict::RunSkip("ironhorse-aborted-limit".into()),
            }
        }
        // ironhorse completed a source the oracle rejected — the over-acceptance
        // the differential exists to catch (gating under `--oracle`) — UNLESS
        // the oracle did not *reject* the source at all but *failed to run* it:
        // a fatal host abort (a value-stack overflow / OOM inside XS's fixed
        // 4096-slot geometry, `fxAbort(XS_JAVASCRIPT_STACK_OVERFLOW_EXIT)`),
        // identified by its explicit machine exit status after successful
        // compilation. Guest thrown strings cannot impersonate this status.
        // A program XS cannot execute for want of stack is a host / oracle
        // limitation on a valid source, never an ironhorse over-acceptance — the
        // symmetric twin of `OracleOnlyComplete`'s `ironhorse-aborted` skip
        // (ironhorse's own limit the oracle cannot share). This is the "host-only
        // exclusion" the acceptance bar carves out, named so the report groups
        // it as an oracle non-result rather than an ironhorse defect.
        Agreement::IronhorseOnlyComplete => {
            if cfg.oracle {
                if oracle_missing_temporal(run) {
                    // Only an exact missing binding in the oracle-only abort
                    // direction identifies this host gap. An assertion wrapper
                    // loses the missing name and cannot establish its cause.
                    Verdict::RunSkip("oracle-host-missing-temporal".into())
                } else if oracle_missing_intl(run) {
                    // The pinned official Moddable XS build has no ECMA-402
                    // host at all. Ironhorse can therefore execute Intl cases,
                    // but this exact oracle cannot certify their values. Keep
                    // the host-only exclusion precise.
                    Verdict::RunSkip("oracle-host-missing-intl".into())
                } else if oracle_eval_frames_script_declarations(run) {
                    // The oracle shim compiles every source with the `eval`
                    // builtin's flags, so a *strict* Script's top-level
                    // `var`/function declarations are eval-local there rather
                    // than the global-object properties ECMA-262
                    // GlobalDeclarationInstantiation (and `xst`'s Script goal)
                    // creates. An official strict-mode assertion observing that
                    // property fails on the shim and passes on Ironhorse's
                    // Script goal. Keep that exact framing gap from becoming a
                    // false over-acceptance (README § "Script goal vs. the
                    // oracle's eval framing").
                    Verdict::RunSkip("oracle-xs-script-decl-eval-framing".into())
                } else if let Some(skip) = oracle_unresolved_name_skip(run) {
                    // The oracle rejected the source only because it could not
                    // resolve a host intrinsic ironhorse has: the same
                    // host-only exclusion the named carve-outs above make,
                    // generalized by the probe so a third such intrinsic is
                    // not read as over-acceptance. It runs after them, so an
                    // established reason name keeps its report grouping.
                    skip
                } else if let Some(skip) = oracle_assertion_wrapped_host_skip(run, features) {
                    // The same host gap behind the harness's assertion
                    // wrapper, attributed by the case's declared features.
                    skip
                } else if oracle_host_aborted(run) {
                    Verdict::RunSkip("oracle-host-stack-limit".into())
                } else {
                    Verdict::Fail(format!(
                        "over-acceptance: ironhorse completed a source the oracle rejected: {}",
                        run.oracle_error
                    ))
                }
            } else {
                Verdict::RunSkip("oracle-gate-off:ironhorse-only-complete".into())
            }
        }
        // ironhorse aborted where the oracle completed. Which way this goes
        // depends on the halt, so the arm inspects it rather than skipping
        // unconditionally: test262 positive cases signal failure by
        // *throwing*, so an uncaught ironhorse throw on a program the oracle
        // ran to completion is the dominant wrong-answer shape of a
        // conformance run, not a limitation.
        Agreement::OracleOnlyComplete => match &run.ironhorse_halt {
            Halt::Throw {
                rendered: thrown, ..
            } if constructor_name(thrown) == "Test262Error" => {
                // ironhorse computed a value the harness's own assertion
                // rejected, on a case XS passes: the assertion is the report.
                // This is the case's own contract failing, not a disagreement
                // with the oracle, so it gates even without `--oracle`.
                Verdict::Fail(format!(
                    "ironhorse failed a harness assertion the oracle passed: {thrown}"
                ))
            }
            Halt::Throw {
                rendered: thrown, ..
            } => match classify_missing_global(&run.source, thrown) {
                // The one honest shape: a host intrinsic the port has not
                // landed — the oracle binds the name in an empty program,
                // ironhorse does not, and the program never declared it.
                // Anything else with this shape is the engine's scope
                // resolution lying about a binding that was there.
                Some(MissingGlobal::Unlanded(name)) => {
                    Verdict::RunSkip(format!("ironhorse-missing-global:{name}"))
                }
                Some(MissingGlobal::Spurious(name, binding)) => oracle_disagreement(
                    cfg,
                    "oracle-only-complete",
                    format!(
                        "spurious ReferenceError: ironhorse could not resolve `{name}` \
                         (bound as a global by oracle={} ironhorse={})",
                        binding.oracle, binding.ironhorse
                    ),
                ),
                Some(MissingGlobal::Unprobeable(name)) => oracle_disagreement(
                    cfg,
                    "oracle-only-complete",
                    format!(
                        "ironhorse threw where the oracle completed: {thrown} (the global \
                         probe for `{name}` did not complete on both engines)"
                    ),
                ),
                // Any other uncaught throw is an error the oracle did not
                // throw — a spurious engine error on a program the oracle
                // completed, a wrong answer.
                None => oracle_disagreement(
                    cfg,
                    "oracle-only-complete",
                    format!("ironhorse threw where the oracle completed: {thrown}"),
                ),
            },
            // The engine's own limits (stack geometry, meter, step ceiling)
            // the oracle cannot share: an ironhorse limitation, honestly
            // named, exactly as in the shared-abort arm above.
            _ => Verdict::RunSkip("ironhorse-aborted-limit".into()),
        },
    }
}

/// The verdict for an engine-invariant halt, wherever the run reached it: a
/// hard failure naming the guard, so the report's `fail:` section carries the
/// exact interpreter invariant that broke. Never a skip — the engine reporting
/// its own state as wrong is the one outcome no agreement shape can excuse.
fn engine_invariant_failure(label: &str) -> Verdict {
    Verdict::Fail(format!("engine-invariant:{label}"))
}

/// The labels the runner itself halts with when its own module-result reader
/// cannot be compiled or linked onto the machine: harness infrastructure
/// declining, not the engine. They are skip-eligible alongside the engine's
/// registered declined labels, and pinned by
/// `harness_declined_labels_are_an_explicit_allowlist` below.
pub(crate) const HARNESS_NOT_IMPLEMENTED_LABELS: &[&str] =
    &["module:result-reader-compile", "module:result-reader-link"];

/// The verdict for a `Halt::NotImplemented(label)`: the honest
/// `unsupported-opcode:<label>` skip **only** for a label the engine has
/// registered as a declined surface (`ironhorse_vm::halt_labels`) or one of the
/// runner's own [`HARNESS_NOT_IMPLEMENTED_LABELS`]. Any other label is a failure: the
/// exemption from the oracle is granted here, by an explicit allowlist, not by
/// the engine reaching for a new string.
fn declined_verdict(label: &str) -> Verdict {
    if is_skip_eligible_label(label) {
        Verdict::RunSkip(format!("unsupported-opcode:{label}"))
    } else {
        Verdict::Fail(format!("unregistered-halt-label:{label}"))
    }
}

/// Report an explicitly classified execution-profile refusal separately from
/// missing implementations. Unknown or swapped labels remain hard failures.
fn refused_verdict(label: &str) -> Verdict {
    if is_refused_label(label) {
        Verdict::RunSkip(format!("refused:{label}"))
    } else {
        Verdict::Fail(format!("unregistered-halt-label:{label}"))
    }
}

/// The name of the global binding an engine could not resolve, when a thrown
/// value has exactly the engine's shape for that: `ReferenceError: get
/// <name>: undefined variable` (XS's `fxGetVariable` text, which ironhorse
/// reproduces). `None` for any other throw, and for a `<name>` that is not a
/// plain identifier.
pub(crate) fn missing_global_binding(thrown: &str) -> Option<&str> {
    let name = thrown
        .strip_prefix("ReferenceError: get ")?
        .strip_suffix(": undefined variable")?;
    // A plain identifier: `ID_Start` first (never a digit — `typeof 123` is
    // `"number"`, which would read as "bound"), identifier characters after.
    let identifier = name.chars().next().is_some_and(|c| !c.is_ascii_digit())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$');
    identifier.then_some(name)
}

/// Which engines bind a name as a global in an **empty** program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct GlobalBinding {
    /// The pinned XS oracle binds it.
    pub oracle: bool,
    /// ironhorse binds it.
    pub ironhorse: bool,
}

/// Does each engine bind `name` as a global in an **empty** program? The
/// probe `typeof <name>` completes whether or not the name is bound and reads
/// `"undefined"` when it is not; both engines run it through the ordinary
/// dual run. `None` only when the oracle machine itself fails. Answers are
/// cached per name for the process: the question is a property of the two
/// engines, not of any case.
///
/// Both halves are needed. A `ReferenceError` ironhorse raised for a name the
/// oracle binds **and ironhorse does not** is an unlanded intrinsic. A name
/// neither binds was bound by the program itself — a `var`, a parameter, a
/// `catch` name, a destructuring target, a `with` object, an `eval`-introduced
/// binding, a property defined on `globalThis` — so failing to resolve it is
/// the engine's scope resolution lying. And a name **both** bind is the same
/// lie on an intrinsic: ironhorse's object-environment and `with` paths raise
/// the identical `get <name>: undefined variable` text when they fail to fall
/// through to the global object, which the oracle half alone would launder
/// into a "missing intrinsic".
pub(crate) fn probe_global(name: &str) -> Result<GlobalBinding, ProbeFailure> {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    static CACHE: OnceLock<Mutex<HashMap<String, Result<GlobalBinding, ProbeFailure>>>> =
        OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(&answer) = cache.lock().unwrap().get(name) {
        return answer;
    }
    // The probe costs a full XS machine and an ironhorse run against the
    // per-case wall-clock budget, so its outcome is cached — but only when it
    // is a property of the engines. A machine that failed to start is
    // transient infrastructure, and caching it would turn one bad start into
    // an `oracle-machine-error` skip for that name for the rest of the
    // process, hiding every later spurious ReferenceError on it.
    let answer = match crate::dual_run(&format!("typeof {name}")) {
        // `typeof` never throws on an unresolvable reference, so a probe an
        // engine did not complete says nothing about the binding — it is not
        // "unbound", and no caller may treat it as such.
        Some(run) if run.agreement != Agreement::BothComplete => Err(ProbeFailure::Unanswered),
        Some(run) => Ok(GlobalBinding {
            oracle: run.oracle_result != "undefined",
            ironhorse: run.ironhorse_result != "undefined",
        }),
        None => Err(ProbeFailure::MachineError),
    };
    if answer != Err(ProbeFailure::MachineError) {
        cache.lock().unwrap().insert(name.to_string(), answer);
    }
    answer
}

/// Why [`probe_global`] could not answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ProbeFailure {
    /// The oracle machine itself failed to start: infrastructure.
    MachineError,
    /// One engine did not complete the probe (an unrelated halt on the empty
    /// program). Not an answer, and never grounds for a skip.
    Unanswered,
}

/// What an **ironhorse** unresolved-name `ReferenceError` on a program the
/// oracle completed means, decided once for every instrument.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum MissingGlobal {
    /// A host intrinsic the port has not landed: the oracle binds the name in
    /// an empty program, ironhorse does not, and the program never declared
    /// it. The one honest skip.
    Unlanded(String),
    /// The engine's scope resolution lied: the program bound the name, or
    /// ironhorse binds it too, or nobody binds it. Carries the probe answer.
    Spurious(String, GlobalBinding),
    /// The probe did not answer — an engine did not complete it, or the
    /// oracle machine could not run it. Nothing is known about the binding,
    /// so the throw is judged as the throw it is, never skipped: the case's
    /// own dual run succeeded, and an auxiliary probe's failure is no
    /// evidence of a host gap.
    Unprobeable(String),
}

/// Classify an ironhorse throw on a program the oracle completed, when it has
/// the unresolved-name shape; `None` for any other throw.
pub(crate) fn classify_missing_global(source: &str, thrown: &str) -> Option<MissingGlobal> {
    let name = missing_global_binding(thrown)?;
    Some(match probe_global(name) {
        Ok(binding) if binding.oracle && !binding.ironhorse && !source_declares(source, name) => {
            MissingGlobal::Unlanded(name.to_string())
        }
        Ok(binding) => MissingGlobal::Spurious(name.to_string(), binding),
        Err(_) => MissingGlobal::Unprobeable(name.to_string()),
    })
}

/// The skip owed when the **oracle's** uncaught throw is its unresolved-name
/// `ReferenceError` for a host intrinsic the pinned XS build lacks and
/// ironhorse has (`Intl`): the oracle certified nothing on such a program,
/// so ironhorse's own throw goes unjudged. `None` for every other name, and
/// deliberately so: an unresolved-name `ReferenceError` from XS on a name the
/// program bound is, in the general case, the **correct** reference behavior
/// (`function f() { var x } f(); x` throws exactly that), so an ironhorse
/// throw of a different constructor there is a divergence the shared-abort
/// comparison exists to judge, not an oracle non-result. A known XS defect on
/// a program-level binding remains a reason-carrying failure for the explicit
/// expectation baseline; source fragments cannot establish attribution.
fn oracle_unresolved_name_skip(run: &DualRun) -> Option<Verdict> {
    let name = missing_global_binding(&run.oracle_error)?;
    match probe_global(name) {
        Ok(binding) if !binding.oracle && binding.ironhorse => Some(Verdict::RunSkip(format!(
            "oracle-host-missing-global:{name}"
        ))),
        Ok(_) | Err(_) => None,
    }
}

/// The skip owed when the oracle's uncaught throw is the harness's assertion
/// wrapper around the `ReferenceError` a missing host global raised: an
/// `assert.throws` that expected another error and reports `... but got a
/// ReferenceError`. The wrapper drops the name, so
/// [`oracle_unresolved_name_skip`] cannot see it; the case's declared
/// `features` name the global instead, and the probe establishes that the
/// pinned XS build lacks it while ironhorse has it. The reason is the same
/// `oracle-host-missing-global:<name>`, so the report groups these rows with
/// the unwrapped ones.
///
/// All three facts are required. Without the feature, a `ReferenceError` in
/// an assertion message names nothing; without the `but got a ReferenceError`
/// shape, an oracle assertion failure unrelated to the missing global (a
/// `SameValue` mismatch, an expected `ReferenceError` that was not thrown)
/// stays a failure; without the probe, the attribution is a guess.
fn oracle_assertion_wrapped_host_skip(run: &DualRun, features: &[String]) -> Option<Verdict> {
    if constructor_name(&run.oracle_error) != "Test262Error"
        || !run.oracle_error.contains("but got a ReferenceError")
    {
        return None;
    }
    let name = host_global_for_features(features)?;
    match probe_global(name) {
        Ok(binding) if !binding.oracle && binding.ironhorse => Some(Verdict::RunSkip(format!(
            "oracle-host-missing-global:{name}"
        ))),
        Ok(_) | Err(_) => None,
    }
}

/// The host global a case's `features` declare it exercises, among the ones
/// the pinned XS build is known to omit: `Temporal`, and `Intl` for any
/// `Intl*` feature. `None` for every other case.
fn host_global_for_features(features: &[String]) -> Option<&'static str> {
    if features.iter().any(|feature| feature == "Temporal") {
        Some("Temporal")
    } else if features.iter().any(|feature| feature.starts_with("Intl")) {
        Some("Intl")
    } else {
        None
    }
}

/// Does `source` declare `name`? A whole-word occurrence preceded by a
/// declaration keyword (`var`, `let`, `const`, `function`, `class`, or the
/// `*` of `function*`) or followed by a plain `=` (a sloppy-mode implicit
/// global) — but not a property access (`o.name = 1`), which binds nothing.
/// Textual: a parameter, `catch` name, or destructuring target is missed,
/// and an occurrence inside a string or comment is not. It is consulted only
/// to **withhold** the missing-global skip, so a miss in either direction
/// leaves the failure visible rather than laundering it.
pub(crate) fn source_declares(source: &str, name: &str) -> bool {
    let is_word = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '$';
    let mut start = 0;
    while let Some(p) = source[start..].find(name) {
        let at = start + p;
        let end = at + name.len();
        start = end;
        let whole = !source[..at].ends_with(is_word) && !source[end..].starts_with(is_word);
        if !whole {
            continue;
        }
        let before = source[..at].trim_end();
        let keyword = ["var", "let", "const", "function", "class"]
            .iter()
            .any(|kw| {
                before.ends_with(kw) && !before[..before.len() - kw.len()].ends_with(is_word)
            })
            || before.ends_with("function*")
            || before.ends_with("function *");
        let after = source[end..].trim_start();
        // A property assignment binds nothing — except on the global object,
        // where `globalThis.foo = 1` (or `this.foo = 1` at program level) is
        // exactly how a program creates a global.
        let receiver = before.strip_suffix('.').map(|r| {
            let r = r.trim_end();
            r.strip_suffix('?').map_or(r, str::trim_end)
        });
        let global_receiver = |r: &str| {
            ["globalThis", "this"]
                .iter()
                .any(|g| r.ends_with(g) && !r[..r.len() - g.len()].ends_with(is_word))
        };
        let property = receiver.is_some_and(|r| !global_receiver(r));
        let assigned = !property
            && after.starts_with('=')
            && !after.starts_with("==")
            && !after.starts_with("=>");
        if keyword || assigned {
            return true;
        }
    }
    false
}

/// Is `label` one the differential instruments may treat as an honest skip:
/// registered by the engine (`ironhorse_vm::halt_labels`) or one of the
/// runner's own [`HARNESS_NOT_IMPLEMENTED_LABELS`]? The one predicate every discard
/// site consults, so a change to what counts as registered lands everywhere
/// at once.
pub(crate) fn is_skip_eligible_label(label: &str) -> bool {
    is_not_implemented_label(label) || HARNESS_NOT_IMPLEMENTED_LABELS.contains(&label)
}

/// A verdict for an **oracle disagreement** — a shape whose failure depends
/// on the oracle being the differential authority. Under `--no-oracle` the
/// oracle cannot fail the build ([`Config::oracle`]), so the same shape is
/// demoted to the named `oracle-gate-off:<shape>` skip, exactly as the
/// over-acceptance arm already does. Engine-invariant halts and unregistered
/// declined labels are not oracle disagreements and never pass through here.
fn oracle_disagreement(cfg: &Config, shape: &str, detail: String) -> Verdict {
    if cfg.oracle {
        Verdict::Fail(detail)
    } else {
        Verdict::RunSkip(format!("oracle-gate-off:{shape}"))
    }
}

/// Select native constructor/message diagnostic groups. Arbitrary thrown values,
/// including Test262Error assertions, also gate when their rendered values differ.
fn is_native_error_constructor(name: &str) -> bool {
    matches!(
        name,
        "Error"
            | "AggregateError"
            | "EvalError"
            | "RangeError"
            | "ReferenceError"
            | "SyntaxError"
            | "TypeError"
            | "URIError"
    )
}

/// A parsed program that XS could not execute due to a machine resource abort.
/// Guest throw text is not evidence: empty strings and resource-related words
/// are valid thrown values and must retain their ordinary failure disposition.
fn oracle_host_aborted(run: &DualRun) -> bool {
    run.oracle_parsed && xs_oracle::is_resource_abort(run.oracle_exit_status)
}

/// The pinned XS oracle omits `Intl`; only the exact missing-binding error
/// in the oracle-only abort direction establishes this host exclusion.
fn oracle_missing_intl(run: &DualRun) -> bool {
    run.agreement == Agreement::IronhorseOnlyComplete
        && run.oracle_parsed
        && run.oracle_error == "ReferenceError: get Intl: undefined variable"
}

fn oracle_missing_temporal(run: &DualRun) -> bool {
    run.agreement == Agreement::IronhorseOnlyComplete
        && run.oracle_parsed
        && run.oracle_error == "ReferenceError: get Temporal: undefined variable"
}

/// The oracle shim's eval-goal framing of a strict Script: the shim parses
/// with `mxProgramFlag | mxEvalFlag` (the `eval` builtin's flags), under
/// which XS keeps a *strict* program's top-level `var`/function
/// declarations as frame locals, where ECMA-262 GlobalDeclarationInstantiation
/// (and `xst`'s `mxProgramFlag`-only Script goal, which Ironhorse's Script
/// goal follows) makes them global-object properties.
///
/// The exclusion **demonstrates** the attribution instead of pattern-matching
/// the failure, which matters in both directions. Inferring it from the
/// source's shape alone would be far too broad — "a strict program with a
/// top-level `var`" describes a large share of test262's strict variants, so a
/// shape test would mask real over-acceptances across all of them. Inferring
/// it from the oracle's error would be too narrow *and* unsound: the gap
/// surfaces as a failed official assertion (`Test262Error`, as in
/// `statements/variable/S12.2_A9`) when the case asserts on the global
/// property directly, but as a plain `ReferenceError` (as in
/// `eval-code/indirect/global-env-rec`) when an **indirect eval** — which
/// evaluates in the global scope — cannot see a binding the oracle's framing
/// kept eval-local. Both are one mechanism.
///
/// The framing also decides the `D` argument
/// `CreateGlobalVarBinding` receives, so the gap is not confined to strict
/// programs: a **sloppy** Script's top-level `var` is a *non-configurable*
/// global property (`D = false`), where the eval-framed shim makes it
/// configurable, and an official case asserting `verifyNotConfigurable`
/// (`global-code/decl-var`, `statements/variable/S12.2_A2`) passes on
/// Ironhorse and fails on the oracle. That is why conjunct 1 asks only
/// whether the program *declares* a top-level `var`/function, not whether it
/// is strict.
///
/// So the two conjuncts are:
///
/// 1. the compiler says the program declares a top-level `var`/function, the
///    class whose behavior can differ between the goals
///    ([`ironhorse_compile::declares_top_level_var_or_function`]);
/// 2. ironhorse re-framed under the **oracle's own** framing — eval goal at
///    compile time, eval declaration instantiation at run time — reproduces
///    the oracle's abort ([`crate::ironhorse_eval_goal_error`], compared by
///    [`reframed_abort_matches`]).
///
/// (2) is load-bearing: compiling the source the way the shim compiles it
/// turns ironhorse's pass into the oracle's identical failure, so the goal
/// framing is demonstrably the whole difference. If ironhorse still passes
/// under the eval goal, or fails differently, something other than framing is
/// in play and the case stays a gating over-acceptance. Note this establishes
/// *attribution*, not that ironhorse's Script-goal answer is right; that is
/// established independently by the spec, the node cross-check, and the pins
/// in `ironhorse-vm/tests/hardened_js_boundary.rs`.
fn oracle_eval_frames_script_declarations(run: &DualRun) -> bool {
    run.oracle_parsed
        && !run.oracle_error.is_empty()
        && ironhorse_compile::declares_top_level_var_or_function(&run.source)
        && crate::ironhorse_eval_goal_error_after(&run.setup, &run.source)
            .is_some_and(|thrown| reframed_abort_matches(&run.oracle_error, &thrown))
}

/// Does ironhorse's re-framed abort (`thrown`) match the oracle's
/// (`oracle_error`) closely enough to attribute the divergence to the goal
/// framing? Exact string equality is the bar, because the whole claim is
/// "same program, same framing, same outcome".
///
/// Constructor-only agreement cannot establish the same cause: two native
/// errors can share a constructor while describing unrelated failures.
fn reframed_abort_matches(oracle_error: &str, thrown: &str) -> bool {
    thrown == oracle_error
}

fn evaluate_negative(cfg: &Config, run: &DualRun, neg: &Negative) -> Verdict {
    // An early-negative compiler disposition cannot excuse internal runtime
    // faults or an engine granting itself an unregistered skip label.
    match &run.ironhorse_halt {
        Halt::EngineInvariant(label) => return engine_invariant_failure(label),
        Halt::Panic(ironhorse_vm::PanicKind::EngineFault { message, .. }) => {
            return Verdict::Fail(format!("engine-fault:{message}"));
        }
        Halt::NotImplemented(label) if !is_skip_eligible_label(label) => {
            return declined_verdict(label)
        }
        Halt::Refused(label) if !is_refused_label(label) => return refused_verdict(label),
        _ => {}
    }
    // Parse/resolution-phase negatives are *early errors*: the spec forbids the
    // source before it ever runs. `ironhorse-compile` now IS ironhorse's own
    // front end, so the runner executes it and reads its reaction
    // (`run.ironhorse_compile`) directly rather than deferring with a blanket
    // `pending-compiler` skip.
    if neg.phase == "parse" || neg.phase == "resolution" {
        return evaluate_negative_early(cfg, run, neg);
    }
    // A runtime negative ironhorse never reached (an unsupported opcode / decode
    // stop) is an honest opcode skip, not a verdict. An engine-invariant halt
    // is a failure whatever the case expected: the engine did not throw the
    // expected error, it reported its own state as wrong.
    match &run.ironhorse_halt {
        Halt::NotImplemented(op) => return declined_verdict(op),
        Halt::Refused(op) => return refused_verdict(op),
        Halt::EngineInvariant(label) => return engine_invariant_failure(label),
        Halt::Panic(ironhorse_vm::PanicKind::EngineFault { message, .. }) => {
            return Verdict::Fail(format!("engine-fault:{message}"));
        }
        Halt::Decode(_) => return Verdict::RunSkip("parse-or-decode".into()),
        _ => {}
    }
    let oracle_ok = oracle_negative_ok(&neg.ty, run);
    let ironhorse_ok = ironhorse_negative_ok(&neg.ty, run);
    if ironhorse_completed(run.agreement) {
        // ironhorse did not abort where a throw was expected.
        if cfg.oracle && oracle_ok {
            Verdict::Fail(format!(
                "negative over-acceptance: ironhorse completed; expected a {} throw",
                neg.ty
            ))
        } else {
            Verdict::RunSkip("negative-oracle-unexpected".into())
        }
    } else if ironhorse_ok && (!cfg.oracle || oracle_ok) {
        Verdict::Covered
    } else if ironhorse_ok {
        // ironhorse got the expected type but the oracle did not — an
        // oracle-side surprise, not an ironhorse failure.
        Verdict::RunSkip("negative-oracle-unexpected".into())
    } else {
        // ironhorse aborted with a value not of the expected type — its Error
        // surface is incomplete here, honestly named.
        Verdict::RunSkip(format!("negative-type-unmatched:{}", neg.ty))
    }
}

/// Verdict for an **early-error** (parse/resolution-phase) negative: the spec
/// forbids the source before it runs. The signal is ironhorse's own front-end
/// reaction (`run.ironhorse_compile`), which the default runner now executes
/// via `ironhorse-compile`; the XS oracle is the differential authority for
/// whether the source really is an early error. The outcomes the design asks us
/// to keep distinct:
///
/// * **compiler rejection** — ironhorse-compile raised its own SyntaxError for a
///   construct it implements; when the oracle agrees the source is an early
///   error, that is `Covered`.
/// * **over-acceptance** — ironhorse-compile *accepted* (emitted bytecode for) a
///   source the oracle rejected at parse; a `Fail` the oracle differential
///   catches (the bar-forbidden defect this instrument exists to surface). The
///   verdict is decided at the **parse phase**, not by whether the assembled
///   program ran to completion: test262 prepends `$DONOTEVALUATE()`
///   (`harness/sta.js`) which throws at RUN, so neither engine "completes" the
///   assembled program even when it wrongly parsed — completion is the wrong
///   discriminator (it made this arm unreachable for ~99.5% of the corpus).
/// * **oracle surprise** — the XS oracle did NOT reject a source test262 marks as
///   an early error; the differential authority disagrees, so we do not claim
///   coverage (`negative-oracle-unexpected`).
/// * **compiler coverage gap** — ironhorse-compile declined an
///   unported-but-valid construct ([`IronhorseCompile::Unsupported`]): an
///   Ironhorse compiler gap named `compiler-unimplemented:<phase>` (→
///   `Category::Unsupported`), never a covered early error. A refusal to *parse*
///   an unported construct must not be counted as a correct *rejection* of a
///   forbidden one.
/// * **compiler fault** — ironhorse-compile PANICKED
///   ([`IronhorseCompile::Panicked`]): not a gap and not a skip but a
///   `Fail` named `compiler-panicked:<phase>` (→
///   `Category::IronhorseFailure`), which reddens `met_bar`.
fn evaluate_negative_early(cfg: &Config, run: &DualRun, neg: &Negative) -> Verdict {
    if xs_oracle::is_resource_abort(run.oracle_exit_status) {
        return Verdict::RunSkip("oracle-host-stack-limit".into());
    }
    // A parse/resolution negative expects the oracle (XS) to reject the source
    // at the PARSE phase. Usually XS emits no bytecode, but some lexer-owned
    // literals (notably a RegExp whose backreference is out of range) emit a
    // small error stub while reporting the SyntaxError. Accept that explicit,
    // expected constructor as the rejection signal too. This deliberately does
    // NOT use bare `!oracle_completed`: the assembled program's leading
    // `$DONOTEVALUATE()` throws a non-SyntaxError at run when XS wrongly parsed
    // (accepted) the source, so it cannot turn an over-rejection into coverage.
    let oracle_parse_rejected = !run.oracle_parsed || oracle_negative_ok(&neg.ty, run);

    match &run.ironhorse_compile {
        // A structured `Unsupported`-kind error: ironhorse-compile declined an
        // unported-but-valid construct. That is an Ironhorse *compiler
        // coverage gap*, named `compiler-unimplemented:<phase>` (→
        // `Category::Unsupported`), never a covered early error and never
        // silently relabeled a pass: a front end that merely cannot parse the
        // construct has not *rejected* the forbidden one. A panic is a
        // different thing and takes the arm below.
        IronhorseCompile::Unsupported(_) => {
            Verdict::RunSkip(format!("compiler-unimplemented:{}", neg.phase))
        }

        // A PANIC is not, and it is not a SKIP either. It is the compiler
        // violating its own invariant, so it is a `Fail` under its own label
        // (-> `Category::IronhorseFailure`, the report's headline correctness
        // column, and a red `met_bar`).
        //
        // It shared `compiler-unimplemented:<phase>` with the coverage gap
        // above for five revisions, which is the distinction a consensus
        // engine needs and the one it did not have: an engine fault read as
        // missing coverage (architecture finding F063). Filing it as a named
        // RunSkip instead was the first attempt at the split and was still
        // wrong twice over: an unclassified skip label falls to
        // `Category::Infrastructure`, i.e. "oracle/harness non-results, NOT
        // Ironhorse gaps", so the fault left the Ironhorse column entirely;
        // and a skip is by construction excused, which is what a fault must
        // never be.
        IronhorseCompile::Panicked(_) => Verdict::Fail(format!("compiler-panicked:{}", neg.phase)),

        // ironhorse's own front end raised the early error.
        IronhorseCompile::Rejected(_) => {
            if !cfg.oracle || oracle_parse_rejected {
                Verdict::Covered
            } else {
                // ironhorse rejected but the oracle parsed (accepted) the source
                // — the differential authority disagrees it is an early error.
                Verdict::RunSkip("negative-oracle-unexpected".into())
            }
        }

        // ironhorse-compile ACCEPTED the source (emitted bytecode) — its parser
        // did not reject a source test262 marks as a parse-phase early error.
        // Decide at the parse phase: whether the assembled program then ran to
        // completion is irrelevant, because `$DONOTEVALUATE()` throws at run.
        IronhorseCompile::Accepted => {
            if cfg.oracle && oracle_parse_rejected {
                // ironhorse parsed a source XS rejected at parse: the
                // bar-forbidden parser over-acceptance the differential exists to
                // surface.
                Verdict::Fail(format!(
                    "negative over-acceptance: ironhorse-compile accepted a source expected to be a {}-phase early error",
                    neg.phase
                ))
            } else {
                if cfg.oracle {
                    Verdict::RunSkip("negative-oracle-unexpected".into())
                } else {
                    Verdict::RunSkip("oracle-gate-off:negative-over-acceptance".into())
                }
            }
        }

        // The oracle-compiler reference path does not exercise ironhorse's front
        // end, so the early-error differential is unavailable there.
        IronhorseCompile::NotAttempted => {
            Verdict::RunSkip(format!("negative-{}:oracle-compiler-path", neg.phase))
        }
    }
}

/// Everything observed on the Ironhorse side, independent of oracle cost
/// drift. Raw fractional costs and emitted bytes matter even when the rounded
/// computrons and rendered result happen to agree.
#[derive(Debug, Clone, PartialEq)]
struct Fingerprint {
    result: String,
    error: String,
    halt: String,
    compile: IronhorseCompile,
    raw: u64,
    computrons: u64,
    dispatched: u64,
    bytecode: Vec<u8>,
    symbols: Vec<u8>,
    async_state: Option<(Option<String>, bool)>,
}

impl Fingerprint {
    fn sync(run: &DualRun) -> Self {
        Self {
            result: run.ironhorse_result.clone(),
            error: run.ironhorse_error.clone(),
            // Halt contains Slots with IEEE floats: NaN is not PartialEq to itself.
            // Compare the complete diagnostic representation within this build.
            halt: format!("{:?}", run.ironhorse_halt),
            compile: run.ironhorse_compile.clone(),
            raw: run.ironhorse_meter_raw,
            computrons: run.ironhorse_computrons,
            dispatched: run.ironhorse_dispatched,
            bytecode: run.bytecode.clone(),
            symbols: run.symbols.clone(),
            async_state: None,
        }
    }

    fn asynchronous(run: &AsyncDualRun) -> Self {
        Self {
            async_state: Some((
                run.ironhorse_signal.clone(),
                run.ironhorse_unhandled_rejection,
            )),
            ..Self::sync(&run.run)
        }
    }
}

/// The baseline is run one. A missing subsequent observation fails closed;
/// callers supply the same runner and configuration that produced the baseline.
fn determinism_violation<T: PartialEq>(
    repeat: u32,
    baseline: &T,
    mut rerun: impl FnMut() -> Option<T>,
) -> bool {
    (1..repeat).any(|_| rerun().as_ref() != Some(baseline))
}

fn nondeterministic(repeat: u32) -> Verdict {
    Verdict::Fail(format!(
        "nondeterministic execution or missing rerun across {repeat} runs"
    ))
}

/// The name of the global the async prelude records the `$DONE` completion
/// into, read back off ironhorse after the job drain
/// ([`crate::AsyncDualRun::ironhorse_signal`]). Assigned as an *implicit* sloppy
/// global (no `var`) so it is a pure global-object property on both engines,
/// never a frame local that closure-cell aliasing could shadow.
const ASYNC_SIGNAL_NAME: &str = "__endorAsyncSignal";

/// The pure-JS async harness prelude, prepended to an `async`-flagged case
/// (design § Part 2, the async row: "`$DONE` host function + did-not-run
/// latch"). Because the oracle compiles the assembled source and ironhorse runs
/// that exact bytecode, `$DONE`/`print` are defined **once, in JS** — so the
/// two engines run byte-identically (no host-function metering to calibrate)
/// and the completion is observed by reading [`ASYNC_SIGNAL_NAME`] off ironhorse
/// after the drain, gated by the dual-run's computron agreement.
///
/// `$DONE` mirrors `doneprintHandle.js`'s classification exactly; a test that
/// lists `doneprintHandle.js` in its `includes:` simply redeclares `$DONE`
/// (a hoisted function) to route through `print`, which this prelude also
/// defines to write the same sentinel — so either path records the same
/// `Test262:AsyncTest{Complete,Failure:…}` marker string.
const ASYNC_PRELUDE: &str = r#"function $DONE(error) {
  if (typeof __endorAsyncSignal === 'string' && __endorAsyncSignal.indexOf('Test262:AsyncTestFailure') === 0) {
    return;
  }
  if (error) {
    if (typeof error === 'object' && error !== null && 'name' in error) {
      __endorAsyncSignal = 'Test262:AsyncTestFailure:' + error.name + ': ' + error.message;
    } else {
      __endorAsyncSignal = 'Test262:AsyncTestFailure:Test262Error: ' + error;
    }
  } else {
    __endorAsyncSignal = 'Test262:AsyncTestComplete';
  }
}
function print(msg) {
  if (typeof __endorAsyncSignal === 'string' && __endorAsyncSignal.indexOf('Test262:AsyncTestFailure') === 0) {
    return;
  }
  __endorAsyncSignal = '' + msg;
}
"#;

/// Run one case (source text) through the full mode/verdict machinery.
pub fn run_case(cfg: &Config, harness_dir: &Path, src: &str) -> CaseResult {
    let fm = frontmatter::parse(src);

    // Feature pre-skip: a declared feature ironhorse does not implement.
    let skip_set = effective_skip_features(cfg);
    if let Some(f) = fm.features.iter().find(|f| skip_set.contains(f.as_str())) {
        return preskip(&format!("feature:{}", f));
    }

    // Modules use their own syntactic goal.  Drive both real front ends now,
    // rather than feeding module syntax to the Script runner or reporting the
    // former blanket `structural:module` pre-skip.  Parse-phase negatives are
    // complete executions of the applicable phase; accepted modules proceed
    // to the explicitly named linker/evaluator boundary below.
    if fm.flags.iter().any(|f| f == "module") {
        return run_module_case(cfg, harness_dir, src, &fm);
    }
    // `CanBlockIsFalse` marks the `$262.agent`/Atomics blocking-agent tests,
    // which need a threading story ironhorse does not have — a named structural
    // skip. (`async` no longer rides this pre-skip; it runs below.)
    if fm.flags.iter().any(|f| f == "CanBlockIsFalse") {
        return preskip("structural:can-block");
    }
    // The multi-agent Atomics/SharedArrayBuffer slice drives a second agent
    // through the `$262.agent` host contract (`$262.agent.start`/`broadcast`/
    // `receiveBroadcast`/`report`), and the blocking-agent primitives
    // `Atomics.wait`/`notify`/`waitAsync` coordinate across agents. ironhorse
    // is single-agent, so these are a standards-grounded host exclusion (a
    // spec-optional host capability — the agent-cluster API and blocking are
    // not required of a conforming implementation; `Atomics.wait` on a
    // non-`can-block` agent is itself a spec TypeError). A named structural
    // skip rather than a divergence, and it also keeps the oracle off the
    // `wait` cases where XS blocks past the watchdog. The single-agent Atomics
    // surface (load/store/add/…) runs and is covered.
    if src.contains("$262.agent") || src.contains("Atomics.wait") || src.contains("Atomics.notify")
    {
        return preskip("structural:multi-agent");
    }

    let (mut run_sloppy, mut run_strict, only_strict) = strict_mode_status(&fm.flags);
    let mut strict_skipped = false;
    // The proprietary exact-meter corpus records the meter of the literal
    // source file, not test262's synthetic second (`"use strict"`) variant.
    // Preserve that byte/meter identity contract while official test262 files
    // continue to execute every mode selected by their flags.
    if fm.features.iter().any(|f| is_exact_meter_feature(f)) {
        if only_strict {
            return preskip("structural:only-strict-meter-exact");
        }
        strict_skipped = run_strict;
        run_sloppy = true;
        run_strict = false;
    }

    // Native lockdown runs during setup. Only the two modes requiring a
    // guest Compartment still refuse before execution.
    if let Some(reason) = cfg.ses_mode.unimplemented_skip() {
        return CaseResult {
            verdict: Verdict::PreSkip(reason.into()),
            strict_skipped: run_strict,
            computron_gap: false,
            mode_outcomes: Vec::new(),
            spec_pass_modes: Vec::new(),
        };
    }

    let meter_exact_gate =
        cfg.gate_meter_exact && fm.features.iter().any(|f| is_exact_meter_feature(f));

    // `async`-flagged case: assemble with the `$DONE` prelude, run the dual-run
    // (both engines drain the promise job queue — the fxRunLoop-equivalent —
    // per case), and layer the async completion verdict on the differential.
    if fm.flags.iter().any(|f| f == "async") {
        let sloppy =
            run_sloppy.then(|| run_async_case(cfg, harness_dir, src, &fm, false, meter_exact_gate));
        let strict =
            run_strict.then(|| run_async_case(cfg, harness_dir, src, &fm, true, meter_exact_gate));
        let mut result = combine_mode_results(sloppy, strict);
        result.strict_skipped |= strict_skipped;
        return result;
    }

    let run_mode = |source: &Assembly| evaluate(cfg, source, &fm, meter_exact_gate);

    let sloppy = if run_sloppy {
        match assemble(harness_dir, src, &fm, cfg.prelude.as_deref(), cfg.ses_mode) {
            Ok(source) => Some(run_mode(&source)),
            Err(reason) => return preskip(&reason),
        }
    } else {
        None
    };
    let strict = if run_strict {
        match assemble_strict(harness_dir, src, &fm, cfg.prelude.as_deref(), cfg.ses_mode) {
            Ok(source) => Some(run_mode(&source)),
            Err(reason) => return preskip(&reason),
        }
    } else {
        None
    };

    let mut mode_outcomes = Vec::new();
    let mut spec_pass_modes = Vec::new();
    if let Some(eval) = &sloppy {
        mode_outcomes.push((Mode::Sloppy, expectation_outcome(&eval.outcome)));
        if eval.spec_pass {
            spec_pass_modes.push(Mode::Sloppy);
        }
    }
    if let Some(eval) = &strict {
        mode_outcomes.push((Mode::Strict, expectation_outcome(&eval.outcome)));
        if eval.spec_pass {
            spec_pass_modes.push(Mode::Strict);
        }
    }

    let (verdict, computron_gap) = match (sloppy, strict) {
        (Some(sloppy), Some(strict)) => {
            let verdict = match (&sloppy.outcome, &strict.outcome) {
                (Verdict::Covered, Verdict::Covered) => Verdict::Covered,
                (Verdict::Fail(reason), _) => Verdict::Fail(reason.clone()),
                (_, Verdict::Fail(reason)) => Verdict::Fail(format!("strict:{reason}")),
                (Verdict::Covered, Verdict::RunSkip(reason)) => {
                    Verdict::RunSkip(format!("strict:{reason}"))
                }
                (Verdict::Covered, Verdict::PreSkip(reason)) => {
                    Verdict::PreSkip(format!("strict:{reason}"))
                }
                (other, _) => other.clone(),
            };
            (verdict, sloppy.computron_gap || strict.computron_gap)
        }
        (Some(eval), None) | (None, Some(eval)) => (eval.outcome, eval.computron_gap),
        (None, None) => unreachable!("strict_mode_status always selects a mode"),
    };

    CaseResult {
        verdict,
        strict_skipped,
        computron_gap,
        mode_outcomes,
        spec_pass_modes,
    }
}

/// Execute the Module-goal phase of one official test262 case against both
/// compilers.  XS's console parser emits a SyntaxError throw stub for malformed
/// modules; [`xs_oracle::compile_module`] recognizes the absence of the
/// `MODULE; SET_RESULT; END` trailer and reports that as a rejection.  This
/// makes parse-negative coverage a genuine XS differential rather than a
/// frontmatter-based relabel.
///
/// Synchronous, single-file modules execute end-to-end after the compile
/// differential succeeds. Loader-dependent shapes remain honestly named run
/// skips: static imports/re-exports, dynamic import, `import.meta`, and
/// top-level await need graph/linker or asynchronous host support before they
/// can contribute coverage.
fn run_module_case(cfg: &Config, harness_dir: &Path, src: &str, fm: &Frontmatter) -> CaseResult {
    let oracle = match xs_oracle::compile_module(src) {
        Some(outcome) => outcome,
        None => {
            return CaseResult {
                verdict: Verdict::RunSkip("oracle-machine-error".into()),
                strict_skipped: false,
                computron_gap: false,
                mode_outcomes: Vec::new(),
                spec_pass_modes: Vec::new(),
            };
        }
    };

    evaluate_module_compile(cfg, harness_dir, src, fm, oracle)
}

fn evaluate_module_compile(
    cfg: &Config,
    harness_dir: &Path,
    src: &str,
    fm: &Frontmatter,
    oracle: xs_oracle::ModuleOutcome,
) -> CaseResult {
    if xs_oracle::is_resource_abort(oracle.exit_status) {
        return CaseResult {
            verdict: Verdict::RunSkip("oracle-host-stack-limit".into()),
            strict_skipped: false,
            computron_gap: false,
            mode_outcomes: Vec::new(),
            spec_pass_modes: Vec::new(),
        };
    }

    let ironhorse = panic::catch_unwind(AssertUnwindSafe(|| {
        ironhorse_compile::compile_module_atoms(src)
    }));

    // Parse-negative modules return before execution, so their compiler
    // acceptance/rejection and emitted atoms need an independent repeat gate.
    if let Ok(baseline) = &ironhorse {
        if determinism_violation(cfg.repeat, baseline, || {
            panic::catch_unwind(AssertUnwindSafe(|| {
                ironhorse_compile::compile_module_atoms(src)
            }))
            .ok()
        }) {
            return CaseResult {
                verdict: nondeterministic(cfg.repeat),
                strict_skipped: false,
                computron_gap: false,
                mode_outcomes: Vec::new(),
                spec_pass_modes: Vec::new(),
            };
        }
    }

    if let Some(negative) = &fm.negative {
        if negative.phase == "parse" {
            // No module body will execute, but requested setup still must
            // succeed. Keep its errors outside the expected parse rejection,
            // and do not run queued jobs after that early error.
            if cfg.ses_mode != SesMode::None || cfg.prelude.is_some() {
                let assembly =
                    match assemble(harness_dir, src, fm, cfg.prelude.as_deref(), cfg.ses_mode) {
                        Ok(assembly) => assembly,
                        Err(reason) => return preskip(&reason),
                    };
                let prepared = crate::dual_run_scripts_checkpoint(&[&assembly.setup], None, false);
                let failure = match prepared.as_deref() {
                    Some([phase]) if phase.run.agreement == Agreement::BothComplete => {
                        let baseline = phase_fingerprint(std::slice::from_ref(phase));
                        determinism_violation(cfg.repeat, &baseline, || {
                            crate::dual_run_scripts_checkpoint(&[&assembly.setup], None, false)
                                .map(|runs| phase_fingerprint(&runs))
                        })
                        .then(|| nondeterministic(cfg.repeat))
                    }
                    Some(runs) => Some(match runs.first() {
                        Some(phase) => match setup_halt_verdict(&phase.run.ironhorse_halt) {
                            Verdict::Fail(_) => Verdict::Fail(format!(
                                "setup failed: oracle={:?} ironhorse={:?}",
                                phase.run.oracle_error, phase.run.ironhorse_halt
                            )),
                            named => named,
                        },
                        None => Verdict::Fail("setup did not execute".into()),
                    }),
                    None => Some(Verdict::RunSkip("oracle-machine-error".into())),
                };
                if let Some(verdict) = failure {
                    return CaseResult {
                        verdict,
                        strict_skipped: false,
                        computron_gap: false,
                        mode_outcomes: Vec::new(),
                        spec_pass_modes: Vec::new(),
                    };
                }
            }
            let ironhorse_rejected = match &ironhorse {
                Ok(Err(error)) => {
                    if matches!(
                        error.kind,
                        ironhorse_compile::parser::ParseErrorKind::Unsupported
                    ) {
                        return CaseResult {
                            verdict: Verdict::RunSkip("compiler-unimplemented:parse".into()),
                            strict_skipped: false,
                            computron_gap: false,
                            mode_outcomes: Vec::new(),
                            spec_pass_modes: Vec::new(),
                        };
                    }
                    true
                }
                Err(_) => {
                    return CaseResult {
                        verdict: Verdict::RunSkip("compiler-unimplemented:parse".into()),
                        strict_skipped: false,
                        computron_gap: false,
                        mode_outcomes: Vec::new(),
                        spec_pass_modes: Vec::new(),
                    };
                }
                Ok(Ok(_)) => false,
            };

            let verdict = match (oracle.compiled, ironhorse_rejected) {
                (false, true) => Verdict::Covered,
                (false, false) if cfg.oracle => Verdict::Fail(format!(
                    "negative over-acceptance: ironhorse module compiler accepted a source XS rejected: {}",
                    oracle.error
                )),
                (false, false) => {
                    Verdict::RunSkip("oracle-gate-off:negative-over-acceptance".into())
                }
                (true, _) => Verdict::RunSkip("negative-oracle-unexpected".into()),
            };
            return CaseResult {
                verdict,
                strict_skipped: false,
                computron_gap: false,
                mode_outcomes: Vec::new(),
                spec_pass_modes: Vec::new(),
            };
        }

        if negative.phase == "resolution" {
            return CaseResult {
                verdict: Verdict::RunSkip("module:resolution-linking".into()),
                strict_skipped: false,
                computron_gap: false,
                mode_outcomes: Vec::new(),
                spec_pass_modes: Vec::new(),
            };
        }
    }

    let verdict = match ironhorse {
        Ok(Ok((bytes, symbols))) if oracle.compiled => {
            if cfg.oracle && (bytes != oracle.bytecode || symbols != oracle.symbols) {
                Verdict::RunSkip("module:compiler-byte-divergence".into())
            } else {
                let assembled =
                    match assemble(harness_dir, src, fm, cfg.prelude.as_deref(), cfg.ses_mode) {
                        Ok(source) => source,
                        Err(reason) => return preskip(&reason),
                    };
                // Setup is a separate Script, so it cannot alter module
                // source or byte identity. Reuse the original compilation.
                let precompiled = (assembled.body == src).then_some((bytes, symbols));
                run_accepted_module(cfg, fm, &assembled.body, &assembled.setup, precompiled)
            }
        }
        Ok(Ok(_)) if cfg.oracle => Verdict::Fail(format!(
            "module over-acceptance: XS rejected the source: {}",
            oracle.error
        )),
        Ok(Ok(_)) => Verdict::RunSkip("oracle-gate-off:module-over-acceptance".into()),
        Ok(Err(error))
            if matches!(
                error.kind,
                ironhorse_compile::parser::ParseErrorKind::Unsupported
            ) =>
        {
            Verdict::RunSkip("compiler-unimplemented:module".into())
        }
        Ok(Err(_)) => Verdict::RunSkip("module:compiler-rejected".into()),
        Err(_) => Verdict::RunSkip("compiler-unimplemented:module".into()),
    };

    CaseResult {
        verdict,
        strict_skipped: false,
        computron_gap: false,
        mode_outcomes: Vec::new(),
        spec_pass_modes: Vec::new(),
    }
}

/// Monotonic suffix for per-case module-oracle directories. Bounded runner
/// workers can overlap after a timeout, so process id alone is not unique.
static MODULE_ORACLE_RUN: AtomicU64 = AtomicU64::new(0);

/// Execute a module on an interpreter retained long enough to observe the same
/// `globalThis.result` value the XS module oracle exposes. The module envelope
/// itself completes with `undefined`; the follow-up reader is a separate crank
/// in the same realm and is excluded from the module halt classification.
fn run_ironhorse_module(
    bytecode: &[u8],
    symbols: &[u8],
    setup: &str,
) -> Result<RunOutcome, Verdict> {
    let names = ironhorse_vm::parse_symbols(symbols);
    let mut machine = crate::interp_with_source_bridge(&[]);
    let prepared = crate::run_setup(&mut machine, setup);
    if !prepared.completed {
        // The same classification the script path gives a setup stop; the
        // module body's own halts are classified below, and a gap should not
        // read as a skip or a failure depending on which phase surfaced it.
        return Err(setup_halt_verdict(&prepared.halt));
    }
    let bytecode = machine
        .relink_crank(bytecode, &names)
        .map_err(|e| Verdict::Fail(format!("module:relink:{e:?}")))?;
    // Same as the script path: the module body is the subject, so its escaping
    // throw is rendered the way the oracle shim renders its own.
    let mut outcome = machine
        .run_rendering_throws_in_guest(&bytecode)
        .host_coerced();
    // Setup ran on this machine, so the cumulative totals carry its cost; the
    // oracle resets `meterIndex` after its own setup (`xs_shim.c`), and
    // `dual_run_scripts_checkpoint` normalizes the script path the same way.
    outcome.computrons = outcome.computrons_this_run;
    outcome.meter_raw = outcome.meter_raw_this_run;
    outcome.dispatched = outcome.dispatched_this_run;
    if !outcome.completed {
        return Ok(outcome);
    }

    let (reader, reader_symbols) = match ironhorse_compile::compile_atoms("globalThis.result") {
        Ok(compiled) => compiled,
        Err(_) => {
            outcome.completed = false;
            outcome.halt = Halt::NotImplemented("module:result-reader-compile");
            return Ok(outcome);
        }
    };
    let reader_names = ironhorse_vm::parse_symbols(&reader_symbols);
    let reader = match machine.relink_crank(&reader, &reader_names) {
        Ok(reader) => reader,
        Err(_) => {
            outcome.completed = false;
            outcome.halt = Halt::NotImplemented("module:result-reader-link");
            return Ok(outcome);
        }
    };
    let observed = machine.run(&reader).host_coerced();
    if observed.completed {
        outcome.result = observed.result;
    } else {
        outcome.completed = false;
        outcome.halt = observed.halt;
    }
    Ok(outcome)
}

/// Materialize one source as `main.mjs`, run it through the pinned XS module
/// loader, and remove only the file/directory created here. The unique suffix
/// avoids sharing filesystem state between bounded case workers.
fn run_oracle_single_module(
    source: &str,
    setup: &str,
) -> Result<xs_oracle::ModuleRunOutcome, String> {
    let dir = loop {
        let serial = MODULE_ORACLE_RUN.fetch_add(1, Ordering::Relaxed);
        let candidate = std::env::temp_dir().join(format!(
            "ironhorse-262-module-{}-{serial}",
            std::process::id()
        ));
        match std::fs::create_dir(&candidate) {
            Ok(()) => break candidate,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(format!("oracle-module-temp:{error}")),
        }
    };
    let main = dir.join("main.mjs");
    if let Err(error) = std::fs::write(&main, source) {
        let _ = std::fs::remove_dir(&dir);
        return Err(format!("oracle-module-write:{error}"));
    }
    let outcome = xs_oracle::run_module_dir_with_setup(&dir, "main.mjs", setup);
    let _ = std::fs::remove_file(&main);
    let _ = std::fs::remove_dir(&dir);
    outcome
        .ok_or_else(|| String::from("oracle-machine-error"))?
        .map_err(|e| format!("setup failed: oracle={:?}", e.error))
}

/// Convert the executable module pair into the runner's existing four-valued
/// differential record so positive and runtime-negative verdict rules stay
/// identical to Script-goal cases. Module-oracle metering includes parsing and
/// linking, so it remains diagnostic and never arms the exact-meter gate.
fn module_dual_run(
    source: &str,
    bytecode: Vec<u8>,
    symbols: Vec<u8>,
    oracle: xs_oracle::ModuleRunOutcome,
    ironhorse: RunOutcome,
) -> DualRun {
    let agreement = match (oracle.completed, ironhorse.completed) {
        (true, true) => Agreement::BothComplete,
        (false, false) => Agreement::BothAbort,
        (false, true) => Agreement::IronhorseOnlyComplete,
        (true, false) => Agreement::OracleOnlyComplete,
    };
    let ironhorse_error = match &ironhorse.halt {
        Halt::Throw { rendered, .. } => rendered.clone(),
        _ => String::new(),
    };
    DualRun {
        source: source.into(),
        setup: Vec::new(),
        agreement,
        result_agrees: oracle.completed && ironhorse.completed && oracle.result == ironhorse.result,
        oracle_result: oracle.result,
        ironhorse_result: ironhorse.result,
        computrons_agree: false,
        oracle_computrons: oracle.computrons,
        ironhorse_computrons: ironhorse.computrons,
        error_agrees: !oracle.completed
            && !ironhorse.completed
            && matches!(ironhorse.halt, Halt::Throw { .. })
            && oracle.error == ironhorse_error,
        oracle_error: oracle.error,
        ironhorse_error,
        oracle_meter_raw: oracle.meter_raw as u64,
        ironhorse_meter_raw: ironhorse.meter_raw,
        ironhorse_dispatched: ironhorse.dispatched,
        ironhorse_halt: ironhorse.halt,
        ironhorse_compile: IronhorseCompile::Accepted,
        bytecode,
        symbols,
        oracle_parsed: true,
        oracle_exit_status: oracle.exit_status,
    }
}

/// Compile the exact assembled module in both front ends, run supported
/// single-file shapes in IronHorse, and only then invoke XS for the executable
/// differential. Running IronHorse first avoids asking the one-file oracle
/// fixture to resolve imports that this tranche deliberately does not claim.
fn run_accepted_module(
    cfg: &Config,
    fm: &Frontmatter,
    source: &str,
    setup: &str,
    // The `(bytecode, symbols)` the caller already compiled from a source
    // byte-identical to `source`, and already byte-checked against the oracle.
    // `Some` skips both compiles and the divergence gate, all three of which
    // are known to reproduce the same answers on identical bytes.
    precompiled: Option<(Vec<u8>, Vec<u8>)>,
) -> Verdict {
    let carried = precompiled.is_some();
    let (bytecode, symbols) = match precompiled {
        Some(compiled) => compiled,
        None => match ironhorse_compile::compile_module_atoms(source) {
            Ok(compiled) => compiled,
            Err(error)
                if matches!(
                    error.kind,
                    ironhorse_compile::parser::ParseErrorKind::Unsupported
                ) =>
            {
                return Verdict::RunSkip("compiler-unimplemented:module-harness".into())
            }
            Err(_) => return Verdict::RunSkip("module:harness-compiler-rejected".into()),
        },
    };
    if cfg.oracle && !carried {
        let oracle_compile = match xs_oracle::compile_module(source) {
            Some(compiled) => compiled,
            None => return Verdict::RunSkip("oracle-machine-error".into()),
        };
        if !oracle_compile.compiled {
            return Verdict::RunSkip("module:harness-oracle-rejected".into());
        }
        if bytecode != oracle_compile.bytecode || symbols != oracle_compile.symbols {
            return Verdict::RunSkip("module:harness-byte-divergence".into());
        }
    }

    let ironhorse = match run_ironhorse_module(&bytecode, &symbols, setup) {
        Ok(run) => run,
        Err(verdict) => return verdict,
    };
    let observed = |run: &RunOutcome| {
        (
            run.completed,
            run.result.clone(),
            format!("{:?}", run.halt),
            run.meter_raw,
            run.computrons,
            run.dispatched,
        )
    };
    let baseline = (bytecode.clone(), symbols.clone(), observed(&ironhorse));
    if determinism_violation(cfg.repeat, &baseline, || {
        let (code, names) = ironhorse_compile::compile_module_atoms(source).ok()?;
        let outcome = observed(&run_ironhorse_module(&code, &names, setup).ok()?);
        Some((code, names, outcome))
    }) {
        return nondeterministic(cfg.repeat);
    }

    match &ironhorse.halt {
        Halt::NotImplemented(op) => return declined_verdict(op),
        Halt::Refused(op) => return refused_verdict(op),
        Halt::EngineInvariant(label) => return engine_invariant_failure(label),
        Halt::Panic(ironhorse_vm::PanicKind::EngineFault { message, .. }) => {
            return Verdict::Fail(format!("engine-fault:{message}"));
        }
        Halt::Decode(_) => return Verdict::RunSkip("parse-or-decode".into()),
        _ => {}
    }

    let oracle = if cfg.oracle {
        match run_oracle_single_module(source, setup) {
            Ok(outcome) => outcome,
            Err(reason) if reason.starts_with("setup failed:") => return Verdict::Fail(reason),
            Err(reason) => return Verdict::RunSkip(reason),
        }
    } else {
        xs_oracle::ModuleRunOutcome {
            exit_status: 0,
            completed: ironhorse.completed,
            result: ironhorse.result.clone(),
            error: match &ironhorse.halt {
                Halt::Throw { rendered, .. } => rendered.clone(),
                _ => String::new(),
            },
            computrons: ironhorse.computrons,
            meter_raw: ironhorse.meter_raw as u32,
        }
    };
    let run = module_dual_run(source, bytecode, symbols, oracle, ironhorse);
    verdict_for(cfg, &run, fm, false)
}

/// Run one `async`-flagged case: prepend the [`ASYNC_PRELUDE`] to the standard
/// assembly, dual-run it (each engine drains its own promise job queue), and
/// resolve the verdict as the base differential verdict *refined* by ironhorse's
/// `$DONE` completion latch. The refinement only ever *narrows* a `Covered`
/// base to an honest skip — never manufactures a failure — so ironhorse cannot lie
/// about an async case (a genuine ironhorse divergence is already caught by the
/// completion/computron differential in [`verdict_for`]).
fn run_async_case(
    cfg: &Config,
    harness_dir: &Path,
    src: &str,
    fm: &Frontmatter,
    strict_mode: bool,
    meter_exact_gate: bool,
) -> CaseResult {
    let mut assembled = match if strict_mode {
        assemble_strict(harness_dir, src, fm, cfg.prelude.as_deref(), cfg.ses_mode)
    } else {
        assemble(harness_dir, src, fm, cfg.prelude.as_deref(), cfg.ses_mode)
    } {
        Ok(s) => s,
        Err(reason) => {
            return CaseResult {
                verdict: Verdict::PreSkip(reason),
                strict_skipped: false,
                computron_gap: false,
                mode_outcomes: Vec::new(),
                spec_pass_modes: Vec::new(),
            }
        }
    };
    assembled.setup = format!("{ASYNC_PRELUDE}{}", assembled.setup);

    let runs = match run_assembly(&assembled, Some(ASYNC_SIGNAL_NAME)) {
        Some(a) => a,
        None => {
            return CaseResult {
                verdict: Verdict::RunSkip("oracle-machine-error".into()),
                strict_skipped: false,
                computron_gap: false,
                mode_outcomes: Vec::new(),
                spec_pass_modes: Vec::new(),
            }
        }
    };

    if let Some(verdict) = setup_failure(&runs) {
        return CaseResult {
            verdict,
            strict_skipped: false,
            computron_gap: false,
            mode_outcomes: Vec::new(),
            spec_pass_modes: Vec::new(),
        };
    }
    let async_run = runs.last().unwrap();
    let base = verdict_for(cfg, &async_run.run, fm, meter_exact_gate);
    let computron_gap = matches!(base, Verdict::Covered)
        && async_run.run.oracle_computrons != async_run.run.ironhorse_computrons;

    // A `Covered` differential means ironhorse reproduced the oracle's full
    // execution (script + microtask drain) — only then is the async completion
    // latch meaningful; a divergence keeps its base Fail/skip.
    let outcome = match base {
        Verdict::Covered => refine_async(async_run),
        other => other,
    };

    // Preserve the async runner, completion sentinel, and rejection latch.
    let verdict = if determinism_violation(cfg.repeat, &phase_fingerprint(&runs), || {
        run_assembly(&assembled, Some(ASYNC_SIGNAL_NAME)).map(|runs| phase_fingerprint(&runs))
    }) {
        nondeterministic(cfg.repeat)
    } else {
        outcome
    };
    let mode = if strict_mode {
        Mode::Strict
    } else {
        Mode::Sloppy
    };
    let spec_pass_modes = if ironhorse_alone_passes(&verdict, &async_run.run, fm, Some(async_run)) {
        vec![mode]
    } else {
        Vec::new()
    };

    CaseResult {
        verdict,
        strict_skipped: false,
        computron_gap,
        mode_outcomes: Vec::new(),
        spec_pass_modes,
    }
}

/// Fold the official sloppy/strict pair into one file verdict.  Full coverage
/// requires both selected modes to be covered; a failure in either mode stays
/// a failure, and a strict-only gap is labelled so reports retain the causal
/// mode instead of silently treating the sloppy pass as file coverage.
fn combine_mode_results(sloppy: Option<CaseResult>, strict: Option<CaseResult>) -> CaseResult {
    let mut mode_outcomes = Vec::new();
    let mut spec_pass_modes = Vec::new();
    if let Some(result) = &sloppy {
        mode_outcomes.push((Mode::Sloppy, expectation_outcome(&result.verdict)));
        spec_pass_modes.extend(result.spec_pass_modes.iter().copied());
    }
    if let Some(result) = &strict {
        mode_outcomes.push((Mode::Strict, expectation_outcome(&result.verdict)));
        spec_pass_modes.extend(result.spec_pass_modes.iter().copied());
    }
    match (sloppy, strict) {
        (Some(sloppy), Some(strict)) => {
            let verdict = match (&sloppy.verdict, &strict.verdict) {
                (Verdict::Covered, Verdict::Covered) => Verdict::Covered,
                (Verdict::Fail(reason), _) => Verdict::Fail(reason.clone()),
                (_, Verdict::Fail(reason)) => Verdict::Fail(format!("strict:{reason}")),
                (Verdict::Covered, Verdict::RunSkip(reason)) => {
                    Verdict::RunSkip(format!("strict:{reason}"))
                }
                (Verdict::Covered, Verdict::PreSkip(reason)) => {
                    Verdict::PreSkip(format!("strict:{reason}"))
                }
                (other, _) => other.clone(),
            };
            CaseResult {
                verdict,
                strict_skipped: false,
                computron_gap: sloppy.computron_gap || strict.computron_gap,
                mode_outcomes,
                spec_pass_modes,
            }
        }
        (Some(mut result), None) | (None, Some(mut result)) => {
            result.mode_outcomes = mode_outcomes;
            result.spec_pass_modes = spec_pass_modes;
            result
        }
        (None, None) => unreachable!("strict_mode_status always selects a mode"),
    }
}

/// Layer the async completion verdict on a `Covered` differential: the
/// `$DONE` sentinel each engine's prelude recorded after its microtask drain,
/// plus ironhorse's unhandled-rejection latch. Only the clean success path
/// counts as covered. When ironhorse did not succeed but the oracle's own
/// `$DONE` reported `Test262:AsyncTestComplete`, ironhorse failed where XS
/// passed: a gating `async:` failure naming what ironhorse reported. Any
/// other non-success is a named skip, because the oracle did not succeed
/// either (both reported failure, or neither signaled).
fn refine_async(async_run: &AsyncDualRun) -> Verdict {
    let skip = if async_run.ironhorse_unhandled_rejection {
        "async:unhandled-rejection"
    } else {
        match async_run.ironhorse_signal.as_deref() {
            Some("Test262:AsyncTestComplete") => return Verdict::Covered,
            Some(s) if s.starts_with("Test262:AsyncTestFailure") => "async:reported-failure",
            // A signal that is neither the success marker nor a known failure
            // marker: some other `print` output, honestly named, not covered.
            Some(_) => "async:unexpected-signal",
            // The did-not-run latch: `$DONE` was never called (nor `print`).
            None => "async:no-completion-signal",
        }
    };
    if async_run.oracle_signal.as_deref() == Some("Test262:AsyncTestComplete")
        && !async_run.ironhorse_unhandled_rejection
    {
        let reported = async_run
            .ironhorse_signal
            .as_deref()
            .unwrap_or("no completion signal");
        return Verdict::Fail(format!("async: {reported} (the oracle completed)"));
    }
    Verdict::RunSkip(skip.into())
}

/// The xst-shaped report over a set of cases: `mode:` / `skip:` / `fail:`
/// plus the ironhorse `advisory:` and `skip-detail:` extensions (design § Part
/// 2, "dual-run oracle wiring" + "the honest-split discipline").
#[derive(Debug, Default, Clone)]
pub struct XstReport {
    pub total: usize,
    /// Cases covered (ran end-to-end, met the bar).
    pub covered: usize,
    /// Cases that attempted a sloppy run (covered + run-skips + failures).
    pub sloppy_run: usize,
    /// Strict-mode runs named-skipped (mode: section).
    pub strict_skipped: usize,
    /// `fail:` — real failures: `(path, detail)`. Must be empty to meet the bar.
    pub failures: Vec<(String, String)>,
    /// `skip:` — pre-run feature/flag/structural skips -> count.
    pub pre_skips: BTreeMap<String, usize>,
    /// `skip-detail:` — post-run honest named skips -> count.
    pub run_skips: BTreeMap<String, usize>,
    /// `advisory:` — covered cases whose computrons drifted from the oracle.
    pub computron_advisories: usize,
    /// The SES lockdown/compartment mode this run applied (`-l`/`-lc`/`-c`),
    /// surfaced in the report's `mode:` section so a reader sees which
    /// Hardened-JavaScript axis produced it. [`SesMode::None`] for a plain run.
    pub ses_mode: SesMode,
    /// Every case's full record — the per-case wire the whole-tree sweep emits
    /// as JSON (`endot-ih --json`) for [`crate::report`] to aggregate.
    /// Populated by [`XstReport::record_case`] and by [`XstReport::record`];
    /// legacy aggregate callers record an empty feature list.
    pub cases: Vec<CaseRecord>,
    /// The per-(case, mode) observed outcome, the serialization of the honest
    /// split into the committed expectation-list shape (design
    /// [`crate::expectations`]). Populated alongside the aggregate counts so a
    /// run either writes an initial list (`--update-expectations`) or is
    /// compared against a committed one (`--expectations`); the aggregate
    /// `met_bar()` path is unchanged when neither flag is set.
    pub observed: BTreeMap<(String, crate::expectations::Mode), crate::expectations::Outcome>,
    /// The spec grade's observation: [`Self::observed`], except that a mode in
    /// which ironhorse passed alone ([`CaseResult::spec_pass_modes`]) is a
    /// `pass` whatever the oracle could certify. The grade reads this, never
    /// the observation lists, which keep the oracle-relative outcome.
    pub spec_observed: BTreeMap<(String, crate::expectations::Mode), crate::expectations::Outcome>,
}

impl XstReport {
    /// The bar: a nonzero total with zero failures (design's honest-split
    /// discipline — zero divergence on whatever the covered grammar reaches).
    pub fn met_bar(&self) -> bool {
        self.total > 0 && self.failures.is_empty()
    }

    /// How many cases the compiler PANICKED on.
    ///
    /// These are `failures`, not `run_skips`: an unported construct is
    /// uncovered ground and is excused by name, a panic is an engine fault
    /// and is not excused at all. The two carried one label until F063.
    /// `met_bar` already forbids them along with every other failure; this
    /// exists so a caller can say which failure it means.
    pub fn compiler_panics(&self) -> usize {
        self.failures
            .iter()
            .filter(|(_, detail)| detail.starts_with("compiler-panicked:"))
            .count()
    }

    /// The cases those panics were filed under, `path: detail`, for a failure
    /// message that names what to look at.
    pub fn compiler_panic_labels(&self) -> Vec<String> {
        self.failures
            .iter()
            .filter(|(_, detail)| detail.starts_with("compiler-panicked:"))
            .map(|(path, detail)| format!("{path}: {detail}"))
            .collect()
    }

    /// Fold one case's result in, attributed to `path`, retaining a per-case
    /// record with an empty feature list for legacy aggregate callers/tests.
    pub fn record(&mut self, path: &str, result: CaseResult) {
        self.record_case(path, Vec::new(), result);
    }

    /// Fold one case's result in and retain its full [`CaseRecord`] (with the
    /// declared `features:`) for the per-case JSON a whole-tree sweep emits.
    pub fn record_case(&mut self, path: &str, features: Vec<String>, result: CaseResult) {
        self.cases
            .push(CaseRecord::from_result(path, features, &result));
        self.total += 1;
        if result.strict_skipped {
            self.strict_skipped += 1;
        }
        if result.computron_gap {
            self.computron_advisories += 1;
        }
        // Serialize this case's outcome into the committed expectation-list
        // shape (design § Mapping the honest split to list entries), keyed by
        // (path, mode). An `onlyStrict` case's sole run is the strict mode (its
        // whole verdict is the named strict skip); every other case's primary
        // run is sloppy, with strict recorded as a separate named skip when the
        // case has a strict mode not yet implemented.
        let outcome = expectation_outcome(&result.verdict);
        if !result.mode_outcomes.is_empty() {
            let mut saw_strict = false;
            for (mode, mode_outcome) in &result.mode_outcomes {
                saw_strict |= matches!(mode, Mode::Strict);
                self.observed
                    .insert((path.to_string(), *mode), mode_outcome.clone());
            }
            // A mode policy can omit the strict variant while still recording
            // sloppy mode outcomes -- the exact-metering corpus sets
            // `strict_skipped` and then clears `run_strict`, so `mode_outcomes`
            // holds only the sloppy row. The named strict skip still belongs in
            // the observed list; without it the two-directional ratchet quietly
            // stops covering strict mode for every case in that corpus.
            if result.strict_skipped && !saw_strict {
                self.observed.insert(
                    (path.to_string(), Mode::Strict),
                    Outcome::Skip("strict-unimplemented".to_string()),
                );
            }
        } else {
            let only_strict = matches!(
                &result.verdict,
                Verdict::PreSkip(reason) if reason.starts_with("onlyStrict")
            );
            if only_strict {
                self.observed
                    .insert((path.to_string(), Mode::Strict), outcome.clone());
            } else {
                self.observed
                    .insert((path.to_string(), Mode::Sloppy), outcome.clone());
                if result.strict_skipped {
                    self.observed.insert(
                        (path.to_string(), Mode::Strict),
                        Outcome::Skip("strict-unimplemented".to_string()),
                    );
                }
            }
        }
        for ((case, mode), outcome) in self
            .observed
            .range((path.to_string(), Mode::Sloppy)..=(path.to_string(), Mode::Strict))
        {
            let spec = if result.spec_pass_modes.contains(mode) {
                Outcome::Pass
            } else {
                outcome.clone()
            };
            self.spec_observed.insert((case.clone(), *mode), spec);
        }
        match result.verdict {
            Verdict::Covered => {
                self.covered += 1;
                self.sloppy_run += 1;
            }
            Verdict::RunSkip(reason) => {
                *self.run_skips.entry(reason).or_insert(0) += 1;
                self.sloppy_run += 1;
            }
            Verdict::PreSkip(reason) => {
                *self.pre_skips.entry(reason).or_insert(0) += 1;
            }
            Verdict::Fail(detail) => {
                self.failures.push((path.to_string(), detail));
                self.sloppy_run += 1;
            }
        }
    }

    fn sorted(map: &BTreeMap<String, usize>) -> Vec<(String, usize)> {
        let mut v: Vec<_> = map.iter().map(|(k, n)| (k.clone(), *n)).collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        v
    }

    /// The pre-run feature/flag skips, most-skipped first.
    pub fn skip_summary(&self) -> Vec<(String, usize)> {
        Self::sorted(&self.pre_skips)
    }

    /// The post-run honest named skips, most-skipped first.
    pub fn skip_detail_summary(&self) -> Vec<(String, usize)> {
        Self::sorted(&self.run_skips)
    }

    /// The xst-shaped YAML report — `mode:` / `skip:` / `fail:` plus the
    /// ironhorse `advisory:` and `skip-detail:` sections. Tooling that reads an
    /// `xst` `-o` report reads this unchanged; the two ironhorse sections are
    /// additive.
    pub fn to_yaml(&self) -> String {
        let mut s = String::new();
        s.push_str("runner: endot-ih\n");
        s.push_str(&format!("total: {}\n", self.total));
        s.push_str(&format!("covered: {}\n", self.covered));
        s.push_str(&format!("bar-met: {}\n", self.met_bar()));
        s.push_str("mode:\n");
        s.push_str(&format!("  sloppy-run: {}\n", self.sloppy_run));
        s.push_str(&format!(
            "  strict-skipped-by-policy: {}\n",
            self.strict_skipped
        ));
        s.push_str(&format!("  ses-mode: {}\n", self.ses_mode.short()));
        s.push_str("fail:\n");
        for (path, detail) in &self.failures {
            s.push_str(&format!("  - path: {}\n", yaml_quote(path)));
            s.push_str(&format!("    detail: {}\n", yaml_quote(detail)));
        }
        s.push_str("skip:\n");
        for (reason, n) in self.skip_summary() {
            s.push_str(&format!("  {}: {}\n", yaml_quote(&reason), n));
        }
        s.push_str("skip-detail:\n");
        for (reason, n) in self.skip_detail_summary() {
            s.push_str(&format!("  {}: {}\n", yaml_quote(&reason), n));
        }
        s.push_str("advisory:\n");
        s.push_str(&format!("  computron-gap: {}\n", self.computron_advisories));
        s
    }
}

/// Double-quote a YAML scalar, escaping `\` and `"` so a colon/bracket in a
/// path or a detail string never breaks the mapping.
fn yaml_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Run one case under a hard wall-clock bound (design § the per-case dispatch
/// bound). The case is dispatched on its own thread and joined with `timeout`;
/// a timeout becomes either a recorded `ironhorse-hang` **failure** (when
/// Ironhorse also fails to terminate alone) or an `oracle-nontermination`
/// infrastructure skip. This avoids wedging the whole per-directory batch
/// process — the batch's other cases still run and its JSON is still written
/// atomically, so a resumable sweep never loses a directory to one
/// non-terminating case. The thread is spawned fresh per case,
/// so the non-hanging path shares no engine state across cases (metering and
/// determinism are identical to an unbounded run); only a genuine hang leaks its
/// thread (stuck in C / a VM dispatch cycle, so uncancellable), reclaimed when
/// the batch process exits.
///
/// The worker is pinned to a large stack ([`CASE_THREAD_STACK_BYTES`], the
/// repo's engine-thread convention): both `ironhorse-compile`'s recursive-descent
/// parser and the XS oracle's C parser recurse on *this* thread's native stack,
/// and a spawned thread otherwise inherits Rust's 2 MiB default — a quarter of
/// the main thread's ~8 MiB — so a deeply-nested source that ran before would
/// overflow and SIGSEGV the whole batch (uncatchable by `catch_unwind`), the
/// exact wedge the bound exists to prevent.
///
/// `timeout` bounds each mode the case runs, not the case: a default
/// two-mode case runs sloppy and strict, each on both engines, under twice
/// the bound. One bound around both modes left a slow but terminating case
/// (the `copyWithin/coerced-values-*-detached.js` files, about 23 s of XS
/// per mode) a few seconds from the 60 s sweep bound, so the nightly sweep
/// recorded it as an `oracle-nontermination` on some nights only.
fn run_case_bounded(
    cfg: &Config,
    harness_dir: &Path,
    src: &str,
    timeout: std::time::Duration,
) -> CaseResult {
    run_case_bounded_with(cfg, harness_dir, src, timeout, run_case)
}

/// The number of modes [`run_case`] runs for `src`, at least one: the
/// multiplier [`run_case_bounded`] applies to its per-mode bound.
fn bounded_mode_count(src: &str) -> u32 {
    let fm = frontmatter::parse(src);
    if fm.flags.iter().any(|flag| flag == "module")
        || fm
            .features
            .iter()
            .any(|feature| is_exact_meter_feature(feature))
    {
        return 1;
    }
    let (run_sloppy, run_strict, _) = strict_mode_status(&fm.flags);
    (u32::from(run_sloppy) + u32::from(run_strict)).max(1)
}

fn run_case_bounded_with(
    cfg: &Config,
    harness_dir: &Path,
    src: &str,
    timeout: std::time::Duration,
    runner: impl FnOnce(&Config, &Path, &str) -> CaseResult + Send + 'static,
) -> CaseResult {
    // The reasons below name the per-mode bound, the one the caller chose.
    let bound = timeout * bounded_mode_count(src);
    let (tx, rx) = std::sync::mpsc::channel();
    let owned_config = cfg.clone();
    let owned_harness_directory = harness_dir.to_path_buf();
    let owned_source = src.to_string();
    // Set at the bound: the worker's oracle runs stop at XS's next meter
    // check rather than run on in the abandoned thread.
    let cancel = std::sync::Arc::new(std::sync::atomic::AtomicI32::new(0));
    let worker_cancel = cancel.clone();
    let spawn = std::thread::Builder::new()
        .name("ironhorse-xst-case".into())
        .stack_size(CASE_THREAD_STACK_BYTES)
        .spawn(move || {
            xs_oracle::cancel_thread_runs_on(worker_cancel);
            // The receiver may already be gone (we timed out): a failed send is
            // expected, never a panic.
            let _ = tx.send(runner(
                &owned_config,
                &owned_harness_directory,
                &owned_source,
            ));
        });
    let handle = match spawn {
        Ok(h) => h,
        // Thread exhaustion: fall back to an unbounded inline run so the case is
        // never dropped (forfeits the bound for this one case only).
        Err(_) => return run_case(cfg, harness_dir, src),
    };
    match rx.recv_timeout(bound) {
        Ok(r) => {
            let _ = handle.join();
            r
        }
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
            // Stop the worker's oracle: an XS run that never finishes (the
            // oracle's own non-termination) aborts at its next meter check, so
            // it no longer spins and allocates beside the attribution run and
            // every later case in the batch. Ironhorse has no such hook: a
            // worker stuck in an Ironhorse dispatch cycle is leaked and dies
            // with the batch process. But `run_case` timed out inside
            // `dual_run`, which runs the ORACLE and ironhorse on one thread — so
            // this bound alone cannot say *which* engine failed to terminate.
            // Attribute it: re-run ironhorse ALONE under the same bound. If
            // ironhorse terminates on its own, the non-termination was the
            // oracle's (e.g. XS's own infinite loop on
            // `for (const i=0; i<1; i++){}`) — a host / infrastructure non-result
            // the differential cannot cover, not the bar-forbidden ironhorse
            // dispatch loop. Only when ironhorse *also* fails to terminate is it
            // the `ironhorse-hang` failure the bar forbids.
            cancel.store(1, std::sync::atomic::Ordering::Relaxed);
            drop(handle);
            let alone = ironhorse_terminates_alone(
                harness_dir,
                src,
                bound,
                cfg.prelude.as_deref(),
                cfg.ses_mode,
            );
            if let Some(result) = alone
                .as_deref()
                .and_then(|modes| oracle_independent_limit_result(cfg, src, modes))
            {
                return result;
            }
            let verdict = if alone.is_some() {
                Verdict::RunSkip(format!(
                    "oracle-nontermination: oracle failed to terminate within {}s (ironhorse terminates alone)",
                    timeout.as_secs()
                ))
            } else {
                Verdict::Fail(format!(
                    "ironhorse-hang: no verdict within {}s (non-terminating dispatch)",
                    timeout.as_secs()
                ))
            };
            CaseResult {
                verdict,
                strict_skipped: false,
                computron_gap: false,
                mode_outcomes: Vec::new(),
                spec_pass_modes: Vec::new(),
            }
        }
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
            // A worker panic can originate in the VM under test; keep it in
            // the bar-forbidden category rather than laundering it as infra.
            let detail = match handle.join() {
                Err(payload) => {
                    if let Some(message) = payload.downcast_ref::<String>() {
                        message.clone()
                    } else if let Some(message) = payload.downcast_ref::<&str>() {
                        (*message).to_string()
                    } else {
                        "non-string panic payload".to_string()
                    }
                }
                Ok(()) => "worker disconnected without a result".to_string(),
            };
            CaseResult {
                verdict: Verdict::Fail(format!("ironhorse-worker-panic:{detail}")),
                strict_skipped: false,
                computron_gap: false,
                mode_outcomes: Vec::new(),
                spec_pass_modes: Vec::new(),
            }
        }
    }
}

/// One mode of a case run on Ironhorse alone, for timeout attribution.
struct AloneMode {
    mode: Mode,
    /// Ironhorse's subject halt (`Ok`), or its setup halt when setup did not
    /// complete (`Err`).
    ironhorse: Result<Halt, Halt>,
    /// Whether XS completes the mode's setup script alone. Asked only when
    /// the subject halted at a deterministic limit
    /// ([`oracle_independent_limit_result`] needs it), otherwise `None`.
    oracle_setup_completed: Option<bool>,
}

/// Attribute a per-case wall-clock hang: does ironhorse terminate on this
/// source *alone* (no oracle) within `timeout`? Reassembles every mode selected
/// for the case and runs [`crate::ironhorse_only_scripts`] on its own
/// wall-clock-bounded thread. `Some` (each run mode's halts)
/// means ironhorse terminates independently, so the timeout was the oracle's
/// non-termination, not ironhorse's. A missing-harness assembly error is itself
/// a prompt terminal (ironhorse never even ran a dispatch loop; the mode is
/// left out of the list); a
/// worker panic (`Disconnected`, the sender dropped before sending) is *also* a
/// prompt terminal — ironhorse stopped, it did not hang — so it counts as
/// terminated (the mode is left out), never a `None` that would mislabel an oracle hang as
/// the bar-forbidden `ironhorse-hang`. A thread-spawn failure forfeits
/// attribution conservatively toward `ironhorse-hang` (`None`).
fn ironhorse_terminates_alone(
    harness_dir: &Path,
    src: &str,
    timeout: std::time::Duration,
    prelude: Option<&str>,
    ses_mode: SesMode,
) -> Option<Vec<AloneMode>> {
    let fm = frontmatter::parse(src);
    let (mut run_sloppy, mut run_strict, only_strict) = strict_mode_status(&fm.flags);
    if fm
        .features
        .iter()
        .any(|feature| is_exact_meter_feature(feature))
    {
        if only_strict {
            return Some(Vec::new());
        }
        run_sloppy = true;
        run_strict = false;
    }
    let mut sources = Vec::new();
    if run_sloppy {
        if let Ok(source) = assemble(harness_dir, src, &fm, prelude, ses_mode) {
            sources.push((Mode::Sloppy, source));
        }
    }
    if run_strict {
        if let Ok(source) = assemble_strict(harness_dir, src, &fm, prelude, ses_mode) {
            sources.push((Mode::Strict, source));
        }
    }
    let attribution_started = std::time::Instant::now();
    let mut modes = Vec::new();
    for (mode, mut source) in sources {
        if fm.flags.iter().any(|flag| flag == "async") {
            source.setup = format!("{ASYNC_PRELUDE}{}", source.setup);
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let spawn = std::thread::Builder::new()
            .name("ironhorse-xst-attribute".into())
            .stack_size(CASE_THREAD_STACK_BYTES)
            .spawn(move || {
                let ironhorse = crate::ironhorse_only_scripts(&source.setup, &source.body);
                // The dual run stops after setup when either engine does
                // not complete it, so a limit verdict also needs XS through
                // setup: the harness alone, no job checkpoint, as the dual
                // run's first phase runs it.
                let oracle_setup_completed =
                    matches!(&ironhorse, Ok(halt) if is_deterministic_limit(halt)).then(|| {
                        xs_oracle::run_scripts_with_checkpoint(&[&source.setup], false)
                            .is_some_and(|outcomes| outcomes.first().is_some_and(|o| o.completed))
                    });
                let _ = tx.send(AloneMode {
                    mode,
                    ironhorse,
                    oracle_setup_completed,
                });
            });
        if spawn.is_err() {
            return None;
        }
        let remaining = timeout.checked_sub(attribution_started.elapsed())?;
        match rx.recv_timeout(remaining) {
            Ok(alone) => modes.push(alone),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => return None,
        }
    }
    Some(modes)
}

/// The halts at which Ironhorse stops for one of its own limits, the same
/// on every host: the stack geometry, the meter, the heap ceilings, the step
/// and reentry ceilings. [`evaluate_positive`] names each of them
/// `ironhorse-aborted-limit` whatever the oracle did.
/// [`Halt::HostAllocationFailed`] is a limit too but belongs to the host,
/// so it stays out.
fn is_deterministic_limit(halt: &Halt) -> bool {
    matches!(
        halt,
        Halt::MeterAbort
            | Halt::HeapExhausted
            | Halt::StackOverflow(_)
            | Halt::StepLimit(_)
            | Halt::ReentryLimit { .. }
    )
}

/// The result a completed run would give a case whose dual run timed out,
/// when that result does not depend on what XS does with the subject.
///
/// For a positive, synchronous Script case run once, each mode's verdict
/// comes from [`evaluate_positive`] once both engines complete setup. When
/// Ironhorse's subject halts at a deterministic limit
/// ([`is_deterministic_limit`]), none of the early arms applies and both
/// arms an aborted Ironhorse can reach (`BothAbort`, `OracleOnlyComplete`)
/// give `ironhorse-aborted-limit`, so the oracle's subject run cannot move
/// it. A case XS takes about as long as the bound to finish (test262's
/// `staging/sm/generators/iterator-next-non-object.js`, about 58 s a mode
/// against 60 s) then records the same row on a quick machine and a slow
/// one, rather than `oracle-nontermination` on slow runs only.
///
/// `None` (keep the timeout verdict) unless every selected mode ran alone
/// to such a halt with XS completing its setup: a negative, async, module,
/// exact-meter or repeated case keeps an oracle-dependent verdict.
fn oracle_independent_limit_result(
    cfg: &Config,
    src: &str,
    modes: &[AloneMode],
) -> Option<CaseResult> {
    let fm = frontmatter::parse(src);
    if fm.negative.is_some()
        || cfg.repeat > 1
        || fm
            .flags
            .iter()
            .any(|flag| flag == "async" || flag == "module")
        || fm
            .features
            .iter()
            .any(|feature| is_exact_meter_feature(feature))
    {
        return None;
    }
    let (run_sloppy, run_strict, _) = strict_mode_status(&fm.flags);
    let selected: Vec<Mode> = [(run_sloppy, Mode::Sloppy), (run_strict, Mode::Strict)]
        .into_iter()
        .filter_map(|(run, mode)| run.then_some(mode))
        .collect();
    let limited = modes.len() == selected.len()
        && modes.iter().zip(&selected).all(|(alone, mode)| {
            alone.mode == *mode
                && matches!(&alone.ironhorse, Ok(halt) if is_deterministic_limit(halt))
                && alone.oracle_setup_completed == Some(true)
        });
    if !limited {
        return None;
    }
    let reason = "ironhorse-aborted-limit";
    Some(CaseResult {
        verdict: Verdict::RunSkip(reason.into()),
        strict_skipped: false,
        computron_gap: false,
        mode_outcomes: selected
            .into_iter()
            .map(|mode| (mode, Outcome::Skip(reason.into())))
            .collect(),
        spec_pass_modes: Vec::new(),
    })
}

/// Run a set of test262 files (absolute paths) against the harness in
/// `harness_dir`, returning the xst-shaped report. `root` is stripped from
/// each path for readable failure labels. The primary differential runs under
/// `cfg.per_case_timeout_seconds` (0 = unbounded, the library default); a
/// timeout permits one additional bound for Ironhorse-only attribution (see
/// [`run_case_bounded`]).
pub fn run_files(cfg: &Config, harness_dir: &Path, root: &Path, files: &[PathBuf]) -> XstReport {
    let mut rep = XstReport::default();
    rep.ses_mode = cfg.ses_mode;
    for path in files {
        let rel = path
            .strip_prefix(root)
            .unwrap_or(path)
            .to_string_lossy()
            .into_owned();
        let src = match std::fs::read_to_string(path) {
            Ok(s) => s,
            Err(_) => {
                rep.record(&rel, preskip("unreadable"));
                continue;
            }
        };
        // Parse the frontmatter once, up front: its `features:` list drives
        // both the optional `--feature-filter` and the per-case record's
        // feature breakdown.
        let fm = frontmatter::parse(&src);
        // `--feature-filter` (the `test262-harness --features-include`
        // semantics): a case that does not carry a required feature is out of
        // scope for this run — not recorded, so it never enters `total`.
        if !cfg.feature_filter.is_empty() {
            let carries = cfg
                .feature_filter
                .iter()
                .any(|want| fm.features.iter().any(|f| f == want));
            if !carries {
                continue;
            }
        }
        let r = if cfg.per_case_timeout_seconds == 0 {
            run_case(cfg, harness_dir, &src)
        } else {
            run_case_bounded(
                cfg,
                harness_dir,
                &src,
                std::time::Duration::from_secs(cfg.per_case_timeout_seconds),
            )
        };
        rep.record_case(&rel, fm.features.clone(), r);
    }
    rep
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{dual_run, dual_run_async};

    #[test]
    fn module_parse_negative_runs_both_module_front_ends() {
        let source = "/*---\nflags: [module]\nnegative:\n  phase: parse\n  type: SyntaxError\n---*/\nexport const = ;";
        let result = run_case(&Config::default(), Path::new("."), source);
        assert_eq!(result.verdict, Verdict::Covered);
    }

    #[test]
    fn module_parse_resource_abort_cannot_certify_a_negative() {
        let source = "/*---\nflags: [module]\nnegative:\n  phase: parse\n  type: SyntaxError\n---*/\nexport const = ;";
        let fm = frontmatter::parse(source);
        for status in [0, 1, 2, 9] {
            let oracle = xs_oracle::ModuleOutcome {
                bytecode: Vec::new(),
                symbols: Vec::new(),
                compiled: false,
                error: "SyntaxError: stale parse diagnostic".into(),
                exit_status: status,
            };
            let verdict =
                evaluate_module_compile(&Config::default(), Path::new("."), source, &fm, oracle)
                    .verdict;
            assert_eq!(
                verdict,
                if status == 0 {
                    Verdict::Covered
                } else {
                    Verdict::RunSkip("oracle-host-stack-limit".into())
                }
            );
        }
    }

    #[test]
    fn accepted_single_file_module_executes_end_to_end() {
        let source = "/*---\nflags: [module, raw]\n---*/\nexport const value = 1;";
        let result = run_case(&Config::default(), Path::new("."), source);
        assert_eq!(result.verdict, Verdict::Covered);
    }

    #[test]
    fn loader_dependent_module_keeps_named_boundary() {
        let source = "/*---\nflags: [module, raw]\n---*/\nimport './fixture.js';";
        let result = run_case(&Config::default(), Path::new("."), source);
        assert_eq!(
            result.verdict,
            Verdict::RunSkip("unsupported-opcode:module:static-linking".into())
        );
    }

    #[test]
    fn module_resolution_negative_reaches_named_linking_boundary() {
        let source = "/*---\nflags: [module]\nnegative:\n  phase: resolution\n  type: SyntaxError\n---*/\nimport { missing } from './fixture.js';";
        let result = run_case(&Config::default(), Path::new("."), source);
        assert_eq!(
            result.verdict,
            Verdict::RunSkip("module:resolution-linking".into())
        );
    }

    #[test]
    fn mode_selection_mirrors_xst() {
        assert_eq!(strict_mode_status(&[]), (true, true, false)); // default: both
        assert_eq!(
            strict_mode_status(&["onlyStrict".into()]),
            (false, true, true)
        );
        assert_eq!(
            strict_mode_status(&["noStrict".into()]),
            (true, false, false)
        );
        assert_eq!(strict_mode_status(&["raw".into()]), (true, false, false));
    }

    #[test]
    fn constructor_name_extracts_the_type() {
        assert_eq!(constructor_name("TypeError: cannot read x"), "TypeError");
        assert_eq!(constructor_name("RangeError"), "RangeError");
        assert_eq!(
            constructor_name("Test262Error: Expected a TypeError"),
            "Test262Error"
        );
    }

    #[test]
    fn expectation_observations_retain_both_default_modes() {
        let Some((_, harness)) = crate::test262::locate_test262() else {
            eprintln!("test262 subset absent; skipping two-mode expectation regression");
            return;
        };
        let source = "/*---\n---*/\n1 + 1;";
        let result = run_case(&Config::default(), &harness, source);
        assert_eq!(result.verdict, Verdict::Covered);
        assert_eq!(
            result.mode_outcomes,
            vec![(Mode::Sloppy, Outcome::Pass), (Mode::Strict, Outcome::Pass)]
        );

        let mut report = XstReport::default();
        report.record("language/both-modes.js", result);
        assert_eq!(
            report
                .observed
                .get(&("language/both-modes.js".into(), Mode::Sloppy)),
            Some(&Outcome::Pass)
        );
        assert_eq!(
            report
                .observed
                .get(&("language/both-modes.js".into(), Mode::Strict)),
            Some(&Outcome::Pass)
        );
    }

    #[test]
    fn ses_mode_parses_the_xst_tokens() {
        assert_eq!(SesMode::parse("l"), Some(SesMode::Lockdown));
        assert_eq!(SesMode::parse("c"), Some(SesMode::Compartment));
        assert_eq!(SesMode::parse("lc"), Some(SesMode::LockdownCompartment));
        assert_eq!(SesMode::parse("cl"), Some(SesMode::LockdownCompartment));
        assert_eq!(SesMode::parse("x"), None);
        assert_eq!(SesMode::None.short(), "none");
        assert_eq!(SesMode::Lockdown.short(), "l");
        assert_eq!(SesMode::LockdownCompartment.short(), "lc");
    }

    #[test]
    fn a_lockdown_mode_actually_splices_the_call() {
        // The regression test for a wire that was never connected.
        // `SesMode::prelude()` existed and was unit-tested here for its SHAPE,
        // but nothing called it: `assemble` spliced only the `--prelude` file,
        // so `-l` ran the corpus unlocked while reporting `ses-mode=l`. A
        // 6053-file differential against the XS oracle came back byte-identical
        // with and without `-l` and was read as agreement rather than as the
        // no-op it was.
        //
        // Asserting on `prelude()`'s shape cannot catch that. This asserts on
        // the separate setup and body that `assemble` produces.
        // `tests/lockdown_setup.rs` checks their actual execution too.
        // **Not a silent skip.** The corpus is committed at
        // `packages/test262-runner/test262`, so `locate_test262` answering
        // `None` means the checkout is broken, not that this case is
        // inapplicable. Returning early here would make the guard against a
        // disconnected `-l` wire itself vacuous -- the same class of green
        // that let the wire go unnoticed in the first place.
        let (_root, harness) = crate::test262::locate_test262().expect(
            "the committed test262 subset must be locatable; a silent skip here \
             would make this splice guard vacuous",
        );
        let fm = frontmatter::parse("1 + 1;\n");
        let mut cfg = Config::default();

        cfg.ses_mode = SesMode::None;
        let unlocked = assemble(&harness, "1 + 1;\n", &fm, None, cfg.ses_mode).expect("assembles");
        assert!(
            !unlocked.setup.contains("lockdown()"),
            "the default mode must not lock down"
        );

        cfg.ses_mode = SesMode::Lockdown;
        let locked = assemble(&harness, "1 + 1;\n", &fm, None, cfg.ses_mode).expect("assembles");
        let call = locked.setup.find("lockdown();").expect(
            "`-l` must put the `lockdown()` call in the setup Script; \
             lifting the pre-skip alone runs the corpus UNLOCKED",
        );

        // Order, not just presence (`xst262.c:1257-1272`): the harness runs
        // first, the call next, the body last. Freezing before
        // `propertyHelper.js` would break the harness itself.
        assert_eq!(locked.body, "1 + 1;\n");
        let assert_js = locked
            .setup
            .find("Test262Error")
            .expect("the harness is present");
        assert!(
            assert_js < call,
            "order must be harness, then lockdown(), then body -- got \
             harness@{assert_js} call@{call}"
        );

        // And it survives the strict wrap, whose directive must still lead.
        let strict =
            assemble_strict(&harness, "1 + 1;\n", &fm, None, SesMode::Lockdown).expect("assembles");
        assert!(strict.body.starts_with("\"use strict\";"));
        assert!(strict.setup.contains("lockdown();"));
    }

    /// A `raw` case skips the harness, not the mode: `xst262.c` calls
    /// `lockdown()` before running the file whatever the file is.
    #[test]
    fn a_raw_case_still_takes_the_lockdown_wrap() {
        // **Not a silent skip.** The corpus is committed at
        // `packages/test262-runner/test262`, so `locate_test262` answering
        // `None` means the checkout is broken, not that this case is
        // inapplicable. Returning early here would make the guard against a
        // disconnected `-l` wire itself vacuous -- the same class of green
        // that let the wire go unnoticed in the first place.
        let (_root, harness) = crate::test262::locate_test262().expect(
            "the committed test262 subset must be locatable; a silent skip here \
             would make this splice guard vacuous",
        );
        let src = "/*---\nflags: [raw]\n---*/\n1 + 1;\n";
        let fm = frontmatter::parse(src);
        let raw = assemble(&harness, src, &fm, None, SesMode::Lockdown).expect("assembles");
        assert!(raw.setup.starts_with("lockdown();"), "got {raw:?}");
        assert_eq!(raw.body, src);
        assert!(
            !raw.setup.contains("Test262Error"),
            "raw must still skip the harness"
        );
    }

    /// A setup phase that did not complete is classified, not lumped.
    ///
    /// Setup became its own Script when the runner stopped concatenating it
    /// onto the case, and the first version of that reported EVERY setup stop
    /// as `Verdict::Fail`. A harness include that reaches an unimplemented
    /// opcode, or a refusal the profile names, is the same honest named skip
    /// there that it is in the body -- while a harness that THROWS stays a
    /// failure, because a broken lane is not a case property and because a
    /// setup error must never satisfy a negative case.
    #[test]
    fn a_setup_stop_keeps_the_bodys_halt_classification() {
        assert_eq!(
            setup_halt_verdict(&Halt::Refused("atomics:wait-notify")),
            Verdict::RunSkip("refused:atomics:wait-notify".into())
        );
        // Drawn from the registry rather than named: this assertion is about
        // the CLASSIFICATION, and hard-coding a label made it rot the day the
        // lazy Iterator helpers were implemented and `Iterator.helper` was
        // retired from `NOT_IMPLEMENTED_LABELS`.
        let declined = ironhorse_vm::halt_labels::NOT_IMPLEMENTED_LABELS
            .first()
            .expect("the engine declines at least one thing");
        assert_eq!(
            setup_halt_verdict(&Halt::NotImplemented(declined)),
            Verdict::RunSkip(format!("unsupported-opcode:{declined}"))
        );
        assert_eq!(
            setup_halt_verdict(&Halt::Decode(ironhorse_vm::DecodeError::MissingBytecode)),
            Verdict::RunSkip("parse-or-decode".into())
        );
        // An unregistered label is a harness failure wherever it appears.
        assert!(matches!(
            setup_halt_verdict(&Halt::Refused("not-a-registered-label")),
            Verdict::Fail(reason) if reason.starts_with("unregistered-halt-label:")
        ));
        // The mode's own operation refusing is a broken lane, not a case that
        // could not run, even though the label IS registered as a refusal.
        assert!(matches!(
            setup_halt_verdict(&Halt::Refused("lockdown:intrinsic-graph")),
            Verdict::Fail(reason) if reason.contains("the mode's lockdown refused")
        ));
        assert!(matches!(
            setup_halt_verdict(&Halt::synthetic_throw("SyntaxError")),
            Verdict::Fail(reason) if reason.starts_with("setup failed:")
        ));
    }

    #[test]
    fn ses_mode_skip_seam() {
        // The default runs the body verbatim and needs no guest surface.
        assert_eq!(SesMode::None.unimplemented_skip(), None);
        // `-l` calls the guest `lockdown()`, which is a landed native, so the
        // mode runs rather than short-circuiting. What it splices is asserted
        // in `a_lockdown_mode_actually_splices_the_call`, against `assemble`'s
        // output rather than against a template.
        assert_eq!(SesMode::Lockdown.unimplemented_skip(), None);
        // The two modes that need `new Compartment()` are still named skips,
        // and `-lc` is one even though its lockdown half now works: a mode is
        // skipped when ANY surface it needs is missing.
        assert_eq!(
            SesMode::Compartment.unimplemented_skip(),
            Some("ses-mode:compartment-unimplemented")
        );
        assert_eq!(
            SesMode::LockdownCompartment.unimplemented_skip(),
            Some("ses-mode:lockdown-compartment-unimplemented")
        );
    }

    #[test]
    fn a_compartment_mode_makes_a_case_a_named_preskip() {
        // With a compartment mode armed, a plain covered-grammar case is a
        // whole-case named pre-skip (there is no guest `Compartment`), never a
        // failure — even though the case itself runs fine with no mode. The
        // harness dir is irrelevant: the mode short-circuits before assembly.
        let mut cfg = Config::default();
        cfg.ses_mode = SesMode::Compartment;
        let r = run_case(&cfg, Path::new("/nonexistent"), "1 + 1;");
        assert_eq!(
            r.verdict,
            Verdict::PreSkip("ses-mode:compartment-unimplemented".into())
        );

        // `-l` does NOT short-circuit: `lockdown()` is a landed native, so the
        // mode reaches assembly and the case runs. It cannot reach a verdict
        // here (the harness dir does not exist), which is the point — the
        // failure it takes is about the missing harness, not about the mode.
        cfg.ses_mode = SesMode::Lockdown;
        let r = run_case(&cfg, Path::new("/nonexistent"), "1 + 1;");
        assert_ne!(
            r.verdict,
            Verdict::PreSkip("ses-mode:lockdown-unimplemented".into()),
            "a landed lockdown must not pre-skip"
        );
    }

    #[test]
    fn a_prelude_lifts_the_skips_for_the_surface_it_supplies() {
        let mut cfg = Config::default();
        let bare = effective_skip_features(&cfg);
        // **The lift is now INERT, and that is the assertion.** The filter is
        // an intersection of `FEATURES_SUPPLIED_BY_PRELUDE` with the default
        // skip list, and both of its names have left that list: `lockdown`
        // when `create_hardened_globals` bound one, `Compartment` when
        // `Native::Compartment` landed. Nothing remains for a prelude to lift,
        // because the engine supplies both natively.
        assert!(!bare.contains("lockdown"));
        assert!(!bare.contains("Compartment"));

        cfg.prelude = Some("globalThis.lockdown = () => {};".into());
        let with_prelude = effective_skip_features(&cfg);
        assert_eq!(
            bare, with_prelude,
            "with neither supplied name still on the default list, a prelude \
             has nothing to lift and must not change the set"
        );
        // It supplies a surface, not a corpus, and not an engine capability.
        assert!(with_prelude.contains("ses-xs-parity"));
        assert!(with_prelude.contains("ShadowRealm"));
    }

    #[test]
    fn neither_guest_compartment_nor_lockdown_is_a_skip_feature() {
        // The `ses-xs-parity` cases declare `Compartment` and `lockdown`
        // features. ironhorse binds both as guest globals now
        // (`designs/ironhorse-native-lockdown.md`,
        // `designs/ironhorse-guest-compartment.md`), so neither is a named
        // `feature:*` skip (the `gxFeatures` analogue) and a case declaring
        // either RUNS.
        //
        // This assertion was the asymmetry between them, and asserted that a
        // case declaring BOTH still skipped on the `Compartment` half. It no
        // longer does. What that bought is honesty rather than coverage: both
        // cases now run under `-l` and both fail on both engines, because
        // `lockdown()` has frozen `Compartment.prototype` before the case asks
        // whether it is configurable. `packages/test262-runner/README.md`
        // carries the measurement.
        let mut cfg = Config::default();
        cfg.features_include = vec!["ses-xs-parity".into()];
        let skip = effective_skip_features(&cfg);
        assert!(!skip.contains("Compartment"));
        assert!(!skip.contains("lockdown"));
        assert!(!skip.contains("ses-xs-parity"));
    }

    #[test]
    fn report_yaml_carries_the_ses_mode() {
        let mut rep = XstReport::default();
        rep.ses_mode = SesMode::Lockdown;
        assert!(rep.to_yaml().contains("ses-mode: l"));
        let plain = XstReport::default();
        assert!(plain.to_yaml().contains("ses-mode: none"));
    }

    #[test]
    fn features_include_opts_a_feature_back_in() {
        let mut cfg = Config::default();
        assert!(effective_skip_features(&cfg).contains("ses-xs-parity"));
        cfg.features_include = vec!["ses-xs-parity".into()];
        assert!(!effective_skip_features(&cfg).contains("ses-xs-parity"));
        // A never-listed feature is never in the skip set.
        assert!(!effective_skip_features(&cfg).contains("Symbol"));
    }

    #[test]
    fn ironhorse_range_error_accepts_stack_and_meter_aborts() {
        // A synthetic dual-run with ironhorse stack overflow: an expected
        // RangeError negative is satisfied on ironhorse's side.
        let run = synthetic_abort(Halt::StackOverflow(4), "");
        assert!(ironhorse_negative_ok("RangeError", &run));
        assert!(!ironhorse_negative_ok("TypeError", &run));

        // An implementation recursion budget is not evidence that the
        // guest threw the expected RangeError or hit XS value-stack geometry.
        let native = synthetic_abort(
            Halt::ReentryLimit {
                depth: 2064,
                limit: 2048,
            },
            "",
        );
        assert!(!ironhorse_negative_ok("RangeError", &native));

        let meter = synthetic_abort(Halt::MeterAbort, "");
        assert!(ironhorse_negative_ok("RangeError", &meter));

        let thrown = synthetic_abort(Halt::synthetic_throw("TypeError: bad"), "TypeError: bad");
        assert!(ironhorse_negative_ok("TypeError", &thrown));
        assert!(!ironhorse_negative_ok("RangeError", &thrown));
    }

    fn early_negative(phase: &str) -> Negative {
        Negative {
            phase: phase.to_string(),
            ty: "SyntaxError".to_string(),
        }
    }

    #[test]
    fn early_error_compiler_rejection_is_covered() {
        // ironhorse-compile raised its own SyntaxError AND the oracle rejected
        // the source: a real early-error reproduction — the covered outcome that
        // replaces the old blanket `pending-compiler` skip.
        // ironhorse rejected AND the oracle rejected at parse (emitted no
        // bytecode): both agree it is an early error. `oracle_parsed = false`.
        let run = synthetic_early(
            Agreement::BothAbort,
            false,
            IronhorseCompile::Rejected("line 1: unexpected token".into()),
        );
        let cfg = Config::default();
        assert_eq!(
            evaluate_negative_early(&cfg, &run, &early_negative("parse")),
            Verdict::Covered
        );
        assert_eq!(
            evaluate_negative_early(&cfg, &run, &early_negative("resolution")),
            Verdict::Covered
        );
    }

    #[test]
    fn early_error_partial_oracle_code_with_expected_syntax_error_is_covered() {
        // XS can emit an error stub when a lexer-owned literal (for example
        // `/\\11/`) raises its SyntaxError. The explicit expected
        // constructor is still authoritative evidence of parse rejection.
        let mut run = synthetic_early(
            Agreement::BothAbort,
            true,
            IronhorseCompile::Rejected("invalid reference number".into()),
        );
        run.oracle_error = "SyntaxError: invalid reference number".into();
        let cfg = Config::default();
        assert_eq!(
            evaluate_negative_early(&cfg, &run, &early_negative("parse")),
            Verdict::Covered
        );
    }

    #[test]
    fn early_error_runtime_abort_after_parse_is_not_a_rejection_signal() {
        // A normally assembled early-negative starts with `$DONOTEVALUATE()`.
        // If XS accepted the source, that helper aborts at run; a generic
        // runtime Error must not be confused with the expected SyntaxError.
        let mut run = synthetic_early(
            Agreement::BothAbort,
            true,
            IronhorseCompile::Rejected("unexpected token".into()),
        );
        run.oracle_error = "Test262Error: This statement should not be evaluated.".into();
        let cfg = Config::default();
        assert_eq!(
            evaluate_negative_early(&cfg, &run, &early_negative("parse")),
            Verdict::RunSkip("negative-oracle-unexpected".into())
        );
    }

    #[test]
    fn early_error_over_acceptance_is_a_failure() {
        // ironhorse-compile ACCEPTED a source the oracle rejected at parse
        // (`oracle_parsed = false`): the bar-forbidden parser over-acceptance the
        // differential exists to catch. The realistic corpus shape is
        // `BothAbort` — the assembled program's leading `$DONOTEVALUATE()` throws
        // at run, so neither engine "completes" even though ironhorse wrongly
        // PARSED it. The verdict is decided at the parse phase, so this Fail is
        // reachable (the old `IronhorseOnlyComplete` premise never was).
        let run = synthetic_early(Agreement::BothAbort, false, IronhorseCompile::Accepted);
        let cfg = Config::default();
        match evaluate_negative_early(&cfg, &run, &early_negative("parse")) {
            Verdict::Fail(m) => assert!(m.contains("over-acceptance"), "got {m}"),
            other => panic!("expected Fail, got {other:?}"),
        }
    }

    /// Build a positive-test `DualRun` where ironhorse completed and the oracle
    /// did not (`IronhorseOnlyComplete`), with a chosen oracle-parse signal
    /// (`oracle_parsed`: did XS emit bytecode?) and thrown-value string — the two
    /// axes `oracle_host_aborted` reads.
    fn synthetic_ironhorse_only_complete(oracle_parsed: bool, oracle_error: &str) -> DualRun {
        let mut run = synthetic_abort(Halt::Return, "");
        run.agreement = Agreement::IronhorseOnlyComplete;
        run.oracle_parsed = oracle_parsed;
        run.oracle_error = oracle_error.to_string();
        run
    }

    #[test]
    fn oracle_host_stack_overflow_is_a_host_exclusion_not_over_acceptance() {
        // XS emitted bytecode (it parsed AND coded the source cleanly) then
        // aborted at RUN with an empty thrown value — the `fxAbort` value-stack
        // overflow signature (the 16 `start-unicode-*` cases: >3912 top-level
        // decls overflow XS's fixed 4096-slot geometry on a valid program). The
        // oracle could not RUN a valid source, so it is a host / oracle
        // non-result the differential cannot cover — NOT an ironhorse
        // over-acceptance — and it scores `infrastructure`, never
        // `ironhorse-failure`.
        let mut run = synthetic_ironhorse_only_complete(true, "");
        run.oracle_exit_status = 2; // XS_JAVASCRIPT_STACK_OVERFLOW_EXIT.
        assert!(oracle_host_aborted(&run));
        let cfg = Config::default();
        assert_eq!(
            evaluate_positive(&cfg, &run, &[], false),
            Verdict::RunSkip("oracle-host-stack-limit".into())
        );
        assert_eq!(
            crate::report::classify(crate::report::Verdict::RunSkip, "oracle-host-stack-limit"),
            crate::report::Category::Infrastructure
        );
    }

    #[test]
    fn early_negative_oracle_resource_abort_is_not_a_parse_rejection() {
        for phase in ["parse", "resolution"] {
            for status in [1, 2, 9] {
                for compile in [
                    IronhorseCompile::Rejected("unexpected token".into()),
                    IronhorseCompile::Accepted,
                ] {
                    let mut run =
                        synthetic_abort(Halt::synthetic_throw("SyntaxError"), "SyntaxError");
                    run.oracle_exit_status = status;
                    run.oracle_parsed = false;
                    run.ironhorse_compile = compile;
                    let negative = Negative {
                        phase: phase.into(),
                        ty: "SyntaxError".into(),
                    };
                    assert_eq!(
                        evaluate_negative_early(&Config::default(), &run, &negative),
                        Verdict::RunSkip("oracle-host-stack-limit".into())
                    );
                }
            }
        }
    }

    #[test]
    fn guest_throw_text_cannot_impersonate_an_oracle_resource_abort() {
        for error in [
            "",
            "undefined",
            "stack",
            "memory",
            "overflow",
            "allocation failed",
        ] {
            let run = synthetic_ironhorse_only_complete(true, error);
            assert!(!oracle_host_aborted(&run));
            assert!(!oracle_negative_ok("RangeError", &run));
            assert!(matches!(
                evaluate_positive(&Config::default(), &run, &[], false),
                Verdict::Fail(_)
            ));
        }
        for status in [1, 2, 9] {
            // XS memory, JavaScript stack, native stack exits.
            let mut run = synthetic_ironhorse_only_complete(true, "");
            run.oracle_exit_status = status;
            assert!(oracle_host_aborted(&run));
            assert!(oracle_negative_ok("RangeError", &run));
            assert!(!oracle_negative_ok("TypeError", &run));
            for stale_error in [
                "TypeError: stale",
                "SyntaxError: stale",
                "RangeError: stale",
            ] {
                run.oracle_error = stale_error.into();
                assert!(oracle_negative_ok("RangeError", &run));
                assert!(!oracle_negative_ok("TypeError", &run));
                assert!(!oracle_negative_ok("SyntaxError", &run));
            }
            run.oracle_parsed = false;
            assert!(!oracle_host_aborted(&run));
        }
        for status in [0, 5, 8, 999] {
            let mut run = synthetic_ironhorse_only_complete(true, "");
            run.oracle_exit_status = status;
            assert!(!oracle_host_aborted(&run));
            assert!(!oracle_negative_ok("RangeError", &run));
        }
    }

    #[test]
    fn worker_panic_identity_survives_the_case_and_expectation_boundaries() {
        use crate::expectations::{compare, Expectations, Ratchet};
        let mut expected = Expectations::default();
        let mut observed = std::collections::BTreeMap::new();
        for (index, message) in ["first engine fault", "second engine fault\nwith details"]
            .into_iter()
            .enumerate()
        {
            let result = run_case_bounded_with(
                &Config::default(),
                Path::new("."),
                "1",
                std::time::Duration::from_secs(5),
                move |_, _, _| {
                    if index == 0 {
                        std::panic::panic_any(message);
                    }
                    std::panic::panic_any(message.to_string());
                },
            );
            assert_eq!(
                result.verdict,
                Verdict::Fail(format!("ironhorse-worker-panic:{message}"))
            );
            let key = ("case.js".into(), Mode::Sloppy);
            if index == 0 {
                expected
                    .entries
                    .insert(key, expectation_outcome(&result.verdict));
            } else {
                observed.insert(key, expectation_outcome(&result.verdict));
            }
        }
        let changes = compare(&observed, &expected);
        assert!(
            matches!(&changes[..], [Ratchet::FailureReasonChanged { from, to, .. }] if from.contains("first engine fault") && to.contains("second engine fault\nwith details"))
        );
        assert!(changes[0].is_gating(false));
    }

    #[test]
    fn changed_oracle_rejection_reason_gates_the_actual_harness_outcome() {
        use crate::expectations::{compare, Expectations, Ratchet};
        let cfg = Config::default();
        let first = synthetic_ironhorse_only_complete(true, "Test262Error: first assertion");
        let second =
            synthetic_ironhorse_only_complete(true, "Test262Error: second assertion\nwith detail");
        let key = ("case.js".into(), Mode::Sloppy);
        let mut expected = Expectations::default();
        expected.entries.insert(
            key.clone(),
            expectation_outcome(&evaluate_positive(&cfg, &first, &[], false)),
        );
        let observed = std::collections::BTreeMap::from([(
            key,
            expectation_outcome(&evaluate_positive(&cfg, &second, &[], false)),
        )]);
        let changes = compare(&observed, &expected);
        assert!(
            matches!(&changes[..], [Ratchet::FailureReasonChanged { from, to, .. }] if from.contains("first assertion") && to.contains("second assertion\nwith detail"))
        );
        assert!(changes[0].is_gating(false));
    }

    #[test]
    fn changed_thrown_value_reason_gates_the_actual_harness_outcome() {
        use crate::expectations::{compare, Expectations, Ratchet};
        for oracle in ["TypeError: expected", "Test262Error: expected", "primitive"] {
            let mut expected = Expectations::default();
            let mut observed = std::collections::BTreeMap::new();
            for (index, thrown) in ["TypeError: first", "TypeError: second\nline"]
                .into_iter()
                .enumerate()
            {
                let mut run = synthetic_abort(Halt::synthetic_throw(thrown), thrown);
                run.oracle_error = oracle.into();
                let verdict = evaluate_positive(&Config::default(), &run, &[], false);
                assert!(matches!(&verdict, Verdict::Fail(reason) if reason.contains(oracle)));
                let key = ("case.js".into(), Mode::Sloppy);
                if index == 0 {
                    expected.entries.insert(key, expectation_outcome(&verdict));
                } else {
                    observed.insert(key, expectation_outcome(&verdict));
                }
                let mut ungated = Config::default();
                ungated.oracle = false;
                assert!(
                    matches!(evaluate_positive(&ungated, &run, &[], false), Verdict::RunSkip(reason) if reason.starts_with("oracle-gate-off:"))
                );
            }
            let changes = compare(&observed, &expected);
            assert!(
                matches!(&changes[..], [Ratchet::FailureReasonChanged { from, to, .. }] if from.contains("first") && to.contains("second\\nline"))
            );
            assert!(changes[0].is_gating(false));
        }
    }

    #[test]
    fn const_assignment_comment_cannot_excuse_oracle_assertion_failure() {
        let cfg = Config::default();
        for source in [
            "/* assignment target should obey `const` semantics. */ unrelated()",
            "unrelated()",
        ] {
            for error in [
                "Test262Error: Expected a RangeError but got a TypeError",
                "Test262Error: arbitrary wrong answer",
            ] {
                let mut run = synthetic_ironhorse_only_complete(true, error);
                run.source = source.into();
                match evaluate_positive(&cfg, &run, &[], false) {
                    Verdict::Fail(reason) => assert!(reason.contains(error), "{reason}"),
                    other => panic!("comment must not waive an assertion divergence: {other:?}"),
                }
            }
        }
    }

    #[test]
    fn oracle_script_declaration_eval_framing_replays_the_harness_setup() {
        // A test262 case runs its harness as a separate setup script before
        // the body, so the body alone references an `assert` it does not
        // define. Re-framing only the body would fail on that missing name
        // and never reproduce the oracle's abort; the replay must run the
        // setup first. This is the `language/eval-code/indirect/global-env-rec`
        // shape: the strict eval-framed oracle loses the top-level `var`, so
        // the indirect eval cannot see it.
        let setup = "function Test262Error(m) { this.message = m; } \
            Test262Error.prototype.toString = function () { return 'Test262Error: ' + this.message; }; \
            function assert(v, m) { if (v !== true) { throw new Test262Error(m); } }";
        let body = "\"use strict\";\nvar seen = 'str'; assert((0, eval)('seen') === 'str', '#1');";
        let runs = crate::dual_run_scripts(&[setup, body], None).expect("oracle machine");
        let run = &runs.last().expect("the body ran").run;
        assert_eq!(run.setup, vec![setup.to_string()]);
        assert_eq!(
            run.agreement,
            Agreement::IronhorseOnlyComplete,
            "{:?}",
            run.oracle_error
        );
        // Without the setup the replay dies on the harness, not the binding.
        assert_eq!(
            crate::ironhorse_eval_goal_error(&run.source).as_deref(),
            Some("ReferenceError: get assert: undefined variable")
        );
        assert_eq!(
            crate::ironhorse_eval_goal_error_after(&run.setup, &run.source).as_deref(),
            Some(run.oracle_error.as_str())
        );
        assert!(oracle_eval_frames_script_declarations(run));
        assert_eq!(
            evaluate_positive(&Config::default(), run, &[], false),
            Verdict::RunSkip("oracle-xs-script-decl-eval-framing".into())
        );

        // The replay still has to reproduce the oracle's exact abort: a body
        // whose eval-framed failure differs from the oracle's stays gating.
        let mut mismatched = run.clone();
        mismatched.oracle_error = "Test262Error: #2".into();
        assert!(!oracle_eval_frames_script_declarations(&mismatched));
        assert!(matches!(
            evaluate_positive(&Config::default(), &mismatched, &[], false),
            Verdict::Fail(_)
        ));
    }

    #[test]
    fn oracle_script_declaration_eval_framing_is_a_precise_exclusion() {
        // The strict variant of `language/statements/variable/S12.2_A11.js`
        // in miniature: a strict Script's `var` must be a global-object
        // property. The shim frames the source as a strict eval (a frame
        // local), fails the assertion, and Ironhorse's Script goal passes it.
        // Native Error data preserves exact diagnostics without guest coercion.
        let harness = "function Test262Error(m) { var e = new Error(m); \
            e.name = 'Test262Error'; return e; } ";
        let body = "this['v'] = 'x'; if (v !== 'x') { throw new Test262Error('#2'); } var v;";
        let source = format!("\"use strict\";\n{harness}{body}");
        let run = dual_run(&source).expect("oracle machine");
        assert_eq!(
            run.agreement,
            Agreement::IronhorseOnlyComplete,
            "{:?}",
            run.oracle_error
        );
        assert!(oracle_eval_frames_script_declarations(&run));
        assert_eq!(
            evaluate_positive(&Config::default(), &run, &[], false),
            Verdict::RunSkip("oracle-xs-script-decl-eval-framing".into())
        );
        assert_eq!(
            crate::report::classify(
                crate::report::Verdict::RunSkip,
                "oracle-xs-script-decl-eval-framing"
            ),
            crate::report::Category::Infrastructure
        );

        // The real sta.js-style custom object requires guest toString in XS.
        // A read-only host diagnostic cannot establish identical failure text;
        // this case must remain gating rather than widening the exclusion.
        let custom_harness = "function Test262Error(m) { this.message = m; } \
            Test262Error.prototype.toString = function () { return 'Test262Error: ' + this.message; }; ";
        let custom =
            dual_run(&format!("\"use strict\";\n{custom_harness}{body}")).expect("oracle machine");
        assert_eq!(custom.agreement, Agreement::IronhorseOnlyComplete);
        assert_eq!(custom.oracle_error, "Test262Error: #2");
        // The host diagnostic now carries the MESSAGE, paired with the tag
        // `Object.prototype.toString` reports: it reads `message` as a data
        // property, which is not the same thing as running the prototype
        // `toString` XS runs to get the name. So the texts still differ, by
        // `Object` against `Test262Error`, and the exclusion stays as narrow
        // as it was — the reason this case keeps gating is unchanged.
        assert_eq!(
            crate::ironhorse_eval_goal_error(&custom.source).as_deref(),
            Some("Object: #2")
        );
        assert!(!oracle_eval_frames_script_declarations(&custom));
        assert!(matches!(
            evaluate_positive(&Config::default(), &custom, &[], false),
            Verdict::Fail(_)
        ));

        // The sloppy twin agrees on both engines: nothing to exclude.
        let sloppy = dual_run(&format!("{harness}{body}")).expect("oracle machine");
        assert!(!oracle_eval_frames_script_declarations(&sloppy));
        assert_eq!(
            evaluate_positive(&Config::default(), &sloppy, &[], false),
            Verdict::Covered
        );

        // The same mechanism surfacing as a plain ReferenceError rather than a
        // failed assertion: an **indirect** eval evaluates in the global scope,
        // so it sees a top-level `var` only when that `var` is a global-object
        // property. This is the `language/eval-code/indirect/global-env-rec*`
        // shape, and an exclusion keyed on `Test262Error` would miss it.
        let indirect = dual_run("\"use strict\";\nvar seen = 'global'; (0,eval)('seen')")
            .expect("oracle machine");
        assert_eq!(indirect.agreement, Agreement::IronhorseOnlyComplete);
        assert_eq!(indirect.ironhorse_result, "global");
        assert!(
            indirect.oracle_error.starts_with("ReferenceError:"),
            "expected the eval-framed oracle to lose the binding, got {:?}",
            indirect.oracle_error
        );
        assert!(oracle_eval_frames_script_declarations(&indirect));
        assert_eq!(
            evaluate_positive(&Config::default(), &indirect, &[], false),
            Verdict::RunSkip("oracle-xs-script-decl-eval-framing".into())
        );

        // A strict program with no top-level `var`/function declaration is not
        // this class, whatever the oracle's Test262Error says.
        let mut other = synthetic_ironhorse_only_complete(true, "Test262Error: #1");
        other.source = "\"use strict\";\nlet v = 1; if (v !== 2) { throw new Test262Error('#1'); }"
            .to_string();
        assert!(!oracle_eval_frames_script_declarations(&other));
        assert!(matches!(
            evaluate_positive(&Config::default(), &other, &[], false),
            Verdict::Fail(_)
        ));

        // The load-bearing condition: a source in the deviating class whose
        // failure the oracle's framing does NOT reproduce on ironhorse is a
        // real over-acceptance, not a framing gap. Without this conjunct the
        // exclusion would swallow every strict test262 variant that declares a
        // top-level `var` — a large share of the corpus.
        let mut unreproduced = synthetic_ironhorse_only_complete(true, "Test262Error: #1");
        unreproduced.source = format!("\"use strict\";\n{harness}var v = 1;");
        assert!(ironhorse_compile::script_goal_deviates(
            &unreproduced.source
        ));
        assert_eq!(constructor_name(&unreproduced.oracle_error), "Test262Error");
        assert_eq!(crate::ironhorse_eval_goal_error(&unreproduced.source), None);
        assert!(!oracle_eval_frames_script_declarations(&unreproduced));
        assert!(matches!(
            evaluate_positive(&Config::default(), &unreproduced, &[], false),
            Verdict::Fail(_)
        ));

        // The bare-constructor relaxation, and its limits.
        assert!(!reframed_abort_matches(
            "TypeError: call: not a function",
            "TypeError"
        ));
        assert!(reframed_abort_matches("TypeError: x", "TypeError: x"));
        assert!(!reframed_abort_matches(
            "TypeError: call: not a function",
            "RangeError"
        ));
        assert!(!reframed_abort_matches("TypeError: a", "TypeError: b"));
        assert!(!reframed_abort_matches("TypeError", "Test262Error"));

        // And a source in the class that reproduces a *different* thrown value
        // under the oracle's framing also stays gating.
        let mut mismatched = synthetic_ironhorse_only_complete(true, "Test262Error: expected-#9");
        mismatched.source =
            format!("\"use strict\";\n{harness}var v = 1; throw new Test262Error('#2');");
        assert_eq!(
            crate::ironhorse_eval_goal_error(&mismatched.source).as_deref(),
            Some("Test262Error: #2")
        );
        assert!(!oracle_eval_frames_script_declarations(&mismatched));
        assert!(matches!(
            evaluate_positive(&Config::default(), &mismatched, &[], false),
            Verdict::Fail(_)
        ));
        // And a non-assertion oracle error on the deviating class stays gating.
        let mut wrong = synthetic_ironhorse_only_complete(true, "TypeError: boom");
        wrong.source = "\"use strict\";\nvar v = 1;".to_string();
        assert!(!oracle_eval_frames_script_declarations(&wrong));
        assert!(matches!(
            evaluate_positive(&Config::default(), &wrong, &[], false),
            Verdict::Fail(_)
        ));
    }

    #[test]
    fn source_fragments_cannot_attribute_oracle_failures() {
        let cfg = Config::default();
        for (fragment, error) in [
            ("with (scope) { delete scope.x; }", "ReferenceError: set x: undefined property"),
            ("super(evaluatedArg = true); Object.setPrototypeOf(C, parseInt)", "Test262Error: performs ArgumentsListEvaluation"),
            ("$DETACHBUFFER(sample.buffer); Should not get other values; sample.set(obj)", "Test262Error: Expected a TypeError but got a Test262Error (Testing with Float64Array.)"),
            ("$DETACHBUFFER(sample.buffer); sample.sort(comparefn); assert.throws(TypeError", "Test262Error: Expected a TypeError but got a Test262Error (Testing with BigInt64Array.)"),
            ("$DETACHBUFFER(ab); [Symbol.toPrimitive]() { called = true; }; ta.sort(function(a, b); assert.throws(TypeError; assert.sameValue(true, called)", "Test262Error: Expected a TypeError to be thrown but no exception was thrown at all (Testing with Float64Array.)"),
        ] {
            for source in [format!("/* {fragment} */ unrelated()"), "unrelated()".into()] {
                for oracle_error in [error, "Test262Error: another assertion failed"] {
                    let mut run = synthetic_ironhorse_only_complete(true, oracle_error);
                    run.source = source.clone();
                    match evaluate_positive(&cfg, &run, &[], false) {
                        Verdict::Fail(reason) => assert!(reason.contains(oracle_error), "{reason}"),
                        other => panic!("source fragments cannot waive oracle failure: {source}: {other:?}"),
                    }
                }
            }
        }
    }

    #[test]
    fn assembled_stale_typed_array_sort_detach_cases_are_shared_failures() {
        let Some((test_root, harness)) = crate::test262::locate_test262() else {
            eprintln!("test262 subset absent; skipping assembled oracle-exclusion regression");
            return;
        };
        // The vendored subset's copies of these cases predate ES2023, which
        // stopped `%TypedArray%.prototype.sort` throwing when the comparator
        // detaches the buffer; they still expect a TypeError. Ironhorse now
        // follows the current spec with XS (upstream test262 rewrote
        // `sort-tonumber.js` to expect no throw, and both pass it), so these
        // stale copies are failures both engines share, not oracle-only
        // failures. The vendored `set/array-arg-targetbuffer-detached-on-get-
        // src-value-throws.js` went the same way with ES2022's
        // `TypedArraySetElement`.
        for relative in [
            "built-ins/TypedArray/prototype/sort/detached-buffer-comparefn.js",
            "built-ins/TypedArray/prototype/sort/BigInt/detached-buffer-comparefn.js",
            "built-ins/TypedArray/prototype/sort/sort-tonumber.js",
        ] {
            let source = std::fs::read_to_string(test_root.join(relative))
                .unwrap_or_else(|error| panic!("read {relative}: {error}"));
            let result = run_case(&Config::default(), &harness, &source);
            assert!(
                matches!(result.verdict, Verdict::RunSkip(ref reason) if reason == "shared-test262-failure"),
                "assembled official case {relative}: {:?}",
                result.verdict
            );
        }
    }

    #[test]
    fn missing_host_globals_are_precise_direction_scoped_exclusions() {
        let cfg = Config::default();
        for (name, helper, reason) in [
            (
                "Temporal",
                oracle_missing_temporal as fn(&DualRun) -> bool,
                "oracle-host-missing-temporal",
            ),
            (
                "Intl",
                oracle_missing_intl as fn(&DualRun) -> bool,
                "oracle-host-missing-intl",
            ),
        ] {
            let missing = format!("ReferenceError: get {name}: undefined variable");
            for source in [
                format!("{name}.method()"),
                format!("/* {name} */ unrelated()"),
                "unrelated()".into(),
            ] {
                for agreement in [
                    Agreement::BothComplete,
                    Agreement::BothAbort,
                    Agreement::OracleOnlyComplete,
                    Agreement::IronhorseOnlyComplete,
                ] {
                    for parsed in [false, true] {
                        for error in [
                            missing.as_str(),
                            "ReferenceError: get unrelated: undefined variable",
                            "Test262Error: Expected a RangeError but got a ReferenceError",
                            "TypeError: unrelated",
                            "",
                        ] {
                            let mut run = synthetic_ironhorse_only_complete(parsed, error);
                            run.source = source.clone();
                            run.agreement = agreement;
                            run.result_agrees = false;
                            let excluded = parsed
                                && agreement == Agreement::IronhorseOnlyComplete
                                && error == missing;
                            assert_eq!(
                                helper(&run),
                                excluded,
                                "{source} {agreement:?} {parsed} {error}"
                            );
                            assert_eq!(
                                evaluate_positive(&cfg, &run, &[], false)
                                    == Verdict::RunSkip(reason.into()),
                                excluded,
                                "{source} {agreement:?} {parsed} {error}"
                            );
                            if agreement == Agreement::IronhorseOnlyComplete
                                && error.ends_with("but got a ReferenceError")
                            {
                                assert!(
                                    matches!(
                                        evaluate_positive(&cfg, &run, &[], false),
                                        Verdict::Fail(_)
                                    ),
                                    "an assertion wrapper must not excuse a divergence: {source}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn genuine_over_acceptance_still_fails() {
        // The host-abort refinement must NOT mask a real over-acceptance. Two
        // distinct non-host shapes stay `Fail`:
        //  * the oracle REJECTED at parse — emitted no bytecode (a real early
        //    error ironhorse wrongly ran to completion);
        let parse_reject = synthetic_ironhorse_only_complete(false, "");
        assert!(!oracle_host_aborted(&parse_reject));
        //  * the oracle threw a real runtime value — a non-empty thrown string
        //    (ironhorse missed a runtime throw the oracle raised).
        let runtime_throw = synthetic_ironhorse_only_complete(true, "TypeError: nope");
        assert!(!oracle_host_aborted(&runtime_throw));
        let cfg = Config::default();
        for run in [parse_reject, runtime_throw] {
            match evaluate_positive(&cfg, &run, &[], false) {
                Verdict::Fail(m) => assert!(m.contains("over-acceptance"), "got {m}"),
                other => panic!("expected Fail, got {other:?}"),
            }
        }
    }

    #[test]
    fn oracle_nontermination_maps_to_infrastructure() {
        // A hang attributed to the ORACLE (ironhorse terminates alone) is a host
        // non-result, never the bar-forbidden `ironhorse-hang` failure.
        assert_eq!(
            crate::report::classify(
                crate::report::Verdict::RunSkip,
                "oracle-nontermination: oracle failed to terminate within 10s (ironhorse terminates alone)"
            ),
            crate::report::Category::Infrastructure
        );
    }

    #[test]
    fn early_error_oracle_also_parsed_is_not_a_failure() {
        // ironhorse-compile accepted AND the oracle also parsed the source
        // (`oracle_parsed = true`): both front ends accepted a source test262
        // marks as a parse negative, so there is no parse-phase differential
        // authority to fail on — a skip, never a Fail and never covered. (Under
        // the old `!oracle_completed` signal this synthetic `BothAbort` shape —
        // both aborting on the `$DONOTEVALUATE()` throw — was miscounted as an
        // oracle rejection and Failed.)
        let run = synthetic_early(Agreement::BothAbort, true, IronhorseCompile::Accepted);
        let cfg = Config::default();
        assert_eq!(
            evaluate_negative_early(&cfg, &run, &early_negative("parse")),
            Verdict::RunSkip("negative-oracle-unexpected".into())
        );
    }

    #[test]
    fn early_error_unsupported_construct_is_a_named_compiler_gap_not_covered() {
        // ironhorse-compile returned an `Unsupported`-kind error: it declined to
        // parse a construct that is valid JS but not yet ported. That is a
        // compiler coverage gap, NOT a covered early error — a refusal to parse
        // an unported construct must never be counted as a correct rejection of
        // a forbidden one, even when the oracle also rejects.
        let run = synthetic_early(
            Agreement::BothAbort,
            false,
            IronhorseCompile::Unsupported("line 1: unsupported: arrow function".into()),
        );
        let cfg = Config::default();
        let v = evaluate_negative_early(&cfg, &run, &early_negative("parse"));
        assert_eq!(v, Verdict::RunSkip("compiler-unimplemented:parse".into()));
        assert_eq!(
            crate::report::classify(
                crate::report::Verdict::RunSkip,
                "compiler-unimplemented:parse"
            ),
            crate::report::Category::Unsupported
        );
    }

    #[test]
    fn early_error_oracle_surprise_is_not_covered() {
        // ironhorse rejected but the oracle ACCEPTED (parsed) the source
        // (`oracle_parsed = true`, and it completed): the differential authority
        // disagrees it is an early error, so we do not claim coverage.
        let run = synthetic_early(
            Agreement::OracleOnlyComplete,
            true,
            IronhorseCompile::Rejected("line 1: unexpected token".into()),
        );
        let cfg = Config::default();
        assert_eq!(
            evaluate_negative_early(&cfg, &run, &early_negative("parse")),
            Verdict::RunSkip("negative-oracle-unexpected".into())
        );
    }

    #[test]
    fn early_error_compile_panic_is_a_named_compiler_fault() {
        // A panic caught by the compile seam is the compiler violating its own
        // invariant: a FAILURE under its own label, never a covered early
        // error, never a coverage gap, and never an excused skip.
        let run = synthetic_early(
            Agreement::BothAbort,
            false,
            IronhorseCompile::Panicked("some coder invariant".into()),
        );
        let cfg = Config::default();
        let v = evaluate_negative_early(&cfg, &run, &early_negative("parse"));
        assert_eq!(v, Verdict::Fail("compiler-panicked:parse".into()));
        assert_eq!(
            crate::report::classify(crate::report::Verdict::Fail, "compiler-panicked:parse"),
            crate::report::Category::IronhorseFailure
        );
        // And it is NOT the coverage gap it used to share a label with. An
        // unclassified RunSkip label falls through to `Infrastructure`
        // ("not Ironhorse gaps"), which is where filing this as a skip put it.
        assert_eq!(
            crate::report::classify(
                crate::report::Verdict::RunSkip,
                "compiler-unimplemented:parse"
            ),
            crate::report::Category::Unsupported
        );
    }

    #[test]
    fn early_error_no_oracle_trusts_ironhorse_rejection() {
        // With the oracle gate off, ironhorse's own rejection stands as covered
        // even though the oracle is not consulted as authority (the oracle-parse
        // signal is irrelevant here).
        let run = synthetic_early(
            Agreement::OracleOnlyComplete,
            true,
            IronhorseCompile::Rejected("line 1: unexpected token".into()),
        );
        let cfg = Config {
            oracle: false,
            ..Config::default()
        };
        assert_eq!(
            evaluate_negative_early(&cfg, &run, &early_negative("parse")),
            Verdict::Covered
        );
    }

    #[test]
    fn the_case_bound_applies_to_each_mode() {
        // A runner that takes 1.5 bounds: a two-mode case has two bounds and
        // completes; a single-mode case has one and times out.
        let slow = |_: &Config, _: &Path, _: &str| {
            std::thread::sleep(std::time::Duration::from_millis(1500));
            CaseResult {
                verdict: Verdict::Covered,
                strict_skipped: false,
                computron_gap: false,
                mode_outcomes: Vec::new(),
                spec_pass_modes: Vec::new(),
            }
        };
        let bound = std::time::Duration::from_secs(1);
        let cfg = Config::default();
        let both = run_case_bounded_with(&cfg, Path::new("."), "1;", bound, slow);
        assert_eq!(both.verdict, Verdict::Covered);
        for flag in ["onlyStrict", "noStrict", "raw"] {
            let source = format!("/*---\nflags: [{flag}]\n---*/\n1;");
            assert_eq!(bounded_mode_count(&source), 1, "{flag}");
            let one = run_case_bounded_with(&cfg, Path::new("."), &source, bound, slow);
            assert_eq!(
                one.verdict,
                Verdict::RunSkip(
                    "oracle-nontermination: oracle failed to terminate within 1s (ironhorse terminates alone)"
                        .into()
                ),
                "{flag}"
            );
        }
        assert_eq!(bounded_mode_count("1;"), 2);
        assert_eq!(bounded_mode_count("/*---\nflags: [module]\n---*/\n1;"), 1);
    }

    #[test]
    fn a_timed_out_case_ironhorse_ends_at_a_limit_records_the_limit() {
        // XS took about as long as the bound on test262's
        // `staging/sm/generators/iterator-next-non-object.js` (about 58 s a
        // mode against 60 s), where Ironhorse alone stops at its heap ceiling.
        // The verdict must not turn on which engine finished first: a
        // completed run records `ironhorse-aborted-limit` whatever XS does,
        // so a timed-out one records it too. The sleeping runner stands in
        // for the slow oracle.
        let Some((_root, harness)) = crate::test262::locate_test262() else {
            return;
        };
        let slow = |_: &Config, _: &Path, _: &str| {
            std::thread::sleep(std::time::Duration::from_millis(1500));
            CaseResult {
                verdict: Verdict::Covered,
                strict_skipped: false,
                computron_gap: false,
                mode_outcomes: Vec::new(),
                spec_pass_modes: Vec::new(),
            }
        };
        let bound = std::time::Duration::from_millis(500);
        let cfg = Config::default();
        let overflow = "function f() { f(); }\nf();\n";
        let limit = || Outcome::Skip("ironhorse-aborted-limit".into());
        let timed_out = run_case_bounded_with(&cfg, &harness, overflow, bound, slow);
        assert_eq!(
            timed_out.verdict,
            Verdict::RunSkip("ironhorse-aborted-limit".into())
        );
        assert_eq!(
            timed_out.mode_outcomes,
            vec![(Mode::Sloppy, limit()), (Mode::Strict, limit())]
        );
        let completed = run_case(&cfg, &harness, overflow);
        assert_eq!(completed.verdict, timed_out.verdict);
        assert_eq!(completed.mode_outcomes, timed_out.mode_outcomes);
        assert_eq!(completed.spec_pass_modes, timed_out.spec_pass_modes);
        assert_eq!(completed.strict_skipped, timed_out.strict_skipped);

        // Where the oracle's run could still move the verdict, the timeout
        // stays an oracle non-result: a negative case (XS's error is the
        // other half of its verdict), a repeated run (its determinism check
        // reruns the oracle), and a case Ironhorse completes.
        let nontermination = Verdict::RunSkip(
            "oracle-nontermination: oracle failed to terminate within 0s (ironhorse terminates alone)"
                .into(),
        );
        let negative =
            format!("/*---\nnegative:\n  phase: runtime\n  type: RangeError\n---*/\n{overflow}");
        let repeated = Config {
            repeat: 2,
            ..Config::default()
        };
        for (cfg, source) in [
            (&cfg, negative.as_str()),
            (&repeated, overflow),
            (&cfg, "1;"),
        ] {
            let result = run_case_bounded_with(cfg, &harness, source, bound, slow);
            assert_eq!(result.verdict, nontermination, "{source}");
            assert!(result.mode_outcomes.is_empty(), "{source}");
        }
    }

    #[test]
    fn a_timed_out_case_stops_its_oracle_run() {
        // The abandoned worker's XS run must stop at the bound, not loop on
        // (and, for test262's `staging/sm/generators/iterator-next-non-object.js`,
        // allocate) for the rest of the batch. The runner reports when its
        // oracle run returns; without the cancel hook it never does.
        let (returned_tx, returned_rx) = std::sync::mpsc::channel();
        let looping = move |_: &Config, _: &Path, _: &str| {
            let outcome = xs_oracle::run("for (;;) {}").expect("oracle starts");
            let _ = returned_tx.send(outcome.exit_status);
            CaseResult {
                verdict: Verdict::Covered,
                strict_skipped: false,
                computron_gap: false,
                mode_outcomes: Vec::new(),
                spec_pass_modes: Vec::new(),
            }
        };
        let source = "/*---\nflags: [noStrict]\n---*/\n1;";
        let result = run_case_bounded_with(
            &Config::default(),
            Path::new("."),
            source,
            std::time::Duration::from_millis(200),
            looping,
        );
        assert!(
            matches!(result.verdict, Verdict::RunSkip(ref reason) if reason.starts_with("oracle-nontermination")),
            "{:?}",
            result.verdict
        );
        let status = returned_rx
            .recv_timeout(std::time::Duration::from_secs(20))
            .expect("the timed-out oracle run is still going 20 s after the bound");
        // XS_TOO_MUCH_COMPUTATION_EXIT (xsCommon.h).
        assert_eq!(status, 7);
    }

    #[test]
    fn per_case_bound_records_a_hang_without_wedging() {
        // Load-bearing: drive a *genuinely* non-terminating source through the
        // bound and assert it returns an `ironhorse-hang` Fail in bounded
        // wall-clock — this actually exercises the `RecvTimeoutError::Timeout`
        // arm, so deleting that arm (or the bound) makes the test hang and fail
        // rather than pass. `while (true) {}` spins the engine forever; a 2s
        // bound is far above the millisecond a real dual-run takes.
        let cfg = Config::default();
        if let Some((_root, harness)) = crate::test262::locate_test262() {
            // A trivial program completes well within the bound.
            let quick =
                run_case_bounded(&cfg, &harness, "1 + 1;", std::time::Duration::from_secs(2));
            assert!(!matches!(&quick.verdict, Verdict::Fail(m) if m.contains("ironhorse-hang")));

            // A non-terminator is recorded as a hang, in bounded time.
            let started = std::time::Instant::now();
            let hung = run_case_bounded(
                &cfg,
                &harness,
                "while (true) {}",
                std::time::Duration::from_secs(2),
            );
            assert!(
                started.elapsed() < std::time::Duration::from_secs(30),
                "the bound must return promptly, not block on the hang"
            );
            match &hung.verdict {
                Verdict::Fail(m) => assert!(
                    m.contains("ironhorse-hang"),
                    "a non-terminating case must be a recorded hang, got: {m}"
                ),
                other => panic!("expected an ironhorse-hang Fail, got {other:?}"),
            }
        }
        // The hang verdict maps to the bar-forbidden ironhorse-failure category.
        assert_eq!(
            crate::report::classify(
                crate::report::Verdict::Fail,
                "ironhorse-hang: no verdict within 2s (non-terminating dispatch)"
            ),
            crate::report::Category::IronhorseFailure
        );
    }

    #[test]
    fn strict_only_hang_attribution_probes_the_strict_variant() {
        // Regression for the sloppy-only attribution bug: an `onlyStrict` case
        // runs *only* the strict variant (`strict_mode_status` → run_sloppy
        // false), so `ironhorse_terminates_alone` must probe the STRICT
        // assembly. Probing the sloppy assembly instead would judge the wrong
        // mode and mislabel a real strict-only ironhorse hang as an
        // `oracle-nontermination` infrastructure skip — the exact category
        // error the attribution exists to prevent.
        let Some((_root, harness)) = crate::test262::locate_test262() else {
            return;
        };

        // `with (…) {}` diverges by mode: a SyntaxError early error under
        // strict (ironhorse terminates at parse), an infinite loop under
        // sloppy. An `onlyStrict` case therefore must report `true` — the
        // buggy sloppy-only probe would run the loop and hang to `false`.
        let strict_diverges = "/*---\nflags: [onlyStrict]\n---*/\nwith ({}) { while (true) {} }\n";
        assert!(
            ironhorse_terminates_alone(
                &harness,
                strict_diverges,
                std::time::Duration::from_secs(10),
                None,
                SesMode::None,
            )
            .is_some(),
            "an onlyStrict case must be probed via its strict assembly (a strict early error terminates), not the sloppy infinite loop"
        );

        // And a genuine strict-only non-terminator is still caught as a hang
        // (ironhorse does not terminate), never laundered onto the oracle.
        let strict_hang = "/*---\nflags: [onlyStrict]\n---*/\nwhile (true) {}\n";
        assert!(
            ironhorse_terminates_alone(
                &harness,
                strict_hang,
                std::time::Duration::from_secs(2),
                None,
                SesMode::None,
            )
            .is_none(),
            "a strict-only infinite loop is an ironhorse hang, not oracle non-termination"
        );
    }

    #[test]
    fn report_yaml_has_the_xst_sections() {
        let mut rep = XstReport::default();
        rep.record(
            "language/a.js",
            CaseResult {
                verdict: Verdict::Covered,
                strict_skipped: true,
                computron_gap: true,
                mode_outcomes: Vec::new(),
                spec_pass_modes: Vec::new(),
            },
        );
        rep.record(
            "language/b.js",
            CaseResult {
                verdict: Verdict::RunSkip("unsupported-opcode:XS_CODE_FOO".into()),
                strict_skipped: true,
                computron_gap: false,
                mode_outcomes: Vec::new(),
                spec_pass_modes: Vec::new(),
            },
        );
        rep.record(
            "language/c.js",
            CaseResult {
                verdict: Verdict::PreSkip("feature:Temporal".into()),
                strict_skipped: false,
                computron_gap: false,
                mode_outcomes: Vec::new(),
                spec_pass_modes: Vec::new(),
            },
        );
        let y = rep.to_yaml();
        assert!(y.contains("runner: endot-ih"));
        assert!(y.contains("mode:"));
        assert!(y.contains("strict-skipped-by-policy: 2"));
        assert!(y.contains("skip:"));
        assert!(y.contains("skip-detail:"));
        assert!(y.contains("advisory:"));
        assert!(y.contains("computron-gap: 1"));
        assert!(rep.met_bar());
    }

    #[test]
    fn covered_grammar_sections_have_zero_failures_through_xst() {
        // The endot-ih analogue of test262.rs's covered-grammar bar: walk a
        // bounded, deterministic slice of the covered-grammar sections
        // through the full mode/verdict/oracle machinery and require ZERO
        // failures — every case ironhorse runs end-to-end either meets the bar
        // (covered) or is honestly named-skipped; nothing diverges. The
        // covered count is reported, not asserted to a target (it grows as
        // stages land the built-ins). The full-tree walk is the `endot-ih`
        // binary; this in-`cargo test` slice stays bounded so the oracle RSS
        // is contained.
        use crate::test262::{collect_js, locate_test262};
        let (root, harness) = match locate_test262() {
            Some(p) => p,
            None => {
                eprintln!("test262 subset absent; skipping the endot-ih covered-grammar bar");
                return;
            }
        };
        let sections = [
            "language/expressions/addition",
            "language/expressions/logical-not",
            "language/statements/throw",
            "language/statements/if",
        ];
        let mut files = Vec::new();
        for s in sections {
            files.extend(collect_js(&root.join(s)));
        }
        assert!(
            !files.is_empty(),
            "covered-grammar sections must have tests"
        );
        let cfg = Config::default();
        let rep = run_files(&cfg, &harness, &root, &files);
        eprintln!(
            "endot-ih covered-grammar slice: total={} covered={} failed={} advisory-computron-gap={}",
            rep.total,
            rep.covered,
            rep.failures.len(),
            rep.computron_advisories,
        );
        for (reason, n) in rep.skip_detail_summary() {
            eprintln!("    {:>5}  {}", n, reason);
        }
        for (path, detail) in &rep.failures {
            eprintln!("  FAIL {}\n    {}", path, detail);
        }
        // The report YAML must be well-formed enough to re-parse its own
        // shape (a smoke check on the emitter).
        let y = rep.to_yaml();
        assert!(y.contains("runner: endot-ih") && y.contains("bar-met: true"));
        assert!(
            rep.met_bar(),
            "zero failures required through the xst runner; got {}",
            rep.failures.len()
        );
    }

    #[test]
    fn repeat_checks_every_observation_and_fails_closed() {
        let run = synthetic_async(Some("done"), false);
        let baseline = Fingerprint::asynchronous(&run);
        let mut calls = 0;
        assert!(!determinism_violation(3, &baseline, || {
            calls += 1;
            Some(Fingerprint::asynchronous(&run))
        }));
        assert_eq!(calls, 2, "baseline counts as run one");
        assert!(!determinism_violation(1, &baseline, || panic!("extra run")));
        assert!(determinism_violation(2, &baseline, || None));
        macro_rules! changed {
            ($field:ident, $value:expr) => {{
                let mut changed = baseline.clone();
                changed.$field = $value;
                assert!(
                    determinism_violation(3, &baseline, || Some(changed.clone())),
                    stringify!($field)
                );
            }};
        }
        changed!(result, "different".into());
        changed!(error, "different".into());
        changed!(halt, format!("{:?}", Halt::MeterAbort));
        changed!(compile, IronhorseCompile::Rejected("syntax".into()));
        changed!(raw, 1); // fractional drift with unchanged whole computrons
        changed!(computrons, 1);
        changed!(dispatched, 1);
        changed!(bytecode, vec![1]);
        changed!(symbols, vec![1]);
        changed!(async_state, Some((None, false)));
        changed!(async_state, Some((Some("done".into()), true)));
        let mut calls = 0;
        assert!(determinism_violation(3, &baseline, || {
            calls += 1;
            (calls == 1).then(|| baseline.clone())
        }));
        assert_eq!(calls, 2, "missing final run must fail");
    }

    #[test]
    fn release_meter_pins_preserve_semantics_and_fail_closed() {
        let cfg = Config::default();
        let mut run = synthetic_abort(Halt::Return, "");
        run.agreement = Agreement::BothComplete;
        run.result_agrees = true;
        run.ironhorse_meter_raw = 42;
        let active = ironhorse_vm::meter::COST_TABLE_VERSION;
        let pin = |raw: &str| format!("{active}-raw-{raw}");
        let mut fm = Frontmatter {
            features: vec![pin("42")],
            ..Frontmatter::default()
        };
        assert_eq!(verdict_for(&cfg, &run, &fm, true), Verdict::Covered);
        if active == "ironhorse-meter-U1" {
            fm.features = vec!["ironhorse-meter-10-raw-99".into()];
            assert_eq!(verdict_for(&cfg, &run, &fm, false), Verdict::Covered);
            assert_eq!(
                verdict_for(&cfg, &run, &fm, true),
                Verdict::Fail("missing raw meter pin for ironhorse-meter-U1".into())
            );
            fm.features.push(pin("42"));
            assert_eq!(verdict_for(&cfg, &run, &fm, true), Verdict::Covered);
        }
        run.result_agrees = false;
        assert!(matches!(
            verdict_for(&cfg, &run, &fm, true),
            Verdict::Fail(_)
        ));
        run.result_agrees = true;
        for tags in [
            vec![pin("0")],
            vec![pin("nope")],
            vec![pin("18446744073709551616")],
            vec!["ironhorse-meter-3-raw-42".into(), pin("42")],
            vec![pin("42"), pin("42")],
            vec!["ironhorse-meter-exact".into(), pin("42")],
        ] {
            fm.features = tags;
            assert!(
                matches!(verdict_for(&cfg, &run, &fm, true), Verdict::Fail(_)),
                "{:?}",
                fm.features
            );
        }
        fm.features = vec![pin("0")];
        run.ironhorse_meter_raw = 0;
        assert_eq!(verdict_for(&cfg, &run, &fm, true), Verdict::Covered);
        run.agreement = Agreement::OracleOnlyComplete;
        run.ironhorse_halt = Halt::HeapExhausted;
        assert_ne!(verdict_for(&cfg, &run, &fm, true), Verdict::Covered);
    }

    /// A `DualRun` in a shared-abort shape for exercising the negative
    /// verdict helpers without an oracle machine.
    fn synthetic_abort(ironhorse_halt: Halt, ironhorse_error: &str) -> DualRun {
        DualRun {
            source: String::new(),
            setup: Vec::new(),
            agreement: Agreement::BothAbort,
            result_agrees: false,
            oracle_result: String::new(),
            ironhorse_result: String::new(),
            computrons_agree: false,
            oracle_computrons: 0,
            ironhorse_computrons: 0,
            error_agrees: false,
            oracle_error: String::new(),
            ironhorse_error: ironhorse_error.to_string(),
            oracle_meter_raw: 0,
            ironhorse_meter_raw: 0,
            ironhorse_dispatched: 0,
            ironhorse_halt,
            ironhorse_compile: IronhorseCompile::NotAttempted,
            bytecode: Vec::new(),
            symbols: Vec::new(),
            oracle_parsed: false,
            oracle_exit_status: 0,
        }
    }

    /// A `DualRun` shaped for the early-error (parse/resolution) negative
    /// verdict: the caller supplies the four-valued `agreement` (whether each
    /// engine completed), whether the XS **oracle** parsed the source
    /// (`oracle_parsed`, its own parse signal), and ironhorse's own front-end
    /// reaction (`ironhorse_compile`) — the axes `evaluate_negative`'s
    /// early-error arm reads.
    fn synthetic_early(
        agreement: Agreement,
        oracle_parsed: bool,
        compile: IronhorseCompile,
    ) -> DualRun {
        let mut run = synthetic_abort(
            Halt::Decode(ironhorse_vm::DecodeError::ProgramCounterOutOfBounds { pc: 0, len: 0 }),
            "",
        );
        run.agreement = agreement;
        run.oracle_parsed = oracle_parsed;
        run.ironhorse_compile = compile;
        run
    }

    #[test]
    fn positive_shared_test262_error_is_not_covered() {
        let mut run = synthetic_abort(
            Halt::synthetic_throw("Test262Error: assertion failed"),
            "Test262Error: assertion failed",
        );
        run.oracle_error = "Test262Error: assertion failed".into();
        run.error_agrees = true;
        assert_eq!(
            evaluate_positive(&Config::default(), &run, &[], false),
            Verdict::RunSkip("shared-test262-failure".into())
        );
    }

    #[test]
    fn positive_shared_uncaught_throw_is_not_covered() {
        for thrown in [
            "TypeError: cannot coerce undefined to object",
            "7",
            "undefined",
        ] {
            let mut run = synthetic_abort(Halt::synthetic_throw(thrown), thrown);
            run.oracle_error = thrown.into();
            run.error_agrees = true;
            assert_eq!(
                evaluate_positive(&Config::default(), &run, &[], false),
                Verdict::RunSkip("shared-positive-test-failure".into())
            );
            run.ironhorse_computrons = 1;
            assert!(matches!(
                evaluate_positive(&Config::default(), &run, &[], true),
                Verdict::RunSkip(reason) if reason == "shared-positive-test-failure"
            ));
        }
        assert_eq!(
            crate::report::classify(
                crate::report::Verdict::RunSkip,
                "shared-positive-test-failure"
            ),
            crate::report::Category::Unsupported
        );
    }

    #[test]
    fn raw_positive_requires_completion_but_runtime_negative_accepts_throw() {
        let cfg = Config::default();
        let harness = Path::new("/nonexistent");
        // Merely mentioning Temporal must not hide an unrelated prelude error,
        // nor may equal errors count as executing the test body successfully.
        let source = "/*---\nflags: [raw]\n---*/\n// Temporal\nthrow new TypeError(\"prelude failed\"); throw 7;";
        assert_eq!(
            run_case(&cfg, harness, source).verdict,
            Verdict::RunSkip("shared-positive-test-failure".into())
        );
        assert_eq!(
            run_case(&cfg, harness, "/*---\nflags: [raw]\n---*/\nthrow 7;").verdict,
            Verdict::RunSkip("shared-positive-test-failure".into())
        );
        let negative = "/*---\nflags: [raw]\nnegative:\n  phase: runtime\n  type: TypeError\n---*/\nObject.keys(undefined);";
        assert_eq!(run_case(&cfg, harness, negative).verdict, Verdict::Covered);
        assert_eq!(
            run_case(&cfg, harness, "/*---\nflags: [raw]\n---*/\n1 + 1;").verdict,
            Verdict::Covered
        );
    }

    #[test]
    fn oracle_test262_error_with_divergent_ironhorse_throw_is_not_shared() {
        // Oracle throws the harness assertion error; ironhorse throws a
        // different value (a real divergence). Nothing is shared, so this must
        // fail as `abort-value-differs`, never be
        // laundered into `shared-test262-failure`.
        let mut run = synthetic_abort(
            Halt::synthetic_throw("TypeError: not a function"),
            "TypeError: not a function",
        );
        run.oracle_error = "Test262Error: assertion failed".into();
        run.error_agrees = false;
        assert_eq!(
            evaluate_positive(&Config::default(), &run, &[], false),
            Verdict::Fail(format!(
                "abort-value-differs: oracle={:?} ironhorse={:?}",
                run.oracle_error,
                match &run.ironhorse_halt {
                    Halt::Throw { rendered, .. } => rendered,
                    _ => unreachable!(),
                }
            ))
        );
    }

    #[test]
    fn abort_type_divergence_from_a_native_oracle_error_is_a_failure() {
        // The oracle threw a native error constructor the port implements;
        // ironhorse threw a different constructor. That is the error model
        // diverging — a wrong answer — not a built-in gap to skip.
        let mut run = synthetic_abort(Halt::synthetic_throw("RangeError"), "RangeError");
        run.oracle_error = "TypeError: not a function".into();
        assert!(matches!(
            evaluate_positive(&Config::default(), &run, &[], false),
            Verdict::Fail(detail) if detail.starts_with("abort-type divergence")
        ));
        // The harness's own assertion error counts as a different constructor
        // too: ironhorse failed an assertion on a path where XS threw the
        // real error.
        let mut run = synthetic_abort(
            Halt::synthetic_throw("Test262Error: Expected a TypeError"),
            "Test262Error: Expected a TypeError",
        );
        run.oracle_error = "TypeError: not a function".into();
        assert!(matches!(
            evaluate_positive(&Config::default(), &run, &[], false),
            Verdict::Fail(_)
        ));
    }

    #[test]
    fn differing_thrown_values_fail_with_distinct_native_message_diagnostics() {
        for (oracle, ironhorse, constructor) in [
            ("TypeError: not a function", "TypeError", "TypeError"),
            (
                "RangeError: invalid array length",
                "RangeError: out of range",
                "RangeError",
            ),
            (
                "SyntaxError: invalid escape",
                "SyntaxError: bad escape",
                "SyntaxError",
            ),
        ] {
            let mut run = synthetic_abort(Halt::synthetic_throw(ironhorse), ironhorse);
            run.oracle_error = oracle.into();
            assert_eq!(
                evaluate_positive(&Config::default(), &run, &[], false),
                Verdict::Fail(format!("error-message-differs:{constructor}: oracle={oracle:?} ironhorse={ironhorse:?}"))
            );
        }
        for (oracle, ironhorse) in [
            ("Test262Error: expected 1", "Test262Error: expected 2"),
            ("first primitive", "second primitive"),
            ("CustomError: first", "CustomError: second"),
        ] {
            let mut run = synthetic_abort(Halt::synthetic_throw(ironhorse), ironhorse);
            run.oracle_error = oracle.into();
            assert_eq!(
                evaluate_positive(&Config::default(), &run, &[], false),
                Verdict::Fail(format!(
                    "abort-value-differs: oracle={:?} ironhorse={:?}",
                    run.oracle_error,
                    match &run.ironhorse_halt {
                        Halt::Throw { rendered, .. } => rendered,
                        _ => unreachable!(),
                    }
                ))
            );
        }
    }

    #[test]
    fn engine_faults_fail_before_all_agreements_and_host_exemptions() {
        for agreement in [
            Agreement::BothComplete,
            Agreement::BothAbort,
            Agreement::OracleOnlyComplete,
            Agreement::IronhorseOnlyComplete,
        ] {
            for oracle in [true, false] {
                let halt = Halt::Panic(ironhorse_vm::PanicKind::EngineFault {
                    message: "synthetic defect".into(),
                    location: Some("interp.rs:1".into()),
                });
                let mut run = synthetic_abort(halt, "");
                run.agreement = agreement;
                run.oracle_error = "ReferenceError: get Temporal: undefined variable".into();
                let cfg = Config {
                    oracle,
                    ..Config::default()
                };
                let expected = Verdict::Fail("engine-fault:synthetic defect".into());
                assert_eq!(evaluate_positive(&cfg, &run, &[], false), expected);
                for phase in ["runtime", "parse", "resolution"] {
                    let negative = Negative {
                        phase: phase.into(),
                        ty: "TypeError".into(),
                    };
                    assert_eq!(evaluate_negative(&cfg, &run, &negative), expected);
                }
                let invariant = synthetic_abort(Halt::EngineInvariant("end:frame-underflow"), "");
                for phase in ["parse", "resolution"] {
                    let negative = Negative {
                        phase: phase.into(),
                        ty: "TypeError".into(),
                    };
                    assert!(matches!(
                        evaluate_negative(&cfg, &invariant, &negative),
                        Verdict::Fail(_)
                    ));
                }
                assert!(matches!(
                    crate::test262::classify_run(run),
                    crate::test262::Class::Divergent(_)
                ));
            }
        }
    }

    #[test]
    fn swapped_or_unregistered_halt_categories_fail_before_disposition() {
        for halt in [
            Halt::NotImplemented("property-key:id-space-exhausted"),
            Halt::Refused("eval:no-compiler"),
            Halt::Refused("sneak:new-exemption"),
        ] {
            let run = synthetic_abort(halt, "");
            assert!(matches!(
                evaluate_positive(&Config::default(), &run, &[], false),
                Verdict::Fail(_)
            ));
            for phase in ["runtime", "parse", "resolution"] {
                let negative = Negative {
                    phase: phase.into(),
                    ty: "TypeError".into(),
                };
                assert!(matches!(
                    evaluate_negative(&Config::default(), &run, &negative),
                    Verdict::Fail(_)
                ));
            }
        }
    }

    /// A `DualRun` where the oracle completed and ironhorse did not.
    fn synthetic_oracle_only(ironhorse_halt: Halt) -> DualRun {
        let mut run = synthetic_abort(ironhorse_halt, "");
        run.agreement = Agreement::OracleOnlyComplete;
        run.oracle_result = "undefined".into();
        run.oracle_parsed = true;
        run
    }

    #[test]
    fn a_harness_assertion_ironhorse_fails_where_the_oracle_completes_is_a_failure() {
        // test262 positive cases signal failure by throwing `Test262Error`;
        // the oracle passed the case, so this is ironhorse computing a value
        // the assertion rejected — the dominant wrong-answer shape, which the
        // unconditional `ironhorse-aborted` skip used to absorb.
        let run = synthetic_oracle_only(Halt::synthetic_throw(
            "Test262Error: Expected SameValue(«1», «2») to be true",
        ));
        assert!(matches!(
            evaluate_positive(&Config::default(), &run, &[], false),
            Verdict::Fail(detail) if detail.starts_with("ironhorse failed a harness assertion")
        ));
    }

    #[test]
    fn an_uncaught_engine_error_where_the_oracle_completes_is_a_failure() {
        let run = synthetic_oracle_only(Halt::synthetic_throw("TypeError"));
        assert!(matches!(
            evaluate_positive(&Config::default(), &run, &[], false),
            Verdict::Fail(detail) if detail.starts_with("ironhorse threw where the oracle completed")
        ));
    }

    #[test]
    fn an_unresolved_program_binding_is_a_spurious_reference_error() {
        // The program bound `x` itself (by whatever declaration form —
        // `var`, a parameter, a `catch` name, a destructuring target, a
        // `with` object, `globalThis.x = …`); ironhorse failed to resolve it
        // where the oracle completed. The oracle binds no `x` in an empty
        // program, so this is the engine's scope resolution lying, never the
        // named global skip.
        assert_eq!(
            probe_global("x"),
            Ok(GlobalBinding {
                oracle: false,
                ironhorse: false
            })
        );
        let mut run = synthetic_oracle_only(Halt::synthetic_throw(
            "ReferenceError: get x: undefined variable",
        ));
        run.source = "function f(x) { return x; } f(1);".into();
        assert!(matches!(
            evaluate_positive(&Config::default(), &run, &[], false),
            Verdict::Fail(detail) if detail.starts_with("spurious ReferenceError")
        ));
    }

    #[test]
    fn a_scope_resolution_miss_on_an_intrinsic_both_engines_bind_is_a_failure() {
        // Both engines bind `Array`; ironhorse still raised its unresolved-
        // variable ReferenceError for it (the `with`/object-environment
        // paths emit the same text when they fail to fall through to the
        // global object). The oracle half alone would call this a missing
        // intrinsic; the ironhorse half says the binding was there.
        assert_eq!(
            probe_global("Array"),
            Ok(GlobalBinding {
                oracle: true,
                ironhorse: true
            })
        );
        let run = synthetic_oracle_only(Halt::synthetic_throw(
            "ReferenceError: get Array: undefined variable",
        ));
        assert!(matches!(
            evaluate_positive(&Config::default(), &run, &[], false),
            Verdict::Fail(detail) if detail.starts_with("spurious ReferenceError")
        ));
    }

    #[test]
    fn oracle_disagreements_are_demoted_without_the_oracle_gate() {
        // Under `--no-oracle` an oracle disagreement cannot fail the build;
        // every new failure shape that depends on the oracle's authority is
        // demoted to the named `oracle-gate-off:` skip, as the existing
        // over-acceptance arm already is. Engine-invariant halts and
        // unregistered labels are not oracle disagreements and still fail.
        let mut cfg = Config::default();
        cfg.oracle = false;
        // A harness assertion ironhorse failed is the case's own contract,
        // not an oracle disagreement: it gates either way.
        let assertion = synthetic_oracle_only(Halt::synthetic_throw("Test262Error: nope"));
        assert!(matches!(
            evaluate_positive(&cfg, &assertion, &[], false),
            Verdict::Fail(detail) if detail.starts_with("ironhorse failed a harness assertion")
        ));
        let spurious = synthetic_oracle_only(Halt::synthetic_throw("TypeError: nope"));
        assert_eq!(
            evaluate_positive(&cfg, &spurious, &[], false),
            Verdict::RunSkip("oracle-gate-off:oracle-only-complete".into())
        );
        let mut mismatch = synthetic_abort(Halt::synthetic_throw("RangeError"), "RangeError");
        mismatch.oracle_error = "TypeError: not a function".into();
        assert_eq!(
            evaluate_positive(&cfg, &mismatch, &[], false),
            Verdict::RunSkip("oracle-gate-off:abort-type-differs".into())
        );
        assert_eq!(
            crate::report::classify(
                crate::report::Verdict::RunSkip,
                "oracle-gate-off:abort-type-differs"
            ),
            crate::report::Category::Infrastructure
        );
        let invariant = synthetic_oracle_only(Halt::EngineInvariant("end:frame-underflow"));
        assert_eq!(
            evaluate_positive(&cfg, &invariant, &[], false),
            Verdict::Fail("engine-invariant:end:frame-underflow".into())
        );
        let unregistered = synthetic_oracle_only(Halt::NotImplemented("sneak:new-exemption"));
        assert_eq!(
            evaluate_positive(&cfg, &unregistered, &[], false),
            Verdict::Fail("unregistered-halt-label:sneak:new-exemption".into())
        );
    }

    #[test]
    fn an_unlanded_intrinsic_is_a_named_missing_global_skip() {
        // The pinned oracle binds `mutabilities` in an empty program; the
        // port does not. That is a host intrinsic the port lacks: an honest
        // coverage gap that names the intrinsic to land.
        //
        // This used to probe `Compartment`, which ironhorse now binds
        // (`designs/ironhorse-guest-compartment.md`). `mutabilities` is the
        // remaining member of the Hardened-JavaScript global set that XS's
        // shim installs and ironhorse does not -- `create_hardened_globals`
        // records the decision to leave it as an ordinary `ReferenceError`
        // rather than a refusing stub.
        assert_eq!(
            probe_global("mutabilities"),
            Ok(GlobalBinding {
                oracle: true,
                ironhorse: false
            })
        );
        let run = synthetic_oracle_only(Halt::synthetic_throw(
            "ReferenceError: get mutabilities: undefined variable",
        ));
        assert_eq!(
            evaluate_positive(&Config::default(), &run, &[], false),
            Verdict::RunSkip("ironhorse-missing-global:mutabilities".into())
        );
        assert_eq!(
            crate::report::classify(
                crate::report::Verdict::RunSkip,
                "ironhorse-missing-global:mutabilities"
            ),
            crate::report::Category::Unsupported
        );
    }

    #[test]
    fn a_program_declared_name_the_oracle_also_binds_is_still_a_failure() {
        // The probe alone would call this a missing intrinsic (the oracle
        // binds `mutabilities`, ironhorse does not), but the program declared
        // its own `mutabilities`, so ironhorse failing to resolve it is a
        // scope-resolution lie about the program's binding.
        let mut run = synthetic_oracle_only(Halt::synthetic_throw(
            "ReferenceError: get mutabilities: undefined variable",
        ));
        run.source = "var mutabilities = {}; mutabilities.x = 1;".into();
        assert!(matches!(
            evaluate_positive(&Config::default(), &run, &[], false),
            Verdict::Fail(detail) if detail.starts_with("spurious ReferenceError")
        ));
    }

    #[test]
    fn an_oracle_miss_on_a_feature_global_neither_engine_has_is_judged() {
        // XS reached an unimplemented feature global after a prefix on which
        // ironhorse diverged with a different error. Neither engine binds the
        // name and the program never declared it, so this is not an XS miss
        // on a program binding: ironhorse's different constructor is the
        // abort-type divergence it would be for any other native error.
        assert_eq!(
            probe_global("Float128Array"),
            Ok(GlobalBinding {
                oracle: false,
                ironhorse: false
            })
        );
        let mut run = synthetic_abort(Halt::synthetic_throw("TypeError"), "TypeError");
        run.oracle_error = "ReferenceError: get Float128Array: undefined variable".into();
        run.source = "var a = []; a.length = 1; new Float128Array(a);".into();
        assert!(matches!(
            evaluate_positive(&Config::default(), &run, &[], false),
            Verdict::Fail(detail) if detail.starts_with("abort-type divergence")
        ));
    }

    #[test]
    fn source_declares_recognizes_the_declaration_forms() {
        assert!(source_declares("var foo = 1;", "foo"));
        assert!(source_declares("let foo;", "foo"));
        assert!(source_declares("const foo = 1;", "foo"));
        assert!(source_declares("function foo() {}", "foo"));
        assert!(source_declares("function* foo() {}", "foo"));
        assert!(source_declares("class foo {}", "foo"));
        assert!(source_declares("foo = 1;", "foo"));
        assert!(source_declares("  foo\n  = 1;", "foo"));
        assert!(!source_declares("foo();", "foo"));
        assert!(!source_declares("if (foo == 1) {}", "foo"));
        assert!(!source_declares("if (foo === 1) {}", "foo"));
        assert!(!source_declares("var f = foo => 1;", "foo"));
        assert!(!source_declares("var foobar = 1; var xfoo = 2;", "foo"));
        assert!(!source_declares("myvar foo", "foo"));
        assert!(!source_declares("var o = {}; o.foo = 1;", "foo"));
        assert!(!source_declares("o?.foo = 1", "foo"));
        // A property assignment on the global object *is* a declaration.
        assert!(source_declares("globalThis.foo = 1;", "foo"));
        assert!(source_declares("globalThis .foo = 1;", "foo"));
        assert!(source_declares("globalThis?.foo = 1;", "foo"));
        assert!(source_declares("this.foo = 1;", "foo"));
        // …but only the global object itself, not a name ending in `this`.
        assert!(!source_declares("var _this = {}; _this.foo = 1;", "foo"));
        assert!(!source_declares(
            "var notglobalThis = {}; notglobalThis.foo = 1;",
            "foo"
        ));
    }

    #[test]
    fn missing_global_binding_parses_only_the_engine_shape() {
        assert_eq!(
            missing_global_binding("ReferenceError: get Intl: undefined variable"),
            Some("Intl")
        );
        assert_eq!(
            missing_global_binding("ReferenceError: get $262: undefined variable"),
            Some("$262")
        );
        assert_eq!(
            missing_global_binding("ReferenceError: get a.b: undefined variable"),
            None
        );
        assert_eq!(
            missing_global_binding("ReferenceError: get : undefined variable"),
            None
        );
        assert_eq!(
            missing_global_binding("ReferenceError: get 123: undefined variable"),
            None
        );
        assert_eq!(missing_global_binding("TypeError: not a function"), None);
        assert_eq!(missing_global_binding("ReferenceError"), None);
    }

    #[test]
    fn an_oracle_side_missing_global_in_a_shared_abort_is_an_oracle_skip() {
        // The pinned XS build has no `Intl`; ironhorse does, ran further, and
        // threw something else. The oracle certified nothing, so this is an
        // oracle non-result named by the intrinsic — never the abort-type
        // failure, which is reserved for a reference behavior the oracle
        // actually exhibited.
        // In the shared-abort direction the probe independently establishes
        // the missing intrinsic; direct named carve-outs only cover completion.
        assert_eq!(
            probe_global("Temporal"),
            Ok(GlobalBinding {
                oracle: false,
                ironhorse: true
            })
        );
        let mut run = synthetic_abort(Halt::synthetic_throw("RangeError"), "RangeError");
        run.oracle_error = "ReferenceError: get Intl: undefined variable".into();
        run.oracle_parsed = true;
        assert_eq!(
            evaluate_positive(&Config::default(), &run, &[], false),
            Verdict::RunSkip("oracle-host-missing-global:Intl".into())
        );
        run.oracle_error = "ReferenceError: get Temporal: undefined variable".into();
        assert_eq!(
            evaluate_positive(&Config::default(), &run, &[], false),
            Verdict::RunSkip("oracle-host-missing-global:Temporal".into())
        );
        assert_eq!(
            crate::report::classify(
                crate::report::Verdict::RunSkip,
                "oracle-host-missing-global:Temporal"
            ),
            crate::report::Category::Skipped
        );
        // A name neither engine binds in an empty program is one this program
        // referenced out of scope, and XS's ReferenceError is the correct
        // reference behavior: ironhorse's different constructor is the
        // abort-type divergence it would be for any other native error.
        run.oracle_error = "ReferenceError: get x: undefined variable".into();
        run.source = "function f() { var x = 1; } f(); x();".into();
        assert!(matches!(
            evaluate_positive(&Config::default(), &run, &[], false),
            Verdict::Fail(detail) if detail.starts_with("abort-type divergence")
        ));
        // A name the oracle binds in an empty program was made unresolvable
        // by this program (`delete globalThis.Array`, a `with` shadow): XS's
        // ReferenceError is the reference behavior, so ironhorse's different
        // constructor is the abort-type divergence it would be for any other
        // native error, not an oracle non-result.
        run.oracle_error = "ReferenceError: get Array: undefined variable".into();
        assert!(matches!(
            evaluate_positive(&Config::default(), &run, &[], false),
            Verdict::Fail(detail) if detail.starts_with("abort-type divergence")
        ));
        // An assertion wrapper does not establish a missing intrinsic. Both
        // engines failed differently, with no reference error to compare.
        run.oracle_error = "Test262Error: Expected a RangeError but got a ReferenceError".into();
        run.source = "new Intl.NumberFormat('en', { style: 'nope' });".into();
        assert_eq!(
            evaluate_positive(&Config::default(), &run, &[], false),
            Verdict::Fail(format!(
                "abort-value-differs: oracle={:?} ironhorse={:?}",
                run.oracle_error,
                match &run.ironhorse_halt {
                    Halt::Throw { rendered, .. } => rendered,
                    _ => unreachable!(),
                }
            ))
        );
        // Removing the Intl spelling cannot alter this disposition.
        run.source = "var d = new Date(); d.toLocaleString();".into();
        assert_eq!(
            evaluate_positive(&Config::default(), &run, &[], false),
            Verdict::Fail(format!(
                "abort-value-differs: oracle={:?} ironhorse={:?}",
                run.oracle_error,
                match &run.ironhorse_halt {
                    Halt::Throw { rendered, .. } => rendered,
                    _ => unreachable!(),
                }
            ))
        );
    }

    #[test]
    fn an_assertion_wrapped_oracle_host_gap_is_attributed_by_the_case_features() {
        // The harness turned the oracle's missing-`Temporal` ReferenceError
        // into its own assertion error, which drops the name. The case's
        // declared feature names the global, and the probe establishes that
        // the oracle lacks it and ironhorse has it.
        let temporal = ["Temporal".to_string()];
        let intl = ["Intl.DisplayNames".to_string()];
        let wrapped = "Test262Error: Calling as constructor Expected a TypeError but got a \
                       ReferenceError";
        let completed = synthetic_ironhorse_only_complete(true, wrapped);
        let cfg = Config::default();
        assert_eq!(
            evaluate_positive(&cfg, &completed, &temporal, false),
            Verdict::RunSkip("oracle-host-missing-global:Temporal".into())
        );
        assert_eq!(
            evaluate_positive(&cfg, &completed, &intl, false),
            Verdict::RunSkip("oracle-host-missing-global:Intl".into())
        );
        // Without a declared host global, the wrapper names nothing: the
        // over-acceptance stays a failure.
        let over_acceptance = Verdict::Fail(format!(
            "over-acceptance: ironhorse completed a source the oracle rejected: {wrapped}"
        ));
        assert_eq!(
            evaluate_positive(&cfg, &completed, &[], false),
            over_acceptance
        );
        // A feature outside the host-global allowlist establishes nothing
        // either (the `AbstractModuleSource` cases, which both engines fail).
        assert_eq!(
            evaluate_positive(
                &cfg,
                &completed,
                &["source-phase-imports".to_string()],
                false
            ),
            over_acceptance
        );
        // The laundering guard: an oracle assertion failure that is not the
        // missing global's ReferenceError stays a failure on a Temporal case,
        // including an expected ReferenceError that was not thrown.
        for unrelated in [
            "Test262Error: Expected SameValue(«1», «2») to be true",
            "Test262Error: Expected a ReferenceError to be thrown but no exception was thrown at all",
            "Test262Error: Expected a ReferenceError but got a RangeError",
            "TypeError: but got a ReferenceError",
        ] {
            let run = synthetic_ironhorse_only_complete(true, unrelated);
            assert_eq!(
                evaluate_positive(&cfg, &run, &temporal, false),
                Verdict::Fail(format!(
                    "over-acceptance: ironhorse completed a source the oracle rejected: {unrelated}"
                )),
                "{unrelated}"
            );
        }
        // The shared-abort shape: both engines threw the harness's assertion
        // error, the oracle's for the missing global.
        let mut aborted = synthetic_abort(
            Halt::synthetic_throw("Test262Error: Expected a TypeError but got a RangeError"),
            "Test262Error: Expected a TypeError but got a RangeError",
        );
        aborted.oracle_error = wrapped.into();
        aborted.oracle_parsed = true;
        assert_eq!(
            evaluate_positive(&cfg, &aborted, &temporal, false),
            Verdict::RunSkip("oracle-host-missing-global:Temporal".into())
        );
        assert!(matches!(
            evaluate_positive(&cfg, &aborted, &[], false),
            Verdict::Fail(detail) if detail.starts_with("abort-value-differs")
        ));
        // Only the allowlisted host globals are ever named.
        assert_eq!(host_global_for_features(&["Array".to_string()]), None);
    }

    #[test]
    fn an_oracle_host_gap_is_not_read_as_over_acceptance() {
        // ironhorse ran a program the pinned oracle rejected — but only
        // because that build lacks `Intl`, which ironhorse has. The probe
        // generalizes the hardcoded Intl and Temporal carve-outs, so a third
        // such intrinsic is a host-only exclusion, not over-acceptance.
        let mut run = synthetic_abort(Halt::Return, "");
        run.agreement = Agreement::IronhorseOnlyComplete;
        run.oracle_parsed = true;
        // `Intl` itself keeps its established, named carve-out; the probe
        // generalizes to any other such intrinsic, here the pinned build's
        // missing `Temporal` reported without the source naming it.
        run.oracle_error = "ReferenceError: get Temporal: undefined variable".into();
        run.ironhorse_result = "ok".into();
        assert_eq!(
            evaluate_positive(&Config::default(), &run, &[], false),
            Verdict::RunSkip("oracle-host-missing-temporal".into())
        );
        // A name neither engine binds is not a host gap: the oracle rejected
        // the source on its own terms and ironhorse ran it anyway.
        run.oracle_error = "ReferenceError: get zzz: undefined variable".into();
        assert!(matches!(
            evaluate_positive(&Config::default(), &run, &[], false),
            Verdict::Fail(detail) if detail.starts_with("over-acceptance")
        ));
    }

    #[test]
    fn an_unregistered_declined_label_is_a_failure() {
        // The exemption from the oracle is granted by the registry, not by
        // the engine producing a label: a `Halt::NotImplemented` whose label is
        // neither a registered declined surface nor one of the runner's own
        // is a failure in every arm that would otherwise skip.
        let unregistered = Halt::NotImplemented("sneak:new-exemption");
        let expected = Verdict::Fail("unregistered-halt-label:sneak:new-exemption".into());
        let positive = synthetic_oracle_only(unregistered.clone());
        assert_eq!(
            evaluate_positive(&Config::default(), &positive, &[], false),
            expected
        );
        let negative = Negative {
            phase: "runtime".into(),
            ty: "TypeError".into(),
        };
        let shared = synthetic_abort(unregistered, "");
        assert_eq!(
            evaluate_negative(&Config::default(), &shared, &negative),
            expected
        );
        // A registered engine label, an opcode mnemonic, and a harness label
        // all keep the honest skip.
        for label in ["eval:no-compiler", "call", "module:result-reader-link"] {
            assert_eq!(
                declined_verdict(label),
                Verdict::RunSkip(format!("unsupported-opcode:{label}"))
            );
        }
    }

    #[test]
    fn harness_declined_labels_are_an_explicit_allowlist() {
        // Every `Halt::NotImplemented("…")` the runner constructs outside its
        // tests is one of HARNESS_NOT_IMPLEMENTED_LABELS, so the runner cannot grant
        // itself a skip either.
        use ironhorse_vm::source_scan::{
            balanced_args, code_only, marker_positions, rs_files, string_literals,
        };
        let mut found = std::collections::BTreeSet::new();
        for path in rs_files(Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src"))) {
            let src = std::fs::read_to_string(&path).unwrap();
            // Non-test code only (each file's test module is its tail), lexed
            // by the same scanner the engine registry uses.
            let code = code_only(src.split("#[cfg(test)]\nmod tests").next().unwrap_or(""));
            let marker = "Halt::NotImplemented(";
            for at in marker_positions(&code, marker) {
                found.extend(string_literals(balanced_args(&code, at, marker)));
            }
        }
        let pinned: std::collections::BTreeSet<String> = HARNESS_NOT_IMPLEMENTED_LABELS
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(
            found, pinned,
            "harness-constructed declined labels drifted from the allowlist"
        );
    }

    #[test]
    fn an_engine_limit_where_the_oracle_completes_stays_a_named_skip() {
        for halt in [Halt::StackOverflow(4), Halt::MeterAbort, Halt::StepLimit(7)] {
            let run = synthetic_oracle_only(halt);
            assert_eq!(
                evaluate_positive(&Config::default(), &run, &[], false),
                Verdict::RunSkip("ironhorse-aborted-limit".into())
            );
        }
    }

    #[test]
    fn an_engine_invariant_halt_is_a_failure_in_every_arm() {
        // Whatever the agreement shape or the case's expectation, the engine
        // reporting its own state as wrong is a hard failure that names the
        // guard — the halt the differential exists to catch, and the one the
        // old `unsupported-opcode:` skip used to launder.
        let halt = Halt::EngineInvariant("end:frame-underflow");
        let expected = Verdict::Fail("engine-invariant:end:frame-underflow".into());
        let positive = synthetic_oracle_only(halt.clone());
        assert_eq!(
            evaluate_positive(&Config::default(), &positive, &[], false),
            expected
        );
        let shared = synthetic_abort(halt.clone(), "");
        assert_eq!(
            evaluate_positive(&Config::default(), &shared, &[], false),
            expected
        );
        let negative = Negative {
            phase: "runtime".into(),
            ty: "TypeError".into(),
        };
        assert_eq!(
            evaluate_negative(&Config::default(), &shared, &negative),
            expected
        );
        // And a declined halt keeps its honest skip in the same arms.
        let declined = synthetic_abort(Halt::NotImplemented("eval:no-compiler"), "");
        assert_eq!(
            evaluate_positive(&Config::default(), &declined, &[], false),
            Verdict::RunSkip("unsupported-opcode:eval:no-compiler".into())
        );
        assert_eq!(
            evaluate_negative(&Config::default(), &declined, &negative),
            Verdict::RunSkip("unsupported-opcode:eval:no-compiler".into())
        );
    }

    #[test]
    fn shared_test262_error_is_not_hidden_by_advisory_meter_drift() {
        // The legacy flag must not replace an observable verdict with cost drift.
        let mut run = synthetic_abort(
            Halt::synthetic_throw("Test262Error: assertion failed"),
            "Test262Error: assertion failed",
        );
        run.oracle_error = "Test262Error: assertion failed".into();
        run.error_agrees = true;
        run.oracle_computrons = 100;
        run.ironhorse_computrons = 101;
        assert!(matches!(
            evaluate_positive(&Config::default(), &run, &[], true),
            Verdict::RunSkip(reason) if reason == "shared-test262-failure"
        ));
    }

    /// An `AsyncDualRun` wrapping a trivially-agreeing dual-run with a chosen
    /// completion signal and rejection latch — for the pure `refine_async`
    /// trichotomy without an oracle machine.
    fn synthetic_async(signal: Option<&str>, unhandled: bool) -> AsyncDualRun {
        AsyncDualRun {
            run: synthetic_abort(Halt::Return, ""),
            ironhorse_signal: signal.map(|s| s.to_string()),
            ironhorse_unhandled_rejection: unhandled,
            oracle_signal: None,
        }
    }

    fn synthetic_async_against(
        signal: Option<&str>,
        unhandled: bool,
        oracle: Option<&str>,
    ) -> AsyncDualRun {
        AsyncDualRun {
            oracle_signal: oracle.map(|s| s.to_string()),
            ..synthetic_async(signal, unhandled)
        }
    }

    #[test]
    fn refine_async_fails_what_only_the_oracle_completed() {
        let complete = Some("Test262:AsyncTestComplete");
        // XS's own `$DONE` succeeded where ironhorse's did not: ironhorse's
        // failure, gated, with what ironhorse reported.
        assert_eq!(
            refine_async(&synthetic_async_against(
                Some("Test262:AsyncTestFailure:TypeError: x"),
                false,
                complete
            )),
            Verdict::Fail(
                "async: Test262:AsyncTestFailure:TypeError: x (the oracle completed)".into()
            )
        );
        assert_eq!(
            refine_async(&synthetic_async_against(None, false, complete)),
            Verdict::Fail("async: no completion signal (the oracle completed)".into())
        );
        // Both succeeded, or both failed: unchanged.
        assert_eq!(
            refine_async(&synthetic_async_against(complete, false, complete)),
            Verdict::Covered
        );
        assert!(matches!(
            refine_async(&synthetic_async_against(
                Some("Test262:AsyncTestFailure:X"),
                false,
                Some("Test262:AsyncTestFailure:Y")
            )),
            Verdict::RunSkip(r) if r == "async:reported-failure"
        ));
        // The unhandled-rejection latch is ironhorse's alone, so it stays a skip.
        assert!(matches!(
            refine_async(&synthetic_async_against(complete, true, complete)),
            Verdict::RunSkip(r) if r == "async:unhandled-rejection"
        ));
    }

    #[test]
    fn the_oracle_reports_its_own_done_after_the_checkpoint() {
        let run = |body: &str| {
            let setup = format!("{ASYNC_PRELUDE}");
            let runs = crate::dual_run_scripts(&[&setup, body], Some(ASYNC_SIGNAL_NAME))
                .expect("oracle machine available");
            let last = runs.last().unwrap();
            (last.oracle_signal.clone(), last.ironhorse_signal.clone())
        };
        let complete = Some("Test262:AsyncTestComplete".to_string());
        assert_eq!(
            run("Promise.resolve().then(function () { $DONE(); });"),
            (complete.clone(), complete.clone())
        );
        assert_eq!(run("1;"), (None, None));
        // A failure is sticky: a later `$DONE()` does not overwrite it.
        let failed = Some("Test262:AsyncTestFailure:Test262Error: first".to_string());
        assert_eq!(
            run("$DONE('first'); Promise.resolve().then(function () { $DONE(); });"),
            (failed.clone(), failed)
        );
    }

    #[test]
    fn the_spec_grade_credits_ironhorse_alone_on_positive_cases_only() {
        let positive = frontmatter::parse("/*---\n---*/\n");
        let negative =
            frontmatter::parse("/*---\nnegative:\n  phase: runtime\n  type: TypeError\n---*/\n");
        let oracle_missing = Verdict::RunSkip("oracle-host-missing-temporal".into());
        // Ironhorse returned normally where XS could not certify: a pass.
        let returned = synthetic_ironhorse_only_complete(false, "ReferenceError: Temporal");
        assert!(ironhorse_alone_passes(
            &oracle_missing,
            &returned,
            &positive,
            None
        ));
        // Both completed with different completion values: test262 ignores
        // the completion value, so a positive case still passed.
        let mut both = synthetic_abort(Halt::Return, "");
        both.agreement = Agreement::BothComplete;
        let divergence = Verdict::RunSkip("non-primitive-completion".into());
        assert!(ironhorse_alone_passes(&divergence, &both, &positive, None));
        // A throw, a limit or a declined opcode is never a pass, whatever
        // the oracle did.
        for halt in [
            Halt::Throw {
                value: ironhorse_vm::Slot::undefined(),
                rendered: "Test262Error: x".into(),
            },
            Halt::MeterAbort,
            Halt::StackOverflow(1),
            Halt::NotImplemented("x"),
        ] {
            let run = synthetic_abort(halt, "");
            let shared = Verdict::RunSkip("shared-test262-failure".into());
            assert!(!ironhorse_alone_passes(&shared, &run, &positive, None));
        }
        // A runtime negative passes on ironhorse's own throw of the
        // expected type, never on a normal return or another type.
        let unexpected = Verdict::RunSkip("negative-oracle-unexpected".into());
        assert!(!ironhorse_alone_passes(
            &unexpected,
            &returned,
            &negative,
            None
        ));
        let typed = |rendered: &str| {
            synthetic_abort(
                Halt::Throw {
                    value: ironhorse_vm::Slot::undefined(),
                    rendered: rendered.into(),
                },
                "",
            )
        };
        assert!(ironhorse_alone_passes(
            &unexpected,
            &typed("TypeError: x"),
            &negative,
            None
        ));
        assert!(!ironhorse_alone_passes(
            &unexpected,
            &typed("RangeError: x"),
            &negative,
            None
        ));
        // An early negative passes when ironhorse's front end rejected it.
        let early =
            frontmatter::parse("/*---\nnegative:\n  phase: parse\n  type: SyntaxError\n---*/\n");
        let mut rejected = typed("SyntaxError: x");
        assert!(!ironhorse_alone_passes(
            &unexpected,
            &rejected,
            &early,
            None
        ));
        rejected.ironhorse_compile = IronhorseCompile::Rejected(Default::default());
        assert!(ironhorse_alone_passes(&unexpected, &rejected, &early, None));
        let mut accepted = returned.clone();
        accepted.ironhorse_compile = IronhorseCompile::Accepted;
        assert!(!ironhorse_alone_passes(
            &unexpected,
            &accepted,
            &early,
            None
        ));
        // A nondeterministic run is never credited.
        assert!(!ironhorse_alone_passes(
            &nondeterministic(2),
            &returned,
            &positive,
            None
        ));
        // An async case also needs `$DONE` success and no unhandled rejection.
        for (signal, unhandled, passes) in [
            (Some("Test262:AsyncTestComplete"), false, true),
            (Some("Test262:AsyncTestComplete"), true, false),
            (
                Some("Test262:AsyncTestFailure:Test262Error: x"),
                false,
                false,
            ),
            (None, false, false),
        ] {
            let async_run = synthetic_async(signal, unhandled);
            assert_eq!(
                ironhorse_alone_passes(&oracle_missing, &returned, &positive, Some(&async_run)),
                passes,
                "{signal:?} {unhandled}"
            );
            // Even a covered differential needs the async success signal.
            assert_eq!(
                ironhorse_alone_passes(&Verdict::Covered, &returned, &positive, Some(&async_run)),
                passes,
                "covered {signal:?} {unhandled}"
            );
        }
    }

    #[test]
    fn the_spec_observation_overrides_only_the_modes_ironhorse_passed_alone() {
        let skip = Outcome::Skip("oracle-host-missing-temporal".into());
        let result = CaseResult {
            verdict: Verdict::RunSkip("oracle-host-missing-temporal".into()),
            strict_skipped: false,
            computron_gap: false,
            mode_outcomes: vec![(Mode::Sloppy, skip.clone()), (Mode::Strict, skip.clone())],
            spec_pass_modes: vec![Mode::Strict],
        };
        let mut report = XstReport::default();
        report.record("built-ins/Temporal/a.js", result);
        let key = |mode| ("built-ins/Temporal/a.js".to_string(), mode);
        // The observation lists keep the oracle-relative outcome.
        assert_eq!(report.observed.get(&key(Mode::Sloppy)), Some(&skip));
        assert_eq!(report.observed.get(&key(Mode::Strict)), Some(&skip));
        // The spec grade sees ironhorse's own pass, mode by mode.
        assert_eq!(report.spec_observed.get(&key(Mode::Sloppy)), Some(&skip));
        assert_eq!(
            report.spec_observed.get(&key(Mode::Strict)),
            Some(&Outcome::Pass)
        );
        assert_eq!(report.spec_observed.len(), report.observed.len());
    }

    #[test]
    fn refine_async_without_the_oracles_success_narrows_to_named_skips() {
        // The clean `$DONE()` success is the only covered shape.
        assert_eq!(
            refine_async(&synthetic_async(Some("Test262:AsyncTestComplete"), false)),
            Verdict::Covered
        );
        // Without the oracle's success, a reported async failure, an
        // unexpected signal, and the did-not-run latch each become a NAMED
        // skip, not a `Fail`.
        assert!(matches!(
            refine_async(&synthetic_async(Some("Test262:AsyncTestFailure:X"), false)),
            Verdict::RunSkip(r) if r == "async:reported-failure"
        ));
        assert!(matches!(
            refine_async(&synthetic_async(Some("something else"), false)),
            Verdict::RunSkip(r) if r == "async:unexpected-signal"
        ));
        assert!(matches!(
            refine_async(&synthetic_async(None, false)),
            Verdict::RunSkip(r) if r == "async:no-completion-signal"
        ));
        // The unhandled-rejection latch wins even over a would-be success.
        assert!(matches!(
            refine_async(&synthetic_async(Some("Test262:AsyncTestComplete"), true)),
            Verdict::RunSkip(r) if r == "async:unhandled-rejection"
        ));
    }

    #[test]
    fn async_prelude_records_done_through_the_drain() {
        // The `$DONE` sentinel + job-drain wiring, exercised end-to-end through
        // the real oracle differential (no test262 tree needed). Each source
        // prepends the async prelude, dual-runs, and the ironhorse completion latch
        // is read after the promise pump drains.
        let done = |body: &str| {
            let src = format!("{ASYNC_PRELUDE}{body}");
            dual_run_async(&src, ASYNC_SIGNAL_NAME).expect("oracle machine available")
        };

        // A synchronous success signals `AsyncTestComplete`.
        let s = done("$DONE();");
        assert_eq!(
            s.ironhorse_signal.as_deref(),
            Some("Test262:AsyncTestComplete")
        );
        assert!(!s.ironhorse_unhandled_rejection);

        // An awaited primitive then `$DONE()` — the resume runs at the drain.
        let a = done("(async function(){ await 1; $DONE(); })();");
        assert_eq!(a.run.agreement, Agreement::BothComplete);
        assert_eq!(
            a.ironhorse_signal.as_deref(),
            Some("Test262:AsyncTestComplete")
        );

        // A resolved-promise reaction feeding `$DONE` — drained the same way.
        let p = done("Promise.resolve(1).then(function(){ $DONE(); }, $DONE);");
        assert_eq!(
            p.ironhorse_signal.as_deref(),
            Some("Test262:AsyncTestComplete")
        );

        // Never signals: the did-not-run latch reads `None`.
        assert_eq!(done("1 + 1;").ironhorse_signal, None);

        // A rejected promise nothing observes trips the unhandled-rejection
        // latch (mirroring `the->rejection`), and never signals `$DONE`.
        let r = done("Promise.reject(new Error('x'));");
        assert!(r.ironhorse_unhandled_rejection);
        assert_eq!(r.ironhorse_signal, None);
    }

    #[test]
    fn async_sections_have_zero_failures_through_xst() {
        // The async analogue of `covered_grammar_sections_have_zero_failures_
        // through_xst`: walk a bounded slice of the async surface (which used
        // to pre-skip wholesale as `structural:async-or-can-block`) through the
        // full runner and require ZERO failures — every `async` case ironhorse runs
        // to a real `$DONE` completion is covered, everything else is honestly
        // named-skipped, nothing diverges. The covered count is reported, not
        // pinned (it grows as the async surface lands more built-ins).
        use crate::test262::{collect_js, locate_test262};
        let (root, harness) = match locate_test262() {
            Some(p) => p,
            None => {
                eprintln!("test262 subset absent; skipping the endot-ih async bar");
                return;
            }
        };
        // Bounded async directories (whole-tree `built-ins/Promise` is large;
        // the await + async-function statement sections are a representative,
        // deterministic slice that stays inside the oracle RSS budget).
        let sections = [
            "language/expressions/await",
            "language/statements/async-function",
        ];
        let mut files = Vec::new();
        for s in sections {
            files.extend(collect_js(&root.join(s)));
        }
        assert!(!files.is_empty(), "async sections must have tests");
        let cfg = Config::default();
        let rep = run_files(&cfg, &harness, &root, &files);
        eprintln!(
            "endot-ih async slice: total={} covered={} failed={}",
            rep.total,
            rep.covered,
            rep.failures.len(),
        );
        for (reason, n) in rep.skip_detail_summary() {
            eprintln!("    {:>5}  {}", n, reason);
        }
        for (path, detail) in &rep.failures {
            eprintln!("  FAIL {}\n    {}", path, detail);
        }
        assert!(
            rep.covered > 0,
            "the async surface has landed; expected some covered async cases"
        );
        assert!(
            rep.failures.is_empty(),
            "zero failures required through the async xst runner; got {}",
            rep.failures.len()
        );
    }
}
