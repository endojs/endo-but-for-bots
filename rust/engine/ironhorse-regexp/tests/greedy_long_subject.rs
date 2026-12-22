//! A greedy quantifier over a one-character body keeps its backtracking
//! states as one counted run, so a subject longer than `MAX_MATCH_STATES`
//! characters matches instead of reporting `resource_limit`. The step
//! stream, and so the meter, is unchanged.

use ironhorse_regexp::matcher::MAX_MATCH_STATES;
use ironhorse_regexp::{compile, match_regexp};

const LONG: usize = 70_000;
const _: () = assert!(LONG > MAX_MATCH_STATES);

fn run(pattern: &str, flags: &str, subject: &str) -> ironhorse_regexp::MatchOutcome {
    match_regexp(&compile(pattern, flags).unwrap(), subject.as_bytes(), 0)
}

#[test]
fn a_greedy_single_character_loop_matches_past_the_state_ceiling() {
    let subject = "a".repeat(LONG);
    for (pattern, flags) in [
        ("^a+$", ""),
        ("^[a-z]+$", "u"),
        ("^.+$", ""),
        ("^(?:a)+$", ""),
    ] {
        let out = run(pattern, flags, &subject);
        assert!(!out.resource_limit, "/{pattern}/{flags}");
        assert!(out.matched, "/{pattern}/{flags}");
        assert_eq!(out.captures[0], (0, LONG as i32), "/{pattern}/{flags}");
    }
}

#[test]
fn backtracking_through_a_counted_run_gives_back_one_character_at_a_time() {
    let mut subject = "a".repeat(LONG);
    let out = run("^a+b", "", &subject);
    assert!(!out.matched && !out.resource_limit);
    // `a+` must give back its last iteration for the trailing `a` to match.
    let out = run("^(a+)a$", "", &subject);
    assert!(out.matched && !out.resource_limit);
    assert_eq!(out.captures[1], (0, LONG as i32 - 1));
    // Under `u`, a supplementary character is one iteration, and giving it
    // back steps over the whole character.
    subject.push('\u{10000}');
    subject.push('\u{10000}');
    let out = run("^[a\\u{10000}]+(\\u{10000})$", "u", &subject);
    assert!(out.matched && !out.resource_limit);
    assert_eq!(out.captures[1].1 - out.captures[1].0, 4);
}

#[test]
fn a_capturing_body_keeps_one_state_per_iteration() {
    let out = run("^(a)+$", "", &"a".repeat(LONG));
    assert!(out.resource_limit);
    assert!(!out.matched);
}

#[test]
fn the_meter_is_unchanged() {
    // Recorded at ae35d7fcdb, before the counted run existed.
    let out = run("^a+$", "", &"a".repeat(1_000));
    assert!(out.matched);
    assert_eq!(out.match_meter_raw, 197_001_216);
    let out = run("^a+b", "", &"a".repeat(1_000));
    assert!(!out.matched);
    assert_eq!(out.match_meter_raw, 327_942_144);
    let out = run("^(a)+$", "", &"a".repeat(1_000));
    assert_eq!(out.match_meter_raw, 328_138_752);
}
