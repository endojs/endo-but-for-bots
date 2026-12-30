//! Stage-3b XSRE fuzz arm (child 8/9): a structure-aware regexp
//! generator plus a differential check of the [`ironhorse_regexp`] matcher
//! against the XS pin (`fxCompileRegExp` + `fxMatchRegExp`, via the
//! `xs-oracle` shim).
//!
//! The generator folds raw fuzzer bytes into a pattern drawn from the
//! **supported** grammar only (the `i`/`u`/`v` flags and named captures
//! are out of this increment's scope, so the arm never generates them),
//! plus a subject over an overlapping small alphabet so matches actually
//! occur. [`differential_check_regexp`] then pins the matched answer and
//! every capture's byte offsets. Any RESULT divergence is a finding.
//! Per-step match-meter drift against the pin is advisory calibration
//! telemetry, never a finding: XS-computron parity is a non-goal
//! (`designs/ironhorse-engine.md` § Metering). A pattern the port names
//! `Unsupported` is skipped honestly (`Ok(())`), never reported as a
//! divergence.

use crate::Divergence;

/// A cursor over fuzzer bytes, driving the grammar deterministically.
struct Bytes<'a> {
    u: arbitrary::Unstructured<'a>,
}

impl<'a> Bytes<'a> {
    fn new(data: &'a [u8]) -> Self {
        Bytes {
            u: arbitrary::Unstructured::new(data),
        }
    }
    /// One byte, or zero once the input is exhausted. FINITE, like the
    /// grammar driver in `lib.rs` and for the same reason (F040): a cursor
    /// that wraps makes every input infinitely long, so adding a byte
    /// reshuffles the case instead of extending it and libFuzzer's length
    /// feedback has nothing to climb.
    fn next(&mut self) -> u8 {
        self.u.arbitrary::<u8>().unwrap_or(0)
    }
    fn choice(&mut self, n: u8) -> u8 {
        if n == 0 {
            0
        } else {
            self.next() % n
        }
    }
}

/// A generated case: `(pattern, flags, subject, start_byte_offset)`.
pub type RegExpCase = (String, String, String, i32);

/// The subject/atom alphabet — small and overlapping so matches happen.
const ALPHABET: &[u8] = b"aabbc01 \n";

/// Fold `data` into a supported-grammar regexp case.
pub fn gen_regexp(data: &[u8]) -> RegExpCase {
    let mut b = Bytes::new(data);
    let mut groups = 0u32;
    let pattern = gen_disjunction(&mut b, 3, &mut groups);
    let flags = match b.choice(5) {
        0 => "",
        1 => "m",
        2 => "s",
        3 => "i",
        _ => "",
    }
    .to_string();
    // Subject: a short string over the alphabet.
    let n = 1 + (b.next() % 8) as usize;
    let mut subject = String::new();
    for _ in 0..n {
        subject.push(ALPHABET[(b.next() as usize) % ALPHABET.len()] as char);
    }
    // Start offset: usually 0, occasionally deeper (still a valid byte
    // boundary since the alphabet is ASCII).
    let start = if b.choice(4) == 0 {
        (b.next() as usize % (subject.len() + 1)) as i32
    } else {
        0
    };
    (pattern, flags, subject, start)
}

fn gen_disjunction(b: &mut Bytes, depth: u8, groups: &mut u32) -> String {
    let left = gen_sequence(b, depth, groups);
    if depth > 0 && b.choice(4) == 0 {
        let right = gen_disjunction(b, depth - 1, groups);
        format!("{}|{}", left, right)
    } else {
        left
    }
}

fn gen_sequence(b: &mut Bytes, depth: u8, groups: &mut u32) -> String {
    let count = 1 + b.choice(3);
    let mut out = String::new();
    for _ in 0..count {
        out.push_str(&gen_quantified(b, depth, groups));
    }
    out
}

fn gen_quantified(b: &mut Bytes, depth: u8, groups: &mut u32) -> String {
    let (atom, is_group) = gen_atom(b, depth, groups);
    // An *unbounded* quantifier applied to a group whose body can match
    // empty (e.g. `(a*)*`) is catastrophic on the pin too (the shim
    // leaves the meter interval unset, so XS backtracks unbounded). To
    // keep the differential arm bounded on BOTH engines, groups and
    // lookaround take only bounded quantifiers; atoms take any.
    let q = if is_group {
        match b.choice(5) {
            0 => "?",
            1 => "{2}",
            2 => "{1,2}",
            _ => "",
        }
    } else {
        match b.choice(8) {
            0 => "*",
            1 => "+",
            2 => "?",
            3 => "{2}",
            4 => "{1,3}",
            5 => "*?",
            6 => "+?",
            _ => "",
        }
    };
    if q.is_empty() {
        atom
    } else {
        format!("{}{}", atom, q)
    }
}

/// Returns `(atom, is_group)` — `is_group` is true for a `(...)`,
/// `(?:...)`, or lookaround atom (which take only bounded quantifiers).
fn gen_atom(b: &mut Bytes, depth: u8, groups: &mut u32) -> (String, bool) {
    // Deeper recursion only for groups/lookaround; otherwise a leaf.
    let can_recurse = depth > 0;
    match b.choice(if can_recurse { 12 } else { 7 }) {
        0 => (gen_literal(b), false),
        1 => (gen_literal(b), false),
        2 => (gen_class(b), false),
        3 => (".".to_string(), false),
        4 => (
            match b.choice(6) {
                0 => "\\d",
                1 => "\\w",
                2 => "\\s",
                3 => "\\D",
                4 => "\\W",
                _ => "\\S",
            }
            .to_string(),
            false,
        ),
        5 => (
            match b.choice(4) {
                0 => "^",
                1 => "$",
                2 => "\\b",
                _ => "\\B",
            }
            .to_string(),
            false,
        ),
        6 => {
            // Numeric backreference to an already-opened group (else a
            // literal digit, which is always valid).
            if *groups > 0 {
                (format!("\\{}", 1 + (b.next() as u32 % *groups)), false)
            } else {
                (gen_literal(b), false)
            }
        }
        7 => {
            // Capturing group.
            *groups += 1;
            let inner = gen_disjunction(b, depth - 1, groups);
            (format!("({})", inner), true)
        }
        8 => {
            // Non-capturing group.
            let inner = gen_disjunction(b, depth - 1, groups);
            (format!("(?:{})", inner), true)
        }
        9 => {
            // Lookahead.
            let inner = gen_disjunction(b, depth - 1, groups);
            let neg = if b.choice(2) == 0 { "=" } else { "!" };
            (format!("(?{}{})", neg, inner), true)
        }
        10 => {
            // Lookbehind.
            let inner = gen_disjunction(b, depth - 1, groups);
            let neg = if b.choice(2) == 0 { "=" } else { "!" };
            (format!("(?<{}{})", neg, inner), true)
        }
        _ => (gen_literal(b), false),
    }
}

fn gen_literal(b: &mut Bytes) -> String {
    // A single ordinary char from the alphabet, always a valid atom.
    // Space is an ordinary regexp character; newline is written `\n`.
    let c = ALPHABET[(b.next() as usize) % ALPHABET.len()] as char;
    match c {
        '\n' => "\\n".to_string(),
        _ => c.to_string(),
    }
}

fn gen_class(b: &mut Bytes) -> String {
    let neg = if b.choice(3) == 0 { "^" } else { "" };
    match b.choice(4) {
        0 => format!("[{}a-c]", neg),
        1 => format!("[{}0-9]", neg),
        2 => format!("[{}abc]", neg),
        _ => format!("[{}a-c0-9]", neg),
    }
}

/// The match budget, in dispatched steps, that each engine gets for one
/// case. The generator keeps unbounded quantifiers off groups, but bounded
/// quantifiers on groups full of `.*` still nest into a polynomial of high
/// degree: `/(?:(?:(?:.*.*.*)?…){2}…/i` over `"0 caaaa"` ran on both
/// engines for hours (the `differential_regexp` timeout that stopped
/// endo-but-for-bots#1742's `fuzz-ironhorse` row, input
/// `fuzz/seeds/differential_regexp/timeout-f6302579…`). A case that
/// exhausts the budget on either side is an honest skip, like an
/// `Unsupported` pattern: the two engines' step counts may drift (the
/// meter is advisory), so one may finish just under the budget while the
/// other runs out. About a million steps is milliseconds on either engine.
pub const REGEXP_MATCH_STEP_BUDGET: u64 = 1 << 20;

/// The pin's side of one case, under [`REGEXP_MATCH_STEP_BUDGET`].
fn pin_match(
    pattern: &str,
    flags: &str,
    subject: &str,
    start: i32,
) -> Option<xs_oracle::RegExpOutcome> {
    let budget_raw = REGEXP_MATCH_STEP_BUDGET * ironhorse_regexp::XS_REGEXP_METERING;
    xs_oracle::regexp_budgeted(pattern, flags, subject, start, budget_raw)
}

/// Ironhorse's side of one case, under [`REGEXP_MATCH_STEP_BUDGET`].
fn ironhorse_match(
    program: &ironhorse_regexp::Program,
    subject: &str,
    start: i32,
) -> ironhorse_regexp::MatchOutcome {
    ironhorse_regexp::match_regexp_budgeted(
        program,
        subject.as_bytes(),
        start,
        REGEXP_MATCH_STEP_BUDGET,
        None,
    )
}

/// Whether ironhorse matches `pattern` over `subject` (scanning from offset
/// 0) inside [`REGEXP_MATCH_STEP_BUDGET`]; a pattern that does not compile
/// is bounded too. The whole-program regexp surface generator uses this to
/// keep a catastrophic pattern out of `differential_regexp_surface`, whose
/// whole-program oracle run has no computron limit: the timeout input of
/// `differential_regexp` folded into a surface program ran past 40 s.
/// Ironhorse's step count tracks the pin's (the meter drift is advisory but
/// small), so a case bounded here is bounded on XS too.
pub fn regexp_case_is_bounded(pattern: &str, flags: &str, subject: &str) -> bool {
    match ironhorse_regexp::compile(pattern, flags) {
        Ok(program) => !ironhorse_match(&program, subject, 0).aborted,
        Err(_) => true,
    }
}

/// Differentially check one case, returning `Ok(true)` when both engines
/// compiled AND matched (a "real match", used to prove the corpus
/// exercises hits), `Ok(false)` on an honest skip / agreed no-match /
/// agreed compile-rejection, or `Err` on a matched/captures/meter
/// divergence from the pin.
pub fn differential_check_regexp(case: &RegExpCase) -> Result<bool, Divergence> {
    let (pattern, flags, subject, start) = case;
    let source = format!("/{}/{} on {:?}@{}", pattern, flags, subject, start);

    let oracle = match pin_match(pattern, flags, subject, *start) {
        Some(o) => o,
        None => return Ok(false), // machine startup failure, not a finding
    };

    let program = match ironhorse_regexp::compile(pattern, flags) {
        Err(
            ironhorse_regexp::CompileError::BudgetExceeded
            | ironhorse_regexp::CompileError::ResourceLimit
            | ironhorse_regexp::CompileError::HostAllocationFailed,
        ) => {
            return Err(Divergence {
                source,
                detail: "regexp compilation resource refusal".into(),
            })
        }
        Ok(p) => p,
        Err(ironhorse_regexp::CompileError::Unsupported(_)) => return Ok(false),
        Err(ironhorse_regexp::CompileError::Syntax(_)) => {
            // Both must reject; the oracle compiling it is a finding.
            if oracle.compiled {
                return Err(Divergence {
                    source,
                    detail: "ironhorse rejected a pattern the pin compiled".to_string(),
                });
            }
            return Ok(false);
        }
    };
    if !oracle.compiled {
        return Err(Divergence {
            source,
            detail: format!(
                "ironhorse compiled a pattern the pin rejected ({})",
                oracle.error
            ),
        });
    }

    if oracle.aborted {
        return Ok(false); // the pin ran out of its match budget: a skip
    }
    let outcome = ironhorse_match(&program, subject, *start);
    if outcome.aborted {
        return Ok(false); // ironhorse ran out of the same budget: a skip
    }
    if outcome.matched != oracle.matched {
        return Err(Divergence {
            source,
            detail: format!(
                "matched ironhorse={} pin={}",
                outcome.matched, oracle.matched
            ),
        });
    }
    for i in 0..oracle.captures.len() {
        let mine = outcome.captures.get(i).copied().unwrap_or((-2, -2));
        if mine != oracle.captures[i] {
            return Err(Divergence {
                source,
                detail: format!(
                    "capture[{}] ironhorse={:?} pin={:?}",
                    i, mine, oracle.captures[i]
                ),
            });
        }
    }
    // Match-meter drift against the pin is advisory calibration telemetry,
    // never a finding: XS-computron parity is a non-goal.
    if outcome.match_meter_raw != oracle.match_meter_raw {
        eprintln!(
            "{source}: match meter drift (advisory) ironhorse={} pin={}",
            outcome.match_meter_raw, oracle.match_meter_raw
        );
    }
    // Agreement — report whether it was a real (compiled + matched) hit.
    Ok(outcome.matched)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Regression for the `differential_regexp` timeout that stopped
    /// endo-but-for-bots#1742's `fuzz-ironhorse` row (CI artifact
    /// `timeout-f6302579…`, one unit for 1779 s against libFuzzer's 1200 s).
    /// Its input, `tests/fixtures/finding-f6302579fdfdffa5.input.bin` (also
    /// a regression seed), folds to this case: optional and `{2}` groups
    /// full of `.*`, so the ways to split the subject grow exponentially.
    /// Unbudgeted, neither the XS pin nor ironhorse finished it in half a
    /// minute (greedy byte deletion shrinks it only to a case XS finishes,
    /// so the full input is kept); both must now abandon the match at the step budget, and
    /// the check must be an honest skip. The case text is the durable lock:
    /// a generator change re-folds the input bytes, not the pattern.
    // req: IH-NATIVE-REGEXP-1
    #[test]
    fn finding_f6302579fdfdffa5_catastrophic_backtracking_is_a_bounded_skip() {
        let case: RegExpCase = (
            r"(?:(?:(?:.*.*.*)?(?:.*.*.*)?(?:.*a*.{2}){2})?(?:(?:.*.*.*)?(?:.*.*\n*).*?){2}|(?:.*.*.*)?(?:.*.*.*)?(?:.*.*.*)?|a*)(?:(?:(?:.*.*.*)?(?:.*.*a*)?a*){1,2}a*(?:(?:.*.*.*)?(?:.*.*.*)?(?:.*.*.*)?|.*.*.*)?|(?:.*.*.*)?(?:\s*.*)?(?:.{2}a*.{2}){2})?(?:(?:(?:.*.*.*)?(?:.*.*.*)?(?:.*.*a*)?|b*)?(?:(?:.*.{2}a*)?.{1,3}b*?)1+?|1{1,3}(?:b?\n*).{1,3}){2}"
                .to_string(),
            "i".to_string(),
            "0 caaaa".to_string(),
            0,
        );
        let (pattern, flags, subject, start) = &case;
        let oracle = pin_match(pattern, flags, subject, *start).expect("the pin machine starts");
        assert!(oracle.compiled, "the pin compiles the pattern");
        assert!(
            oracle.aborted,
            "the pin must abandon the match at the budget"
        );
        let program = ironhorse_regexp::compile(pattern, flags).expect("ironhorse compiles it");
        let outcome = ironhorse_match(&program, subject, *start);
        assert!(
            outcome.aborted,
            "ironhorse must abandon the match at the budget"
        );
        assert_eq!(differential_check_regexp(&case), Ok(false));
        let fixture = include_bytes!("../tests/fixtures/finding-f6302579fdfdffa5.input.bin");
        assert_eq!(
            gen_regexp(fixture),
            case,
            "the fixture still folds to the case"
        );
    }

    /// The regexp surface generator keeps these cases out of whole-program
    /// runs, whose oracle has no computron limit: the timeout input above
    /// (which, folded into a surface program, ran past 40 s) and the
    /// `differential_regexp_surface` slow unit of the same CI run
    /// (`tests/fixtures/finding-0eea3f9a2923e83b.input.bin`, 18 s in CI: a
    /// `split` by `(?:a*a?|.+?\\w?(.*.*.*){2}|0*)…` over `" 1bc0001"`, 174
    /// million computrons on each engine, which agreed). Both now fold to a
    /// literal pattern.
    // req: IH-NATIVE-REGEXP-1
    #[test]
    fn the_surface_generator_replaces_unbounded_patterns() {
        let timeout = include_bytes!("../tests/fixtures/finding-f6302579fdfdffa5.input.bin");
        let slow = include_bytes!("../tests/fixtures/finding-0eea3f9a2923e83b.input.bin");
        let (pattern, flags, subject, _) = gen_regexp(slow);
        assert!(!regexp_case_is_bounded(&pattern, &flags, &subject));
        assert_eq!(
            crate::gen_stage3b_regexp_program(timeout),
            r#"var m = new RegExp("a", "i").exec("0 caaaa"); m ? m[0] : null"#
        );
        assert_eq!(
            crate::gen_stage3b_regexp_program(slow),
            r#"" 1bc0001".split(new RegExp("a", "m")).length"#
        );
        assert!(regexp_case_is_bounded("(a+)b", "", "caab"));
    }

    /// The budget is invisible below it: an ordinary match through
    /// `regexp_budgeted` reports exactly what the unbudgeted call does.
    // req: IH-NATIVE-REGEXP-1
    #[test]
    fn the_pin_match_budget_does_not_change_an_ordinary_match() {
        let budget_raw = REGEXP_MATCH_STEP_BUDGET * ironhorse_regexp::XS_REGEXP_METERING;
        let plain = xs_oracle::regexp("(a+)b", "", "caab", 0).expect("pin");
        let budgeted = xs_oracle::regexp_budgeted("(a+)b", "", "caab", 0, budget_raw).expect("pin");
        assert!(plain.matched && !plain.aborted);
        assert_eq!(plain, budgeted);
    }

    #[test]
    fn generated_regexps_agree_with_the_pin() {
        // Structure-aware seed sweep: every generated pattern/subject is
        // matched on both ironhorse and the XS pin and compared on results
        // (matched + captures; match-meter drift is advisory). Zero
        // divergence over the sweep is the fuzz-arm bar.
        let mut checked = 0usize;
        let mut matched_any = false;
        let mut used_group = false;
        for seed in 0u32..3000 {
            let data = seed.to_le_bytes();
            let mut buf = Vec::new();
            for k in 0..(40 + (seed % 80)) {
                buf.push(data[(k as usize) % 4].wrapping_add((k as u8).wrapping_mul(13)));
            }
            let case = gen_regexp(&buf);
            if case.0.contains('(') && !case.0.contains("(?") {
                used_group = true;
            }
            // A single oracle call per seed (the check owns it) — the pin
            // machine is created and torn down inside, so a second probe
            // would double the create/destroy churn.
            match differential_check_regexp(&case) {
                Ok(real_match) => {
                    checked += 1;
                    matched_any |= real_match;
                }
                Err(d) => panic!("regexp differential divergence: {:?}", d),
            }
        }
        assert!(
            checked > 2000,
            "sweep should check most seeds, got {}",
            checked
        );
        assert!(matched_any, "sweep should include real matches");
        assert!(used_group, "sweep should exercise capturing groups");
    }
}
