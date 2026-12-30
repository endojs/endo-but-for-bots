//! A whole-tree gate must bind its complete batch inventory and invalidate
//! resumed results whenever a committed shard changes.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

use ironhorse_262::report::batch_filename;

struct Fixture(PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Fixture {
    fn shell(&self, operation: &str) -> Output {
        self.shell_mode(operation, "")
    }

    /// An empty mode omits the argument, which exercises the default.
    fn shell_mode(&self, operation: &str, mode: &str) -> Output {
        Command::new("bash")
            .args(["-euo", "pipefail", "-c"])
            .arg("source \"$1\"; case \"$2\" in validate) validate_expectation_shards \"$3/shards\" \"$3/discovery.txt\" \"$4\" ${5:+\"$5\"};; digest) expectation_shards_digest \"$3/shards\";; esac")
            .arg("expectation-shard-test")
            .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/scripts/expectation-shards.sh"))
            .arg(operation)
            .arg(&self.0)
            .arg(env!("CARGO_BIN_EXE_ironhorse-262-report"))
            .arg(mode)
            .output()
            .expect("run shared shard checks")
    }
}

#[test]
fn manifest_inventory_and_resume_identity_cannot_lose_cases() {
    let fixture =
        Fixture(std::env::temp_dir().join(format!("ih262-shards-{}", std::process::id())));
    fs::create_dir(&fixture.0).unwrap();
    let shards = fixture.0.join("shards");
    fs::create_dir(&shards).unwrap();
    let batches = ["language/call@@0000", "language/throw@@0000"];
    let manifest = format!("{}\n{}\n", batches[0], batches[1]);
    fs::write(fixture.0.join("discovery.txt"), &manifest).unwrap();
    fs::write(shards.join("manifest.txt"), &manifest).unwrap();
    let names: Vec<_> = batches
        .iter()
        .map(|batch| batch_filename(batch).replace(".json", ".txt"))
        .collect();
    for name in &names {
        fs::write(shards.join(name), "# fixture\ncase.js sloppy pass\n").unwrap();
    }
    assert!(fixture.shell("validate").status.success());
    let original_digest = fixture.shell("digest");
    assert!(original_digest.status.success());
    fs::write(
        shards.join(&names[0]),
        "# fixture\ncase.js sloppy fail:\"changed\"\n",
    )
    .unwrap();
    assert_ne!(original_digest.stdout, fixture.shell("digest").stdout);

    fs::remove_file(shards.join(&names[0])).unwrap();
    assert!(
        !fixture.shell("validate").status.success(),
        "missing shard must fail"
    );
    fs::write(shards.join(&names[0]), "restored").unwrap();
    fs::write(shards.join("unlisted.txt"), "extra").unwrap();
    assert!(
        !fixture.shell("validate").status.success(),
        "unexpected shard must fail"
    );
    fs::remove_file(shards.join("unlisted.txt")).unwrap();
    fs::write(fixture.0.join("discovery.txt"), format!("{}\n", batches[0])).unwrap();
    assert!(
        !fixture.shell("validate").status.success(),
        "deleted batch must fail before workers run"
    );
    fs::write(
        fixture.0.join("discovery.txt"),
        format!("{manifest}language/new@@0000\n"),
    )
    .unwrap();
    assert!(
        !fixture.shell("validate").status.success(),
        "new batch must fail before workers run"
    );
}

/// A subtree run gated against the whole-tree directory checks only the
/// batches it discovers, but every one of those must be listed and recorded.
#[test]
fn subset_mode_binds_discovered_batches_to_the_manifest() {
    let fixture =
        Fixture(std::env::temp_dir().join(format!("ih262-subset-{}", std::process::id())));
    fs::create_dir(&fixture.0).unwrap();
    let shards = fixture.0.join("shards");
    fs::create_dir(&shards).unwrap();
    let batches = [
        "built-ins/Array@@0000",
        "language/call@@0000",
        "language/throw@@0000",
    ];
    let manifest: String = batches.iter().map(|batch| format!("{batch}\n")).collect();
    fs::write(shards.join("manifest.txt"), &manifest).unwrap();
    let shard = |batch: &str| shards.join(batch_filename(batch).replace(".json", ".txt"));
    for batch in batches {
        fs::write(shard(batch), "# fixture\ncase.js sloppy pass\n").unwrap();
    }
    let subset = format!("{}\n{}\n", batches[1], batches[2]);
    fs::write(fixture.0.join("discovery.txt"), &subset).unwrap();

    let accepted = fixture.shell_mode("validate", "subset");
    assert!(
        accepted.status.success(),
        "{}",
        String::from_utf8_lossy(&accepted.stderr)
    );
    let whole = fixture.shell_mode("validate", "whole");
    assert!(
        !whole.status.success(),
        "whole mode must still reject a subset discovery"
    );
    assert!(String::from_utf8_lossy(&whole.stderr).contains("batch manifest differs"));
    assert!(
        !fixture.shell("validate").status.success(),
        "the default mode is whole"
    );

    fs::write(
        fixture.0.join("discovery.txt"),
        format!("{subset}language/new@@0000\n"),
    )
    .unwrap();
    fs::write(shard("language/new@@0000"), "# fixture\n").unwrap();
    let unlisted = fixture.shell_mode("validate", "subset");
    assert!(
        !unlisted.status.success(),
        "a discovered batch absent from the manifest must fail"
    );
    assert!(String::from_utf8_lossy(&unlisted.stderr).contains("not in the manifest"));
    fs::remove_file(shard("language/new@@0000")).unwrap();

    fs::write(fixture.0.join("discovery.txt"), &subset).unwrap();
    fs::remove_file(shard(batches[2])).unwrap();
    let missing = fixture.shell_mode("validate", "subset");
    assert!(
        !missing.status.success(),
        "a discovered batch without its shard must fail"
    );
    assert!(String::from_utf8_lossy(&missing.stderr).contains("missing shard"));

    assert!(
        !fixture.shell_mode("validate", "partial").status.success(),
        "an unknown mode must fail"
    );
}

/// A partial baseline must never be generated: the refusal comes before the
/// build, the corpus, or the output directory.
#[test]
fn a_subtree_sweep_cannot_generate_expectation_shards() {
    let fixture =
        Fixture(std::env::temp_dir().join(format!("ih262-subtree-update-{}", std::process::id())));
    fs::create_dir(&fixture.0).unwrap();
    let generated = fixture.0.join("generated");
    let output = Command::new("bash")
        .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/scripts/full-run.sh"))
        .args([
            "--subtree",
            "language",
            "--no-fetch",
            "--update-expectations-dir",
        ])
        .arg(&generated)
        .args(["--output"])
        .arg(fixture.0.join("output"))
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(2),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stderr)
        .contains("a subtree sweep cannot generate expectation shards"));
    assert!(!generated.exists());
    assert!(!fixture.0.join("output").exists());
}

#[cfg(unix)]
#[test]
fn complete_reports_retain_failed_ratchets_across_resume_and_quarantine() {
    use std::os::unix::fs::PermissionsExt;

    fn run(command: &mut Command) {
        let output = command.output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    fn executable(path: &std::path::Path, text: &str) {
        fs::write(path, text).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    fn commit(path: &std::path::Path) {
        run(Command::new("git").arg("-C").arg(path).args(["init", "-q"]));
        run(Command::new("git").arg("-C").arg(path).args(["add", "."]));
        run(Command::new("git").arg("-C").arg(path).args([
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "commit",
            "-qm",
            "fixture",
        ]));
    }

    let fixture =
        Fixture(std::env::temp_dir().join(format!("ih262-full-run-{}", std::process::id())));
    let root = &fixture.0;
    let scripts = root.join("rust/engine/ironhorse-262/scripts");
    let corpus = root.join("corpus");
    let target = root.join("target");
    let shards = root.join("shards");
    for directory in [
        &scripts,
        &corpus.join("harness"),
        &corpus.join("test/language"),
        &root.join("c/moddable"),
        &target.join("release"),
        &root.join("bin"),
        &shards,
    ] {
        fs::create_dir_all(directory).unwrap();
    }
    for name in ["full-run.sh", "expectation-shards.sh"] {
        fs::copy(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("scripts")
                .join(name),
            scripts.join(name),
        )
        .unwrap();
    }
    fs::copy(
        concat!(env!("CARGO_MANIFEST_DIR"), "/TEST262_REVISION"),
        scripts.parent().unwrap().join("TEST262_REVISION"),
    )
    .unwrap();
    fs::write(corpus.join("harness/sta.js"), "").unwrap();
    fs::write(
        corpus.join("test/language/probe.js"),
        "/*---\nflags: [raw]\n---*/\n42;\n",
    )
    .unwrap();
    commit(&corpus);
    fs::write(root.join("c/moddable/fixture"), "fixture").unwrap();
    commit(&root.join("c/moddable"));
    fs::write(
        root.join(".gitignore"),
        "bin/\ntarget/\noutput/\nquarantined/\nshards/\ncalls\nmode\ntimeouts\n",
    )
    .unwrap();
    commit(root);
    executable(&root.join("bin/cargo"), "#!/bin/sh\nexit 0\n");
    std::os::unix::fs::symlink(
        env!("CARGO_BIN_EXE_ironhorse-262-report"),
        target.join("release/ironhorse-262-report"),
    )
    .unwrap();
    // The executable stub preserves the real runner's complete, run-ID-bound
    // JSON, while independently forcing a gate failure. Quarantine mode emits
    // no JSON, so production retry and quarantine behavior is exercised too.
    executable(
        &target.join("release/endot-ih"),
        r#"#!/usr/bin/env bash
set -euo pipefail
printf 'called\n' >> "$FIXTURE_ROOT/calls"
previous=""
for argument in "$@"; do
  if [ "$previous" = --case-timeout ]; then printf '%s\n' "$argument" >> "$FIXTURE_ROOT/timeouts"; fi
  previous="$argument"
done
if [ -f "$FIXTURE_ROOT/mode" ]; then
  if [ "$(cat "$FIXTURE_ROOT/mode")" = real ]; then exec "$REAL_RUNNER" "$@"; fi
  exit 2
fi
arguments=()
while [ "$#" -gt 0 ]; do
  case "$1" in
    --strict-skip-reasons) shift ;;
    --expectations) shift 2 ;;
    *) arguments+=("$1"); shift ;;
  esac
done
"$REAL_RUNNER" "${arguments[@]}"
exit 1
"#,
    );
    let batch = "language@@0000";
    fs::write(shards.join("manifest.txt"), format!("{batch}\n")).unwrap();
    fs::write(
        shards.join(batch_filename(batch).replace(".json", ".txt")),
        "fixture baseline consumed by stub\n",
    )
    .unwrap();
    let invoke_mode = |output: &str, option: &str, baseline: &std::path::Path, extra: &[&str]| {
        Command::new("bash")
            .arg(scripts.join("full-run.sh"))
            .args(["--test262-dir"])
            .arg(&corpus)
            .args(["--output"])
            .arg(root.join(output))
            .arg(option)
            .arg(baseline)
            .args(["--jobs", "1", "--oracle", "off", "--no-fetch"])
            .args(extra)
            .env(
                "PATH",
                format!(
                    "{}:{}",
                    root.join("bin").display(),
                    std::env::var("PATH").unwrap()
                ),
            )
            .env("CARGO_TARGET_DIR", &target)
            .env_remove("CARGO_BUILD_TARGET")
            .env("FIXTURE_ROOT", root)
            .env("REAL_RUNNER", env!("CARGO_BIN_EXE_endot-ih"))
            .output()
            .unwrap()
    };
    let invoke = |output: &str| invoke_mode(output, "--expectations-dir", &shards, &[]);
    let first = invoke("output");
    assert_eq!(
        first.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    assert!(
        root.join("output/results")
            .join(batch_filename(batch))
            .is_file(),
        "complete JSON is promoted despite failed gate"
    );
    assert!(root.join("output/report.json").is_file());
    assert_eq!(
        fs::read_to_string(root.join("calls"))
            .unwrap()
            .lines()
            .count(),
        1
    );
    let resumed = invoke("output");
    assert_eq!(
        resumed.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&resumed.stderr)
    );
    assert_eq!(
        fs::read_to_string(root.join("calls"))
            .unwrap()
            .lines()
            .count(),
        1,
        "resume must retain the failed gate without rerunning a complete batch"
    );

    fs::write(root.join("mode"), "quarantine").unwrap();
    let quarantine = invoke("quarantined");
    assert_eq!(
        quarantine.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&quarantine.stderr)
    );
    assert_eq!(
        fs::read_to_string(root.join("calls"))
            .unwrap()
            .lines()
            .count(),
        4,
        "failed worker is retried three times"
    );
    assert!(root.join("quarantined/report.json").is_file());
    let resumed = invoke("quarantined");
    assert_eq!(resumed.status.code(), Some(1));
    assert_eq!(
        fs::read_to_string(root.join("calls"))
            .unwrap()
            .lines()
            .count(),
        4,
        "quarantined resume stays failed without new attempts"
    );

    // Run the actual runner through generation and comparison to exercise
    // shard argument forwarding, portable corpus headers, and atomic manifest
    // publication. An actual failing positive test makes generation exit 1;
    // that is a complete observation, and its exact Fail reason must compare
    // successfully afterward. Only the build command remains stubbed here.
    fs::write(
        corpus.join("test/language/probe.js"),
        // `mutabilities`, not `Compartment`: ironhorse binds a guest
        // `Compartment` now (`designs/ironhorse-guest-compartment.md`), so
        // that probe stopped failing and stopped exercising the gate.
        // `mutabilities` is the remaining Hardened-JavaScript global the
        // oracle binds and ironhorse deliberately does not.
        "/*---\nflags: [raw]\n---*/\nif (typeof mutabilities === 'undefined') throw 'Test262Error: baseline failure';\n",
    )
    .unwrap();
    commit(&corpus);
    fs::write(root.join("mode"), "real").unwrap();
    let generated = root.join("generated");
    let generation = invoke_mode(
        "generated-output",
        "--update-expectations-dir",
        &generated,
        &[],
    );
    assert!(
        generation.status.success(),
        "{}",
        String::from_utf8_lossy(&generation.stderr)
    );
    assert!(generated.join("manifest.txt").is_file());
    let baseline =
        fs::read_to_string(generated.join(batch_filename(batch).replace(".json", ".txt"))).unwrap();
    assert!(baseline.contains("fail:\""), "{baseline}");
    let comparison = invoke_mode("compared-output", "--expectations-dir", &generated, &[]);
    assert!(
        comparison.status.success(),
        "{}",
        String::from_utf8_lossy(&comparison.stderr)
    );
    // A whole-tree directory lists batches outside the subtree. A subtree
    // sweep gates its own batches against it; a whole-tree sweep refuses it.
    let wider = root.join("wider");
    fs::create_dir(&wider).unwrap();
    for entry in fs::read_dir(&generated).unwrap() {
        let entry = entry.unwrap();
        fs::copy(entry.path(), wider.join(entry.file_name())).unwrap();
    }
    let outside = "other@@0000";
    let mut manifest = fs::read_to_string(wider.join("manifest.txt")).unwrap();
    manifest.push_str(&format!("{outside}\n"));
    fs::write(wider.join("manifest.txt"), manifest).unwrap();
    fs::write(
        wider.join(batch_filename(outside).replace(".json", ".txt")),
        "# outside the subtree\n",
    )
    .unwrap();
    let subtree = invoke_mode(
        "subtree-output",
        "--expectations-dir",
        &wider,
        &["--subtree", "language"],
    );
    assert!(
        subtree.status.success(),
        "{}",
        String::from_utf8_lossy(&subtree.stderr)
    );
    let subtree_provenance =
        fs::read_to_string(root.join("subtree-output/provenance.json")).unwrap();
    assert!(
        subtree_provenance.contains("expectations=subset"),
        "{subtree_provenance}"
    );
    let whole = invoke_mode("whole-output", "--expectations-dir", &wider, &[]);
    assert_eq!(whole.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&whole.stderr).contains("batch manifest differs"));
    // Default and explicit identical bounds reuse results. A changed bound
    // reruns the batch, including when every other input is unchanged.
    let calls = || {
        fs::read_to_string(root.join("calls"))
            .unwrap()
            .lines()
            .count()
    };
    let before = calls();
    assert!(
        invoke_mode("timeout-output", "--expectations-dir", &generated, &[])
            .status
            .success()
    );
    assert_eq!(calls(), before + 1);
    let provenance = || fs::read_to_string(root.join("timeout-output/provenance.json")).unwrap();
    let field = |text: &str, key: &str| {
        let prefix = format!("\"{key}\":");
        text.lines()
            .find(|line| line.trim_start().starts_with(&prefix))
            .unwrap()
            .to_string()
    };
    let default_provenance = provenance();
    for key in ["run_id", "config"] {
        assert!(field(&default_provenance, key).contains("case-timeout=60"));
    }
    assert!(field(&default_provenance, "command").contains("--case-timeout 60"));
    assert!(invoke_mode(
        "timeout-output",
        "--expectations-dir",
        &generated,
        &["--case-timeout", "60"]
    )
    .status
    .success());
    assert_eq!(calls(), before + 1, "same bound must resume");
    assert!(invoke_mode(
        "timeout-output",
        "--expectations-dir",
        &generated,
        &["--case-timeout", "61"]
    )
    .status
    .success());
    assert_eq!(
        calls(),
        before + 2,
        "changed timeout must invalidate cached results"
    );
    let changed = provenance();
    assert_ne!(
        field(&changed, "run_id"),
        field(&default_provenance, "run_id")
    );
    assert!(field(&changed, "config").contains("case-timeout=61"));
    let forwarded = fs::read_to_string(root.join("timeouts")).unwrap();
    assert!(forwarded.lines().rev().take(2).eq(["61", "60"]));
    for invalid in ["0", "-1", "no", "3601", "99999999999999999999"] {
        let outcome = invoke_mode(
            "invalid-timeout",
            "--expectations-dir",
            &generated,
            &["--case-timeout", invalid],
        );
        assert_eq!(outcome.status.code(), Some(2), "{invalid}");
        assert!(String::from_utf8_lossy(&outcome.stderr)
            .contains("--case-timeout needs seconds (1..3600)"));
    }
    assert_eq!(calls(), before + 2, "invalid bounds must not start workers");
}

/// No committed expectation records a compiler FAULT (architecture finding
/// F063).
///
/// A caught compiler panic is filed as `compiler-panicked:<phase>`, and the
/// whole-tree shards are the only place in the repository where the sweep's
/// per-case verdicts are written down. So this is the one gate that can
/// observe a panic over parse-phase negatives without running the corpus:
/// re-baselining a shard that records one would have to delete this line
/// first.
///
/// It is deliberately NOT in `corpus_conversion_equivalence.rs` beside
/// `XstReport::compiler_panics`. That corpus is a positive one — its four
/// `negative:` cases are all `phase: runtime` — and `compiler-panicked` is
/// raised only on the parse/resolution negative path, so the counter there is
/// structurally zero whatever the compiler does. A gate that cannot fail is
/// worse than no gate, because it reads like one.
#[test]
fn committed_expectations_record_no_compiler_fault() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("expectations/whole-tree");
    let mut shards = 0usize;
    let mut lines = 0usize;
    let mut offenders: Vec<String> = Vec::new();
    for entry in fs::read_dir(&dir).expect("the committed shards").flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|e| e == "txt")
            && path.file_name().is_some_and(|n| n != "manifest.txt")
        {
            shards += 1;
            let body = fs::read_to_string(&path).expect("a readable shard");
            for line in body.lines() {
                lines += 1;
                if line.contains("compiler-panicked:") {
                    offenders.push(format!("{}: {line}", path.display()));
                }
            }
        }
    }
    // The scan must have READ something. An empty or renamed directory would
    // otherwise pass this by finding nothing in nothing.
    assert!(
        shards > 100 && lines > 10_000,
        "only {shards} shard(s) and {lines} line(s) under {}: the scan is \
         broken, not the expectations",
        dir.display()
    );
    assert!(
        offenders.is_empty(),
        "the committed expectations record {} compiler fault(s). A panic is \
         an engine fault, not a coverage gap and not an excused skip; it is \
         never a baseline. Route the site through `Coder::report_kind` with a \
         kind, or fix the invariant, and re-run the sweep.\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
    eprintln!("expectations: {shards} shards, {lines} lines, 0 compiler faults");
}
