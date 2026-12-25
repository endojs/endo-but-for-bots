//! Staging is scored apart (design
//! `designs/ironhorse-test262-grading-discipline.md`, rollout step 3): the
//! whole-tree sweep never discovers `staging/`, `full-run.sh --staging`
//! sweeps it alone into its own shards and known-failures list, a case in
//! both staging and a proposal counts once, under staging, and staging's
//! spec grade is informational: it never fails the sweep.

#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct Fixture(PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run(command: &mut Command) {
    let output = command.output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn commit(path: &Path) {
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

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

// Each case runs in both modes, so each counts two rows.
const PASS: &str = "/*---\n---*/\n42;\n";
const FAIL: &str = "/*---\n---*/\nthrow 'Test262Error: fixture failure';\n";
const PROPOSAL_PASS: &str = "/*---\nfeatures: [fixture-proposal]\n---*/\n42;\n";
const PROPOSAL_FAIL: &str =
    "/*---\nfeatures: [fixture-proposal]\n---*/\nthrow 'Test262Error: fixture failure';\n";

#[test]
fn staging_is_swept_apart_counted_once_and_never_fails_the_grade() {
    let fixture =
        Fixture(std::env::temp_dir().join(format!("ih262-staging-{}", std::process::id())));
    let root = &fixture.0;
    let _ = fs::remove_dir_all(root);
    let scripts = root.join("rust/engine/ironhorse-262/scripts");
    let corpus = root.join("corpus");
    let target = root.join("target");
    fs::create_dir_all(&scripts).unwrap();
    fs::create_dir_all(target.join("release")).unwrap();
    fs::create_dir_all(root.join("bin")).unwrap();
    for name in ["full-run.sh", "expectation-shards.sh"] {
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR"))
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
    write(&corpus.join("harness/sta.js"), "");
    write(&corpus.join("harness/assert.js"), "");
    write(
        &corpus.join("features.txt"),
        "## Proposed language features\n#\n# A fixture proposal\nfixture-proposal\n\n## Standard language features\n#\nAggregateError\n",
    );
    write(&corpus.join("test/language/pass.js"), PASS);
    write(&corpus.join("test/language/proposal.js"), PROPOSAL_PASS);
    write(&corpus.join("test/language/fail.js"), FAIL);
    write(&corpus.join("test/staging/pass.js"), PASS);
    write(&corpus.join("test/staging/fail.js"), FAIL);
    write(&corpus.join("test/staging/proposal/both.js"), PROPOSAL_FAIL);
    commit(&corpus);
    write(&root.join("c/moddable/fixture"), "fixture");
    commit(&root.join("c/moddable"));
    write(
        &root.join(".gitignore"),
        "bin/\ntarget/\nout-*/\nrecords/\n",
    );
    commit(root);
    let cargo = root.join("bin/cargo");
    fs::write(&cargo, "#!/bin/sh\nexit 0\n").unwrap();
    fs::set_permissions(&cargo, fs::Permissions::from_mode(0o755)).unwrap();
    std::os::unix::fs::symlink(
        env!("CARGO_BIN_EXE_ironhorse-262-report"),
        target.join("release/ironhorse-262-report"),
    )
    .unwrap();
    std::os::unix::fs::symlink(
        env!("CARGO_BIN_EXE_endot-ih"),
        target.join("release/endot-ih"),
    )
    .unwrap();
    let records = root.join("records");
    fs::create_dir_all(&records).unwrap();
    let sweep = |output: &str, extra: &[&str]| -> Output {
        Command::new("bash")
            .arg(scripts.join("full-run.sh"))
            .arg("--test262-dir")
            .arg(&corpus)
            .arg("--output")
            .arg(root.join(output))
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
            .output()
            .unwrap()
    };
    let record = |name: &str| records.join(name).to_string_lossy().into_owned();
    let read = |path: &Path| fs::read_to_string(path).unwrap();

    // Generation: the staging sweep writes its own manifest, shards and
    // known-failures list, holding staging alone; the whole tree's hold
    // none of staging.
    let staging_shards = record("staging");
    let staging_known = record("known-failures-staging.txt");
    let generated = sweep(
        "out-staging-update",
        &[
            "--staging",
            "--update-expectations-dir",
            &staging_shards,
            "--update-known-failures",
            &staging_known,
        ],
    );
    assert!(generated.status.success(), "{}", stderr(&generated));
    assert_eq!(
        read(&records.join("staging/manifest.txt")),
        "staging/proposal@@0000\nstaging@@0000\n"
    );
    let known = read(Path::new(&staging_known));
    let ids: Vec<&str> = known.lines().filter(|l| !l.starts_with('#')).collect();
    assert_eq!(
        ids,
        [
            "staging/fail.js:sloppy",
            "staging/fail.js:strict",
            "staging/proposal/both.js:sloppy",
            "staging/proposal/both.js:strict",
        ]
    );
    let whole_shards = record("whole-tree");
    let whole_known = record("known-failures.txt");
    let generated = sweep(
        "out-whole-update",
        &[
            "--update-expectations-dir",
            &whole_shards,
            "--update-known-failures",
            &whole_known,
        ],
    );
    assert!(generated.status.success(), "{}", stderr(&generated));
    assert_eq!(
        read(&records.join("whole-tree/manifest.txt")),
        "language@@0000\n"
    );
    assert!(!read(Path::new(&whole_known)).contains("staging/"));

    // Grading against an empty list: the staging misses are FAILs, reported
    // under the staging tree, and the sweep still succeeds.
    let empty = record("empty.txt");
    fs::write(&empty, "").unwrap();
    let graded = sweep(
        "out-staging-graded",
        &[
            "--staging",
            "--expectations-dir",
            &staging_shards,
            "--known-failures",
            &empty,
            "--grade",
            "normal",
        ],
    );
    assert!(graded.status.success(), "{}", stderr(&graded));
    let summary = read(&root.join("out-staging-graded/grade-summary.txt"));
    assert!(
        summary.starts_with("grade: normal (informational: staging"),
        "{summary}"
    );
    assert!(
        summary.contains(
            "  total: {PASS: 2, FAIL: 4, XFAIL: 0, XPASS: 0, EXCEPTION: 0, EXCLUDED: 0}\n"
        ),
        "{summary}"
    );
    assert!(
        summary.contains(
            "    \"staging\": {PASS: 2, FAIL: 4, XFAIL: 0, XPASS: 0, EXCEPTION: 0, EXCLUDED: 0}\n"
        ),
        "{summary}"
    );
    // The staging case that declares a proposal counts once, under staging.
    assert!(
        summary.contains(
            "  proposals: {PASS: 0, FAIL: 0, XFAIL: 0, XPASS: 0, EXCEPTION: 0, EXCLUDED: 0}\n"
        ),
        "{summary}"
    );
    let provenance = read(&root.join("out-staging-graded/provenance.json"));
    assert!(
        provenance.contains("\"scope\": \"staging\""),
        "{provenance}"
    );
    let html = read(&root.join("out-staging-graded/report.html"));
    assert!(html.contains("staging tree, scored apart"), "{html}");

    // Against its own list the staging grade has no FAIL and no XPASS.
    let graded = sweep(
        "out-staging-listed",
        &[
            "--staging",
            "--expectations-dir",
            &staging_shards,
            "--known-failures",
            &staging_known,
            "--grade",
            "normal",
        ],
    );
    assert!(graded.status.success(), "{}", stderr(&graded));
    let summary = read(&root.join("out-staging-listed/grade-summary.txt"));
    assert!(
        summary.contains(
            "  total: {PASS: 2, FAIL: 0, XFAIL: 4, XPASS: 0, EXCEPTION: 0, EXCLUDED: 0}\n"
        ),
        "{summary}"
    );

    // The same grade on the whole tree gates: its FAIL fails the sweep, and
    // its proposal case counts on the proposals line.
    let graded = sweep(
        "out-whole-graded",
        &[
            "--expectations-dir",
            &whole_shards,
            "--known-failures",
            &empty,
            "--grade",
            "normal",
        ],
    );
    assert_eq!(graded.status.code(), Some(1), "{}", stderr(&graded));
    let summary = read(&root.join("out-whole-graded/grade-summary.txt"));
    assert!(summary.starts_with("grade: normal\n"), "{summary}");
    assert!(
        summary.contains(
            "    \"language\": {PASS: 4, FAIL: 2, XFAIL: 0, XPASS: 0, EXCEPTION: 0, EXCLUDED: 0}\n"
        ),
        "{summary}"
    );
    assert!(!summary.contains("\"staging\""), "{summary}");
    assert!(
        summary.contains(
            "  proposals: {PASS: 2, FAIL: 0, XFAIL: 0, XPASS: 0, EXCEPTION: 0, EXCLUDED: 0}\n"
        ),
        "{summary}"
    );
    let html = read(&root.join("out-whole-graded/report.html"));
    assert!(html.contains("excluding staging (scored apart)"), "{html}");

    // An observation drift in staging still fails the staging sweep: only
    // the grade is informational.
    let drifted = root.join("records/staging-drifted");
    fs::create_dir_all(&drifted).unwrap();
    for entry in fs::read_dir(&staging_shards).unwrap() {
        let entry = entry.unwrap();
        let text = read(&entry.path()).replace(" pass\n", " fail:\"drift\"\n");
        fs::write(drifted.join(entry.file_name()), text).unwrap();
    }
    let drift = sweep(
        "out-staging-drift",
        &[
            "--staging",
            "--expectations-dir",
            &drifted.to_string_lossy(),
            "--known-failures",
            &staging_known,
            "--grade",
            "normal",
        ],
    );
    assert_eq!(drift.status.code(), Some(1), "{}", stderr(&drift));

    // Scope refusals: staging only through --staging, and --staging only
    // over staging.
    let refused = sweep("out-refused", &["--subtree", "staging/proposal"]);
    assert_eq!(refused.status.code(), Some(2));
    assert!(stderr(&refused).contains("sweep it with --staging"));
    let refused = sweep("out-refused", &["--staging", "--subtree", "language"]);
    assert_eq!(refused.status.code(), Some(2));
    assert!(stderr(&refused).contains("--staging takes a --subtree under staging/"));
    let subtree = sweep(
        "out-staging-subtree",
        &[
            "--staging",
            "--subtree",
            "staging/proposal",
            "--expectations-dir",
            &staging_shards,
        ],
    );
    assert!(subtree.status.success(), "{}", stderr(&subtree));
    assert!(read(&root.join("out-staging-subtree/discovery.txt")) == "staging/proposal@@0000\n");
}
