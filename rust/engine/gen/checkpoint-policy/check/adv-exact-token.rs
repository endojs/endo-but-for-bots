#![forbid(unsafe_code)]

use ironhorse_checkpoint_policy::{Action, Event, Mode, decide};

// check: IH-POLICY-REQUEST-1
#[test]
fn compares_token_content_without_whitespace_normalization() -> Result<(), &'static str> {
    let reserved = String::from("0123456789abcdef0123456789abcdef");
    let independent_token = reserved.clone();
    let trailing_space = format!("{reserved} ");
    let interior_space = format!("{} {}", &reserved[..16], &reserved[16..]);

    for mode in [Mode::Standalone, Mode::Create, Mode::Resume] {
        for (close, accepted) in [(false, Action::Commit), (true, Action::CommitAndStop)] {
            for (token, expected) in [
                (independent_token.as_str(), accepted),
                (trailing_space.as_str(), Action::InvalidToken),
                (interior_space.as_str(), Action::InvalidToken),
            ] {
                let event = Event::Checkpoint {
                    close: Some(close),
                    token: Some(token),
                };
                if decide(mode, event, &reserved) != expected {
                    return Err("specgraph assertion");
                }
            }
        }
    }
    Ok(())
}
