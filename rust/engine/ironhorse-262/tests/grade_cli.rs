//! The spec grade through the real CLI (design
//! `designs/ironhorse-test262-grading-discipline.md`, rollout step 1):
//! `--known-failures`, `--exceptions` and `--grade` change the exit status
//! and add the report's `grade:` section, beside the oracle-axis gate.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

struct Fixture(PathBuf);

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Fixture {
    fn new() -> Fixture {
        Fixture::named("grade")
    }

    fn named(name: &str) -> Fixture {
        let root =
            std::env::temp_dir().join(format!("ironhorse-{name}-cli-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("test/language")).unwrap();
        fs::create_dir(root.join("harness")).unwrap();
        fs::write(root.join("harness/sta.js"), "").unwrap();
        // A raw case both engines pass.
        fs::write(
            root.join("test/language/pass.js"),
            "/*---\nflags: [raw]\n---*/\nif (1 + 1 !== 2) throw 'Test262Error: arithmetic';",
        )
        .unwrap();
        // The pinned oracle binds `mutabilities` and Ironhorse deliberately
        // does not, so this raw case fails on Ironhorse alone (the fixture
        // `expectation_cli.rs` uses).
        fs::write(
            root.join("test/language/miss.js"),
            "/*---\nflags: [raw]\n---*/\nif (typeof mutabilities === 'undefined') throw 'Test262Error: fixture failure';",
        )
        .unwrap();
        Fixture(root)
    }

    fn path(&self, name: &str) -> String {
        self.0.join(name).to_str().unwrap().to_string()
    }

    fn write(&self, name: &str, text: &str) -> String {
        fs::write(self.0.join(name), text).unwrap();
        self.path(name)
    }

    fn run(&self, flags: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_endot-ih"))
            .arg("--test262-dir")
            .arg(&self.0)
            .args(["--case-timeout", "5"])
            .args(flags)
            .arg("language")
            .env("GARDEN_TEST262_TIP", "grade-cli-fixture")
            .output()
            .expect("run endot-ih")
    }
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn the_spec_grade_gates_beside_the_oracle_axis() {
    let fixture = Fixture::new();
    // The oracle axis is quarantined by an observation list, so only the
    // spec grade decides the exit status below.
    let observations = fixture.path("observations.txt");
    let baseline = fixture.run(&["--update-expectations", &observations]);
    assert_eq!(baseline.status.code(), Some(1), "{}", stdout(&baseline));
    let observed = fs::read_to_string(&observations).unwrap();
    assert!(
        observed.contains("language/miss.js sloppy fail:"),
        "{observed}"
    );
    let miss_observation = observed
        .lines()
        .find(|l| l.starts_with("language/miss.js "))
        .and_then(|l| l.splitn(3, ' ').nth(2))
        .unwrap()
        .to_string();

    // No list: the miss is FAIL and the normal grade is red.
    let empty = fixture.write("empty.txt", "");
    let unlisted = fixture.run(&["--expectations", &observations, "--known-failures", &empty]);
    assert_eq!(unlisted.status.code(), Some(1), "{}", stdout(&unlisted));
    assert!(stdout(&unlisted).contains("GRADE NOT MET (normal): 1 failing row(s)"));
    assert!(stdout(&unlisted).contains("\"language/miss.js:sloppy\": FAIL"));

    // Listed: XFAIL is green under normal and red under strict.
    let known = fixture.write("known-failures.txt", "# fixture\nlanguage/miss.js:sloppy\n");
    let report = fixture.path("report.yaml");
    let normal = fixture.run(&[
        "--expectations",
        &observations,
        "--known-failures",
        &known,
        "--grade",
        "normal",
        "--report",
        &report,
    ]);
    assert!(normal.status.success(), "{}", stdout(&normal));
    let yaml = fs::read_to_string(&report).unwrap();
    assert!(
        yaml.contains("\ngrade:\n  gate: normal\n  result: pass\n  normal: pass\n  strict: fail\n"),
        "{yaml}"
    );
    assert!(
        yaml.contains(
            "  total: {PASS: 1, FAIL: 0, XFAIL: 1, XPASS: 0, EXCEPTION: 0, EXCLUDED: 0}\n"
        ),
        "{yaml}"
    );
    let strict = fixture.run(&[
        "--expectations",
        &observations,
        "--known-failures",
        &known,
        "--grade",
        "strict",
    ]);
    assert_eq!(strict.status.code(), Some(1), "{}", stdout(&strict));
    assert!(stdout(&strict).contains("GRADE NOT MET (strict)"));

    // A listed pass is XPASS, which fails the normal grade.
    let xpass = fixture.write(
        "xpass.txt",
        "language/pass.js:sloppy\nlanguage/miss.js:sloppy\n",
    );
    let out = fixture.run(&["--expectations", &observations, "--known-failures", &xpass]);
    assert_eq!(out.status.code(), Some(1), "{}", stdout(&out));
    assert!(stdout(&out).contains("\"language/pass.js:sloppy\": XPASS"));

    // An exception with the exact observation is EXCEPTION, green under both
    // grades; one byte of drift makes it FAIL.
    let exact = fixture.write(
        "exceptions.tsv",
        &format!(
            "language/miss.js\tEXCEPTION\t{}\tfixture: Ironhorse omits mutabilities\n",
            miss_observation
        ),
    );
    let out = fixture.run(&[
        "--expectations",
        &observations,
        "--exceptions",
        &exact,
        "--grade",
        "strict",
    ]);
    assert!(out.status.success(), "{}", stdout(&out));
    assert!(stdout(&out).contains("EXCEPTION: 1"));
    let drifted = fixture.write(
        "drifted.tsv",
        &format!(
            "language/miss.js\tEXCEPTION\t{}\tfixture\n",
            miss_observation.replace("fixture failure", "fixture failurE")
        ),
    );
    let out = fixture.run(&["--expectations", &observations, "--exceptions", &drifted]);
    assert_eq!(out.status.code(), Some(1), "{}", stdout(&out));

    // A malformed list fails closed before any case runs.
    let bad = fixture.write("bad.txt", "language/*.js:sloppy\n");
    let out = fixture.run(&["--known-failures", &bad]);
    assert_eq!(out.status.code(), Some(2), "{}", stdout(&out));
    assert!(String::from_utf8_lossy(&out.stderr).contains("wildcards"));
}

#[test]
fn the_spec_grade_judges_ironhorse_alone_and_writes_its_misses() {
    let fixture = Fixture::named("alone");
    // XS has no Temporal: the oracle throws its unresolved-name ReferenceError,
    // so the oracle axis can only skip this case, while Ironhorse runs it to a
    // normal return. The spec grade credits that pass; the observation list
    // keeps the oracle-relative skip.
    fs::write(
        fixture.0.join("test/language/alone.js"),
        "/*---\nflags: [raw]\n---*/\nif (typeof Temporal.Now.instant !== 'function') throw 'Test262Error: no Temporal';",
    )
    .unwrap();
    let observations = fixture.path("observations.txt");
    let baseline = fixture.run(&["--update-expectations", &observations]);
    assert_eq!(baseline.status.code(), Some(1), "{}", stdout(&baseline));
    let observed = fs::read_to_string(&observations).unwrap();
    assert!(
        observed.contains("language/alone.js sloppy skip:oracle-host-missing-temporal"),
        "{observed}"
    );

    let empty = fixture.write("empty.txt", "");
    let out = fixture.run(&[
        "--expectations",
        &observations,
        "--known-failures",
        &empty,
        "--grade",
        "normal",
    ]);
    let text = stdout(&out);
    assert_eq!(out.status.code(), Some(1), "{text}");
    assert!(text.contains("PASS: 2, FAIL: 1,"), "{text}");
    assert!(text.contains("\"language/miss.js:sloppy\": FAIL"), "{text}");
    assert!(!text.contains("alone.js"), "{text}");

    // The writer lists exactly the misses, and grading against that list
    // meets the normal grade.
    let written = fixture.path("known-failures.txt");
    let out = fixture.run(&[
        "--expectations",
        &observations,
        "--update-known-failures",
        &written,
    ]);
    // The writer run gates on the observation list, not on the grade.
    assert!(out.status.success(), "{}", stdout(&out));
    let list = fs::read_to_string(&written).unwrap();
    let ids: Vec<_> = list.lines().filter(|l| !l.starts_with('#')).collect();
    assert_eq!(ids, ["language/miss.js:sloppy"], "{list}");
    let out = fixture.run(&[
        "--expectations",
        &observations,
        "--known-failures",
        &written,
        "--grade",
        "normal",
    ]);
    assert!(out.status.success(), "{}", stdout(&out));
}
