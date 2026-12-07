//! Exercise rejection and the jobs surviving an uncaught guest TypeError against the populated Map.

use super::{run_scale, scale_packet, ScaleCase};
use crate::{Atom, COMBINED, LIVE};
use ironhorse_vm::aot::TRUSTED_SCRIPT_CONTEXT;
use serde_json::Value;

const THROW: &str = r#"
    "use strict";
    globalThis.throwWrite = 73;
    Promise.resolve().then(() => {
        emit(new Uint8Array([31, globalThis.throwWrite]));
        Promise.resolve().then(() => emit(new Uint8Array([33, globalThis.throwWrite])));
    });
    Promise.resolve().then(() => emit(new Uint8Array([32, globalThis.throwWrite])));
    globalThis.throwMissingFunction();
    emit(new Uint8Array([99]));
"#;

// The nested job runs after the earlier queued sibling. The uncaught call
// contributes no record, and the retained await runs its rejection handlers.
const GROUP_EFFECTS: &[&[u8]] = &[
    &[2, 2, 0, 7, 1, 0],
    &[17, 19, 31],
    &[19, 31],
    &[31, 73],
    &[32, 73],
    &[33, 73],
    &[1],
    &[12],
    &[13],
    &[2],
    &[14],
];
// The cold probe reads the selected closure and the write made before the
// uncaught call, then resumes the retained rejection with its value of 22.
const PROBE_EFFECTS: &[&[u8]] = &[
    &[3, 0, 7, 1, 1, 1, 11],
    &[17, 19, 31],
    &[19, 31],
    &[73],
    &[3],
    &[15],
    &[4],
    &[22],
];

pub(super) fn rejection_case() -> ScaleCase {
    let mut packet = scale_packet();
    let combined: Value = serde_json::from_str(COMBINED).unwrap();
    let live: Value = serde_json::from_str(LIVE).unwrap();
    let probe = live["closureLiveProbe"]["source"]
        .as_str()
        .unwrap()
        .replace("kept.get(1)", "kept.get(selectedKey)")
        .replace(
            "emit(weakState.overlap);",
            "emit(weakState.overlap);\nemit(new Uint8Array([globalThis.throwWrite]));",
        );
    packet
        .entries
        .retain(|(name, _)| !matches!(*name, "fulfill" | "probe"));
    packet.entries.extend([
        ("throw", Atom::compile(THROW, TRUSTED_SCRIPT_CONTEXT)),
        (
            "reject",
            Atom::compile(
                combined["trusted"]["reject"].as_str().unwrap(),
                TRUSTED_SCRIPT_CONTEXT,
            ),
        ),
        ("probe", Atom::compile(&probe, TRUSTED_SCRIPT_CONTEXT)),
    ]);

    ScaleCase {
        packet,
        prefix: &["a", "throw"],
        settlement: "reject",
        prefix_effect_count: 6,
        group_effects: GROUP_EFFECTS,
        probe_effects: PROBE_EFFECTS,
    }
}

#[test]
fn public_authorized_child_rejected_await_preserves_1024_live_values() {
    run_scale(1_024, rejection_case());
}

#[test]
#[ignore = "million-entry public consumer qualification"]
fn public_authorized_child_rejected_await_preserves_million_live_values() {
    run_scale(1_000_000, rejection_case());
}
