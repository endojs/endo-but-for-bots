//! Saved guest JSON callables and callback order across checkpoint transfer.

pub const SETUP: &str = concat!(
    include_str!("../tests/support/json61/replay.js"),
    "\nout(123);",
);
pub const SETTLE: &str = "reply(42);";
pub const VERIFY: &str =
    "out(passed && savedJSON === JSON && savedParse === JSON.parse && savedStringify === JSON.stringify && savedParse(result).tail === savedBeforeWait.tail ? 124 : 99);";
pub const CONSUMER_SETUP: &str = include_str!("../tests/support/json61/replay.js");
