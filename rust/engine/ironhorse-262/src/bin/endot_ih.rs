//! `endot-ih`: the xst-analogue test262 runner (design
//! [`designs/ironhorse-test262-convergence.md`] § Part 2). It plays for
//! the Rust engine the role `xs/tools/xst.c` + `xst262.c` play for XS —
//! full YAML frontmatter, the not-yet-implemented feature skip list,
//! sloppy+strict mode selection, negative verdicts, the xst-shaped `-o` YAML
//! report — plus the one thing `xst` never had: a differential oracle
//! (`--oracle`, default on) whose verdict + observable agreement gate the
//! build and whose computron comparison is advisory.
//!
//! It subsumes `test262-language`: the same positional-subtree walk, the
//! same per-subtree-process memory bounding, the same honest covered /
//! skipped / divergent split — now with the full verdict and report layer.
//!
//! Usage:
//!   endot-ih                                  # all of language/ (default)
//!   endot-ih expressions/addition             # a language/ subtree
//!   endot-ih built-ins/Boolean                # a built-ins/ subtree
//!   endot-ih --features-include ses-xs-parity built-ins/Object
//!   endot-ih --repeat 3 --gate-meter-exact language/expressions/addition
//!   endot-ih -o report.yaml language/statements
//!   endot-ih --test262-dir /path/to/test262 --no-oracle built-ins/Math
//!   endot-ih -l --feature-filter ses-xs-parity --features-include ses-xs-parity built-ins
//!
//! The last line is the third-host `ses-xs-parity` invocation: ironhorse joins
//! `xst -l` and node-with-SES-prelude as the third `packages/test262-runner`
//! host on that parity axis (design § Staging step 4). `-l` runs: ironhorse
//! binds a guest `lockdown()` and `assemble` splices the call between the
//! harness and the case body, as `xst262.c:1267` does. `-c`/`-lc` still do not:
//! there is no guest `Compartment`, so those modes stay honest named skips
//! (`ses-mode:compartment-unimplemented`) and a case that READS `Compartment`
//! is a `feature:Compartment` skip under any mode. That coverage lights up
//! when the constructor lands.
//!
//! Positional paths are subtrees under the located test262 root; a bare path
//! defaults under `language/` for back-compat with `test262-language`. Without
//! a committed expectation list, any failure produces a nonzero exit. With a
//! list, exact known failures are accepted and every gating ratchet drift
//! (including changed failure reasons) produces a nonzero exit.
//!
//! Memory note (inherited from `test262-language`): the XS oracle
//! accumulates process memory across the tens of thousands of machine
//! create/destroy cycles a whole-tree run makes, so the full sweep caps the
//! number of cases per process; each subprocess frees everything on exit.

use ironhorse_262::expectations::{compare, Expectations, Header};
use ironhorse_262::grade::{
    grade, proposal_features, Exceptions, GradeMode, KnownFailures, Verdict,
};
use ironhorse_262::report::RunReport;
use ironhorse_262::test262::{collect_js, collect_js_batch, collect_js_direct, locate_test262};
use ironhorse_262::xst::{run_files, Config, SesMode, DEFAULT_CASE_TIMEOUT_SECONDS};
use std::path::PathBuf;

fn main() {
    let mut cfg = Config::default();
    // CLI policy: opt in to the per-case wall-clock bound the library leaves off
    // by default (overridable with `--case-timeout`, `0` = unbounded).
    cfg.per_case_timeout_seconds = DEFAULT_CASE_TIMEOUT_SECONDS;
    let mut test262_dir: Option<PathBuf> = None;
    let mut report_path: Option<PathBuf> = None;
    let mut json_path: Option<PathBuf> = None;
    let mut direct_only = false;
    let mut batch_index: Option<usize> = None;
    let mut batch_size: Option<usize> = None;
    let mut run_id: String = String::new();
    let mut expectations_path: Option<PathBuf> = None;
    let mut update_expectations: Option<PathBuf> = None;
    let mut strict_skip_reasons = false;
    let mut known_failures_path: Option<PathBuf> = None;
    let mut exceptions_path: Option<PathBuf> = None;
    let mut grade_mode: Option<GradeMode> = None;
    let mut grade_informational = false;
    let mut update_known_failures: Option<PathBuf> = None;
    let mut subtrees: Vec<String> = Vec::new();

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--oracle" => cfg.oracle = true,
            "--no-oracle" => cfg.oracle = false,
            "--case-timeout" => {
                cfg.per_case_timeout_seconds =
                    args.next().and_then(|n| n.parse().ok()).unwrap_or_else(|| {
                        fail("--case-timeout needs a non-negative integer (seconds; 0 = unbounded)")
                    });
            }
            "--gate-meter-exact" => cfg.gate_meter_exact = true,
            "--repeat" => {
                cfg.repeat = args
                    .next()
                    .and_then(|n| n.parse().ok())
                    .filter(|&n| n >= 1)
                    .unwrap_or_else(|| fail("--repeat needs a positive integer"));
            }
            "--features-include" => {
                let v = args
                    .next()
                    .unwrap_or_else(|| fail("--features-include needs a feature"));
                // Comma-separated or repeated: both accepted.
                cfg.features_include.extend(
                    v.split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty()),
                );
            }
            "--feature-filter" => {
                let v = args
                    .next()
                    .unwrap_or_else(|| fail("--feature-filter needs a feature"));
                cfg.feature_filter.extend(
                    v.split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty()),
                );
            }
            // SES lockdown/compartment modes — the `xst262.c` `-l`/`-lc`/`-c`
            // analogues; `--ses-mode <l|lc|c>` is the long form.
            "-l" => cfg.ses_mode = SesMode::Lockdown,
            "-lc" | "-cl" => cfg.ses_mode = SesMode::LockdownCompartment,
            "-c" => cfg.ses_mode = SesMode::Compartment,
            "--ses-mode" => {
                let v = args
                    .next()
                    .unwrap_or_else(|| fail("--ses-mode needs one of l|lc|c"));
                cfg.ses_mode =
                    SesMode::parse(&v).unwrap_or_else(|| fail("--ses-mode must be l, lc, or c"));
            }
            // `--prelude <file>`: the SHIM route, as `test262-harness --prelude`
            // does it for the xs and node hosts. Distinct from `-l`, which is
            // the native route and still fails closed: a prelude does not make
            // `-l` work, it makes `-l` unnecessary.
            "--prelude" => {
                let path = args
                    .next()
                    .unwrap_or_else(|| fail("--prelude needs a path"));
                let source = std::fs::read_to_string(&path)
                    .unwrap_or_else(|e| fail(&format!("--prelude {path}: {e}")));
                cfg.prelude = Some(source);
            }
            "--test262-dir" => {
                test262_dir = Some(PathBuf::from(
                    args.next()
                        .unwrap_or_else(|| fail("--test262-dir needs a path")),
                ));
            }
            "-o" | "--report" => {
                report_path = Some(PathBuf::from(
                    args.next().unwrap_or_else(|| fail("-o needs a path")),
                ));
            }
            "--json" => {
                json_path = Some(PathBuf::from(
                    args.next().unwrap_or_else(|| fail("--json needs a path")),
                ));
            }
            "--direct-only" => direct_only = true,
            "--run-id" => {
                run_id = args
                    .next()
                    .unwrap_or_else(|| fail("--run-id needs a value"));
            }
            "--batch-index" => {
                batch_index = Some(
                    args.next()
                        .and_then(|value| value.parse().ok())
                        .unwrap_or_else(|| fail("--batch-index needs a non-negative integer")),
                );
            }
            "--batch-size" => {
                batch_size = Some(
                    args.next()
                        .and_then(|value| value.parse().ok())
                        .filter(|size| *size > 0)
                        .unwrap_or_else(|| fail("--batch-size needs a positive integer")),
                );
            }
            "--expectations" => {
                expectations_path = Some(PathBuf::from(
                    args.next()
                        .unwrap_or_else(|| fail("--expectations needs a path")),
                ));
            }
            "--update-expectations" => {
                update_expectations =
                    Some(PathBuf::from(args.next().unwrap_or_else(|| {
                        fail("--update-expectations needs a path")
                    })));
            }
            "--strict-skip-reasons" => strict_skip_reasons = true,
            "--known-failures" => {
                known_failures_path = Some(PathBuf::from(
                    args.next()
                        .unwrap_or_else(|| fail("--known-failures needs a path")),
                ));
            }
            "--exceptions" => {
                exceptions_path = Some(PathBuf::from(
                    args.next()
                        .unwrap_or_else(|| fail("--exceptions needs a path")),
                ));
            }
            "--update-known-failures" => {
                update_known_failures =
                    Some(PathBuf::from(args.next().unwrap_or_else(|| {
                        fail("--update-known-failures needs a path")
                    })));
            }
            "--grade-informational" => grade_informational = true,
            "--grade" => {
                grade_mode = Some(
                    args.next()
                        .as_deref()
                        .and_then(GradeMode::parse)
                        .unwrap_or_else(|| fail("--grade needs normal or strict")),
                );
            }
            "-h" | "--help" => {
                print!("{}", HELP);
                return;
            }
            other if other.starts_with('-') => fail(&format!("unknown flag: {}", other)),
            other => subtrees.push(other.to_string()),
        }
    }

    // Locate the test262 root + harness dir: the `--test262-dir` override, or
    // the checked-in `packages/test262-runner/test262` subset.
    let (root, harness) = match test262_dir {
        Some(dir) => {
            let harness = dir.join("harness");
            if !harness.join("sta.js").is_file() {
                fail(&format!("no test262 harness under {}", harness.display()));
            }
            (dir.join("test"), harness)
        }
        None => match locate_test262() {
            Some(p) => p,
            None => fail("test262 subset not found under packages/test262-runner/test262"),
        },
    };

    // Default to all of `language/` (test262-language's default); a bare
    // subpath resolves under `language/`, `language/…` and `built-ins/…`
    // from the root.
    if subtrees.is_empty() {
        subtrees.push("language".to_string());
    }

    let mut files = Vec::new();
    let mut corpus_paths = Vec::new();
    let canonical_root = root
        .canonicalize()
        .unwrap_or_else(|error| fail(&format!("cannot resolve corpus root: {error}")));
    for sub in &subtrees {
        // A positional that already names an existing filesystem path (a case
        // file or a directory of cases — e.g. the generated `test/ironhorse`
        // tree) is run directly, exactly as `xst` takes case paths. Otherwise
        // it resolves as a subtree under the located test262 root.
        let direct = PathBuf::from(sub);
        let target = if direct.exists() {
            direct
        } else if sub.starts_with("language") || sub.starts_with("built-ins") {
            root.join(sub)
        } else {
            root.join("language").join(sub)
        };
        // Header scope is relative to the corpus root, not the machine's
        // checkout path. Whole-tree workers pass absolute batch directories;
        // their committed lists must validate on another host too.
        let scope = target
            .canonicalize()
            .ok()
            .and_then(|path| {
                path.strip_prefix(&canonical_root).ok().map(|relative| {
                    if relative.as_os_str().is_empty() {
                        ".".to_string()
                    } else {
                        relative.to_string_lossy().replace('\\', "/")
                    }
                })
            })
            .unwrap_or_else(|| sub.clone());
        corpus_paths.push(scope);
        let found = if batch_index.is_some() {
            Vec::new()
        } else if target.is_file() {
            vec![target.clone()]
        } else if target.is_dir() {
            if direct_only {
                collect_js_direct(&target)
            } else {
                collect_js(&target)
            }
        } else {
            Vec::new()
        };
        let found = match (batch_index, batch_size) {
            (Some(index), Some(size)) => {
                if subtrees.len() != 1 {
                    fail("batching accepts exactly one positional directory");
                }
                if !target.is_dir() {
                    fail("batching requires one positional directory");
                }
                collect_js_batch(&target, index, size).unwrap_or_else(|error| fail(&error))
            }
            (None, None) => found,
            _ => fail("--batch-index and --batch-size must be used together"),
        };
        if found.is_empty() {
            eprintln!("warning: no test files under {}", sub);
        }
        files.extend(found);
    }
    files.sort();
    files.dedup();
    if files.is_empty() {
        fail("no test files to run");
    }

    eprintln!(
        "endot-ih: running {} test262 files (oracle={}, repeat={}, gate-meter-exact={}, ses-mode={})",
        files.len(),
        cfg.oracle,
        cfg.repeat,
        cfg.gate_meter_exact,
        cfg.ses_mode.short(),
    );
    // Fail closed on a SES mode ironhorse cannot actually provide, BEFORE any
    // case runs. See `refuse_unimplemented_ses_mode`.
    if let Some(msg) = refuse_unimplemented_ses_mode(cfg.ses_mode) {
        fail(&msg);
    }

    // The spec grade's records are read before any case runs, so a malformed
    // list fails closed without a sweep.
    let grading = known_failures_path.is_some()
        || exceptions_path.is_some()
        || grade_mode.is_some()
        || grade_informational
        || update_known_failures.is_some();
    let grade_mode = grade_mode.unwrap_or(GradeMode::Normal);
    let read_list = |path: &PathBuf| {
        std::fs::read_to_string(path)
            .unwrap_or_else(|e| fail(&format!("could not read {}: {}", path.display(), e)))
    };
    let known_failures = known_failures_path
        .as_ref()
        .map(|path| {
            KnownFailures::parse(&read_list(path)).unwrap_or_else(|e| {
                fail(&format!(
                    "bad known-failures list {}: {}",
                    path.display(),
                    e
                ))
            })
        })
        .unwrap_or_default();
    let exceptions = exceptions_path
        .as_ref()
        .map(|path| {
            Exceptions::parse(&read_list(path)).unwrap_or_else(|e| {
                fail(&format!("bad exceptions table {}: {}", path.display(), e))
            })
        })
        .unwrap_or_default();

    let rep = run_files(&cfg, &harness, &root, &files);
    let spec_grade = grading.then(|| {
        let mut g = grade(&rep.spec_observed, &known_failures, &exceptions);
        g.proposal_cases = proposal_cases(&root, &rep.spec_observed);
        g
    });

    // `--update-known-failures`: the run's spec-grade misses not matched by an
    // exception row, as a known-failures list. The writer refuses a panic, an
    // interrupted run or a quarantined worker, which are fixed, never listed.
    if let (Some(path), Some(g)) = (&update_known_failures, &spec_grade) {
        let misses: std::collections::BTreeMap<_, _> = g
            .rows
            .iter()
            .filter(|row| matches!(row.verdict, Verdict::Fail | Verdict::XFail))
            .map(|row| {
                let key = (row.path.clone(), row.mode);
                let outcome = rep.spec_observed[&key].clone();
                (key, outcome)
            })
            .collect();
        let header = format!(
            "spec-grade misses of endot-ih at test262 {}",
            std::env::var("GARDEN_TEST262_TIP").unwrap_or_else(|_| "unknown".to_string())
        );
        match KnownFailures::write(&header, &misses) {
            Ok(text) => std::fs::write(path, text)
                .unwrap_or_else(|e| fail(&format!("could not write {}: {}", path.display(), e))),
            Err(refused) => {
                for (id, why) in &refused {
                    eprintln!("endot-ih: refused known failure ({why}): {id}");
                }
                fail(&format!(
                    "{} row(s) can never be listed; fix them first ({} not written)",
                    refused.len(),
                    path.display()
                ));
            }
        }
    }

    println!("{}", "=".repeat(72));
    println!(
        "endot-ih: total={} covered={} failed={} skipped={}",
        rep.total,
        rep.covered,
        rep.failures.len(),
        rep.total - rep.covered - rep.failures.len(),
    );
    println!(
        "  mode: sloppy-run={} strict-skipped-by-policy={} ses-mode={}",
        rep.sloppy_run,
        rep.strict_skipped,
        rep.ses_mode.short()
    );
    println!("  advisory: computron-gap={}", rep.computron_advisories);
    println!("{}", "-".repeat(72));
    println!("skip: (pre-run feature/flag/structural skips — named, not folded into a rate)");
    for (reason, n) in rep.skip_summary() {
        println!("  {:>6}  {}", n, reason);
    }
    println!("skip-detail: (post-run honest split by opcode/value/reason)");
    for (reason, n) in rep.skip_detail_summary() {
        println!("  {:>6}  {}", n, reason);
    }
    if !rep.failures.is_empty() {
        println!("{}", "-".repeat(72));
        println!("fail: ({}):", rep.failures.len());
        for (path, detail) in &rep.failures {
            println!("  {}\n    {}", path, detail);
        }
    }
    if let Some(g) = &spec_grade {
        println!("{}", "-".repeat(72));
        print!("{}", g.to_yaml(grade_mode));
    }
    println!("{}", "=".repeat(72));

    if let Some(path) = &report_path {
        let mut yaml = rep.to_yaml();
        if let Some(g) = &spec_grade {
            if !yaml.ends_with('\n') {
                yaml.push('\n');
            }
            yaml.push_str(&g.to_yaml(grade_mode));
        }
        match std::fs::write(path, yaml) {
            Ok(()) => eprintln!("wrote report to {}", path.display()),
            Err(e) => fail(&format!(
                "could not write report to {}: {}",
                path.display(),
                e
            )),
        }
    }

    // `--json`: the per-case batch file the whole-tree sweep aggregates. Written
    // BEFORE the bar-check exit below so a batch that contains a failure still
    // records its cases (the orchestrator gates on the aggregate, not per-batch
    // exit status), and so an interrupted sweep can resume from what completed.
    if let Some(path) = &json_path {
        match std::fs::write(path, RunReport::batch_json_with_id(&run_id, &rep.cases)) {
            Ok(()) => eprintln!(
                "wrote {} case records to {}",
                rep.cases.len(),
                path.display()
            ),
            Err(e) => fail(&format!(
                "could not write json to {}: {}",
                path.display(),
                e
            )),
        }
    }

    // A committed list can quarantine exact known failures. Without a list,
    // retain the ordinary zero-failure bar; with one, every outcome (including
    // its failure reason) is judged by the ratchet below.
    let mut gate_failed = rep.total == 0 || (expectations_path.is_none() && !rep.met_bar());

    // Expectation-list mode (design `designs/test262-fixture-consolidation.md`):
    // `--update-expectations` writes the observed run as the committed list;
    // `--expectations` compares the run to a committed list and gates on the
    // two-directional ratchet (progress AND regression both surface, so
    // neither is silently absorbed).
    let expected_header = Header {
        engine: "ironhorse".to_string(),
        features: features_label(&cfg.features_include),
        corpus: corpus_label(&corpus_paths),
        tip: std::env::var("GARDEN_TEST262_TIP").unwrap_or_else(|_| "unknown".to_string()),
    };
    if let Some(path) = &update_expectations {
        let mut exp = Expectations::new(expected_header.clone());
        exp.entries = rep.observed.clone();
        match std::fs::write(path, exp.to_text()) {
            Ok(()) => eprintln!(
                "wrote {} expectation entries to {}",
                exp.entries.len(),
                path.display()
            ),
            Err(e) => fail(&format!(
                "could not write expectations to {}: {}",
                path.display(),
                e
            )),
        }
    }
    if let Some(path) = &expectations_path {
        let text = std::fs::read_to_string(path)
            .unwrap_or_else(|e| fail(&format!("could not read {}: {}", path.display(), e)));
        let exp = Expectations::parse(&text)
            .unwrap_or_else(|e| fail(&format!("bad expectation list {}: {}", path.display(), e)));
        exp.header.validate(&expected_header).unwrap_or_else(|e| {
            fail(&format!(
                "expectation list {} does not match this run: {}",
                path.display(),
                e
            ))
        });
        let events = compare(&rep.observed, &exp);
        let gating: Vec<_> = events
            .iter()
            .filter(|ev| ev.is_gating(strict_skip_reasons))
            .collect();
        println!("{}", "-".repeat(72));
        println!(
            "expectations: {} entries, {} ratchet event(s) ({} gating)",
            exp.entries.len(),
            events.len(),
            gating.len()
        );
        for ev in &events {
            println!("  {}", ev.describe());
        }
        if !gating.is_empty() {
            println!(
                "RATCHET: {} gating drift(s); re-baseline with --update-expectations {}",
                gating.len(),
                path.display()
            );
            gate_failed = true;
        }
    }

    // The spec grade gates beside the oracle axis, never instead of it. A
    // `--update-known-failures` run writes the list instead of gating on it.
    if let Some(g) = spec_grade
        .as_ref()
        .filter(|_| update_known_failures.is_none())
    {
        if !g.passes(grade_mode) {
            println!(
                "GRADE NOT MET ({}{}): {} failing row(s)",
                grade_mode.as_str(),
                if grade_informational {
                    ", informational"
                } else {
                    ""
                },
                g.failing(grade_mode).count()
            );
            // An informational grade (the staging tree, scored apart) is
            // reported, never gated; the oracle axis still gates.
            gate_failed |= !grade_informational;
        }
    }

    if !gate_failed && expectations_path.is_some() {
        println!(
            "EXPECTATIONS MET: {} covered, {} expected failure(s) (of {} total)",
            rep.covered,
            rep.failures.len(),
            rep.total
        );
    } else if !gate_failed {
        println!(
            "BAR MET: {} covered, 0 failed (of {} total; {} skipped by named reason)",
            rep.covered,
            rep.total,
            rep.total - rep.covered
        );
    } else {
        if !rep.met_bar() {
            println!("BAR NOT MET: {} failure(s)", rep.failures.len());
        }
        std::process::exit(1);
    }
}

/// The `features=` label a committed list header carries: the opted-in feature
/// set, or `default` when the run used the default skip set.
fn features_label(features_include: &[String]) -> String {
    if features_include.is_empty() {
        "default".to_string()
    } else {
        let mut features = features_include.to_vec();
        features.sort();
        features.dedup();
        features.join("+")
    }
}

/// The selected corpus paths in canonical set order, so invocation ordering
/// does not create a distinct expectation-list parameterization.
/// The observed cases that declare a feature the corpus's `features.txt`
/// lists as an unfinished proposal (none when the corpus has no
/// `features.txt`, as the checked-in subset has none).
fn proposal_cases(
    root: &std::path::Path,
    observed: &std::collections::BTreeMap<
        (String, ironhorse_262::expectations::Mode),
        ironhorse_262::expectations::Outcome,
    >,
) -> std::collections::BTreeSet<String> {
    let features_txt = root
        .parent()
        .map(|corpus| corpus.join("features.txt"))
        .and_then(|path| std::fs::read_to_string(path).ok())
        .unwrap_or_default();
    let proposals = proposal_features(&features_txt);
    let mut out = std::collections::BTreeSet::new();
    if proposals.is_empty() {
        return out;
    }
    for (path, _mode) in observed.keys() {
        if out.contains(path) {
            continue;
        }
        let Ok(source) = std::fs::read_to_string(root.join(path)) else {
            continue;
        };
        let front = ironhorse_262::frontmatter::parse(&source);
        if front.features.iter().any(|f| proposals.contains(f)) {
            out.insert(path.clone());
        }
    }
    out
}

fn corpus_label(subtrees: &[String]) -> String {
    let mut corpus = subtrees.to_vec();
    corpus.sort();
    corpus.dedup();
    corpus.join(",")
}

/// Refuse a SES mode whose guest surface ironhorse does not expose, rather
/// than running every case as a named pre-skip.
///
/// The pre-skip is honest per case -- each names `ses-mode:*-unimplemented`
/// -- but the RUN is not: every case skips, nothing fails, and the process
/// exits 0, so `test262:ironhorse` reports a clean run while testing nothing
/// at all.
///
/// The `ses-xs-parity` axis is a RATCHET, not a CI gate
/// (`packages/test262-runner/README.md`): it is read for a pass count that
/// should go up and never down, and it gates no build. That is precisely why
/// this refuses rather than exiting 0. A gate can survive a meaningless
/// green, because something else fails when the code is wrong; a ratchet
/// cannot survive a meaningless NUMBER, because the number is the whole
/// signal. 15288 skips reported as success would ratchet against nothing.
///
/// So the mode fails closed: asking for a surface that does not exist is a
/// configuration error, not a skip. A per-case skip stays the right answer for
/// a case whose own feature is missing (`Compartment` unbound, say); it is the
/// wrong answer for "the mode you selected has no implementation".
///
/// This is the other half of [`SesMode::unimplemented_skip`]'s seam, and the
/// seam has now moved once, which is the thing to understand before reading
/// this function. `-l` no longer refuses: `lockdown()` is a guest-callable
/// native (`ironhorse-vm::Interp::do_lockdown`,
/// `designs/ironhorse-native-lockdown.md`), so `unimplemented_skip` returns
/// `None` for it and so does this. `-c` and `-lc` still refuse, on the
/// `Compartment` constructor, which is not a guest intrinsic.
fn refuse_unimplemented_ses_mode(mode: SesMode) -> Option<String> {
    let reason = mode.unimplemented_skip()?;
    Some(format!(
        "SES mode `{}` ({reason}): ironhorse exposes no guest `Compartment` \
         constructor, so every case would be a named pre-skip and the run would \
         exit 0 having tested nothing. Refusing instead of reporting green. Use \
         `-l` for a locked-down realm without compartments, drop the mode flag \
         for the corpus unlocked down, or supply the surface with `--prelude`.",
        mode.short(),
    ))
}

fn fail(msg: &str) -> ! {
    eprintln!("endot-ih: {}", msg);
    std::process::exit(2);
}

const HELP: &str = "\
endot-ih: the xst-analogue test262 runner (design § Part 2)

USAGE:
    endot-ih [OPTIONS] [SUBTREE...]

SUBTREE:
    A subtree under the test262 root. `language/…` and `built-ins/…` resolve
    from the root; a bare path resolves under `language/`. Default: language/

OPTIONS:
    --oracle                 gate on XS oracle agreement (default on)
    --no-oracle              do not gate on oracle agreement
    --case-timeout SECS      hard wall-clock bound on each mode of a case; an
                             Ironhorse-only non-terminator is an ironhorse-hang
                             failure, while an oracle-only one is an
                             infrastructure skip (default 10; 0 = off)
    --gate-meter-exact       legacy flag; oracle computron drift is always advisory
    --repeat N               re-run N times; require identical results, halts, and raw costs
    --features-include F[,F] opt features OUT of the skip set (e.g. ses-xs-parity)
    --feature-filter F[,F]   run ONLY cases carrying a feature (test262-harness
                             --features-include semantics; e.g. ses-xs-parity)
    -l | -lc | -c            SES lockdown / lockdown+compartment / compartment
    --ses-mode l|lc|c        mode (xst262.c -l/-lc/-c analogues); `l` runs the
                             corpus under a native lockdown(), the two
                             Compartment modes are named whole-case skips
    --test262-dir DIR        use DIR as the test262 root (has harness/, test/)
    -o, --report FILE        write the xst-shaped YAML report to FILE
    --json FILE              write the per-case JSON batch file (for the
                             whole-tree sweep's aggregator) to FILE
    --run-id ID              stamp the --json batch with this run identity so
                             the aggregator can bind the report to one run
    --direct-only            for a directory positional, run only its DIRECT
                             .js cases (non-recursive)
    --batch-index N          zero-based chunk of the directory's sorted DIRECT cases (implies --direct-only)
    --batch-size N           positive maximum files in that chunk
    --expectations FILE      gate on a committed parameterized expectation list
                             (green iff observed == expected per (case, mode);
                             both progress and regression surface as a ratchet)
    --update-expectations FILE
                             write the observed run as a committed list at FILE
                             (the re-baseline that accepts a ratchet drift)
    --strict-skip-reasons    also gate when a skip's named reason moves (off by
                             default while the opcode surface still grows)
    --known-failures FILE    the spec grade's exact case:mode known failures
                             (a listed miss is XFAIL, a listed pass XPASS)
    --exceptions FILE        the spec grade's exceptions table: case, kind
                             (EXCEPTION, CONFLICT, INVALID_TEST), exact
                             observation, reason
    --grade normal|strict    gate on the spec grade (normal fails on FAIL and
                             XPASS; strict also on XFAIL). Any of these four
                             flags adds the report's grade: section; the
                             oracle-agreement gate still applies
    --grade-informational    report the spec grade without gating on it, as
                             the staging tree is scored (design rollout step
                             3); the oracle-agreement gate still applies
    --update-known-failures FILE
                             write the run's spec-grade misses (FAIL or XFAIL,
                             less exception rows) as a known-failures list;
                             refuses panic, interrupted and quarantined rows.
                             The writer run does not gate on the grade
    -h, --help               print this help

THIRD-HOST (ses-xs-parity axis, alongside `xst -l` and node+SES prelude):
    endot-ih -l --feature-filter ses-xs-parity --features-include ses-xs-parity built-ins
";

#[cfg(test)]
mod tests {
    use super::{refuse_unimplemented_ses_mode, SesMode};

    #[test]
    fn an_unimplemented_ses_mode_is_refused_rather_than_skipped_green() {
        // The unlocked corpus runs; there is nothing to refuse.
        assert_eq!(refuse_unimplemented_ses_mode(SesMode::None), None);

        // `-l` runs for real now: `lockdown()` is a landed native. This
        // assertion is the whole point of the seam -- a mode whose surface
        // exists must NOT fail closed, or the lane stays dark after the work
        // that was supposed to light it up.
        assert_eq!(refuse_unimplemented_ses_mode(SesMode::Lockdown), None);

        // The two modes that need `new Compartment()` still refuse, and say
        // why in terms of the outcome they are preventing -- a run that exits
        // 0 having tested nothing. `-lc` refuses on its compartment half even
        // though its lockdown half works.
        for mode in [SesMode::Compartment, SesMode::LockdownCompartment] {
            let msg = refuse_unimplemented_ses_mode(mode)
                .unwrap_or_else(|| panic!("{mode:?} must fail closed while its surface is absent"));
            assert!(msg.contains(mode.unimplemented_skip().unwrap()));
            assert!(msg.contains("tested nothing"), "{msg}");
            // It names the surface that is actually missing, and points at the
            // mode that does work.
            assert!(msg.contains("Compartment"), "{msg}");
            assert!(msg.contains("`-l`"), "{msg}");
        }
    }
}
