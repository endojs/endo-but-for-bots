//! grade-migrate: the one mechanical pass that turns the whole-tree
//! observation lists into the spec grade's draft records (the grading
//! design's § Migration of today's lists, rollout step 2).
//!
//! ```text
//! grade-migrate <whole-tree-dir> <out-dir>
//! ```
//!
//! Reads every list the manifest names and writes, under `<out-dir>`:
//! `known-failures.txt` and `exceptions.tsv` (the drafts),
//! `rerun-oracle-missing.txt` (cases XS cannot judge, to rerun on Iron
//! Horse alone), `hand-sort.txt` (rows no rule places), `refused.txt` (the
//! panic, interrupted and quarantined rows, which are fixed, never listed)
//! and `report.txt`, which counts rows in and rows out per slice and in
//! total. Exits 1 when any row is refused, as the design requires, after
//! writing everything else; exits 2 when rows in and rows out differ.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ironhorse_262::expectations::Expectations;
use ironhorse_262::grade::{case_id, migrate, KnownFailures, Migration};

fn fail(msg: &str) -> ! {
    eprintln!("grade-migrate: {msg}");
    std::process::exit(2);
}

/// The list file a manifest entry names: the entry, percent-encoded.
fn list_file(dir: &Path, entry: &str) -> PathBuf {
    let mut name = String::new();
    for c in entry.chars() {
        match c {
            '/' => name.push_str("%2F"),
            '@' => name.push_str("%40"),
            '%' => name.push_str("%25"),
            c => name.push(c),
        }
    }
    dir.join(format!("{name}.txt"))
}

fn write(path: &Path, text: &str) {
    std::fs::write(path, text)
        .unwrap_or_else(|e| fail(&format!("could not write {}: {e}", path.display())));
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [dir, out] = args.as_slice() else {
        fail("usage: grade-migrate <whole-tree-dir> <out-dir>");
    };
    let (dir, out) = (Path::new(dir), Path::new(out));
    let manifest = std::fs::read_to_string(dir.join("manifest.txt"))
        .unwrap_or_else(|e| fail(&format!("could not read the manifest: {e}")));
    std::fs::create_dir_all(out).unwrap_or_else(|e| fail(&format!("{}: {e}", out.display())));

    let mut total = Migration::default();
    let mut tip = String::new();
    let mut per_slice = String::new();
    let mut slices = 0usize;
    for entry in manifest
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        let path = list_file(dir, entry);
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| fail(&format!("{}: {e}", path.display())));
        let list = Expectations::parse(&text)
            .unwrap_or_else(|e| fail(&format!("{}: {e}", path.display())));
        if tip.is_empty() {
            tip = list.header.tip.clone();
        } else if list.header.tip != tip {
            fail(&format!(
                "{} is at tip {}, not {tip}",
                path.display(),
                list.header.tip
            ));
        }
        let slice = migrate(&list.entries);
        if slice.rows_in != slice.rows_out() {
            fail(&format!(
                "{entry}: {} rows in, {} rows out",
                slice.rows_in,
                slice.rows_out()
            ));
        }
        let before =
            total.known.len() + total.rerun.len() + total.hand_sort.len() + total.refused.len();
        let recorded =
            slice.known.len() + slice.rerun.len() + slice.hand_sort.len() + slice.refused.len();
        per_slice.push_str(&format!(
            "{entry}\t{}\t{}\n",
            slice.rows_in,
            slice.rows_out()
        ));
        total.absorb(slice);
        let after =
            total.known.len() + total.rerun.len() + total.hand_sort.len() + total.refused.len();
        if after != before + recorded {
            fail(&format!("{entry}: a row is recorded by two slices"));
        }
        slices += 1;
    }
    if total.rows_in != total.rows_out() {
        fail(&format!(
            "{} rows in, {} rows out",
            total.rows_in,
            total.rows_out()
        ));
    }

    let header = format!(
        "DRAFT from the whole-tree observation lists at test262 {tip}\n\
         ({} slices, {} rows in); not yet gating",
        slices, total.rows_in
    );
    let known = KnownFailures::write(
        &format!(
            "{header}\nexact case:mode IDs the spec grade expects to miss; may only shrink\n\
             the oracle-missing rerun and the staging sweep will add rows"
        ),
        &total.known,
    )
    .unwrap_or_else(|_| fail("a refused row reached the known failures"));
    write(&out.join("known-failures.txt"), &known);
    write(
        &out.join("exceptions.tsv"),
        &total.exceptions.to_text(&format!(
            "{header}\ncase\tkind\tobservation\treason; every row needs a maintainer's review"
        )),
    );
    let ids = |keys: &mut dyn Iterator<Item = &(String, ironhorse_262::expectations::Mode)>| {
        keys.map(|(p, m)| format!("{}\n", case_id(p, *m)))
            .collect::<String>()
    };
    write(
        &out.join("rerun-oracle-missing.txt"),
        &format!(
            "# {}\n{}",
            header.replace('\n', "\n# "),
            ids(&mut total.rerun.iter())
        ),
    );
    let with_obs = |rows: &BTreeMap<_, ironhorse_262::expectations::Outcome>| {
        rows.iter()
            .map(|((p, m), o): (&(String, _), _)| {
                format!("{}\t{}\n", case_id(p, *m), o.serialize())
            })
            .collect::<String>()
    };
    write(
        &out.join("hand-sort.txt"),
        &format!(
            "# {}\n{}",
            header.replace('\n', "\n# "),
            with_obs(&total.hand_sort)
        ),
    );
    write(
        &out.join("refused.txt"),
        &format!(
            "# {}\n{}",
            header.replace('\n', "\n# "),
            with_obs(&total.refused)
        ),
    );

    let mut report = format!(
        "grade-migrate: {} slices at test262 {tip}\nrows-in: {}\nrows-out: {}\n",
        slices,
        total.rows_in,
        total.rows_out()
    );
    for (label, n) in &total.counts {
        report.push_str(&format!("  {n:>6}  {label}\n"));
    }
    report.push_str(&format!(
        "known-failures: {}\nexception-drafts: {} cases\nrerun-oracle-missing: {}\nhand-sort: {}\nrefused: {}\n",
        total.known.len(),
        total.exceptions.len(),
        total.rerun.len(),
        total.hand_sort.len(),
        total.refused.len()
    ));
    report.push_str("per-slice: (slice, rows in, rows out)\n");
    report.push_str(&per_slice);
    write(&out.join("report.txt"), &report);
    print!("{}", report.split("per-slice:").next().unwrap_or(""));
    if !total.refused.is_empty() {
        println!(
            "MIGRATION REFUSED: {} panic, interrupted or quarantined row(s) must be fixed first (refused.txt)",
            total.refused.len()
        );
        std::process::exit(1);
    }
}
