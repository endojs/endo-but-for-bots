//! The spec grade's committed records (design
//! `designs/ironhorse-test262-grading-discipline.md`, rollout step 2):
//! `expectations/known-failures.txt` and `expectations/exceptions.tsv` parse
//! as the grader reads them, the list is sorted and holds no panic, and the
//! hand sort of the 100 rows grade-migrate could not place covers exactly
//! those rows, each with a cause, and agrees with the list.
//!
//! The list itself is what `full-run.sh --update-known-failures` wrote from a
//! whole-tree sweep at the pinned test262; the nightly sweep's normal grade
//! is what proves it equals the sweep's misses.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use ironhorse_262::grade::{Exceptions, KnownFailures};

fn read(name: &str) -> String {
    fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("expectations")
            .join(name),
    )
    .unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn ids(text: &str) -> Vec<&str> {
    text.lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .collect()
}

#[test]
fn the_records_parse_and_the_list_is_sorted() {
    let text = read("known-failures.txt");
    let known = KnownFailures::parse(&text).expect("known-failures.txt parses");
    let lines = ids(&text);
    assert_eq!(known.len(), lines.len());
    let mut sorted = lines.clone();
    sorted.sort_unstable();
    assert_eq!(lines, sorted, "known-failures.txt is sorted (LC_ALL=C)");
    // Exceptions land only through a maintainer's review; none has yet.
    let exceptions = Exceptions::parse(&read("exceptions.tsv")).expect("exceptions.tsv parses");
    assert!(exceptions.is_empty());
    // The writer refused panics; a draft row with one would not be here.
    for id in ["built-ins/Temporal/Duration/prototype/toString/max-value.js:sloppy"] {
        assert!(
            !lines.contains(&id),
            "{id} passes since Duration strings stopped overflowing"
        );
    }
}

#[test]
fn the_hand_sort_covers_the_100_rows_and_agrees_with_the_list() {
    let drafts = read("grade-drafts/hand-sort.txt");
    let wanted: BTreeSet<&str> = ids(&drafts)
        .into_iter()
        .map(|l| l.split('\t').next().unwrap())
        .collect();
    assert_eq!(wanted.len(), 100);
    let known_text = read("known-failures.txt");
    let known: BTreeSet<&str> = ids(&known_text).into_iter().collect();
    let sorted = read("grade-drafts/hand-sort-causes.tsv");
    let mut seen = BTreeSet::new();
    for line in ids(&sorted) {
        let fields: Vec<&str> = line.split('\t').collect();
        assert_eq!(fields.len(), 5, "{line}");
        let (id, grade, cause, reason) = (fields[0], fields[2], fields[3], fields[4]);
        assert!(seen.insert(id), "duplicate {id}");
        assert!(
            [
                "engine bug",
                "missing feature",
                "harness",
                "expected-by-design"
            ]
            .contains(&cause),
            "{line}"
        );
        assert!(!reason.is_empty(), "{line}");
        match grade {
            "MISS" => assert!(known.contains(id), "{id} is a miss but not listed"),
            "PASS" => assert!(!known.contains(id), "{id} passes but is listed"),
            other => panic!("grade {other:?}: {line}"),
        }
    }
    assert_eq!(seen, wanted);
}
