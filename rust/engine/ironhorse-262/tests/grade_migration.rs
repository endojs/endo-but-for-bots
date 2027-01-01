//! The committed spec-grade drafts under `expectations/grade-drafts/` are
//! exactly what `grade-migrate` makes of the committed whole-tree lists:
//! rows in equal rows out, no row is refused (the five Temporal panics the
//! first sweep recorded are fixed), and grading the lists against their own
//! drafts leaves only the rows the design sends elsewhere (the
//! oracle-missing rerun and the hand sort).
//!
//! A re-record of `expectations/whole-tree/` regenerates the drafts with
//! `grade-migrate expectations/whole-tree expectations/grade-drafts`.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::Command;

use ironhorse_262::expectations::Expectations;
use ironhorse_262::grade::{grade, Exceptions, GradeMode, KnownFailures, Verdict};

#[test]
fn the_drafts_are_the_mechanical_migration_of_the_whole_tree_lists() {
    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let lists = crate_dir.join("expectations/whole-tree");
    let drafts = crate_dir.join("expectations/grade-drafts");
    let out = std::env::temp_dir().join(format!("ironhorse-grade-migrate-{}", std::process::id()));
    let _ = fs::remove_dir_all(&out);
    let run = Command::new(env!("CARGO_BIN_EXE_grade-migrate"))
        .arg(&lists)
        .arg(&out)
        .output()
        .expect("run grade-migrate");
    let stdout = String::from_utf8_lossy(&run.stdout).into_owned();
    assert_eq!(
        run.status.code(),
        Some(0),
        "no row refuses the pass: {stdout}"
    );
    assert!(!stdout.contains("MIGRATION REFUSED"), "{stdout}");
    assert!(stdout.contains("refused: 0\n"), "{stdout}");
    for name in [
        "known-failures.txt",
        "exceptions.tsv",
        "rerun-oracle-missing.txt",
        "hand-sort.txt",
        "refused.txt",
        "report.txt",
    ] {
        assert!(
            fs::read(out.join(name)).unwrap() == fs::read(drafts.join(name)).unwrap(),
            "{name} differs from the committed draft; regenerate with grade-migrate"
        );
    }
    let report = fs::read_to_string(drafts.join("report.txt")).unwrap();
    let field = |name: &str| {
        report
            .lines()
            .find_map(|l| l.strip_prefix(name))
            .unwrap()
            .trim()
            .to_string()
    };
    assert_eq!(field("rows-in:"), field("rows-out:"));
    for line in report.split("per-slice:").nth(1).unwrap().lines().skip(1) {
        let cols: Vec<&str> = line.split('\t').collect();
        assert_eq!(cols[1], cols[2], "{line}");
    }

    // Grade every recorded row against the drafts.
    let mut rows = BTreeMap::new();
    for entry in fs::read_dir(&lists).unwrap() {
        let path = entry.unwrap().path();
        if path.file_name().unwrap() == "manifest.txt" {
            continue;
        }
        let list = Expectations::parse(&fs::read_to_string(&path).unwrap()).unwrap();
        rows.extend(list.entries);
    }
    assert_eq!(rows.len().to_string(), field("rows-in:"));
    let known =
        KnownFailures::parse(&fs::read_to_string(drafts.join("known-failures.txt")).unwrap())
            .unwrap();
    let exceptions =
        Exceptions::parse(&fs::read_to_string(drafts.join("exceptions.tsv")).unwrap()).unwrap();
    let g = grade(&rows, &known, &exceptions);
    let totals = g.totals();
    let count = |v: Verdict| totals.get(&v).copied().unwrap_or(0);
    let elsewhere = |name: &str| {
        fs::read_to_string(drafts.join(name))
            .unwrap()
            .lines()
            .filter(|l| !l.starts_with('#'))
            .count()
    };
    assert_eq!(count(Verdict::XFail), known.len());
    assert_eq!(count(Verdict::XPass), 0);
    assert_eq!(
        count(Verdict::Fail),
        elsewhere("rerun-oracle-missing.txt")
            + elsewhere("hand-sort.txt")
            + elsewhere("refused.txt")
    );
    assert!(!g.passes(GradeMode::Normal));
    let _ = fs::remove_dir_all(&out);
}
