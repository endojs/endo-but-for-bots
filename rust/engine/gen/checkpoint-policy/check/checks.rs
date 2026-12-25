#![forbid(unsafe_code)]

use ironhorse_checkpoint_policy::{Action, Event, Mode, decide};

const MODES: [Mode; 3] = [Mode::Standalone, Mode::Create, Mode::Resume];
const RESERVATION: &str = "0123456789abcdef0123456789abcdef";

// Fixtures extracted from the checkpoint-policy vector table.
const BOOT_VECTORS: &[(Option<Mode>, Event<'static>, Action)] = &[
    (Some(Mode::Standalone), Event::Boot, Action::Commit),
    (Some(Mode::Create), Event::Boot, Action::Continue),
    (Some(Mode::Resume), Event::Boot, Action::Continue),
];

const STOP_VECTORS: &[(Option<Mode>, Event<'static>, Action)] = &[
    (Some(Mode::Standalone), Event::Close, Action::CommitAndStop),
    (Some(Mode::Create), Event::Close, Action::Stop),
    (Some(Mode::Resume), Event::Close, Action::Stop),
    (None, Event::Disconnect, Action::Stop),
];

const REQUEST_VECTORS: &[(Option<Mode>, Event<'static>, Action)] = &[
    (
        None,
        Event::Checkpoint {
            close: None,
            token: None,
        },
        Action::InvalidClose,
    ),
    (
        None,
        Event::Checkpoint {
            close: Some(false),
            token: None,
        },
        Action::InvalidToken,
    ),
    (
        None,
        Event::Checkpoint {
            close: Some(true),
            token: Some("0123456789abcdef0123456789abcdee"),
        },
        Action::InvalidToken,
    ),
    (
        None,
        Event::Checkpoint {
            close: Some(true),
            token: Some(RESERVATION),
        },
        Action::CommitAndStop,
    ),
    (
        None,
        Event::Checkpoint {
            close: Some(false),
            token: Some(RESERVATION),
        },
        Action::Commit,
    ),
];

fn verify(observed: Action, expected: Action) -> Result<(), &'static str> {
    if observed != expected {
        return Err("specgraph assertion");
    }
    Ok(())
}

fn verify_vectors(vectors: &[(Option<Mode>, Event<'_>, Action)]) -> Result<(), &'static str> {
    for &(mode, event, expected) in vectors {
        match mode {
            Some(mode) => verify(decide(mode, event, RESERVATION), expected)?,
            None => {
                for mode in MODES {
                    verify(decide(mode, event, RESERVATION), expected)?;
                }
            }
        }
    }
    Ok(())
}

// check: IH-POLICY-BOOT-1
#[test]
fn boot_vectors() -> Result<(), &'static str> {
    verify_vectors(BOOT_VECTORS)
}

// check: IH-POLICY-STOP-1
#[test]
fn stop_vectors() -> Result<(), &'static str> {
    verify_vectors(STOP_VECTORS)
}

// check: IH-POLICY-REQUEST-1
#[test]
fn checkpoint_vectors() -> Result<(), &'static str> {
    verify_vectors(REQUEST_VECTORS)
}

fn checkpoint(close: Option<bool>, token: Option<&str>) -> Event<'_> {
    Event::Checkpoint { close, token }
}

fn checkpoint_model(close: Option<bool>, token: Option<&str>, reserved: &str) -> Action {
    match (close, token == Some(reserved)) {
        (None, _) => Action::InvalidClose,
        (Some(_), false) => Action::InvalidToken,
        (Some(false), true) => Action::Commit,
        (Some(true), true) => Action::CommitAndStop,
    }
}

fn verify_checkpoint_inputs(reserved: &str, token: Option<&str>) -> Result<(), &'static str> {
    for mode in MODES {
        for close in [None, Some(false), Some(true)] {
            verify(
                decide(mode, checkpoint(close, token), reserved),
                checkpoint_model(close, token, reserved),
            )?;
        }
    }
    Ok(())
}

// check: IH-POLICY-REQUEST-1
#[test]
fn token_comparison_checks_case_length_whitespace_and_all_positions() -> Result<(), &'static str> {
    let altered_tokens = [
        String::new(),
        RESERVATION.to_uppercase(),
        format!(" {RESERVATION}"),
        format!("{RESERVATION}\t\n"),
        format!("\u{00a0}{RESERVATION}"),
        format!("{RESERVATION}\u{00a0}"),
        format!("{RESERVATION}0"),
        format!("0{RESERVATION}"),
        format!("\0{RESERVATION}"),
        format!("{RESERVATION}\0"),
    ];
    for token in &altered_tokens {
        verify_checkpoint_inputs(RESERVATION, Some(token))?;
    }
    for (index, ch) in RESERVATION.char_indices() {
        verify_checkpoint_inputs(RESERVATION, Some(&RESERVATION[..index]))?;
        let mut changed = RESERVATION.to_owned();
        let replacement = if ch == '0' { "1" } else { "0" };
        changed.replace_range(index..index + ch.len_utf8(), replacement);
        verify_checkpoint_inputs(RESERVATION, Some(&changed))?;
    }
    Ok(())
}

fn next_word(state: &mut u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}

// check: IH-POLICY-REQUEST-1
#[test]
fn checkpoint_matches_model_for_varied_reservations() -> Result<(), &'static str> {
    let mut state = 0x530c_76d3_1ab5_729e;
    let mut previous = RESERVATION.to_owned();
    for reserved in [
        "00000000000000000000000000000001",
        "10000000000000000000000000000000",
        "ffffffffffffffffffffffffffffffff",
    ] {
        verify_checkpoint_inputs(reserved, Some(reserved))?;
        verify_checkpoint_inputs(reserved, Some(RESERVATION))?;
    }
    for _ in 0..128 {
        let high = next_word(&mut state);
        let low = next_word(&mut state) | 1;
        let reserved = format!("{high:016x}{low:016x}");
        let other_token = format!("{high:016x}{:016x}", low ^ 2);
        for token in [
            None,
            Some(reserved.as_str()),
            Some(other_token.as_str()),
            Some(previous.as_str()),
        ] {
            verify_checkpoint_inputs(&reserved, token)?;
        }
        previous = reserved;
    }
    Ok(())
}

// check: IH-POLICY-REQUEST-1
#[test]
fn checkpoint_accepts_corrected_fields_after_rejection() -> Result<(), &'static str> {
    for mode in MODES {
        for (close, expected) in [(false, Action::Commit), (true, Action::CommitAndStop)] {
            for (event, rejected) in [
                (checkpoint(None, None), Action::InvalidClose),
                (checkpoint(None, Some(RESERVATION)), Action::InvalidClose),
                (checkpoint(Some(close), None), Action::InvalidToken),
                (
                    checkpoint(Some(close), Some("invalid")),
                    Action::InvalidToken,
                ),
            ] {
                verify(decide(mode, event, RESERVATION), rejected)?;
                verify(
                    decide(
                        mode,
                        checkpoint(Some(close), Some(RESERVATION)),
                        RESERVATION,
                    ),
                    expected,
                )?;
            }
        }
    }
    Ok(())
}

// check: IH-POLICY-STOP-1, IH-POLICY-REQUEST-1
#[test]
fn disconnect_stops_after_a_successful_checkpoint() -> Result<(), &'static str> {
    for mode in MODES {
        verify(
            decide(
                mode,
                checkpoint(Some(false), Some(RESERVATION)),
                RESERVATION,
            ),
            Action::Commit,
        )?;
        verify(decide(mode, Event::Disconnect, RESERVATION), Action::Stop)?;
    }
    Ok(())
}
