#![forbid(unsafe_code)]

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Standalone,
    Create,
    Resume,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event<'a> {
    Boot,
    Close,
    Disconnect,
    Checkpoint {
        close: Option<bool>,
        token: Option<&'a str>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Continue,
    Stop,
    Commit,
    CommitAndStop,
    InvalidClose,
    InvalidToken,
}

pub fn decide(mode: Mode, event: Event<'_>, reserved: &str) -> Action {
    match event {
        // req: IH-POLICY-BOOT-1
        Event::Boot => match mode {
            Mode::Standalone => Action::Commit,
            Mode::Create | Mode::Resume => Action::Continue,
        },
        // req: IH-POLICY-STOP-1
        Event::Close => match mode {
            Mode::Standalone => Action::CommitAndStop,
            Mode::Create | Mode::Resume => Action::Stop,
        },
        // req: IH-POLICY-STOP-1
        Event::Disconnect => Action::Stop,
        // req: IH-POLICY-REQUEST-1
        Event::Checkpoint { close, token } => {
            let Some(close) = close else {
                return Action::InvalidClose;
            };
            if token != Some(reserved) {
                return Action::InvalidToken;
            }
            if close {
                Action::CommitAndStop
            } else {
                Action::Commit
            }
        }
    }
}
