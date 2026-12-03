//! Retained descriptor callables, records and prototype identities across checkpoint transfer.

pub const SETUP: &str = concat!(
    include_str!("../tests/support/object-descriptors60/replay.js"),
    "\nout(123);",
);
pub const SETTLE: &str = "reply(42);";
pub const VERIFY: &str =
    "out(passed && target.result === 42 && trace === 'map;value;writable;' ? 124 : 99);";
pub const CONSUMER_SETUP: &str = include_str!("../tests/support/object-descriptors60/replay.js");
