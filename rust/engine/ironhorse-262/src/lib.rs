#![forbid(unsafe_code)]
//! ironhorse-262: the dual-run harness (design § test262 conformance;
//! requirement 6).
//!
//! For each program it executes the source on the XS oracle
//! (`xs-oracle`) to obtain the reference `(result, run-only computrons)`
//! and, post stage-6 seam flip, runs ironhorse's **own** bytecode (compiled by
//! the default `ironhorse-compile` pipeline; the oracle's exact bytes remain a
//! selectable differential reference via [`Compiler::Oracle`]) on
//! `ironhorse-vm`, then records four-valued agreement. Matching the oracle's
//! *fail* vector matters as much as its pass vector: a program ironhorse
//! completes that XS throws on (or vice versa) is a divergence, never a silent
//! improvement.
//!
//! **What the differential gates — and what it does not.** The oracle
//! certifies *observable results*: completion kind, completion value, and
//! thrown-value identity ([`DualRun::observables_agree`]). Computron counts
//! are recorded from both engines as **advisory calibration telemetry only**.
//! Iron Horse's metering objective is to approximate actual CPU time with a
//! deterministic, release-versioned cost model; to that end it MAY diverge
//! from XS's computron counts, and **XS-computron parity is a non-goal — not
//! a deferred goal** (maintainer directive, `designs/ironhorse-engine.md`
//! § Metering). No predicate in this crate treats
//! `oracle_computrons == ironhorse_computrons` as a success criterion.
//! Determinism of Iron Horse's *own* meter (identical computrons across
//! repeated runs of the same binary on the same platform) is a separate, hard
//! requirement and is gated elsewhere (`--repeat`, the golden own-cost
//! vectors).
//!
//! The bespoke per-stage corpus (`corpora/*.js` + the `stage*_corpus()`
//! accessors) that drove bring-up has **retired** into a test262-shaped
//! `packages/test262-runner/test262/test/ironhorse/` tree: the
//! `corpus-to-262` converter (bin) dual-runs each corpus line once and emits
//! one standard test262 case, and `endot-ih` ([`xst`]) runs that tree
//! with the same differential (design § Part 1, "the corpus becomes test262
//! cases"). The coverage-equivalence proof lives in
//! `tests/corpus_conversion_equivalence.rs`. Whole-section runs draw from the
//! monorepo's existing `packages/test262-runner` test262 subset and its
//! `ses-xs-parity` feature markers -- the same tree that package uses to
//! prove XS<->Node HardenedJS parity -- rather than a separate pinned test262
//! submodule (maintainer directive, PR #600, 2026-07-03; design section
//! "test262 conformance"). [`dual_run`] and [`parse_corpus`] remain the
//! differential and line-splitting primitives the converter and the runner
//! share.

use ironhorse_vm::{Halt, RunOutcome};

pub use ironhorse_runtime::IronhorseSourceCompiler;

/// Construct a realm interpreter linked against `names` **and** armed with the
/// runtime source compiler, so a program that calls `eval` on a string (or the
/// `Function` constructor) executes it in-realm rather than reaching the honest
/// `eval:no-compiler` gap. This is the single wiring point that turns the
/// compiler/VM bridge on for the conformance harness, and the single point
/// that installs the test262 `$262` host object (the oracle shim exposes the
/// same `$262.detachArrayBuffer`): a default `Interp` carries no `$262`, so a
/// production machine never exposes the detach primitive.
fn interp_with_source_bridge(names: &[ironhorse_vm::SymbolName]) -> ironhorse_vm::Interp {
    let mut interp = ironhorse_vm::Interp::new();
    interp.install_test262_host();
    interp.link_intrinsics(names);
    interp.set_source_compiler(std::rc::Rc::new(IronhorseSourceCompiler));
    interp
}

/// Run a program bytecode buffer with its symbols atom on a realm armed with
/// the runtime source bridge (so an in-program `eval` of a string executes).
/// Mirrors [`ironhorse_vm::run_program_with_symbols`] but installs the
/// compiler, and is the entry the differential run path uses. Like every
/// ironhorse run this crate compares against the oracle, the outcome is in
/// the harness's shape ([`RunOutcome::host_coerced`]): the xsnap shim
/// coerces the completion with `String(result)` after the run, so a Symbol
/// or null-prototype completion is the abort the oracle reports.
fn run_program_with_symbols(bytecode: &[u8], symbols: &[u8]) -> RunOutcome {
    run_program_with_symbols_under(bytecode, symbols, GRADING_HEAP_BUDGET)
        .expect("the grading budget fits every build")
}

/// [`run_program_with_symbols`] under the heap budget `budget`, set after the
/// intrinsics are linked so that a budget below what linking takes halts the
/// run rather than the host. `Err` is a budget this build refuses
/// ([`ironhorse_vm::HeapBudget::check`]), before anything runs.
fn run_program_with_symbols_under(
    bytecode: &[u8],
    symbols: &[u8],
    budget: ironhorse_vm::HeapBudget,
) -> Result<RunOutcome, ironhorse_vm::CeilingRefused> {
    let names = ironhorse_vm::parse_symbols(symbols);
    let mut interp = interp_with_source_bridge(&names);
    interp.set_heap_budget(budget)?;
    Ok(interp.run(bytecode).host_coerced())
}

/// The heap budget every graded and differential run in this crate uses: the
/// engine's default profile, the same on every host.
///
/// A heap-ceiling halt (`Halt::HeapExhausted`) is a host-independent verdict
/// only under an agreed budget, so the grade pins this one and no host
/// setting reaches it. A host that wants more room for its own work (the
/// plain host's `--heap-slots` and `--heap-chunk-bytes`) uses
/// [`run_script_source_under`], whose results are not grades.
pub const GRADING_HEAP_BUDGET: ironhorse_vm::HeapBudget = ironhorse_vm::HeapBudget::DEFAULT;

/// Compile and run one test262 script source the way a HOST does: on a realm
/// with the runtime source bridge and `$262` installed, with no oracle and no
/// differential.
///
/// This is the whole of what `node` and `xst` do for the other two hosts of
/// the `ses-xs-parity` axis -- run the assembled source, and let an uncaught
/// throw be the failure. [`xst`] is the differential runner and answers a
/// different question (does ironhorse AGREE with XS); this answers "does
/// ironhorse pass the test", which is what the corpus's own `Test262Error`
/// assertions already encode.
///
/// `Err` is the compile failure ITSELF, not a rendered string: the caller has
/// to know which error name to print, and [`compile_failure_name`] can only
/// decide that from the kind. `Ok` carries the run outcome, whose
/// [`Halt::Throw`] renders as `Name: message` -- the shape `eshost` parses
/// off stderr.
pub fn run_script_source(source: &str) -> Result<RunOutcome, ironhorse_compile::ParseError> {
    let (bytecode, symbols) =
        ironhorse_compile::compile_atoms_goal(source, ironhorse_compile::Goal::Script, false)?;
    Ok(run_program_with_symbols(&bytecode, &symbols))
}

/// A failure of [`run_script_source_under`] before the run: the source did
/// not compile, or this build refuses the budget.
#[derive(Debug)]
pub enum HostRunError {
    /// The compile failure itself, as [`run_script_source`] returns it.
    Compile(ironhorse_compile::ParseError),
    /// A budget this build cannot honor (a `consensus` build's caps).
    Budget(ironhorse_vm::CeilingRefused),
}

/// [`run_script_source`] under a heap budget the host chose for this machine,
/// in place of [`GRADING_HEAP_BUDGET`].
///
/// The outcome under a given budget is the same on every host; a different
/// budget can move where, or whether, the run halts `HeapExhausted`, so a
/// result under any budget but the grading one is not a test262 grade.
pub fn run_script_source_under(
    source: &str,
    budget: ironhorse_vm::HeapBudget,
) -> Result<RunOutcome, HostRunError> {
    let (bytecode, symbols) =
        ironhorse_compile::compile_atoms_goal(source, ironhorse_compile::Goal::Script, false)
            .map_err(HostRunError::Compile)?;
    run_program_with_symbols_under(&bytecode, &symbols, budget).map_err(HostRunError::Budget)
}

/// The error name a compile failure must be reported under.
///
/// `SyntaxError` is a CLAIM, not a label: a test262 case carrying
/// `negative: { phase: parse, type: SyntaxError }` PASSES when the host prints
/// that name, because `eshost` matches it off stderr. So only a failure that is
/// really the grammar's early error may use it. A construct we have not ported
/// (`Unsupported`), an exhausted work allowance (`MeterLimit`, `MeterAbort`) or
/// a regexp resource ceiling are all engine gaps, and reporting them as
/// `SyntaxError` would turn each one into a green case and walk the ratchet up
/// on our own shortfall. They report as `InternalError`, which fails the case
/// honestly.
///
/// The dual-run runner already draws this line (it keys on the kind, and
/// `ironhorse_negative_ok` only credits a real throw); this is that judgment,
/// for the plain host.
pub fn compile_failure_name(error: &ironhorse_compile::ParseError) -> &'static str {
    use ironhorse_compile::{LexErrorKind, ParseErrorKind};
    match &error.kind {
        ParseErrorKind::Syntax => "SyntaxError",
        // Both say "ironhorse stopped", not "the source is invalid".
        ParseErrorKind::Unsupported | ParseErrorKind::MeterLimit => "InternalError",
        // No wildcard, deliberately. `SyntaxError` is the name that makes a
        // negative parse-phase case PASS, so a `_` arm defaulting to it would
        // credit the ratchet for whatever lex kind someone adds next --
        // reintroducing, silently, the bug this function exists to fix.
        // `LexErrorKind` carries no `#[non_exhaustive]`, so naming all seventeen
        // makes an eighteenth a compile error HERE and forces whoever adds it
        // to classify it. Same discipline as `Refusal`'s `Display`.
        ParseErrorKind::Lex(lex) => match lex.kind {
            // Resource ceilings, not grammar. `RegExpBudgetExceeded`'s own doc
            // says it is "never a guest SyntaxError".
            LexErrorKind::MeterLimit
            | LexErrorKind::RegExpBudgetExceeded
            | LexErrorKind::RegExpResourceLimit
            | LexErrorKind::RegExpHostAllocationFailed
            | LexErrorKind::Overflow => "InternalError",
            // The grammar rejecting the source: an unterminated string, a bad
            // escape, a strict-mode octal, and the rest.
            LexErrorKind::InvalidCharacter(_)
            | LexErrorKind::InvalidEscape
            | LexErrorKind::InvalidNumber
            | LexErrorKind::StrictOctal
            | LexErrorKind::UnterminatedString
            | LexErrorKind::LineTerminatorInString
            | LexErrorKind::UnterminatedComment
            | LexErrorKind::UnterminatedRegExp
            | LexErrorKind::LineTerminatorInRegExp
            | LexErrorKind::InvalidRegExp
            | LexErrorKind::InvalidRegExpPattern
            | LexErrorKind::InvalidAtSign
            | LexErrorKind::UnexpectedCharacter(_) => "SyntaxError",
        },
    }
}

pub mod compile_diff;
pub mod expectations;
pub mod frontmatter;
pub mod grade;
pub mod report;
pub mod test262;
pub mod xst;

/// The four-valued completion agreement (design § test262 conformance).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Agreement {
    /// Both engines completed normally.
    BothComplete,
    /// Both engines aborted (threw / failed to parse).
    BothAbort,
    /// ironhorse completed where the oracle aborted.
    IronhorseOnlyComplete,
    /// The oracle completed where ironhorse aborted.
    OracleOnlyComplete,
}

/// How ironhorse's **own** front end (`ironhorse-compile`) reacted to the
/// program's source — the signal the early-error (parse/resolution) negative
/// verdict needs to tell an honest *compiler rejection* (ironhorse raised the
/// SyntaxError itself for a construct it implements) apart from an
/// *over-acceptance* (it emitted bytecode for a source the spec forbids) and a
/// *compiler coverage gap* (it panicked, or declined an unported-but-valid
/// construct via [`Self::Unsupported`]). Captured by `compile_for` and reached
/// through the public [`dual_run_with`]; meaningful only on the
/// [`Compiler::Ironhorse`] path (the default runner), [`Self::NotAttempted`] on
/// the oracle-reference path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IronhorseCompile {
    /// The oracle-compiler reference path: ironhorse-compile was not consulted,
    /// so no rejection/acceptance signal exists.
    NotAttempted,
    /// ironhorse-compile emitted bytecode — it *accepted* the source.
    Accepted,
    /// ironhorse-compile returned a structured parser/scoper early error (the
    /// SyntaxError its own front end raises) for a construct it *does*
    /// implement — a real early-error reproduction. The string is the rendered
    /// `ParseError`, for the report. Distinct from [`Self::Unsupported`] so a
    /// refusal to parse an unported construct is never miscounted as a correct
    /// early-error rejection.
    Rejected(String),
    /// ironhorse-compile returned a structured error whose kind is
    /// [`ironhorse_compile::parser::ParseErrorKind::Unsupported`] — the front
    /// end declined a construct that is *valid JS but not yet ported*, not a
    /// spec early error. This is an Ironhorse compiler coverage gap
    /// (`compiler-unimplemented:<phase>`), never a covered early error. The
    /// string is the rendered `ParseError`.
    Unsupported(String),
    /// ironhorse-compile **panicked** — the compiler violated its own
    /// invariant. This is an engine FAULT, filed as a `Fail` named
    /// `compiler-panicked:<phase>`; the string is the panic message. It shared
    /// `compiler-unimplemented:<phase>` with [`Self::Unsupported`] until F063,
    /// which made an engine fault read as an honest coverage gap. Distinct
    /// from [`Self::Rejected`] (a clean SyntaxError) so a crash is never
    /// miscounted as a correct rejection.
    Panicked(String),
}

impl IronhorseCompile {
    /// The uncaught SyntaxError a [`Self::Rejected`] program throws: the
    /// parser's message, as XS reports its early errors (`SyntaxError:
    /// missing ;`), not the `line N: ` display the report string carries.
    /// Under `eval` the VM already throws that message.
    fn rejection_throw(&self) -> Halt {
        let message = match self {
            Self::Rejected(rendered) => rendered
                .strip_prefix("line ")
                .and_then(|rest| rest.split_once(": "))
                .map_or(rendered.as_str(), |(_, message)| message),
            _ => "",
        };
        if message.is_empty() {
            Halt::synthetic_throw("SyntaxError")
        } else {
            Halt::synthetic_throw(format!("SyntaxError: {message}"))
        }
    }
}

/// One program's dual-run record.
#[derive(Debug, Clone)]
pub struct DualRun {
    pub source: String,
    pub agreement: Agreement,
    /// Completion-value string agreement (only meaningful when both
    /// completed).
    pub result_agrees: bool,
    pub oracle_result: String,
    pub ironhorse_result: String,
    /// Computron agreement (only meaningful when both completed). **Advisory
    /// calibration telemetry only**: XS-computron parity is a non-goal, and no
    /// verdict predicate reads this as a success criterion. A large,
    /// unexpected drift is worth a look as an allocation-faithfulness canary;
    /// equality is never required.
    pub computrons_agree: bool,
    pub oracle_computrons: u64,
    pub ironhorse_computrons: u64,
    /// Thrown-value agreement (only meaningful on a shared abort): the
    /// oracle's `String(exception)` versus ironhorse's `Halt::Throw` string.
    pub error_agrees: bool,
    /// The oracle's thrown value coerced to `String()` (valid when the
    /// oracle aborted).
    pub oracle_error: String,
    /// ironhorse's thrown value string, from a `Halt::Throw` halt (empty for
    /// any other halt).
    pub ironhorse_error: String,
    /// Raw 16.16 meter indices, for calibrating fractional
    /// (allocation/built-in) metering on a divergence.
    pub oracle_meter_raw: u64,
    pub ironhorse_meter_raw: u64,
    /// ironhorse's raw dispatched-opcode count (before the invocation
    /// baseline), for isolating a metering divergence.
    pub ironhorse_dispatched: u64,
    /// Why ironhorse stopped, verbatim, so an unsupported opcode names
    /// itself.
    pub ironhorse_halt: Halt,
    /// How ironhorse's own front end reacted to the source — the early-error
    /// negative verdict reads this to separate a real compiler rejection from
    /// an over-acceptance or a harness panic.
    pub ironhorse_compile: IronhorseCompile,
    /// The bytecode ironhorse **ran** — the *selected* compiler's output
    /// (`ironhorse-compile`'s on the default [`Compiler::Ironhorse`] path, the
    /// oracle's on the reference path), kept for disassembly on a divergence.
    /// NOT the oracle's bytes on the default runner; a verdict predicate that
    /// needs the oracle's own parse signal reads [`Self::oracle_parsed`], never
    /// this field.
    pub bytecode: Vec<u8>,
    /// The selected compiler's symbols atom, retained for determinism checks.
    pub symbols: Vec<u8>,
    /// Whether the XS **oracle** emitted bytecode — normally evidence that it
    /// parsed and coded the source. Some lexer-owned errors are represented by
    /// a small bytecode stub that throws the reported SyntaxError, so an early-
    /// error verdict also checks the oracle's explicit thrown constructor. This
    /// signal is retained independently of
    /// [`Self::bytecode`] (which under the default runner holds *ironhorse's*
    /// bytes). The early-error negative verdict and the host-abort exclusion both
    /// read this to tell an oracle *parse rejection* (early error) apart from an
    /// oracle *runtime abort* on a source XS parsed.
    pub oracle_parsed: bool,
    /// Original XS abort status; zero for an ordinary guest throw.
    pub oracle_exit_status: i32,
    /// The scripts (the harness setup) that ran before `source` in the same
    /// realm on both engines, in order; empty for a standalone run. A
    /// re-framed replay of `source` ([`ironhorse_eval_goal_error_after`]) must
    /// run them first, or it fails on the missing harness instead of on the
    /// divergence it is meant to reproduce.
    pub setup: Vec<String>,
}

impl DualRun {
    /// The result-correctness gate — the ONLY success predicate this record
    /// offers. XS computation costs are advisory telemetry, never part of it.
    ///
    /// A shared abort agrees only when ironhorse aborted for a reason the
    /// oracle can share: a JS-level `Throw` whose rendered value matches. An
    /// `Unsupported` (opcode outside the subset) or `Decode`
    /// (truncated/invalid bytecode) halt means ironhorse bailed on bytecode it
    /// cannot model — the oracle "also aborting" (a parse error, a different
    /// throw) is not agreement and must never pass silently.
    ///
    /// (A historical `is_bit_exact` predicate additionally required
    /// `oracle_computrons == ironhorse_computrons`. It was removed
    /// deliberately: a harness-level concept that treats computron equality
    /// with the XS oracle as a success criterion re-seeds the retired
    /// XS-computron-parity framing — accuracy over parity,
    /// `designs/ironhorse-engine.md` § Metering. Do not reintroduce it.)
    pub fn observables_agree(&self) -> bool {
        match self.agreement {
            Agreement::BothComplete => self.result_agrees,
            Agreement::BothAbort => {
                matches!(self.ironhorse_halt, Halt::Throw { .. }) && self.error_agrees
            }
            _ => false,
        }
    }
}

/// Which compiler produces the bytecode `ironhorse-vm` executes in the
/// dual-run runner — the **pipeline seam** (stage-5 child 7). Stage 5's
/// byte-identity bar (`ironhorse-compile` == the XS oracle over the whole
/// conformance corpus) is accepted, so `Ironhorse` is now the **default**: the
/// default runner runs ironhorse's *own* bytecode and *own* symbols atom
/// (stage-6 child 1, design § roadmap row 5). `Oracle` survives only as a
/// selectable differential REFERENCE — the byte-identity/dual-run harnesses
/// that compare ironhorse against the exact XS-emitted bytes.
///
/// In either mode the oracle is still *consulted* for the **reference**
/// result/computrons the run is compared against; the selection only
/// decides whose *bytecode* ironhorse runs — its own, or the oracle's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Compiler {
    /// The differential XS oracle compiler (`xs_oracle::run`): the
    /// exact XS-emitted bytecode. No longer a default execution path — a
    /// selectable reference for the byte-identity/dual-run differentials
    /// only.
    Oracle,
    /// The pure-Rust `ironhorse-compile` pipeline (lexer → parser → scoper →
    /// coder), now the **default**. Post stage 5 its bytes AND its symbols
    /// atom equal the oracle's, so the seam no longer borrows the oracle's
    /// SYMB payload; a compile fold (parser/scoper reject or a coder panic)
    /// yields empty bytecode the runner treats as an ironhorse abort.
    #[default]
    Ironhorse,
}

/// Compile `source` to `(bytecode, symbols)` under the selected compiler,
/// given the oracle outcome already in hand (the reference). The ironhorse
/// path is total over the coder's panics (`catch_unwind`); a fold returns
/// empty bytecode, which `ironhorse-vm` decodes as an abort — the honest
/// "ironhorse could not run its own output here" signal, never a harness
/// panic. The seam the default now rides lives entirely here.
fn compile_for(
    compiler: Compiler,
    source: &str,
    oracle: &xs_oracle::OracleOutcome,
) -> (Vec<u8>, Vec<u8>, IronhorseCompile) {
    match compiler {
        Compiler::Oracle => (
            oracle.bytecode.clone(),
            oracle.symbols.clone(),
            IronhorseCompile::NotAttempted,
        ),
        Compiler::Ironhorse => {
            // Ironhorse emits BOTH halves now — its own bytecode and its own
            // SYMB atom (`compile_atoms`) — so the flipped default no longer
            // borrows the oracle's `symbols`. Byte-identity of that atom
            // against the oracle is a committed gate
            // (`compile_diff::symbols_diff_programs`, exercised by
            // `corpora_symbols_atom_byte_identity`).
            let compiled = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                ironhorse_compile::compile_atoms(source)
            }));
            match compiled {
                Ok(Ok((bytes, symbols))) => (bytes, symbols, IronhorseCompile::Accepted),
                // A structured reject. Empty bytecode -> ironhorse-vm aborts on
                // decode, mirroring "ironhorse rejected". Split on the error
                // *kind*: a real early error the front end implements is a
                // `Rejected` (countable as covered), but an `Unsupported` kind is
                // a refusal to parse an unported-but-valid construct — a compiler
                // coverage gap, never a covered early-error rejection.
                Ok(Err(e)) => {
                    let rendered = e.to_string();
                    let signal = match e.kind {
                        ironhorse_compile::ParseErrorKind::Lex(ironhorse_compile::LexError {
                            kind:
                                ironhorse_compile::LexErrorKind::RegExpBudgetExceeded
                                | ironhorse_compile::LexErrorKind::RegExpResourceLimit
                                | ironhorse_compile::LexErrorKind::RegExpHostAllocationFailed,
                            ..
                        }) => IronhorseCompile::Unsupported(rendered),
                        ironhorse_compile::parser::ParseErrorKind::Unsupported => {
                            IronhorseCompile::Unsupported(rendered)
                        }
                        _ => IronhorseCompile::Rejected(rendered),
                    };
                    (Vec::new(), Vec::new(), signal)
                }
                // ironhorse-compile PANICKED. Empty bytecode, and the panic
                // payload becomes an engine-fault label — distinct both from a
                // clean rejection (so a crash is never miscounted as a correct
                // SyntaxError) and from a structured `Unsupported` (so a fault
                // is never miscounted as honest missing coverage).
                Err(payload) => (
                    Vec::new(),
                    Vec::new(),
                    IronhorseCompile::Panicked(panic_message(payload.as_ref())),
                ),
            }
        }
    }
}

/// Best-effort render of a caught panic payload (the `dyn Any` behind the `Box`
/// from [`std::panic::catch_unwind`]) as a short one-line message, for a
/// compiler-gap label. Falls back to a generic string for a non-string payload.
fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    let msg = if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "panic".to_string()
    };
    // One line AND length-bounded — this becomes part of a report reason string
    // published into report.json/HTML, so a panic payload embedding a minified
    // source cannot land unbounded in the artifact.
    let line = msg.lines().next().unwrap_or("panic").trim();
    line.chars().take(200).collect()
}

/// Run one program on both engines and compare, using the default
/// compiler (now [`Compiler::Ironhorse`] — ironhorse runs its own bytecode, the
/// oracle stays the reference). Returns `None` only if the oracle machine
/// fails to start.
pub fn dual_run(source: &str) -> Option<DualRun> {
    dual_run_with(source, Compiler::default())
}

/// Run one program on both engines and compare, choosing which compiler
/// produces the bytecode ironhorse executes (the pipeline seam). Returns
/// `None` only if the oracle machine itself fails to start.
pub fn dual_run_with(source: &str, compiler: Compiler) -> Option<DualRun> {
    let oracle = xs_oracle::run(source)?;

    // The pipeline seam: the bytecode ironhorse runs comes from the selected
    // compiler. The default (oracle) path is the exact XS-emitted bytes;
    // the ironhorse path is `ironhorse-compile`'s own output.
    let (bytecode, symbols, compile) = compile_for(compiler, source, &oracle);

    // Pass the symbols atom so ironhorse relinks the program's intrinsic
    // references (`Object`, `Boolean`, the Error hierarchy, …) to its own
    // intrinsics by name — the XS compiler numbers those symbols
    // program-locally, so the id→name table is what makes `Boolean` mean the
    // native `Boolean` and not an undefined variable (design § fundamentals).
    // A clean early-error rejection by ironhorse-compile (`Rejected`) means the
    // source never runs: per the language, a program with an early SyntaxError
    // throws that SyntaxError before any evaluation, exactly as XS represents a
    // lexer-owned rejection with a small bytecode stub that throws. Running the
    // *empty* bytecode `compile_for` returns for a rejection would instead decode
    // past the end and surface a spurious `Halt::Decode` ("parse-or-decode"),
    // masking a correct, oracle-agreeing rejection (e.g. a RegExp literal whose
    // backreference is out of range). Present the rejection as the SyntaxError
    // throw it is, with the parser's message as XS reports it, so the
    // differential compares two rejections and their messages rather than a
    // crash.
    let ironhorse: RunOutcome = match &compile {
        IronhorseCompile::Rejected(_) => RunOutcome {
            meter_raw_this_run: 0,
            computrons_this_run: 0,
            dispatched_this_run: 0,
            completed: false,
            result: String::new(),
            coercion_error: None,
            host_render_halt: None,
            unhandled_rejection: None,
            computrons: 0,
            dispatched: 0,
            meter_raw: 0,
            halt: compile.rejection_throw(),
        },
        _ => run_program_with_symbols(&bytecode, &symbols),
    };

    Some(build_dual_run(
        source, oracle, ironhorse, compile, bytecode, symbols,
    ))
}

/// MULTI-CRANK differential mode (the wave-6 pattern-2 antidote): run
/// `sources` as SEQUENTIAL CRANKS on one machine per engine — XS keeps
/// one live machine across every crank (`xs_oracle::run_cranks`), and
/// ironhorse keeps one `Interp`, relinking each crank's oracle-emitted
/// bytecode (`relink_crank`, the managed-lifecycle path) — and compare
/// per crank. This is the harness's window onto CROSS-CRANK semantics
/// (state created by one crank observed by a later one), which
/// [`dual_run`] structurally cannot see: the class of divergence the
/// wave-6 analysis showed 1093 single-crank tests missed (an error
/// constructor's own `message` read by a LATER crank was its live
/// specimen).
///
/// Retained defining-crank bytecode extends the scope to function and
/// closure calls created by earlier cranks. Per-crank ironhorse
/// computrons are the RAW meter delta
/// across the crank (`meter_index`), matching the shim's per-crank
/// `meterIndex` reset. The run stops at the first crank where either
/// engine fails to complete (that crank's comparison is returned;
/// later sources are not run).
///
/// Returns `None` only if the oracle machine fails to start.
pub fn dual_run_cranks(sources: &[&str]) -> Option<Vec<DualRun>> {
    let oracle_outcomes = xs_oracle::run_cranks(sources)?;
    let mut interp: Option<ironhorse_vm::Interp> = None;
    let mut out = Vec::new();
    for (source, oracle) in sources.iter().zip(oracle_outcomes) {
        let bytecode = oracle.bytecode.clone();
        let names = ironhorse_vm::parse_symbols(&oracle.symbols);
        let mut ironhorse = if bytecode.is_empty() {
            // The oracle did not emit this crank (a parse failure, or a
            // prior crank aborted the run): present ironhorse's side as
            // the same non-run.
            RunOutcome {
                meter_raw_this_run: 0,
                computrons_this_run: 0,
                dispatched_this_run: 0,
                completed: false,
                result: String::new(),
                coercion_error: None,
                host_render_halt: None,
                unhandled_rejection: interp.as_ref().and_then(|m| m.unhandled_rejection()),
                computrons: 0,
                dispatched: 0,
                meter_raw: 0,
                halt: ironhorse_vm::Halt::synthetic_throw("SyntaxError"),
            }
        } else {
            match interp.as_mut() {
                None => {
                    let mut m = interp_with_source_bridge(&names);
                    let o = m.run(&bytecode).host_coerced();
                    interp = Some(m);
                    o
                }
                Some(m) => match m.relink_crank(&bytecode, &names) {
                    Ok(relinked) => m.run(&relinked).host_coerced(),
                    Err(e) => RunOutcome {
                        meter_raw_this_run: 0,
                        computrons_this_run: 0,
                        dispatched_this_run: 0,
                        completed: false,
                        result: String::new(),
                        coercion_error: None,
                        host_render_halt: None,
                        unhandled_rejection: m.unhandled_rejection(),
                        computrons: 0,
                        dispatched: 0,
                        meter_raw: 0,
                        halt: ironhorse_vm::Halt::Decode(ironhorse_vm::DecodeError::Relink(e)),
                    },
                },
            }
        };
        ironhorse.computrons = ironhorse.computrons_this_run;
        ironhorse.meter_raw = ironhorse.meter_raw_this_run;
        ironhorse.dispatched = ironhorse.dispatched_this_run;
        let stop = !(oracle.completed && ironhorse.completed);
        let symbols = oracle.symbols.clone();
        out.push(build_dual_run(
            source,
            oracle,
            ironhorse,
            IronhorseCompile::NotAttempted,
            bytecode,
            symbols,
        ));
        if stop {
            break;
        }
    }
    Some(out)
}

/// Run separately compiled scripts in one realm with one final microtask
/// checkpoint. Every script uses IronHorse's own compiler; the oracle supplies
/// independent execution and compile evidence. The sequence stops when either
/// engine refuses a phase. Callers must check its length before attributing an
/// early setup error to the final subject (especially for negative tests).
/// `signal_name` optionally reads an async completion latch from each phase.
pub fn dual_run_scripts(sources: &[&str], signal_name: Option<&str>) -> Option<Vec<AsyncDualRun>> {
    dual_run_scripts_checkpoint(sources, signal_name, true)
}

pub(crate) fn dual_run_scripts_checkpoint(
    sources: &[&str],
    signal_name: Option<&str>,
    checkpoint: bool,
) -> Option<Vec<AsyncDualRun>> {
    let oracles = xs_oracle::run_scripts_with_checkpoint(sources, checkpoint)?;
    let mut interp = interp_with_source_bridge(&[]);
    let mut result = Vec::new();
    for (i, (source, oracle)) in sources.iter().zip(oracles).enumerate() {
        let (bytecode, symbols, compile) = compile_for(Compiler::default(), source, &oracle);
        let mut run = run_compiled_script(
            &mut interp,
            &bytecode,
            &symbols,
            &compile,
            checkpoint && i + 1 == sources.len(),
        );
        run.computrons = run.computrons_this_run;
        run.meter_raw = run.meter_raw_this_run;
        run.dispatched = run.dispatched_this_run;
        let stop = !oracle.completed || !run.completed;
        let oracle_signal = signal_name.and(oracle.async_signal.clone());
        let mut run = build_dual_run(source, oracle, run, compile, bytecode, symbols);
        run.setup = sources[..i].iter().map(|setup| setup.to_string()).collect();
        result.push(AsyncDualRun {
            ironhorse_signal: signal_name.and_then(|name| interp.global_string(name)),
            ironhorse_unhandled_rejection: interp.has_unhandled_rejection(),
            oracle_signal,
            run,
        });
        if stop {
            break;
        }
    }
    Some(result)
}

/// Relink independently compiled source into a retained interpreter. Compilation
/// rejection remains an early SyntaxError, never execution of empty bytecode.
fn run_compiled_script(
    interp: &mut ironhorse_vm::Interp,
    bytecode: &[u8],
    symbols: &[u8],
    compile: &IronhorseCompile,
    pump_jobs: bool,
) -> RunOutcome {
    let halt = if matches!(compile, IronhorseCompile::Rejected(_)) {
        compile.rejection_throw()
    } else {
        let names = ironhorse_vm::parse_symbols(symbols);
        match interp.relink_crank(bytecode, &names) {
            Ok(code) => {
                return if pump_jobs {
                    // The SUBJECT case: an escaping thrown value is rendered by
                    // running the guest's `toString`, because the oracle side of
                    // this comparison is `xs_shim.c`'s `endor_error_from_exception`
                    // doing exactly that. The engine's ordinary boundary stays
                    // guest-free and keeps its meter- and heap-ceiling guarantees.
                    interp.run_rendering_throws_in_guest(&code).host_coerced()
                } else {
                    // Setup sources end in undefined, so coercion cannot invoke
                    // a guest callback between setup and the subject.
                    interp
                        .run_script_shared(std::rc::Rc::from(code))
                        .host_coerced()
                };
            }
            Err(error) => Halt::Decode(ironhorse_vm::DecodeError::Relink(error)),
        }
    };
    RunOutcome {
        meter_raw_this_run: 0,
        computrons_this_run: 0,
        dispatched_this_run: 0,
        completed: false,
        result: String::new(),
        coercion_error: None,
        host_render_halt: None,
        unhandled_rejection: interp.unhandled_rejection(),
        computrons: 0,
        dispatched: 0,
        meter_raw: 0,
        halt,
    }
}

/// Execute setup with the native compiler before another Script or Module,
/// retaining pending jobs for the subject's final checkpoint.
pub(crate) fn run_setup(interp: &mut ironhorse_vm::Interp, setup: &str) -> RunOutcome {
    let compiled = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        ironhorse_compile::compile_atoms(setup)
    }));
    match compiled {
        Ok(Ok((code, names))) => {
            run_compiled_script(interp, &code, &names, &IronhorseCompile::Accepted, false)
        }
        _ => run_compiled_script(
            interp,
            &[],
            &[],
            &IronhorseCompile::Rejected("setup compilation failed".into()),
            false,
        ),
    }
}

/// Run the same setup/subject phases without an oracle for timeout attribution.
/// `Ok` carries the subject's halt; `Err` the setup's, when setup did not
/// complete and the subject never ran.
pub(crate) fn ironhorse_only_scripts(setup: &str, source: &str) -> Result<Halt, Halt> {
    let mut interp = interp_with_source_bridge(&[]);
    let setup_result = run_setup(&mut interp, setup);
    if !setup_result.completed {
        return Err(setup_result.halt);
    }
    Ok(
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            ironhorse_compile::compile_atoms(source)
        })) {
            Ok(Ok((code, names))) => {
                run_compiled_script(
                    &mut interp,
                    &code,
                    &names,
                    &IronhorseCompile::Accepted,
                    true,
                )
                .halt
            }
            _ => Halt::Decode(ironhorse_vm::DecodeError::MissingBytecode),
        },
    )
}

/// Assemble a [`DualRun`] record from an oracle outcome and ironhorse's run of
/// (the compiler-selected) `bytecode`, computing the four-valued agreement plus
/// the result/computron/error comparisons. Shared by [`dual_run_with`] and
/// [`dual_run_async`], which differ only in whether they retain ironhorse's
/// interpreter afterward to read the async completion latch.
fn build_dual_run(
    source: &str,
    oracle: xs_oracle::OracleOutcome,
    ironhorse: RunOutcome,
    ironhorse_compile: IronhorseCompile,
    bytecode: Vec<u8>,
    symbols: Vec<u8>,
) -> DualRun {
    let agreement = match (oracle.completed, ironhorse.completed) {
        (true, true) => Agreement::BothComplete,
        (false, false) => Agreement::BothAbort,
        (false, true) => Agreement::IronhorseOnlyComplete,
        (true, false) => Agreement::OracleOnlyComplete,
    };

    // The oracle's own parse signal: XS emitted bytecode iff it parsed AND
    // coded the source. Captured before `oracle` is consumed below.
    let oracle_parsed = !oracle.bytecode.is_empty();

    let result_agrees =
        oracle.completed && ironhorse.completed && oracle.result == ironhorse.result;
    let computrons_agree =
        oracle.completed && ironhorse.completed && oracle.computrons == ironhorse.computrons;

    // ironhorse's thrown value string comes from a `Halt::Throw`; any other
    // halt yields no comparable error string.
    let ironhorse_error = match &ironhorse.halt {
        Halt::Throw { rendered, .. } => rendered.clone(),
        _ => String::new(),
    };
    // The thrown value agrees only on a shared abort where ironhorse threw a
    // JS-level exception (`Halt::Throw`): compare the oracle's
    // `String(exception)` against ironhorse's throw string.
    let error_agrees = !oracle.completed
        && !ironhorse.completed
        && matches!(ironhorse.halt, Halt::Throw { .. })
        && oracle.error == ironhorse_error;

    DualRun {
        source: source.to_string(),
        setup: Vec::new(),
        agreement,
        result_agrees,
        oracle_result: oracle.result,
        ironhorse_result: ironhorse.result,
        computrons_agree,
        oracle_computrons: oracle.computrons,
        ironhorse_computrons: ironhorse.computrons,
        error_agrees,
        oracle_error: oracle.error,
        ironhorse_error,
        oracle_meter_raw: oracle.meter_raw as u64,
        ironhorse_meter_raw: ironhorse.meter_raw,
        ironhorse_dispatched: ironhorse.dispatched,
        ironhorse_halt: ironhorse.halt,
        ironhorse_compile,
        bytecode,
        symbols,
        oracle_parsed,
        oracle_exit_status: oracle.exit_status,
    }
}

/// A dual-run that also retains the ironhorse-side async observations an
/// `async`-flagged test262 case needs (design § Part 2, the async row): the
/// `$DONE` completion sentinel a pure-JS async prelude records into a global,
/// and the unhandled-rejection latch mirroring XS's `the->rejection`. The
/// oracle shim already drains the promise job queue (`fxRunPromiseJobs`), and
/// ironhorse's [`ironhorse_vm::Interp::run`] drains its own (the stage-3b
/// promise pump), so the observable agreement in `run` covers the oracle's
/// whole execution *including* the microtask drain — the gate the async
/// verdict layers on top of. (Computron counts from the two engines remain
/// advisory telemetry here as everywhere; they gate nothing.)
#[derive(Debug, Clone)]
pub struct AsyncDualRun {
    pub run: DualRun,
    /// The ironhorse async completion sentinel (`$DONE`'s outcome as the async
    /// prelude records it), rendered `String()`; `None` if the program never
    /// signaled (the did-not-run latch — `$DONE` was never called).
    pub ironhorse_signal: Option<String>,
    /// ironhorse saw a promise settle rejected that nothing ever observed
    /// (`the->rejection`-equivalent).
    pub ironhorse_unhandled_rejection: bool,
    /// The oracle's own completion sentinel, read after its final microtask
    /// checkpoint ([`xs_oracle::OracleOutcome::async_signal`]); `None` when
    /// it never signaled or the run took a path that does not read it.
    pub oracle_signal: Option<String>,
}

/// Run one async-harness `source` on both engines and, keeping ironhorse's
/// interpreter past the run, read the `$DONE` completion sentinel out of the
/// global named `signal_name` plus the unhandled-rejection latch. Uses the
/// default compiler ([`Compiler::Ironhorse`]) like [`dual_run`]; returns
/// `None` only if the oracle machine itself fails to start.
pub fn dual_run_async(source: &str, signal_name: &str) -> Option<AsyncDualRun> {
    let oracle = xs_oracle::run(source)?;
    let (bytecode, symbols, compile) = compile_for(Compiler::default(), source, &oracle);

    // Mirror `run_program_with_symbols`, but retain the interpreter so the
    // async completion latch can be read after the job drain.
    let names = ironhorse_vm::parse_symbols(&symbols);
    let mut interp = interp_with_source_bridge(&names);
    let ironhorse: RunOutcome = interp.run(&bytecode).host_coerced();

    let ironhorse_signal = interp.global_string(signal_name);
    let ironhorse_unhandled_rejection = interp.has_unhandled_rejection();

    Some(AsyncDualRun {
        run: build_dual_run(source, oracle, ironhorse, compile, bytecode, symbols),
        ironhorse_signal,
        ironhorse_unhandled_rejection,
        // The single-source oracle run does not read the latch.
        oracle_signal: None,
    })
}

/// Run `source` on ironhorse ALONE — its own front end
/// ([`ironhorse_compile`]) then [`ironhorse_vm`], with **no oracle**.
///
/// The per-case wall-clock bound ([`crate::xst`] § the dispatch bound) runs
/// [`dual_run`] — the oracle AND ironhorse — on one thread, so a timeout there
/// does not say *which* engine failed to terminate. Re-running ironhorse alone
/// under the same bound attributes it: if ironhorse terminates on its own, the
/// non-termination was the **oracle's** (a host / infrastructure non-result the
/// differential cannot cover), not an ironhorse dispatch loop. A compiler
/// reject or coder panic yields no bytecode — itself a prompt terminal outcome
/// — so this returns quickly for every case except a genuine ironhorse VM
/// dispatch cycle, which never returns (the caller's wall-clock join bounds
/// that). Metering-neutral: it shares no engine state with any other run.
pub fn ironhorse_only_run(source: &str) -> Halt {
    let compiled = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        ironhorse_compile::compile_atoms(source)
    }));
    let (bytecode, symbols) = match compiled {
        Ok(Ok((b, s))) => (b, s),
        // A structured reject or a coder panic: ironhorse produced no bytecode,
        // a terminal (non-hanging) outcome — ironhorse did not fail to
        // terminate, so the hang, if any, was not on the ironhorse side.
        _ => return Halt::Decode(ironhorse_vm::DecodeError::MissingBytecode),
    };
    let names = ironhorse_vm::parse_symbols(&symbols);
    interp_with_source_bridge(&names)
        .run(&bytecode)
        .host_coerced()
        .halt
}

/// Run `source` on ironhorse under the **oracle's own framing** and return the
/// thrown value's string, or `None` if it completed, halted without a
/// JavaScript throw, or did not compile.
///
/// The `xs-oracle` shim compiles *and runs* every source with the `eval`
/// builtin's flags (`fxParseScript(..., mxProgramFlag | mxEvalFlag)`), so
/// reproducing it takes both halves:
///
/// * the **eval goal** at compile time
///   ([`ironhorse_compile::compile_with`]) — a strict program's top-level
///   `var`/function declarations stay frame locals rather than hoisting;
/// * eval **declaration-instantiation** at run time
///   ([`ironhorse_vm::Interp::set_eval_program_framing`]) — a global binding
///   the program does create is configurable (`D = true`), as an eval's is.
///
/// This is the attribution primitive for the places ironhorse deliberately
/// diverges from the oracle (README § "Script goal vs. the oracle's eval
/// framing"). When re-framing the source as the oracle frames it reproduces
/// the oracle's abort, the divergence is *demonstrably* the goal framing and
/// nothing else — the differential can name it instead of inferring it from
/// the source's shape. The caller decides how closely the two aborts must
/// agree (`xst::reframed_abort_matches`).
pub fn ironhorse_eval_goal_error(source: &str) -> Option<String> {
    ironhorse_eval_goal_error_after(&[], source)
}

/// [`ironhorse_eval_goal_error`] for a `source` that ran after `setup` (the
/// harness scripts) in one realm, as [`dual_run_scripts`] runs a test262
/// case. The setup runs first under its ordinary Script framing, exactly as
/// the differential ran it; only `source` is re-framed. The thrown value is
/// rendered through the guest's `toString`, as the oracle renders its abort,
/// so a harness `Test262Error` compares by its message.
pub fn ironhorse_eval_goal_error_after(setup: &[String], source: &str) -> Option<String> {
    let compiled = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        ironhorse_compile::compile_atoms_with(source, false)
    }));
    let (bytecode, symbols) = match compiled {
        Ok(Ok((b, s))) => (b, s),
        _ => return None,
    };
    let names = ironhorse_vm::parse_symbols(&symbols);
    if setup.is_empty() {
        let mut interp = interp_with_source_bridge(&names);
        interp.set_eval_program_framing(true);
        return match interp.run(&bytecode).halt {
            Halt::Throw { rendered, .. } => Some(rendered),
            _ => None,
        };
    }
    let mut interp = interp_with_source_bridge(&[]);
    for script in setup {
        if !run_setup(&mut interp, script).completed {
            return None;
        }
    }
    interp.set_eval_program_framing(true);
    let code = interp.relink_crank(&bytecode, &names).ok()?;
    match interp.run_rendering_throws_in_guest(&code).host_coerced() {
        RunOutcome {
            halt: Halt::Throw { rendered, .. },
            ..
        } => Some(rendered),
        _ => None,
    }
}

/// Parse a corpus file: one program per non-empty, non-`//` line. Keeping
/// entries to a single line keeps the completion value (the last expression)
/// unambiguous. The per-stage `stage*_corpus()` accessors this once fed
/// retired with the corpus → test262 case conversion (design § Part 1); the
/// function survives because the `corpus-to-262` converter still reads the
/// `corpora/*.js` lines through it during a re-generation.
pub fn parse_corpus(text: &str) -> Vec<String> {
    text.lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty() && !l.starts_with("//"))
        .map(|l| l.to_string())
        .collect()
}

/// The **committed** daemon boot-bundle sources the endor daemon evaluates
/// during its bootstrap (design `daemon-endor-architecture.md` § Unified
/// runner, steps 6–7; § Embedded JS bundles). Returned as `(label, source)`
/// pairs so the stage-4 boot-bundle bar can dual-run each against the pin.
///
/// **Provenance.** These two files are the checked-in sources embedded via
/// `include_str!` by `rust/endo/xsnap/src/lib.rs` (`POLYFILLS`,
/// `HOST_ALIASES`) — read here verbatim from the same paths, so the bar runs
/// the *actual* bytes the daemon boots, not a copy that could drift. The
/// third boot step — **`ses_boot.js`** — is **not committed**: it is a 70 KB
/// build artifact `yarn bundle:xs` generates into `src/ses_boot.js` via
/// `@endo/compartment-mapper`'s `makeBundle`, absent in a fresh checkout.
/// Despite its name it carries no `lockdown` and is not the SES shim: it is
/// `@endo/harden` + `@endo/env-options` + `@endo/eventual-send` + the daemon's
/// boot file, whose only `globalThis` write is `HandledPromise`
/// (`packages/daemon/src/bus-worker-xs-ses-boot.js:16`). Because it is
/// generated rather than committed it is not dual-run *here*; the integration
/// test `tests/stage4_ses_boot.rs` covers it in the CI lane that bundles.
/// `host_aliases.js` is a self-contained `globalThis` IIFE
/// that aliases only host functions that exist, so with no host powers
/// registered it completes to `undefined` — safe to dual-run in the engine.
pub fn daemon_boot_bundle_sources() -> Vec<(&'static str, String)> {
    // Relative to this file (`rust/engine/ironhorse-262/src/lib.rs`): up three to
    // `rust/`, then into the daemon crate's committed bundle sources.
    const POLYFILLS: &str = include_str!("../../../endo/xsnap/src/polyfills.js");
    const HOST_ALIASES: &str = include_str!("../../../endo/xsnap/src/host_aliases.js");
    vec![
        ("polyfills.js", POLYFILLS.to_string()),
        ("host_aliases.js", HOST_ALIASES.to_string()),
        // The boot prefix as the daemon evaluates it: polyfills, then the
        // host-alias shim, then a trailing sentinel so the completion value
        // is defined.
        (
            "boot-prefix (polyfills → host_aliases)",
            format!("{POLYFILLS}\n{HOST_ALIASES}\ntrue"),
        ),
    ]
}

/// One boot-bundle program's dual-run verdict, bucketed for the stage-4
/// boot-bundle bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BootVerdict {
    /// ironhorse ran the bundle end-to-end and agreed with the pin's completion
    /// value (the bar's green terminal state — reached once the ledgered
    /// engine gaps below land).
    Agrees,
    /// ironhorse honestly aborted with a self-named halt before diverging: the
    /// bundle references an engine surface ironhorse does not yet model. Carries
    /// the ledgered gap key. This is the doctrine's honest named skip — never
    /// a wrong value — and the current expected state of the committed
    /// bundle.
    NamedGap(String),
    /// ironhorse produced a WRONG value, or accepted a program the pin rejected:
    /// a real divergence the bar forbids. Carries a human detail string.
    Divergent(String),
}

/// Dual-run one boot-bundle source against the pin and bucket it. The gap key
/// on an honest abort is derived from ironhorse's self-named halt so a new
/// blocker names itself rather than hiding.
pub fn boot_bundle_verdict(source: &str) -> BootVerdict {
    let r = match dual_run(source) {
        Some(r) => r,
        None => return BootVerdict::NamedGap("oracle-machine-error".into()),
    };
    boot_run_verdict(&r)
}

fn boot_run_verdict(r: &DualRun) -> BootVerdict {
    // The halt is judged before the agreement shape, as in every other
    // instrument: the engine reporting its own state as wrong, or declining
    // with a label it never registered, is a divergence whatever the pin did
    // — never a gap the ledger can wait on, and never excused by the pin's
    // own unrelated abort.
    match &r.ironhorse_halt {
        Halt::Panic(ironhorse_vm::PanicKind::EngineFault { message, .. }) => {
            return BootVerdict::Divergent(format!("engine-fault:{message}"));
        }
        Halt::EngineInvariant(label) => {
            return BootVerdict::Divergent(format!(
                "ironhorse violated an engine invariant: {label} (pin completed={})",
                xst::oracle_completed(r.agreement)
            ))
        }
        Halt::NotImplemented(op) if !xst::is_skip_eligible_label(op) => {
            return BootVerdict::Divergent(format!(
                "ironhorse declined with an unregistered label: {op} (pin completed={})",
                xst::oracle_completed(r.agreement)
            ))
        }
        Halt::Refused(label) if !ironhorse_vm::halt_labels::is_refused_label(label) => {
            return BootVerdict::Divergent(format!(
                "unregistered or misclassified refusal: {label}"
            ));
        }
        Halt::Refused(_) => return BootVerdict::NamedGap(boot_gap_key(r)),
        _ => {}
    }
    match r.agreement {
        Agreement::BothComplete => {
            if r.result_agrees {
                BootVerdict::Agrees
            } else {
                BootVerdict::Divergent(format!(
                    "ironhorse completed with a WRONG value: oracle={:?} ironhorse={:?}",
                    r.oracle_result, r.ironhorse_result
                ))
            }
        }
        // Both threw: a shared abort is not a boot divergence (the pin itself
        // rejects the program), reported as the pin's reason.
        Agreement::BothAbort => BootVerdict::NamedGap(format!("both-abort:{}", r.oracle_error)),
        // ironhorse honestly aborted where the pin completed: the bundle hit an
        // engine surface ironhorse does not model. Name the gap from the halt.
        Agreement::OracleOnlyComplete => BootVerdict::NamedGap(boot_gap_key(r)),
        // ironhorse completed a program the pin rejected: over-acceptance.
        Agreement::IronhorseOnlyComplete => BootVerdict::Divergent(format!(
            "ironhorse completed a program the pin rejected: ironhorse={:?} pin aborted={:?}",
            r.ironhorse_result, r.oracle_error
        )),
    }
}

/// Map an honest ironhorse abort on a boot-bundle program to a stable, ledgered
/// gap key (design's staged-roadmap follow-ups). An `Unsupported(op)` halt
/// self-names by opcode; a `Throw` on an unbound global names the missing
/// intrinsic; anything else carries its halt verbatim.
fn boot_gap_key(r: &DualRun) -> String {
    match &r.ironhorse_halt {
        Halt::NotImplemented(op) => format!("boot:unsupported:{op}"),
        Halt::Refused(label) => format!("boot:refused:{label}"),
        Halt::Throw { rendered, .. } if rendered.contains("undefined variable") => {
            // Historical stage-4 gap: before stage-7 child 1 the committed
            // bundle's first statement (`globalThis`) had no live global-object
            // binding and every bundle stopped here. That binding has since
            // landed, so this key is retained only as the stable ledger name
            // for that (now-closed) gap; a bundle no longer reaches it.
            "boot:no-globalThis-global-object-binding".to_string()
        }
        Halt::Throw { rendered, .. } => format!("boot:throw:{rendered}"),
        other => format!("boot:halt:{other:?}"),
    }
}

/// One program's compartment differential record: the oracle result and
/// the result each of two compartments over one shared-intrinsics machine
/// produced when it evaluated the oracle's exact bytecode.
#[derive(Debug, Clone)]
pub struct CompartmentDualRun {
    pub source: String,
    /// The oracle completed normally.
    pub oracle_completed: bool,
    pub oracle_result: String,
    /// Both compartments completed normally.
    pub both_completed: bool,
    /// Compartment A's completion value string.
    pub a_result: String,
    /// Compartment B's completion value string.
    pub b_result: String,
    /// The two compartments held the same machine intrinsics marker
    /// (`Rc::ptr_eq`). Marker identity only: each evaluation links the
    /// intrinsics into a fresh `Interp`, so no intrinsic *object* is
    /// shared — see `ironhorse_vm::compartment`'s realm decision.
    pub shared_intrinsics: bool,
    /// Compartment A's computrons, retained beside the oracle's as advisory
    /// calibration telemetry (XS-computron parity is a non-goal; nothing
    /// gates on these).
    pub a_computrons: u64,
    pub oracle_computrons: u64,
    pub a_halt: ironhorse_vm::Halt,
}

impl CompartmentDualRun {
    /// RESULT agreement (the compartment acceptance bar): the oracle and
    /// BOTH compartments completed with the same completion value, on
    /// one machine. A completion mismatch or a cross-compartment
    /// disagreement is a divergence, never a silent pass.
    pub fn result_agrees(&self) -> bool {
        self.oracle_completed
            && self.both_completed
            && self.shared_intrinsics
            && self.a_result == self.oracle_result
            && self.b_result == self.oracle_result
    }
}

/// Evaluate `source` in two compartments on one machine and compare
/// against the oracle reference. Post stage-6 flip
/// the bytecode/symbols the compartments evaluate come from the **default
/// (ironhorse) compiler** — this was the review ledger's standing residual
/// ("the ironhorse-vm compartment evaluate path still oracle-compiles"), a
/// default execution path that must run ironhorse's own output, not the
/// oracle's. The oracle is still *run* to supply the reference
/// result/computrons the compartments are checked against. Returns `None`
/// only if the oracle machine itself fails to start.
pub fn compartment_dual_run(source: &str) -> Option<CompartmentDualRun> {
    use ironhorse_vm::Machine;

    let oracle = xs_oracle::run(source)?;
    // The compartments run ironhorse's OWN bytecode + symbols (the flipped
    // default), never the oracle's; the oracle stays the reference.
    let (bytecode, symbols, _compile) = compile_for(Compiler::default(), source, &oracle);
    let machine = Machine::new();
    let a = machine.new_compartment();
    let b = machine.new_compartment();
    let shared_intrinsics = std::rc::Rc::ptr_eq(a.intrinsics(), b.intrinsics());

    // Compared against the oracle, so in the harness's shape: the shim's
    // post-run `String(result)` makes an uncoercible completion an abort.
    let ra = a.evaluate_with_symbols(&bytecode, &symbols).host_coerced();
    let rb = b.evaluate_with_symbols(&bytecode, &symbols).host_coerced();

    Some(CompartmentDualRun {
        source: source.to_string(),
        oracle_completed: oracle.completed,
        oracle_result: oracle.result,
        both_completed: ra.completed && rb.completed,
        a_result: ra.result,
        b_result: rb.result,
        shared_intrinsics,
        a_computrons: ra.computrons,
        oracle_computrons: oracle.computrons,
        a_halt: ra.halt,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ironhorse_only_run_terminates_on_the_const_for_hang_source() {
        // The three `*-invalid-assignment-next-expression-for.js` cases hang the
        // ORACLE (XS itself loops forever on `for (const i=0; i<1; i++){}`), not
        // ironhorse. `ironhorse_only_run` is the attribution probe: ironhorse
        // must reach a terminal `Halt` on its own — if this test hangs, the
        // premise (ironhorse terminates alone) is false. No oracle involved.
        let halt = ironhorse_only_run("for (const i = 0; i < 1; i++) {}");
        assert!(
            !matches!(halt, Halt::StepLimit(_)),
            "ironhorse should terminate naturally, not by a step ceiling: {halt:?}"
        );
        // A compiler reject/panic is also terminal (empty bytecode → decode).
        let rejected = ironhorse_only_run("for (const {");
        assert!(matches!(
            rejected,
            Halt::Decode(_) | Halt::Return | Halt::Throw { .. }
        ));
    }

    #[test]
    fn compiler_seam_endor_matches_oracle_on_byte_identical_programs() {
        // The pipeline seam (stage-5 child 7): running the dual-run through
        // the `Ironhorse` compiler must, on programs whose ironhorse bytecode is
        // byte-identical to the oracle's, execute the *same* bytecode and
        // reach the *same* agreement/result as the default `Oracle` path.
        // This proves the seam actually flips compilers and the ironhorse path
        // runs ironhorse's own output — not a no-op that always uses the oracle.
        let programs = [
            "1 + 2 * 3",
            "if (1) { 2 } else { 3 }",
            "(function(a){ return a + 1 })(4)",
            // Each static block is its own BODY scope, as in XS.
            "class A { static { let y = 1; } static { let y = 2; } } 0",
            "var r = []; class B { static { var x = 1; r.push(x); } static { const x = 2; r.push(x); } } r.join()",
        ];
        for src in programs {
            let oracle = dual_run_with(src, Compiler::Oracle).expect("oracle runs");
            let ironhorse = dual_run_with(src, Compiler::Ironhorse).expect("oracle reference runs");
            // The ironhorse path compiled with ironhorse-compile; its bytes must
            // equal the oracle's (the byte-identity bar) for these programs.
            assert_eq!(
                oracle.bytecode, ironhorse.bytecode,
                "seam: ironhorse-compile bytes must match the oracle's for {src:?}"
            );
            assert_eq!(
                oracle.agreement, ironhorse.agreement,
                "seam: same agreement via either compiler for {src:?}"
            );
            assert_eq!(
                oracle.ironhorse_result, ironhorse.ironhorse_result,
                "seam: same ironhorse result via either compiler for {src:?}"
            );
        }
    }

    #[test]
    fn compiler_seam_endor_fold_is_a_clean_abort_not_a_panic() {
        // A construct the coder folds on must, through the `Ironhorse` seam,
        // produce empty bytecode that ironhorse-vm treats as an abort — never a
        // harness panic. Static blocks no longer fold (each is its own BODY
        // scope), so this uses the coder's own early-error report, which takes
        // the same empty-bytecode path.
        let src = "({ a = 1 });";
        let ironhorse = dual_run_with(src, Compiler::Ironhorse).expect("oracle reference runs");
        assert!(
            ironhorse.bytecode.is_empty(),
            "an ironhorse coder fold must yield empty bytecode via the seam"
        );
        assert_ne!(
            ironhorse.agreement,
            Agreement::BothComplete,
            "an empty-bytecode ironhorse run must not spuriously complete like the oracle"
        );
    }

    #[test]
    fn compiler_seam_accepts_static_blocks_with_lexical_declarations() {
        // This used to be the seam's `Unsupported` fixture: a static block's
        // lexical declarations were a deferred coder fold. Each block is now
        // its own BODY scope, so the seam must report an acceptance, not a
        // refusal to parse an unported construct.
        let source = "class A { static { let y = 1; } }";
        let run = dual_run_with(source, Compiler::Ironhorse).expect("oracle reference runs");
        assert!(
            matches!(run.ironhorse_compile, IronhorseCompile::Accepted),
            "the production compiler seam must accept a static block: {:?}",
            run.ironhorse_compile
        );
    }

    #[test]
    fn compiler_seam_lone_surrogate_keys_are_covered() {
        for (source, expected) in [
            (
                r#"var o={"\uD800":1,"\uD801":2}; Object.keys(o).length"#,
                "2",
            ),
            (r#"var o={"\uD800":1}; o["\uD801"]"#, "undefined"),
            (
                r#"var o={"\uD800":1}; Object.keys(o)[0].charCodeAt(0)"#,
                "55296",
            ),
        ] {
            let run = dual_run_with(source, Compiler::Ironhorse).expect("oracle runs");
            assert_eq!(run.oracle_result, expected, "{source}");
            assert_eq!(run.agreement, Agreement::BothComplete, "{source}: {run:?}");
            assert_eq!(run.ironhorse_result, expected, "{source}");
        }
        use ironhorse_vm::SourceCompiler;
        assert!(IronhorseSourceCompiler
            .compile_source(r#"({"\uD800": 1})"#, false, u64::MAX, &mut |_| true)
            .is_ok());
    }

    /// js-04 helper: a source whose sloppy dual-run must agree with the XS
    /// oracle (BothComplete + observable agreement — a "covered" verdict).
    fn assert_covers_oracle(src: &str) {
        let r = dual_run(src).expect("oracle machine runs");
        assert_eq!(
            r.agreement,
            Agreement::BothComplete,
            "js-04: expected both engines to complete for {src:?} \
             (ironhorse_halt={:?}, ironhorse_result={:?})",
            r.ironhorse_halt,
            r.ironhorse_result,
        );
        assert!(
            r.result_agrees,
            "js-04: expected observable agreement for {src:?} \
             (oracle={:?} ironhorse={:?})",
            r.oracle_result, r.ironhorse_result,
        );
    }

    #[test]
    fn calling_a_non_callable_throws_a_catchable_type_error() {
        // ECMA-262 `Call` (7.3.14): invoking a non-callable is a *catchable*
        // TypeError, not an uncatchable host abort. Before js-04 the callee
        // gate raised `Halt::Throw("call: not a function")`, which `try`/`catch`
        // could not observe; now it raises a realm-correct `TypeError`.
        assert_covers_oracle(
            "var x = {}; var caught = false; \
             try { x(); } catch (e) { caught = e instanceof TypeError; } caught",
        );
        // The same gate fronts `new` on a non-constructable ordinary object.
        assert_covers_oracle(
            "var x = {}; var caught = false; \
             try { new x(); } catch (e) { caught = e instanceof TypeError; } caught",
        );
    }

    #[test]
    fn reading_an_unresolvable_reference_throws_a_catchable_reference_error() {
        // `GetValue` on an unresolvable Reference is a catchable ReferenceError
        // (6.2.5.5 → ResolveBinding). Before js-04 the `get_variable` miss
        // raised an uncatchable `Halt::Throw("get …: undefined variable")`.
        assert_covers_oracle(
            "var ok = false; \
             try { thisGlobalIsNotDefinedXYZ; } catch (e) { ok = e instanceof ReferenceError; } ok",
        );
    }

    #[test]
    fn to_instance_toobject_identity_null_typeerror_and_primitive_box() {
        // `XS_CODE_TO_INSTANCE` (ToObject, 7.1.18), emitted by object
        // destructuring (and the base-class constructor bind / `with`).
        // Object RHS → identity: the own property is read straight through.
        assert_covers_oracle("var { a } = { a: 5 }; a");
        // null / undefined RHS → catchable TypeError.
        assert_covers_oracle(
            "var ok = false; \
             try { var { b } = null; } catch (e) { ok = e instanceof TypeError; } ok",
        );
        assert_covers_oracle(
            "var ok = false; \
             try { var { c } = undefined; } catch (e) { ok = e instanceof TypeError; } ok",
        );
        // A base-class constructor bind (`TO_INSTANCE` on an already-object
        // constructor) also takes the identity arm — exercised end-to-end by
        // the boot-bundle ledger test, which now advances past `to_instance`.
        //
        // The boxed-primitive ToObject arm (string/number destructuring) is a
        // named `to_instance:primitive-box` skip, not covered here: the boxed
        // wrapper's exotic own properties are a later child's surface.
    }

    #[test]
    fn synchronous_iteration_uses_guest_protocol_and_closes_abruptly() {
        assert_covers_oracle(
            "var log = ''; var iterable = { \
               [Symbol.iterator]: function () { return this; }, \
               next: function () { log += 'n'; return { value: 1, done: false }; }, \
               return: function () { log += 'r'; return {}; } \
             }; var value; for (value of iterable) { log += value; break; } log",
        );
        // A lexical/destructuring head is reset to TDZ and initialized again
        // for every iteration (`RESET_LOCAL`), rather than retaining the
        // preceding iteration's value.
        assert_covers_oracle(
            "var values = []; for (let [value] of [[1], [2]]) { values.push(value); } \
             values.join(':')",
        );
    }

    #[test]
    fn generator_return_and_throw_resume_through_finally() {
        assert_covers_oracle(
            "var log = ''; function* g() { try { yield 1; } finally { log += 'f'; } } \
             var iterator = g(); iterator.next(); var result = iterator.return(9); \
             log + ':' + result.value + ':' + result.done",
        );
        assert_covers_oracle(
            "var log = ''; function* g() { try { yield 1; } catch (error) { log += error; } \
             finally { log += 'f'; } } var iterator = g(); iterator.next(); \
             var result = iterator.throw('x'); log + ':' + result.done",
        );
    }

    #[test]
    fn generator_yield_preserves_live_exception_handlers() {
        assert_covers_oracle(
            "function* g() { try { yield 1; throw 2; } catch (error) { yield error + 1; } } \
             var iterator = g(); iterator.next(); iterator.next().value",
        );
        assert_covers_oracle(
            "function* g() { return yield* [1, 2]; } var iterator = g(); \
             iterator.next().value + ':' + iterator.next().value + ':' + iterator.next(7).value",
        );
    }

    // A `DualRun` with the given agreement and ironhorse halt. For a
    // `Halt::Throw`, the oracle is modeled as throwing the same value (the
    // agreeing case), so `observables_agree` turns on the halt kind; a
    // non-`Throw` halt never agrees.
    fn abort_run(agreement: Agreement, ironhorse_halt: Halt) -> DualRun {
        let ironhorse_error = match &ironhorse_halt {
            Halt::Throw { rendered, .. } => rendered.clone(),
            _ => String::new(),
        };
        let error_agrees = matches!(ironhorse_halt, Halt::Throw { .. });
        DualRun {
            source: String::new(),
            setup: Vec::new(),
            agreement,
            result_agrees: false,
            oracle_result: String::new(),
            ironhorse_result: String::new(),
            computrons_agree: false,
            oracle_computrons: 0,
            ironhorse_computrons: 0,
            error_agrees,
            oracle_error: ironhorse_error.clone(),
            ironhorse_error,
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

    #[test]
    fn boot_engine_fault_is_never_a_named_gap() {
        for agreement in [
            Agreement::BothComplete,
            Agreement::BothAbort,
            Agreement::OracleOnlyComplete,
            Agreement::IronhorseOnlyComplete,
        ] {
            let run = abort_run(
                agreement,
                Halt::Panic(ironhorse_vm::PanicKind::EngineFault {
                    message: "synthetic defect".into(),
                    location: None,
                }),
            );
            assert!(
                matches!(boot_run_verdict(&run), BootVerdict::Divergent(detail) if detail == "engine-fault:synthetic defect")
            );
        }
    }

    #[test]
    fn boot_refusals_require_the_correct_registered_category() {
        for halt in [
            Halt::Refused("sneak:new-exemption"),
            Halt::Refused("eval:no-compiler"),
            Halt::NotImplemented("property-key:id-space-exhausted"),
        ] {
            let run = abort_run(Agreement::OracleOnlyComplete, halt);
            assert!(matches!(boot_run_verdict(&run), BootVerdict::Divergent(_)));
        }
        let run = abort_run(
            Agreement::OracleOnlyComplete,
            Halt::Refused("property-key:id-space-exhausted"),
        );
        assert_eq!(
            boot_run_verdict(&run),
            BootVerdict::NamedGap("boot:refused:property-key:id-space-exhausted".into())
        );
    }

    #[test]
    fn both_abort_agrees_only_when_endor_throws() {
        // A matching JS-level throw is a genuine shared abort.
        let throwing = abort_run(Agreement::BothAbort, Halt::synthetic_throw("boom"));
        assert!(
            throwing.observables_agree(),
            "BothAbort with a matching Throw agrees"
        );

        // An `Unsupported` bail is not agreement even if the oracle also
        // aborted (finding 3): it must never pass silently.
        let unsupported = abort_run(Agreement::BothAbort, Halt::NotImplemented("XS_CODE_CALL"));
        assert!(
            !unsupported.observables_agree(),
            "BothAbort with an Unsupported halt is not agreement"
        );

        // A `Decode` bail (truncated/invalid bytecode) is likewise not
        // agreement.
        let decode = abort_run(
            Agreement::BothAbort,
            Halt::Decode(ironhorse_vm::DecodeError::ProgramCounterOutOfBounds { pc: 0, len: 0 }),
        );
        assert!(
            !decode.observables_agree(),
            "BothAbort with a Decode halt is not agreement"
        );

        // Divergent thrown value: the oracle threw "8" where ironhorse
        // threw "boom".
        let mut wrong_value = throwing.clone();
        wrong_value.oracle_error = "8".into();
        wrong_value.error_agrees = false;
        assert!(
            !wrong_value.observables_agree(),
            "a divergent thrown value is not agreement"
        );
    }

    #[test]
    fn observable_agreement_ignores_computron_drift() {
        // The doctrine pin (accuracy over parity): a run whose observables
        // match is agreement REGARDLESS of how far the two engines' computron
        // counts drift apart. XS-computron parity is a non-goal, and no
        // harness predicate may treat computron equality with the oracle as a
        // success criterion. If a change makes this test fail, the myth has
        // regrown — remove the parity gate, do not adjust this test.
        let mut r = abort_run(Agreement::BothAbort, Halt::synthetic_throw("7"));
        r.oracle_computrons = 6;
        r.ironhorse_computrons = u64::MAX;
        r.computrons_agree = false;
        assert!(
            r.observables_agree(),
            "computron drift must not break shared-abort agreement"
        );

        let mut completed = abort_run(Agreement::BothComplete, Halt::Return);
        completed.result_agrees = true;
        completed.oracle_computrons = 1;
        completed.ironhorse_computrons = u64::MAX;
        completed.computrons_agree = false;
        assert!(
            completed.observables_agree(),
            "computron drift must not break completed-run agreement"
        );
    }

    // Arm a fresh ironhorse interpreter on the oracle's bytecode for `src`,
    // recording every computron value the meter host is consulted at and
    // whether the run was allowed to complete (`allow`) or refused at the
    // `refuse_at`-th consultation (1-based; 0 = never refuse). Returns
    // `(halt, completed, consulted_computrons)`.
    fn metered_run(
        src: &str,
        interval: u64,
        refuse_at: usize,
    ) -> (ironhorse_vm::Halt, bool, Vec<u64>) {
        use ironhorse_vm::Interp;
        use std::cell::RefCell;
        use std::rc::Rc;
        let oracle = xs_oracle::run(src).expect("oracle machine");
        let seen = Rc::new(RefCell::new(Vec::new()));
        let seen_cb = Rc::clone(&seen);
        let mut interp = Interp::new();
        interp.arm_meter(
            interval,
            Box::new(move |computrons| {
                let mut s = seen_cb.borrow_mut();
                s.push(computrons);
                refuse_at == 0 || s.len() < refuse_at
            }),
        );
        let out = interp.run(&oracle.bytecode);
        let consulted = seen.borrow().clone();
        (out.halt, out.completed, consulted)
    }

    #[test]
    fn no_meter_check_when_program_returns_to_c() {
        // A straight-line program (no backward branch, no call) has no
        // loop-closing point, so XS never checks the meter — its `return`
        // exits to the C caller unconditionally. An ironhorse armed to refuse
        // immediately therefore still *completes*: the host is never
        // consulted, proving the exit-to-C `return` carries no
        // `mxFirstCode` check (stage-2a review finding 1).
        let (halt, completed, consulted) = metered_run("1 + 2 * 3", 1, 1);
        assert_eq!(
            halt,
            ironhorse_vm::Halt::Return,
            "must complete: no check point"
        );
        assert!(completed);
        assert!(
            consulted.is_empty(),
            "the exit-to-C return must not check the meter"
        );
    }

    #[test]
    fn meter_checks_fire_at_call_entry_and_return_into_js() {
        // A single user-function call has exactly two `mxFirstCode` check
        // points: call entry (`run` installing the callee frame) and the
        // callee's `end` returning into the JS program frame. The
        // program's own final `return` (exit to C) does not check. So a
        // permissive armed run is consulted exactly twice and completes.
        let (halt, completed, consulted) = metered_run("(function(){return 1})()", 1, 0);
        assert_eq!(halt, ironhorse_vm::Halt::Return);
        assert!(completed);
        assert_eq!(
            consulted.len(),
            2,
            "call entry + return-into-JS check; the exit-to-C return does not check (got {:?})",
            consulted,
        );
    }

    #[test]
    fn armed_meter_aborts_at_call_entry_not_at_program_exit() {
        // Refusing at the first consultation (the call-entry `mxFirstCode`)
        // aborts the crank there — before the callee body's completion is
        // observed — rather than letting the program run to its exit-to-C
        // `return`. This is the abort-point determinism the check-placement
        // fix exists to guarantee.
        let (halt, completed, consulted) = metered_run("(function(){return 1})()", 1, 1);
        assert_eq!(
            halt,
            ironhorse_vm::Halt::MeterAbort,
            "must abort at the call-entry check"
        );
        assert!(
            !completed,
            "the call must not complete once refused at entry"
        );
        assert_eq!(
            consulted.len(),
            1,
            "aborts on the first (call-entry) consultation"
        );
    }

    #[test]
    fn armed_meter_aborts_at_backward_branch_in_a_loop() {
        // A loop's backward branch is a check point (as in stage 2a); a
        // function body containing a loop still aborts there under an armed
        // meter, never at the function's `end` exit or the program
        // `return`.
        let src = "var i=0; while(i<1000000){i=i+1} i";
        let (halt, completed, _consulted) = metered_run(src, 1, 3);
        assert_eq!(
            halt,
            ironhorse_vm::Halt::MeterAbort,
            "the backward branch must abort"
        );
        assert!(!completed);
    }

    #[test]
    fn uncaught_throw_has_shared_abort_semantics() {
        // Error rendering remains an oracle semantic gate. Runtime costs are
        // pinned independently, so XS cannot veto a cost-table recalibration.
        let r = dual_run("throw 7").expect("oracle");
        assert_eq!(r.agreement, Agreement::BothAbort);
        assert_eq!(r.ironhorse_error, "7");
        assert_eq!(r.oracle_error, "7");
        assert!(r.observables_agree());

        // A caught throw completes with the same observable result.
        let c = dual_run("try { throw 7 } catch (e) { e + 1 }").expect("oracle");
        assert_eq!(c.agreement, Agreement::BothComplete);
        assert_eq!(c.ironhorse_result, "8");
        assert!(c.observables_agree());
    }

    #[test]
    fn closure_mutation_persists_and_activations_do_not_alias() {
        // Behavioural spot-checks decoupled from metering: a counter
        // closure's cell mutates across calls, and two counters built from
        // separate activations of the same factory keep independent cells.
        let one = dual_run(
            "var mk=function(){var c=0; return function(){c=c+1; return c}}; var f=mk(); f(); f()",
        )
        .expect("oracle");
        assert_eq!(
            one.ironhorse_result, "2",
            "the shared cell mutates across calls"
        );
        assert_eq!(one.oracle_result, "2");

        let two = dual_run(
            "var mk=function(){var n=0; return function(){return n=n+1}}; var a=mk(),b=mk(); a(); a(); b()",
        )
        .expect("oracle");
        assert_eq!(two.ironhorse_result, "1", "b's cell is independent of a's");
        assert_eq!(two.oracle_result, "1");
    }

    #[test]
    fn bound_function_in_call_apply_position_agrees() {
        let programs = [
            "var b=function(v){return v;}.bind(null); b.call(null)",
            "var b=function(v){return 7;}.bind(null); b.apply(null,[])",
            "function s(a,b){return a+b} var b=s.bind(null,1); b.call(null,2)",
            "function s(a,b){return a+b} var b=s.bind(null,1); b.apply(null,[2])",
        ];
        for p in programs {
            let r = dual_run(p).expect("oracle machine available");
            assert_eq!(r.agreement, Agreement::BothComplete, "{p:?}");
            assert!(r.result_agrees, "{p:?}");
        }
    }

    #[test]
    fn stage4_daemon_boot_bundle_agrees_with_the_pin() {
        // The stage-4 closure boot-bundle bar (child 5/5; design
        // `daemon-endor-architecture.md` § Unified runner). Dual-run the
        // COMMITTED daemon boot-bundle sources (`polyfills.js`,
        // `host_aliases.js`, and the boot prefix as the daemon evaluates it)
        // against the pin. **Result agreement is the bar** — but the doctrine
        // (accuracy over parity) is what this test actually enforces: ironhorse
        // must NEVER complete a boot-bundle program with a wrong value or
        // accept one the pin rejects. Every program either agrees with the
        // pin or aborts with a SELF-NAMED halt.
        //
        // The computed-name intrinsic installation gap was the final named
        // stop in these committed sources. All three programs now complete
        // with the oracle result, while the verdict machinery remains the
        // regression guard against either a wrong completion or a newly
        // introduced self-named gap.
        let bundles = daemon_boot_bundle_sources();
        assert!(!bundles.is_empty(), "boot-bundle sources must be present");
        let mut divergences = Vec::new();
        let mut gaps = std::collections::BTreeMap::new();
        let mut agree = 0usize;
        for (label, src) in &bundles {
            match boot_bundle_verdict(src) {
                BootVerdict::Agrees => {
                    eprintln!("boot-bundle {label}: AGREES with the pin");
                    agree += 1;
                }
                BootVerdict::NamedGap(key) => {
                    eprintln!("boot-bundle {label}: named gap `{key}`");
                    *gaps.entry(key).or_insert(0usize) += 1;
                }
                BootVerdict::Divergent(detail) => {
                    divergences.push(format!("{label}: {detail}"));
                }
            }
        }
        eprintln!(
            "boot-bundle verdict: {}/{} agree; named gaps: {:?}",
            agree,
            bundles.len(),
            gaps
        );
        // (1) The bar: ironhorse never diverges on a boot-bundle program.
        assert!(
            divergences.is_empty(),
            "boot-bundle divergence(s) forbidden by the accuracy-over-parity doctrine: {divergences:?}"
        );
        // (2) Historical ledger anchors remain explicit so a regression gets
        // attributed to the surface that returned, rather than merely lowering
        // the aggregate agreement count.
        assert_eq!(
            gaps.get("boot:no-globalThis-global-object-binding")
                .copied(),
            None,
            "the `globalThis` global-object binding landed (stage-7 child 1); no committed \
             bundle should still stop at that gap, but got {gaps:?}"
        );
        assert_eq!(
            gaps.get("boot:unsupported:to_instance").copied(),
            None,
            "the `to_instance` (ToObject) surface landed (js-04); no committed bundle should \
             still stop at that gap, but got {gaps:?}"
        );
        assert_eq!(
            gaps.get("boot:unsupported:at").copied(),
            None,
            "computed default-key access now lands; no committed bundle should \
             stop at `at`, but got {gaps:?}"
        );
        assert!(
            gaps.is_empty(),
            "all committed boot bundles must now run end-to-end; got {gaps:?}"
        );
        assert_eq!(
            agree,
            bundles.len(),
            "every committed boot bundle must agree with the pin"
        );
    }

    #[test]
    fn compartments_isolate_their_own_globals_against_a_seeded_value() {
        // Global separation, differential against the oracle's notion of a
        // value: seed the SAME global id with a different value in each of
        // two compartments over one machine, evaluate the exact bytecode the
        // oracle emits for a program that reads that global, and confirm each
        // compartment renders ITS OWN binding — matching the oracle's
        // `String()` of that value, and diverging between the compartments.
        use ironhorse_vm::{Machine, Slot};

        // The oracle compiles `x` (a lone global reference) to the read-global
        // bytecode; we seed `x`'s program-local id per compartment. Two
        // literals whose `String()` the oracle certifies:
        let one = xs_oracle::run("String(11)").expect("oracle");
        let two = xs_oracle::run("String(22)").expect("oracle");
        assert_eq!(one.result, "11");
        assert_eq!(two.result, "22");

        // The read-global program addresses the global by its symbol id; we
        // reuse the compartment unit-test shape via the public seam.
        let read_x = {
            use ironhorse_vm::Opcode;
            let [lo, hi] = 7u16.to_le_bytes();
            vec![
                Opcode::XS_CODE_EVAL_REFERENCE as u8,
                lo,
                hi,
                Opcode::XS_CODE_GET_VARIABLE as u8,
                lo,
                hi,
                Opcode::XS_CODE_SET_RESULT as u8,
                Opcode::XS_CODE_END as u8,
            ]
        };

        let machine = Machine::new();
        let mut a = machine.new_compartment();
        let mut b = machine.new_compartment();
        a.define_global_id(7, Slot::integer(11));
        b.define_global_id(7, Slot::integer(22));
        let ra = a.evaluate(&read_x);
        let rb = b.evaluate(&read_x);
        assert!(ra.completed && rb.completed);
        // Each compartment observes its own global, matching the oracle's
        // `String()` of that value...
        assert_eq!(ra.result, one.result, "compartment A sees its own 11");
        assert_eq!(rb.result, two.result, "compartment B sees its own 22");
        // ...and the two compartments diverge while holding one machine's
        // intrinsics MARKER (marker identity, not a shared primordial graph —
        // see `ironhorse_vm::compartment`'s realm decision).
        assert_ne!(ra.result, rb.result);
        assert!(std::rc::Rc::ptr_eq(a.intrinsics(), b.intrinsics()));
    }

    #[test]
    fn utf16_meter_expectations_are_the_frozen_recalibrated_costs() {
        // The frozen recalibrated UTF-16 computron costs (the build's re-based
        // string metering), asserted against ironhorse DIRECTLY — NOT back-fitted
        // to the pin's CESU-8 byte length nor to the oracle. This locks the
        // per-release determinism of the meter: these numbers are ironhorse's own
        // UTF-16 cost and must not drift silently. Where a value differs from
        // the pin it is noted; the pin equality is neither required nor checked
        // here. If a legitimate metering change moves one, update it here
        // deliberately (that is the point of a frozen expectation).
        let cases: &[(&str, u64)] = &[
            // scalar reads that meter the same as CESU-8 for this content
            (r#""𝒜".length"#, 9),
            (r#""a𝒜b".codePointAt(1)"#, 13),
            (r#"[..."a𝒜b"].length"#, 93),
            // multi-unit cases whose cost is re-based off code-unit length
            // (these differ from the pin — the recalibration witnesses):
            (
                r#"var s0 = "a𝒜b"; var t0 = 0; for (var i = 0; i < s0.length; i++) { t0 += s0.charCodeAt(i); } t0"#,
                159,
            ),
            (
                r#"var s="";for(var i=0;i<3;i++){s=s.concat("𝒜")};s.length"#,
                105,
            ),
            (r#""a𝒜b".slice(1, 2).charCodeAt(0)"#, 19),
        ];
        for (src, expected) in cases {
            let oracle = xs_oracle::run(src).expect("oracle compiles the program");
            let a = run_program_with_symbols(&oracle.bytecode, &oracle.symbols);
            let b = run_program_with_symbols(&oracle.bytecode, &oracle.symbols);
            assert!(
                a.completed,
                "ironhorse completes {src:?} (halt={:?})",
                a.halt
            );
            assert_eq!(
                a.computrons, b.computrons,
                "determinism-per-release for {src:?}"
            );
            assert_eq!(
                a.computrons, *expected,
                "frozen UTF-16 computron cost for {src:?} (ironhorse's recalibrated value)",
            );
        }
    }
}
