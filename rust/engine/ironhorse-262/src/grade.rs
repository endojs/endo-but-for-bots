//! The spec grade: test262 graded on Iron Horse's own observations, beside
//! the oracle-agreement axis (design
//! `designs/ironhorse-test262-grading-discipline.md`, rollout step 1).
//!
//! Every observed (case, mode) receives one verdict:
//!
//! - `PASS`: passed.
//! - `FAIL`: did not pass and is listed nowhere, or is a panic, an
//!   interrupted run or a quarantined worker, which no list can excuse.
//! - `XFAIL`: did not pass and its exact `case:mode` ID is a known failure.
//! - `XPASS`: passed although listed. It still counts as a raw pass.
//! - `EXCEPTION`: did not pass, and every mode of the case reproduces the
//!   exact observation an `EXCEPTION` or `CONFLICT` row records. A miss.
//! - `EXCLUDED`: as `EXCEPTION`, for an `INVALID_TEST` row (one that cites
//!   the 40-hex upstream commit that fixed the test after the pin). Not
//!   graded.
//!
//! *Normal* grading fails on `FAIL` and `XPASS`; *strict* grading also fails
//! on `XFAIL`. Strict changes only the grading, never the run, so both
//! grades come from one sweep.
//!
//! The observation a row is graded on is the run's per-mode outcome, the
//! same token the observation lists record (`pass`, `fail:"…"`,
//! `skip:…`). Only `pass` earns credit: a shared failure, a limit abort, an
//! oracle-dependent skip or a named gap is a miss on this axis, whatever
//! the oracle axis says of it.

use std::collections::{BTreeMap, BTreeSet};

use crate::expectations::{Key, Mode, Outcome};

/// One graded row's verdict.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Verdict {
    Pass,
    Fail,
    XFail,
    XPass,
    Exception,
    Excluded,
}

impl Verdict {
    pub const ALL: [Verdict; 6] = [
        Verdict::Pass,
        Verdict::Fail,
        Verdict::XFail,
        Verdict::XPass,
        Verdict::Exception,
        Verdict::Excluded,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Verdict::Pass => "PASS",
            Verdict::Fail => "FAIL",
            Verdict::XFail => "XFAIL",
            Verdict::XPass => "XPASS",
            Verdict::Exception => "EXCEPTION",
            Verdict::Excluded => "EXCLUDED",
        }
    }
}

/// `--grade normal|strict`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GradeMode {
    Normal,
    Strict,
}

impl GradeMode {
    pub fn parse(token: &str) -> Option<GradeMode> {
        match token {
            "normal" => Some(GradeMode::Normal),
            "strict" => Some(GradeMode::Strict),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            GradeMode::Normal => "normal",
            GradeMode::Strict => "strict",
        }
    }

    /// Does a row with this verdict fail the grade?
    pub fn fails_on(self, verdict: Verdict) -> bool {
        match verdict {
            Verdict::Fail | Verdict::XPass => true,
            Verdict::XFail => self == GradeMode::Strict,
            Verdict::Pass | Verdict::Exception | Verdict::Excluded => false,
        }
    }
}

/// The three kinds an exception row may carry (jillclimb's
/// `exceptions.bzl:10`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ExceptionKind {
    /// An accepted gap with a reason. A miss.
    Exception,
    /// The test contradicts the standard or another test, cited by path. A
    /// miss.
    Conflict,
    /// Excluded, and only with the 40-hex upstream commit that fixed the
    /// test after the pin.
    InvalidTest,
}

impl ExceptionKind {
    pub fn parse(token: &str) -> Option<ExceptionKind> {
        match token {
            "EXCEPTION" => Some(ExceptionKind::Exception),
            "CONFLICT" => Some(ExceptionKind::Conflict),
            "INVALID_TEST" => Some(ExceptionKind::InvalidTest),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            ExceptionKind::Exception => "EXCEPTION",
            ExceptionKind::Conflict => "CONFLICT",
            ExceptionKind::InvalidTest => "INVALID_TEST",
        }
    }
}

/// Why an observation can never be excused by a list: a panic, an
/// interrupted (timed-out) run or a quarantined worker. `None` for an
/// ordinary observation.
pub fn refusal(outcome: &Outcome) -> Option<&'static str> {
    let reason = match outcome {
        Outcome::Pass => return None,
        Outcome::Fail(reason) | Outcome::Skip(reason) => reason.as_str(),
    };
    if reason.starts_with("ironhorse-worker-panic") || reason.contains("panicked") {
        Some("panic")
    } else if reason.starts_with("ironhorse-hang") {
        Some("interrupted")
    } else if reason.starts_with("quarantine:") {
        Some("quarantined")
    } else {
        None
    }
}

/// The exact observation an exception row matches: the serialized outcome
/// token the observation lists already use.
pub fn observation(outcome: &Outcome) -> String {
    outcome.serialize()
}

/// Format a `case:mode` ID.
pub fn case_id(path: &str, mode: Mode) -> String {
    format!("{}:{}", path, mode.as_str())
}

/// Parse a `case:mode` ID.
pub fn parse_case_id(id: &str) -> Result<Key, String> {
    let (path, mode) = id
        .rsplit_once(':')
        .ok_or_else(|| format!("{id:?} is not a case:mode ID"))?;
    let mode = Mode::parse(mode).ok_or_else(|| format!("{id:?}: mode must be sloppy or strict"))?;
    if path.is_empty() || path.chars().any(char::is_whitespace) {
        return Err(format!("{id:?}: bad case path"));
    }
    if path.contains(['*', '?', '[', ']']) {
        return Err(format!("{id:?}: wildcards are not allowed; list exact IDs"));
    }
    Ok((path.to_string(), mode))
}

/// `expectations/known-failures.txt`: exact `case:mode` IDs, one per line.
/// Blank lines and `#` comments are ignored. No wildcards, no duplicates.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct KnownFailures {
    pub ids: BTreeSet<Key>,
}

impl KnownFailures {
    pub fn parse(text: &str) -> Result<KnownFailures, String> {
        let mut ids = BTreeSet::new();
        for (i, raw) in text.lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let key = parse_case_id(line).map_err(|e| format!("line {}: {}", i + 1, e))?;
            if !ids.insert(key) {
                return Err(format!("line {}: duplicate ID {:?}", i + 1, line));
            }
        }
        Ok(KnownFailures { ids })
    }

    /// The list writer. It refuses any row whose observation is a panic, an
    /// interrupted run or a quarantined worker: those are fixed, never
    /// listed. Returns the text, or the refused IDs.
    pub fn write(
        header: &str,
        rows: &BTreeMap<Key, Outcome>,
    ) -> Result<String, Vec<(String, &'static str)>> {
        let refused: Vec<_> = rows
            .iter()
            .filter_map(|((path, mode), outcome)| {
                refusal(outcome).map(|why| (case_id(path, *mode), why))
            })
            .collect();
        if !refused.is_empty() {
            return Err(refused);
        }
        let mut s = String::new();
        for line in header.lines() {
            s.push_str("# ");
            s.push_str(line);
            s.push('\n');
        }
        for ((path, mode), outcome) in rows {
            if *outcome != Outcome::Pass {
                s.push_str(&case_id(path, *mode));
                s.push('\n');
            }
        }
        Ok(s)
    }

    pub fn len(&self) -> usize {
        self.ids.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }
}

/// One `expectations/exceptions.tsv` row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExceptionRow {
    pub path: String,
    pub kind: ExceptionKind,
    /// The exact observation, unescaped.
    pub observation: String,
    pub reason: String,
}

/// Escape a TSV field: backslash, tab, newline and carriage return.
pub fn tsv_escape(field: &str) -> String {
    let mut s = String::with_capacity(field.len());
    for c in field.chars() {
        match c {
            '\\' => s.push_str("\\\\"),
            '\t' => s.push_str("\\t"),
            '\n' => s.push_str("\\n"),
            '\r' => s.push_str("\\r"),
            c => s.push(c),
        }
    }
    s
}

/// The inverse of [`tsv_escape`]; an unknown escape is an error.
pub fn tsv_unescape(field: &str) -> Result<String, String> {
    let mut s = String::with_capacity(field.len());
    let mut chars = field.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            s.push(c);
            continue;
        }
        match chars.next() {
            Some('\\') => s.push('\\'),
            Some('t') => s.push('\t'),
            Some('n') => s.push('\n'),
            Some('r') => s.push('\r'),
            other => {
                return Err(format!(
                    "bad escape \\{}",
                    other.map(String::from).unwrap_or_default()
                ))
            }
        }
    }
    Ok(s)
}

fn has_upstream_commit(reason: &str) -> bool {
    reason
        .split(|c: char| !c.is_ascii_hexdigit())
        .any(|word| word.len() == 40)
}

fn cites_test_path(reason: &str) -> bool {
    reason
        .split(|c: char| c.is_whitespace() || c == ',' || c == '(' || c == ')')
        .any(|word| word.ends_with(".js") && word.contains('/'))
}

/// An observation that names a missing feature explicitly, the only kind a
/// "missing prerequisite" reason may excuse. A throw never does.
fn is_missing_feature_observation(observation: &str) -> bool {
    observation.starts_with("skip:")
        && [
            "feature:",
            "missing",
            "unimplemented",
            "unsupported",
            "structural:",
        ]
        .iter()
        .any(|marker| observation.contains(marker))
}

impl ExceptionRow {
    pub fn to_line(&self) -> String {
        format!(
            "{}\t{}\t{}\t{}\n",
            self.path,
            self.kind.as_str(),
            tsv_escape(&self.observation),
            tsv_escape(&self.reason)
        )
    }

    fn validate(&self) -> Result<(), String> {
        if self.path.is_empty() || self.path.contains(['*', '?', '[', ']']) {
            return Err(format!("{:?}: exact case paths only", self.path));
        }
        let outcome = Outcome::parse(&self.observation)
            .ok_or_else(|| format!("{:?} is not an observation", self.observation))?;
        if outcome == Outcome::Pass {
            return Err("a pass needs no exception".to_string());
        }
        if let Some(why) = refusal(&outcome) {
            return Err(format!(
                "a {why} observation can never be an exception; fix it"
            ));
        }
        if self.reason.trim().is_empty() {
            return Err("an exception needs a reason".to_string());
        }
        if self
            .reason
            .to_ascii_lowercase()
            .contains("missing prerequisite")
            && !is_missing_feature_observation(&self.observation)
        {
            return Err(
                "a \"missing prerequisite\" reason matches only an explicit missing-feature \
                 observation, never a throw"
                    .to_string(),
            );
        }
        match self.kind {
            ExceptionKind::Exception => {}
            ExceptionKind::Conflict => {
                if !cites_test_path(&self.reason) {
                    return Err("a CONFLICT must cite the contradicting test by path".to_string());
                }
            }
            ExceptionKind::InvalidTest => {
                if !has_upstream_commit(&self.reason) {
                    return Err(
                        "an INVALID_TEST must cite the 40-hex upstream commit that fixed it"
                            .to_string(),
                    );
                }
            }
        }
        Ok(())
    }
}

/// `expectations/exceptions.tsv`: case path, kind, exact escaped
/// observation, reason. `#` comments and blank lines are ignored.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Exceptions {
    pub rows: BTreeMap<String, ExceptionRow>,
}

impl Exceptions {
    pub fn parse(text: &str) -> Result<Exceptions, String> {
        let mut rows = BTreeMap::new();
        for (i, raw) in text.lines().enumerate() {
            let at = |e: String| format!("line {}: {}", i + 1, e);
            if raw.trim().is_empty() || raw.starts_with('#') {
                continue;
            }
            let fields: Vec<&str> = raw.split('\t').collect();
            if fields.len() != 4 {
                return Err(at(format!(
                    "want 4 tab-separated fields (case, kind, observation, reason), got {}",
                    fields.len()
                )));
            }
            let kind = ExceptionKind::parse(fields[1]).ok_or_else(|| {
                at(format!(
                    "kind {:?} is not EXCEPTION, CONFLICT or INVALID_TEST",
                    fields[1]
                ))
            })?;
            let row = ExceptionRow {
                path: fields[0].to_string(),
                kind,
                observation: tsv_unescape(fields[2]).map_err(at)?,
                reason: tsv_unescape(fields[3]).map_err(at)?,
            };
            row.validate().map_err(at)?;
            if rows.insert(row.path.clone(), row).is_some() {
                return Err(at(format!("duplicate case {:?}", fields[0])));
            }
        }
        Ok(Exceptions { rows })
    }

    pub fn to_text(&self, header: &str) -> String {
        let mut s = String::new();
        for line in header.lines() {
            s.push_str("# ");
            s.push_str(line);
            s.push('\n');
        }
        for row in self.rows.values() {
            s.push_str(&row.to_line());
        }
        s
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
}

/// One graded (case, mode).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GradedRow {
    pub path: String,
    pub mode: Mode,
    pub verdict: Verdict,
    /// Set when the row is a `FAIL` because its observation is refused.
    pub refused: Option<&'static str>,
}

/// The bucket a case is counted under: its test262 tree (`annexB`,
/// `built-ins`, `intl402`, `language`, `staging`, …).
pub fn tree(path: &str) -> &str {
    let path = path.strip_prefix("test/").unwrap_or(path);
    path.split('/').next().unwrap_or(path)
}

/// The test262 tree a sweep scores apart from the whole tree: its grade is
/// reported, never gated (Kris's answer 5: staging is informational until
/// parity closes).
pub const STAGING: &str = "staging";

/// Is this case in the staging tree?
pub fn is_staging(path: &str) -> bool {
    tree(path) == STAGING
}

/// The unfinished-proposal feature flags of a test262 `features.txt`: the
/// names under `## Proposed language features`, up to `## Standard language
/// features`, less comments.
pub fn proposal_features(features_txt: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut in_proposals = false;
    for line in features_txt.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("## ") {
            let heading = trimmed.trim_start_matches('#').trim();
            if heading == "Proposed language features" {
                in_proposals = true;
                continue;
            }
            if heading == "Standard language features" || heading == "Test-Harness Features" {
                in_proposals = false;
                continue;
            }
        }
        if !in_proposals {
            continue;
        }
        let name = trimmed.split('#').next().unwrap_or("").trim();
        if !name.is_empty() {
            out.insert(name.to_string());
        }
    }
    out
}

/// A run's spec grade.
#[derive(Debug, Clone, Default)]
pub struct Grade {
    pub rows: Vec<GradedRow>,
    pub known_failures: usize,
    pub exceptions: usize,
    /// Listed IDs the run did not observe: informational (a slice run sees
    /// only its slice).
    pub unobserved_known: usize,
    /// The observed cases that declare an unfinished-proposal feature. The
    /// `proposals:` line counts them apart, less any staging case: a case in
    /// both staging and a proposal counts once, under staging (design § The
    /// corpus is the whole pin; jillclimb's conformance skill).
    pub proposal_cases: BTreeSet<String>,
}

impl Grade {
    /// Counts per verdict, per tree.
    pub fn by_tree(&self) -> BTreeMap<String, BTreeMap<Verdict, usize>> {
        let mut out: BTreeMap<String, BTreeMap<Verdict, usize>> = BTreeMap::new();
        for row in &self.rows {
            *out.entry(tree(&row.path).to_string())
                .or_default()
                .entry(row.verdict)
                .or_default() += 1;
        }
        out
    }

    /// Counts per verdict of the proposal cases outside staging.
    pub fn proposals(&self) -> BTreeMap<Verdict, usize> {
        let mut out = BTreeMap::new();
        for row in &self.rows {
            if self.proposal_cases.contains(&row.path) && !is_staging(&row.path) {
                *out.entry(row.verdict).or_default() += 1;
            }
        }
        out
    }

    pub fn totals(&self) -> BTreeMap<Verdict, usize> {
        let mut out = BTreeMap::new();
        for row in &self.rows {
            *out.entry(row.verdict).or_default() += 1;
        }
        out
    }

    pub fn failing(&self, mode: GradeMode) -> impl Iterator<Item = &GradedRow> {
        self.rows.iter().filter(move |r| mode.fails_on(r.verdict))
    }

    pub fn passes(&self, mode: GradeMode) -> bool {
        self.failing(mode).next().is_none()
    }

    /// The report's `grade:` section, in the xst-shaped YAML style.
    pub fn to_yaml(&self, mode: GradeMode) -> String {
        let counts = |m: &BTreeMap<Verdict, usize>| {
            Verdict::ALL
                .iter()
                .map(|v| format!("{}: {}", v.as_str(), m.get(v).copied().unwrap_or(0)))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let verdict = |m: GradeMode| if self.passes(m) { "pass" } else { "fail" };
        let mut s = String::from("grade:\n");
        s.push_str(&format!("  gate: {}\n", mode.as_str()));
        s.push_str(&format!("  result: {}\n", verdict(mode)));
        s.push_str(&format!("  normal: {}\n", verdict(GradeMode::Normal)));
        s.push_str(&format!("  strict: {}\n", verdict(GradeMode::Strict)));
        s.push_str(&format!("  known-failures: {}\n", self.known_failures));
        s.push_str(&format!(
            "  known-failures-unobserved: {}\n",
            self.unobserved_known
        ));
        s.push_str(&format!("  exceptions: {}\n", self.exceptions));
        s.push_str(&format!("  total: {{{}}}\n", counts(&self.totals())));
        s.push_str("  trees:\n");
        for (tree, m) in self.by_tree() {
            s.push_str(&format!(
                "    {}: {{{}}}\n",
                crate::report::json_str(&tree),
                counts(&m)
            ));
        }
        s.push_str(&format!("  proposals: {{{}}}\n", counts(&self.proposals())));
        let failing: Vec<_> = self.failing(mode).collect();
        s.push_str(&format!("  failing: # {}\n", failing.len()));
        for row in failing {
            let why = match row.refused {
                Some(why) => format!("{} ({})", row.verdict.as_str(), why),
                None => row.verdict.as_str().to_string(),
            };
            s.push_str(&format!(
                "    - {}: {}\n",
                crate::report::json_str(&case_id(&row.path, row.mode)),
                why
            ));
        }
        s
    }
}

/// Grade a run's observations against the two records.
pub fn grade(
    observed: &BTreeMap<Key, Outcome>,
    known: &KnownFailures,
    exceptions: &Exceptions,
) -> Grade {
    // An exception matches a case only when every observed mode reproduces
    // its exact observation (and none of them is refused).
    let mut by_case: BTreeMap<&str, Vec<&Outcome>> = BTreeMap::new();
    for ((path, _), outcome) in observed {
        by_case.entry(path.as_str()).or_default().push(outcome);
    }
    let exception_matches = |path: &str| -> Option<ExceptionKind> {
        let row = exceptions.rows.get(path)?;
        let outcomes = by_case.get(path)?;
        outcomes
            .iter()
            .all(|o| refusal(o).is_none() && observation(o) == row.observation)
            .then_some(row.kind)
    };
    let mut rows = Vec::with_capacity(observed.len());
    for ((path, mode), outcome) in observed {
        let listed =
            known.ids.contains(&(path.clone(), *mode)) || exceptions.rows.contains_key(path);
        let refused = refusal(outcome);
        let verdict = if *outcome == Outcome::Pass {
            if listed {
                Verdict::XPass
            } else {
                Verdict::Pass
            }
        } else if refused.is_some() {
            Verdict::Fail
        } else if let Some(kind) = exception_matches(path) {
            match kind {
                ExceptionKind::InvalidTest => Verdict::Excluded,
                ExceptionKind::Exception | ExceptionKind::Conflict => Verdict::Exception,
            }
        } else if known.ids.contains(&(path.clone(), *mode)) {
            Verdict::XFail
        } else {
            Verdict::Fail
        };
        rows.push(GradedRow {
            path: path.clone(),
            mode: *mode,
            verdict,
            refused,
        });
    }
    Grade {
        rows,
        known_failures: known.len(),
        exceptions: exceptions.len(),
        unobserved_known: known
            .ids
            .iter()
            .filter(|k| !observed.contains_key(*k))
            .count(),
        proposal_cases: BTreeSet::new(),
    }
}

/// Where one observation-list row goes in the migration to the spec grade's
/// records (design, § Migration of today's lists).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum MigrationClass {
    /// A pass: nothing to record; it must stay a pass.
    Pass,
    /// A known failure, labeled by the row's source: `fail`, `shared`,
    /// `limit` or `named-gap`.
    KnownFailure(&'static str),
    /// A panic, interrupted or quarantined row: fixed first, never listed.
    Refused(&'static str),
    /// XS lacks the global: rerun on Iron Horse alone, where passes record
    /// nothing and misses become known failures.
    Rerun,
    /// A feature or structural skip: an `EXCEPTION` draft for review.
    ExceptionDraft(&'static str),
    /// Sorted by hand.
    HandSort,
}

impl MigrationClass {
    pub fn label(self) -> String {
        match self {
            MigrationClass::Pass => "pass".to_string(),
            MigrationClass::KnownFailure(source) => format!("known-failure:{source}"),
            MigrationClass::Refused(why) => format!("refused:{why}"),
            MigrationClass::Rerun => "rerun-oracle-missing".to_string(),
            MigrationClass::ExceptionDraft(_) => "exception-draft".to_string(),
            MigrationClass::HandSort => "hand-sort".to_string(),
        }
    }
}

/// Classify one recorded outcome.
pub fn migration_class(outcome: &Outcome) -> MigrationClass {
    if let Some(why) = refusal(outcome) {
        return MigrationClass::Refused(why);
    }
    let reason = match outcome {
        Outcome::Pass => return MigrationClass::Pass,
        Outcome::Fail(_) => return MigrationClass::KnownFailure("fail"),
        Outcome::Skip(reason) => reason.as_str(),
    };
    let has = |prefix: &str| reason.starts_with(prefix);
    if has("shared-test262-failure") || has("shared-positive-test-failure") {
        MigrationClass::KnownFailure("shared")
    } else if has("ironhorse-aborted-limit") {
        MigrationClass::KnownFailure("limit")
    } else if [
        "unsupported-opcode:",
        "compiler-unimplemented:",
        "ironhorse-missing-global:",
        "module:",
        "async:",
        "parse-or-decode",
    ]
    .iter()
    .any(|p| has(p))
    {
        MigrationClass::KnownFailure("named-gap")
    } else if has("oracle-host-missing-") {
        MigrationClass::Rerun
    } else if reason == "structural:multi-agent" {
        MigrationClass::ExceptionDraft(
            "draft for review: multi-agent ($262.agent) is out of scope for a single-agent engine",
        )
    } else if reason == "structural:can-block" {
        MigrationClass::ExceptionDraft(
            "draft for review: the host's [[CanBlock]] structure is not provided",
        )
    } else if reason == "feature:IsHTMLDDA" {
        MigrationClass::ExceptionDraft(
            "draft for review: the IsHTMLDDA host hook (Annex B document.all) is not provided",
        )
    } else if reason == "feature:ShadowRealm" {
        MigrationClass::ExceptionDraft("draft for review: ShadowRealm is not implemented")
    } else if reason == "feature:tail-call-optimization" {
        MigrationClass::ExceptionDraft("draft for review: proper tail calls are not implemented")
    } else {
        MigrationClass::HandSort
    }
}

/// The result of migrating a set of observation-list rows.
#[derive(Debug, Default, Clone)]
pub struct Migration {
    pub rows_in: usize,
    /// Rows out per class label; their sum equals `rows_in`.
    pub counts: BTreeMap<String, usize>,
    pub known: BTreeMap<Key, Outcome>,
    pub exceptions: Exceptions,
    pub rerun: BTreeSet<Key>,
    pub hand_sort: BTreeMap<Key, Outcome>,
    pub refused: BTreeMap<Key, Outcome>,
}

impl Migration {
    pub fn rows_out(&self) -> usize {
        self.counts.values().sum()
    }

    /// Fold another slice's migration into this one.
    pub fn absorb(&mut self, other: Migration) {
        self.rows_in += other.rows_in;
        for (label, n) in other.counts {
            *self.counts.entry(label).or_default() += n;
        }
        self.known.extend(other.known);
        self.exceptions.rows.extend(other.exceptions.rows);
        self.rerun.extend(other.rerun);
        self.hand_sort.extend(other.hand_sort);
        self.refused.extend(other.refused);
    }
}

/// Migrate observation-list rows. An exception draft is one row per case,
/// so a case becomes one only when every recorded mode is the same feature
/// or structural skip; otherwise its draft rows are sorted by hand.
pub fn migrate(rows: &BTreeMap<Key, Outcome>) -> Migration {
    let mut m = Migration {
        rows_in: rows.len(),
        ..Migration::default()
    };
    let mut by_case: BTreeMap<&str, Vec<(&Key, &Outcome)>> = BTreeMap::new();
    for (key, outcome) in rows {
        by_case
            .entry(key.0.as_str())
            .or_default()
            .push((key, outcome));
    }
    for (path, modes) in by_case {
        let first = &modes[0].1;
        let one_draft = match migration_class(first) {
            MigrationClass::ExceptionDraft(reason) => {
                modes.iter().all(|(_, o)| o == first).then_some(reason)
            }
            _ => None,
        };
        if let Some(reason) = one_draft {
            m.exceptions.rows.insert(
                path.to_string(),
                ExceptionRow {
                    path: path.to_string(),
                    kind: ExceptionKind::Exception,
                    observation: observation(first),
                    reason: reason.to_string(),
                },
            );
        }
        for (key, outcome) in modes {
            let mut class = migration_class(outcome);
            if matches!(class, MigrationClass::ExceptionDraft(_)) && one_draft.is_none() {
                class = MigrationClass::HandSort;
            }
            *m.counts.entry(class.label()).or_default() += 1;
            match class {
                MigrationClass::Pass | MigrationClass::ExceptionDraft(_) => {}
                MigrationClass::KnownFailure(_) => {
                    m.known.insert(key.clone(), outcome.clone());
                }
                MigrationClass::Refused(_) => {
                    m.refused.insert(key.clone(), outcome.clone());
                }
                MigrationClass::Rerun => {
                    m.rerun.insert(key.clone());
                }
                MigrationClass::HandSort => {
                    m.hand_sort.insert(key.clone(), outcome.clone());
                }
            }
        }
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    fn obs(rows: &[(&str, Mode, Outcome)]) -> BTreeMap<Key, Outcome> {
        rows.iter()
            .map(|(p, m, o)| ((p.to_string(), *m), o.clone()))
            .collect()
    }

    fn fail(reason: &str) -> Outcome {
        Outcome::Fail(reason.to_string())
    }

    fn skip(reason: &str) -> Outcome {
        Outcome::Skip(reason.to_string())
    }

    fn verdicts(g: &Grade) -> Vec<(String, Verdict)> {
        g.rows
            .iter()
            .map(|r| (case_id(&r.path, r.mode), r.verdict))
            .collect()
    }

    const S: Mode = Mode::Sloppy;
    const T: Mode = Mode::Strict;

    #[test]
    fn each_verdict() {
        let observed = obs(&[
            ("language/a.js", S, Outcome::Pass),
            ("language/b.js", S, fail("Test262Error: b")),
            ("language/c.js", S, fail("Test262Error: c")),
            ("language/d.js", S, Outcome::Pass),
            ("built-ins/e.js", S, skip("feature:IsHTMLDDA")),
            ("built-ins/e.js", T, skip("feature:IsHTMLDDA")),
            ("built-ins/f.js", S, fail("Test262Error: f")),
        ]);
        let known =
            KnownFailures::parse("# header\nlanguage/c.js:sloppy\nlanguage/d.js:sloppy\n").unwrap();
        let exceptions = Exceptions::parse(
            "built-ins/e.js\tEXCEPTION\tskip:feature:IsHTMLDDA\thost hook out of scope\n\
             built-ins/f.js\tINVALID_TEST\tfail:\"Test262Error: f\"\tfixed upstream in \
             0123456789abcdef0123456789abcdef01234567\n",
        )
        .unwrap();
        let g = grade(&observed, &known, &exceptions);
        assert_eq!(
            verdicts(&g),
            vec![
                ("built-ins/e.js:sloppy".into(), Verdict::Exception),
                ("built-ins/e.js:strict".into(), Verdict::Exception),
                ("built-ins/f.js:sloppy".into(), Verdict::Excluded),
                ("language/a.js:sloppy".into(), Verdict::Pass),
                ("language/b.js:sloppy".into(), Verdict::Fail),
                ("language/c.js:sloppy".into(), Verdict::XFail),
                ("language/d.js:sloppy".into(), Verdict::XPass),
            ]
        );
        assert!(!g.passes(GradeMode::Normal));
        assert!(!g.passes(GradeMode::Strict));
        let yaml = g.to_yaml(GradeMode::Normal);
        assert!(
            yaml.contains(
                "  total: {PASS: 1, FAIL: 1, XFAIL: 1, XPASS: 1, EXCEPTION: 2, EXCLUDED: 1}\n"
            ),
            "{yaml}"
        );
        assert!(yaml.contains("    \"language\": {PASS: 1, FAIL: 1, XFAIL: 1, XPASS: 1, EXCEPTION: 0, EXCLUDED: 0}\n"), "{yaml}");
        assert!(yaml.contains("  failing: # 2\n"), "{yaml}");
    }

    #[test]
    fn normal_passes_on_xfail_and_strict_does_not() {
        let observed = obs(&[
            ("language/a.js", S, Outcome::Pass),
            ("language/c.js", T, fail("Test262Error: c")),
        ]);
        let known = KnownFailures::parse("language/c.js:strict\n").unwrap();
        let g = grade(&observed, &known, &Exceptions::default());
        assert!(g.passes(GradeMode::Normal));
        assert!(!g.passes(GradeMode::Strict));
        assert!(g
            .to_yaml(GradeMode::Strict)
            .contains("  result: fail\n  normal: pass\n  strict: fail\n"));
    }

    #[test]
    fn xpass_fails_the_normal_grade() {
        let observed = obs(&[("language/d.js", S, Outcome::Pass)]);
        let known = KnownFailures::parse("language/d.js:sloppy\n").unwrap();
        let g = grade(&observed, &known, &Exceptions::default());
        assert!(!g.passes(GradeMode::Normal));
    }

    #[test]
    fn a_shared_failure_a_limit_abort_and_an_oracle_skip_earn_no_credit() {
        let observed = obs(&[
            ("language/s.js", S, skip("shared-test262-failure")),
            ("language/l.js", S, skip("ironhorse-aborted-limit")),
            ("intl402/o.js", S, skip("oracle-host-missing-intl")),
        ]);
        let g = grade(&observed, &KnownFailures::default(), &Exceptions::default());
        assert!(g.rows.iter().all(|r| r.verdict == Verdict::Fail));
    }

    #[test]
    fn a_stack_overflow_range_error_is_a_pass_when_the_run_counts_it_one() {
        // The run decides that an expected `RangeError` is satisfied by a
        // stack overflow (as `xst` does) and records `pass`; the grade
        // credits the row like any other pass.
        let observed = obs(&[("language/deep.js", S, Outcome::Pass)]);
        let g = grade(&observed, &KnownFailures::default(), &Exceptions::default());
        assert_eq!(g.rows[0].verdict, Verdict::Pass);
    }

    #[test]
    fn a_missing_done_is_a_fail() {
        let observed = obs(&[("built-ins/p.js", S, skip("async:reported-failure"))]);
        let g = grade(&observed, &KnownFailures::default(), &Exceptions::default());
        assert_eq!(g.rows[0].verdict, Verdict::Fail);
    }

    #[test]
    fn a_panic_is_a_fail_even_when_listed_and_the_writer_refuses_it() {
        let panic = fail("ironhorse-worker-panic:index out of bounds");
        let observed = obs(&[
            ("language/p.js", S, panic.clone()),
            ("language/h.js", S, fail("ironhorse-hang:10s")),
            (
                "language/q.js",
                S,
                skip("quarantine:worker-failed-after-3-attempts:status-124"),
            ),
        ]);
        let known = KnownFailures::parse(
            "language/p.js:sloppy\nlanguage/h.js:sloppy\nlanguage/q.js:sloppy\n",
        )
        .unwrap();
        let g = grade(&observed, &known, &Exceptions::default());
        assert_eq!(
            g.rows
                .iter()
                .map(|r| (r.verdict, r.refused))
                .collect::<Vec<_>>(),
            vec![
                (Verdict::Fail, Some("interrupted")),
                (Verdict::Fail, Some("panic")),
                (Verdict::Fail, Some("quarantined")),
            ]
        );
        assert!(g
            .to_yaml(GradeMode::Normal)
            .contains("\"language/p.js:sloppy\": FAIL (panic)"));
        let refused = KnownFailures::write("h", &observed).unwrap_err();
        assert_eq!(refused.len(), 3);
        let err = Exceptions::parse(&format!(
            "language/p.js\tEXCEPTION\t{}\tsomething\n",
            tsv_escape(&observation(&panic))
        ))
        .unwrap_err();
        assert!(
            err.contains("panic observation can never be an exception"),
            "{err}"
        );
    }

    #[test]
    fn the_writer_lists_misses_only_with_its_header() {
        let observed = obs(&[
            ("language/a.js", S, Outcome::Pass),
            ("language/b.js", T, fail("x")),
            ("language/c.js", S, skip("shared-test262-failure")),
        ]);
        let text = KnownFailures::write("known failures\npin be13516", &observed).unwrap();
        assert_eq!(
            text,
            "# known failures\n# pin be13516\nlanguage/b.js:strict\nlanguage/c.js:sloppy\n"
        );
        assert_eq!(KnownFailures::parse(&text).unwrap().len(), 2);
    }

    #[test]
    fn known_failures_refuse_wildcards_duplicates_and_bad_modes() {
        assert!(KnownFailures::parse("language/*.js:sloppy\n")
            .unwrap_err()
            .contains("wildcards"));
        assert!(KnownFailures::parse("a.js:sloppy\na.js:sloppy\n")
            .unwrap_err()
            .contains("duplicate"));
        assert!(KnownFailures::parse("a.js:loose\n")
            .unwrap_err()
            .contains("mode"));
        assert!(KnownFailures::parse("a.js\n")
            .unwrap_err()
            .contains("case:mode"));
    }

    #[test]
    fn an_exception_whose_observation_drifts_by_one_byte_is_a_fail() {
        let observed = obs(&[("built-ins/e.js", S, fail("Test262Error: expected 1"))]);
        let exceptions = Exceptions::parse(
            "built-ins/e.js\tEXCEPTION\tfail:\"Test262Error: expected 2\"\tgap\n",
        )
        .unwrap();
        let g = grade(&observed, &KnownFailures::default(), &exceptions);
        assert_eq!(g.rows[0].verdict, Verdict::Fail);
    }

    #[test]
    fn an_exception_needs_both_modes_to_reproduce_the_observation() {
        let observed = obs(&[
            ("built-ins/e.js", S, skip("feature:IsHTMLDDA")),
            ("built-ins/e.js", T, fail("TypeError: x")),
        ]);
        let exceptions =
            Exceptions::parse("built-ins/e.js\tEXCEPTION\tskip:feature:IsHTMLDDA\thost hook\n")
                .unwrap();
        let g = grade(&observed, &KnownFailures::default(), &exceptions);
        assert!(g.rows.iter().all(|r| r.verdict == Verdict::Fail));
    }

    #[test]
    fn an_exception_that_now_passes_is_an_xpass() {
        let observed = obs(&[("built-ins/e.js", S, Outcome::Pass)]);
        let exceptions =
            Exceptions::parse("built-ins/e.js\tEXCEPTION\tskip:feature:IsHTMLDDA\thost hook\n")
                .unwrap();
        let g = grade(&observed, &KnownFailures::default(), &exceptions);
        assert_eq!(g.rows[0].verdict, Verdict::XPass);
    }

    #[test]
    fn each_exception_kind_and_its_rule() {
        let conflict =
            "language/x.js\tCONFLICT\tfail:\"Test262Error: x\"\tcontradicts language/y.js\n";
        let g = grade(
            &obs(&[("language/x.js", S, fail("Test262Error: x"))]),
            &KnownFailures::default(),
            &Exceptions::parse(conflict).unwrap(),
        );
        assert_eq!(g.rows[0].verdict, Verdict::Exception);
        assert!(
            Exceptions::parse("language/x.js\tCONFLICT\tfail:\"x\"\tcontradicts the spec\n")
                .unwrap_err()
                .contains("cite the contradicting test")
        );
        assert!(
            Exceptions::parse("language/x.js\tINVALID_TEST\tfail:\"x\"\tfixed upstream\n")
                .unwrap_err()
                .contains("40-hex")
        );
        assert!(
            Exceptions::parse("language/x.js\tINVALID_TEST\tfail:\"x\"\tfixed in 0123456\n")
                .unwrap_err()
                .contains("40-hex")
        );
        assert!(Exceptions::parse("language/x.js\tWAIVED\tfail:\"x\"\tr\n")
            .unwrap_err()
            .contains("kind"));
        assert!(
            Exceptions::parse("language/x.js\tEXCEPTION\tfail:\"x\"\t\n")
                .unwrap_err()
                .contains("reason")
        );
        assert!(Exceptions::parse("language/x.js\tEXCEPTION\tpass\tr\n")
            .unwrap_err()
            .contains("pass"));
        assert!(Exceptions::parse("language/x.js\tEXCEPTION\tfail:\"x\"\n")
            .unwrap_err()
            .contains("4 tab-separated"));
        assert!(Exceptions::parse(
            "language/x.js\tEXCEPTION\tskip:a\tr\nlanguage/x.js\tEXCEPTION\tskip:a\tr\n"
        )
        .unwrap_err()
        .contains("duplicate"));
    }

    #[test]
    fn a_throw_never_matches_a_missing_prerequisite_reason() {
        assert!(Exceptions::parse(
            "language/x.js\tEXCEPTION\tfail:\"TypeError: x is not a function\"\tmissing prerequisite: x\n"
        )
        .unwrap_err()
        .contains("never a throw"));
        assert!(Exceptions::parse(
            "language/x.js\tEXCEPTION\tskip:feature:ShadowRealm\tmissing prerequisite: ShadowRealm\n"
        )
        .is_ok());
    }

    #[test]
    fn observations_round_trip_through_tsv_escaping() {
        let tricky = fail("Error: tab\there\nand \\ backslash");
        let row = ExceptionRow {
            path: "language/t.js".into(),
            kind: ExceptionKind::Exception,
            observation: observation(&tricky),
            reason: "multi\tline\nreason".into(),
        };
        let mut ex = Exceptions::default();
        ex.rows.insert(row.path.clone(), row.clone());
        let text = ex.to_text("draft");
        assert_eq!(text.lines().count(), 2);
        let back = Exceptions::parse(&text).unwrap();
        assert_eq!(back.rows["language/t.js"], row);
        let g = grade(
            &obs(&[("language/t.js", S, tricky)]),
            &KnownFailures::default(),
            &back,
        );
        assert_eq!(g.rows[0].verdict, Verdict::Exception);
    }

    #[test]
    fn grading_is_deterministic() {
        let observed = obs(&[
            ("language/b.js", S, fail("x")),
            ("annexB/a.js", T, Outcome::Pass),
            ("staging/s.js", S, fail("y")),
        ]);
        let known = KnownFailures::parse("staging/s.js:sloppy\n").unwrap();
        let a = grade(&observed, &known, &Exceptions::default()).to_yaml(GradeMode::Normal);
        let b = grade(&observed, &known, &Exceptions::default()).to_yaml(GradeMode::Normal);
        assert_eq!(a, b);
        assert!(
            a.contains("    \"staging\": {PASS: 0, FAIL: 0, XFAIL: 1,"),
            "{a}"
        );
    }

    #[test]
    fn a_case_in_staging_and_a_proposal_counts_once_under_staging() {
        let observed = obs(&[
            ("staging/decorators/d.js", S, fail("SyntaxError: x")),
            ("staging/decorators/d.js", T, fail("SyntaxError: x")),
            ("language/statements/class/decorator/a.js", S, Outcome::Pass),
            ("language/statements/class/c.js", S, Outcome::Pass),
        ]);
        let mut g = grade(&observed, &KnownFailures::default(), &Exceptions::default());
        g.proposal_cases = [
            "staging/decorators/d.js",
            "language/statements/class/decorator/a.js",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        // Every row is in exactly one tree; the proposal line takes the
        // language proposal case and not the staging one.
        let trees = g.by_tree();
        assert_eq!(trees["staging"].values().sum::<usize>(), 2);
        assert_eq!(trees["language"].values().sum::<usize>(), 2);
        assert_eq!(
            trees.values().flat_map(|m| m.values()).sum::<usize>(),
            g.rows.len()
        );
        assert_eq!(g.proposals().values().sum::<usize>(), 1);
        assert_eq!(g.proposals()[&Verdict::Pass], 1);
        let yaml = g.to_yaml(GradeMode::Normal);
        assert!(
            yaml.contains(
                "  proposals: {PASS: 1, FAIL: 0, XFAIL: 0, XPASS: 0, EXCEPTION: 0, EXCLUDED: 0}\n"
            ),
            "{yaml}"
        );
        assert!(
            yaml.contains("    \"staging\": {PASS: 0, FAIL: 2,"),
            "{yaml}"
        );
    }

    #[test]
    fn proposal_features_read_the_proposed_section_only() {
        let text = "## Proposed language features\n#\n# Decorators\n# https://x\ndecorators\n\n## https://y\n## test262 special specifier\nsource-phase-imports-module-source\nImmutable-ArrayBuffer  # note\n\n## Standard language features\n#\nAggregateError\n\n## Test-Harness Features\nIsHTMLDDA\n";
        let features = proposal_features(text);
        assert_eq!(
            features.into_iter().collect::<Vec<_>>(),
            vec![
                "Immutable-ArrayBuffer",
                "decorators",
                "source-phase-imports-module-source"
            ]
        );
        assert!(is_staging("staging/sm/x.js"));
        assert!(is_staging("test/staging/x.js"));
        assert!(!is_staging("language/staging/x.js"));
    }

    #[test]
    fn migration_classes_follow_the_design_table() {
        let c = |o: Outcome| migration_class(&o).label();
        assert_eq!(c(Outcome::Pass), "pass");
        assert_eq!(c(fail("Test262Error: x")), "known-failure:fail");
        assert_eq!(c(fail("ironhorse-worker-panic:boom")), "refused:panic");
        assert_eq!(c(skip("shared-test262-failure")), "known-failure:shared");
        assert_eq!(
            c(skip("shared-positive-test-failure")),
            "known-failure:shared"
        );
        assert_eq!(c(skip("ironhorse-aborted-limit")), "known-failure:limit");
        for gap in [
            "unsupported-opcode:native-call",
            "compiler-unimplemented:parse",
            "ironhorse-missing-global:WeakRef",
            "module:compiler-rejected",
            "async:reported-failure",
            "parse-or-decode",
        ] {
            assert_eq!(c(skip(gap)), "known-failure:named-gap", "{gap}");
        }
        for oracle in [
            "oracle-host-missing-global:Temporal",
            "oracle-host-missing-temporal",
            "oracle-host-missing-intl",
        ] {
            assert_eq!(c(skip(oracle)), "rerun-oracle-missing", "{oracle}");
        }
        for draft in [
            "structural:multi-agent",
            "structural:can-block",
            "feature:IsHTMLDDA",
            "feature:ShadowRealm",
            "feature:tail-call-optimization",
        ] {
            assert_eq!(c(skip(draft)), "exception-draft", "{draft}");
        }
        assert_eq!(c(skip("negative-type-unmatched:Test262Error")), "hand-sort");
        assert_eq!(c(skip("oracle-nontermination:")), "hand-sort");
    }

    #[test]
    fn migration_counts_rows_in_equal_rows_out() {
        let rows = obs(&[
            ("language/a.js", S, Outcome::Pass),
            ("language/a.js", T, fail("Test262Error: strict only")),
            ("language/p.js", S, fail("ironhorse-worker-panic:boom")),
            ("built-ins/h.js", S, skip("feature:IsHTMLDDA")),
            ("built-ins/h.js", T, skip("feature:IsHTMLDDA")),
            ("built-ins/m.js", S, skip("structural:multi-agent")),
            ("built-ins/m.js", T, fail("Test262Error: differs")),
            ("intl402/i.js", S, skip("oracle-host-missing-intl")),
            ("language/n.js", S, skip("negative-oracle-unexpected")),
        ]);
        let m = migrate(&rows);
        assert_eq!(m.rows_in, 9);
        assert_eq!(m.rows_out(), 9);
        assert_eq!(m.counts["pass"], 1);
        assert_eq!(m.counts["known-failure:fail"], 2);
        assert_eq!(m.counts["refused:panic"], 1);
        assert_eq!(m.counts["exception-draft"], 2);
        assert_eq!(m.counts["hand-sort"], 2);
        assert_eq!(m.counts["rerun-oracle-missing"], 1);
        assert_eq!(
            m.exceptions.rows.keys().collect::<Vec<_>>(),
            vec!["built-ins/h.js"]
        );
        // The drafts parse back as records, and the known failures write.
        let text = m.exceptions.to_text("draft");
        assert_eq!(Exceptions::parse(&text).unwrap(), m.exceptions);
        let known = KnownFailures::write("draft", &m.known).unwrap();
        assert_eq!(
            known,
            "# draft\nbuilt-ins/m.js:strict\nlanguage/a.js:strict\n"
        );
        // Graded against its own drafts, the migrated run is green under
        // normal except for the refused panic.
        let g = grade(
            &rows,
            &KnownFailures::parse(&known).unwrap(),
            &Exceptions::parse(&text).unwrap(),
        );
        let failing: Vec<_> = g
            .failing(GradeMode::Normal)
            .map(|r| case_id(&r.path, r.mode))
            .collect();
        assert_eq!(
            failing,
            vec![
                "built-ins/m.js:sloppy",
                "intl402/i.js:sloppy",
                "language/n.js:sloppy",
                "language/p.js:sloppy",
            ]
        );
    }
}
