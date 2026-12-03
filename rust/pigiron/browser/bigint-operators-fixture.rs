//! A suspended compound reference and retained BigInt operands across checkpoint transfer.

pub const SETUP: &str = concat!(
    include_str!("../tests/support/bigint-operators/compound.js"),
    "\nout(119);",
);
pub const SETTLE: &str = "reply(42);";
pub const VERIFY: &str =
    "out(passed && stored === -27n && trace === 'base;key:string;get;set;' ? 122 : 99);";
pub const CONSUMER_SETUP: &str = include_str!("../tests/support/bigint-operators/compound.js");
