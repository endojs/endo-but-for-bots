//! Scoped RegExp through native Script ingestion, dispatch, and checkpoint replay.
#![forbid(unsafe_code)]
#![cfg(all(feature = "conformance-cli", not(target_arch = "wasm32")))]

use pigiron::{
    compiler::{compile_script_for_profile, CompileError},
    heap::Value,
    program_wire::{
        compile_artifact_for_profile, install_for_profile, load_artifact, ProgramError,
        ScriptProfile, WireError,
    },
    store::{MemoryStore, NextHead, Publication, Store, StoreGroup},
    vm::{
        create_object_enumeration_compartment, create_regexp_modifiers_compartment, evaluate,
        DeliveryProgress, Evaluation, FuelAccounting,
    },
};

const PROFILE: ScriptProfile = ScriptProfile::RegExpModifiers64;
const PREDECESSOR: ScriptProfile = ScriptProfile::ObjectEnumeration63;
const FORMAT: &str = "64";
const SCHEDULE: &str = "pigiron-script-work-64";
const BUDGET: u64 = 100_000;

fn install(group: &mut impl StoreGroup, profile: ScriptProfile, source: &str) {
    let artifact = compile_artifact_for_profile(source, profile).unwrap();
    install_for_profile(group, 1, &artifact, profile).unwrap();
}

fn completed(
    group: &mut impl StoreGroup,
    source: &str,
    budget: u64,
    schedule: &str,
) -> FuelAccounting {
    let (progress, result) = evaluate(group, 1, source, budget).unwrap();
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("{source} stopped: {progress:?}");
    };
    assert!(
        matches!(result, Some(Evaluation::Completed(Value::Bool(true)))),
        "{source} returned {result:?}",
    );
    assert_eq!(fuel.schedule, schedule);
    assert_eq!(fuel.initial, budget);
    assert_eq!(fuel.consumed + fuel.remaining, budget);
    fuel
}

fn publish(group: impl StoreGroup, revision: &str, format: &str) {
    assert_eq!(group.checkpoint_format(), format);
    let publication = group.commit(
        NextHead {
            revision: revision.into(),
            format_version: format.into(),
            consumer: Vec::new(),
        },
        &[],
    );
    assert!(
        matches!(publication, Publication::Committed(_)),
        "{publication:?}"
    );
}

#[test]
fn dormant_literal_admission_and_whole_artifact_verification() {
    let dormant = "function make() { return /(?i-:)/; } 12 / 3 === 4;";
    let artifact = compile_artifact_for_profile(dormant, PROFILE).unwrap();
    load_artifact(artifact.bytes()).unwrap();
    let immediate = [
        0x8c, 6, 0, 0, 0, 0, b'(', 0, b'?', 0, b'i', 0, b'-', 0, b':', 0, b')', 0,
    ];
    let offset = artifact
        .bytes()
        .windows(immediate.len())
        .position(|window| window == immediate)
        .expect("encoded dormant literal");
    for (field, replacement) in [(12, b'i'), (8, b'/'), (1, 0xff)] {
        let mut corrupt = artifact.bytes().to_vec();
        corrupt[offset + field] = replacement;
        assert_eq!(load_artifact(&corrupt).unwrap_err(), WireError::Format);
    }
    assert_eq!(
        compile_script_for_profile(dormant, PREDECESSOR).unwrap_err(),
        CompileError::RegExpUnsupported,
    );
    assert_eq!(
        compile_script_for_profile("if (false) /(?i-i:)/;", PROFILE).unwrap_err(),
        CompileError::RegExpSyntax,
    );
    assert!(compile_script_for_profile(r"if (false) /(?i:)/\u0067;", PROFILE).is_err());
}

#[test]
fn native_scope_flags_captures_and_constructor_order() {
    let source = r#"
        (() => {
            function make() { return /(?i:a(?-i:b)c)d/yd; }
            const literal = make();
            const next = make();
            const dynamic = new RegExp("(?i:a(?-i:b)c)d", "yd");
            const descriptor = Object.getOwnPropertyDescriptor(next, "lastIndex");
            if (literal === next || descriptor.value !== 0 || !descriptor.writable ||
                descriptor.enumerable || descriptor.configurable) throw 1;
            for (const re of [literal, dynamic]) {
                if (re.source !== "(?i:a(?-i:b)c)d" || re.flags !== "dy" || re.ignoreCase) throw 2;
                const result = re.exec("AbCd");
                if (result[0] !== "AbCd" || result.indices[0][0] !== 0 ||
                    result.indices[0][1] !== 4 || re.lastIndex !== 4) throw 3;
                re.lastIndex = 0;
                if (re.exec("ABCd") !== null || re.lastIndex !== 0 ||
                    re.exec("AbCD") !== null || re.lastIndex !== 0) throw 4;
            }
            const deseret = "\uD801\uDC00";
            const capture = /(?=(?i:(\p{sc=Dsrt})))/du.exec(deseret);
            if (capture[0] !== "" || capture[1] !== deseret ||
                capture.indices[0][0] !== 0 || capture.indices[0][1] !== 0 ||
                capture.indices[1][0] !== 0 || capture.indices[1][1] !== 2) throw 5;
            if (/(?m:^a$)\n$/.exec("a\n")[0] !== "a\n" ||
                /(?-m:^a$)/m.test("x\na\nx") ||
                /(?-s:.)/s.test("\n") ||
                /(?s:..|.)X/.exec("\nX")[0] !== "\nX" ||
                /(?s:.){2}./.exec("\n\nx")[0] !== "\n\nx" ||
                /(?i:(k))(?-i:\1)/u.test("Kk") ||
                /(k)(?i:\1)\1/u.exec("kKk")[1] !== "k" ||
                /(?=(?i:a))a/.test("A")) throw 6;
            if (RegExp("(?i:a\n)b").exec("A\nb")[0] !== "A\nb") throw 7;
            let history = "";
            let nested = null;
            const pattern = { toString() {
                history += "p";
                nested = new RegExp("(?i:a)");
                return "(?i-i:)";
            } };
            const flags = { toString() { history += "f"; return ""; } };
            try { new RegExp(pattern, flags); }
            catch (error) {
                return error.name === "SyntaxError" && history === "pf" && nested.test("A");
            }
            return false;
        })();
    "#;
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_regexp_modifiers_compartment(&mut group, 1, &[]).unwrap();
    install(&mut group, PROFILE, source);
    completed(&mut group, source, BUDGET, SCHEDULE);
    publish(group, "scopes", FORMAT);
}

#[test]
fn identical_source_is_authenticated_by_its_own_profile() {
    const SOURCE: &str = r#"const re = /a/gi; re.test("A") && re.lastIndex === 1;"#;
    let previous = compile_artifact_for_profile(SOURCE, PREDECESSOR).unwrap();
    let candidate = compile_artifact_for_profile(SOURCE, PROFILE).unwrap();
    assert_eq!(
        &candidate.bytes()[8..20],
        &[2, 0, 64, 0, 1, 0, 0, 0, 0, 0, 0, 0],
    );
    assert_eq!(
        &previous.bytes()[8..20],
        &[2, 0, 63, 0, 1, 0, 0, 0, 0, 0, 0, 0],
    );
    assert_eq!(
        &previous.bytes()[24..56],
        &[
            0x26, 0xcc, 0x29, 0x21, 0x50, 0x5b, 0x7c, 0x45, 0x8f, 0xb1, 0x2a, 0xf1, 0x7e, 0xae,
            0x4f, 0x18, 0x3c, 0x61, 0x4d, 0xea, 0x2c, 0x2a, 0xb6, 0xa3, 0xdb, 0xfa, 0x25, 0x46,
            0xe3, 0xf8, 0x95, 0x9e
        ],
    );
    assert_eq!(
        &candidate.bytes()[24..56],
        &[
            0x7e, 0x63, 0xb0, 0xbb, 0x45, 0xe4, 0x6d, 0x63, 0xfe, 0x4c, 0xeb, 0xdb, 0xa9, 0xa0,
            0xc0, 0x39, 0x8e, 0x3f, 0x41, 0x21, 0xea, 0xad, 0x14, 0x08, 0xf2, 0x31, 0x1c, 0x85,
            0x43, 0xd4, 0x19, 0x17
        ],
    );
    let mut work = Vec::new();
    for (profile, own, foreign, format, schedule) in [
        (
            PREDECESSOR,
            &previous,
            &candidate,
            "63",
            "pigiron-script-work-63",
        ),
        (PROFILE, &candidate, &previous, FORMAT, SCHEDULE),
    ] {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        if profile == PREDECESSOR {
            create_object_enumeration_compartment(&mut group, 1, &[]).unwrap();
        } else {
            create_regexp_modifiers_compartment(&mut group, 1, &[]).unwrap();
        }
        assert!(matches!(
            install_for_profile(&mut group, 1, foreign, profile),
            Err(ProgramError::Wire(WireError::Incompatible))
        ));
        install_for_profile(&mut group, 1, own, profile).unwrap();
        publish(group, "installed", format);
        let mut group = store.begin(Some("installed")).unwrap();
        if profile == PREDECESSOR {
            assert!(create_regexp_modifiers_compartment(&mut group, 2, &[]).is_err());
        }
        work.push(completed(&mut group, SOURCE, BUDGET, schedule).consumed);
        publish(group, "executed", format);
    }
    assert_eq!(work[0], work[1]);
}

#[cfg(feature = "native-sqlite")]
#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

#[cfg(feature = "native-sqlite")]
mod persistence {
    use super::*;
    use pigiron::{sqlite::SqliteStore, vm::Endowment};
    use std::process::Command;

    const TAG: u32 = 64;

    const SAVE: &str = r#"
        globalThis.history = "";
        globalThis.make = function () { return /(?i:(\p{sc=Dsrt}))d/ugd; };
        globalThis.item = make();
        globalThis.alias = item;
        globalThis.exec = RegExp.prototype.exec;
        globalThis.start = { valueOf() { history += "v"; return 1; } };
        item.lastIndex = start;
        true;
    "#;

    const MATCH: &str = r#"
        (() => {
            if (item !== alias || item.lastIndex !== start || item.exec !== exec ||
                exec !== RegExp.prototype.exec || item.source !== "(?i:(\\p{sc=Dsrt}))d" ||
                item.flags !== "dgu" || item.ignoreCase || history !== "") throw 1;
            const deseret = "\uD801\uDC00";
            const input = "!" + deseret + "d";
            const result = exec.call(alias, { toString() { history += "s"; return input; } });
            if (result[0] !== deseret + "d" || result[1] !== deseret || result.index !== 1 ||
                result.indices[0][0] !== 1 || result.indices[0][1] !== 4 ||
                result.indices[1][0] !== 1 || result.indices[1][1] !== 3 ||
                alias.lastIndex !== 4 || history !== "sv") throw 2;
            globalThis.matchResult = result;
            out(new Uint8Array([result.index, result[1].length, alias.lastIndex]));
            return true;
        })();
    "#;

    const SETTLED: &str = r#"
        (() => {
            const next = make();
            return item === alias && alias.lastIndex === 4 && history === "sv" &&
                matchResult[1] === "\uD801\uDC00" && matchResult.indices[1][1] === 3 &&
                next !== item && next.lastIndex === 0 && next.source === item.source &&
                next.exec === exec && next.test("\uD801\uDC00d") && next.lastIndex === 3;
        })();
    "#;

    #[test]
    fn global_last_index_and_capture_replay_in_a_fresh_native_process() {
        let fixture = cold::Fixture::new();
        let path = fixture.path();
        let (needed, frontier) = {
            let store = SqliteStore::open(&path).unwrap();
            let mut group = store.begin(None).unwrap();
            create_regexp_modifiers_compartment(
                &mut group,
                1,
                &[Endowment {
                    name: "out".into(),
                    tag: TAG,
                }],
            )
            .unwrap();
            for source in [SAVE, MATCH, SETTLED] {
                install(&mut group, PROFILE, source);
            }
            completed(&mut group, SAVE, BUDGET, SCHEDULE);
            publish(group, "saved", FORMAT);
            let before = store.snapshot().unwrap().unwrap();
            let mut warm = cold::Observed::new(store.begin(Some("saved")).unwrap());
            let needed = completed(&mut warm, MATCH, BUDGET, SCHEDULE).consumed;
            assert_eq!(warm.trace.outputs, [1, 2, 4]);
            warm.discard().unwrap();
            assert_eq!(store.snapshot().unwrap().unwrap(), before);
            (needed, before.frontier)
        };
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "persistence::replay_child",
                "--ignored",
                "--nocapture",
            ])
            .env("PIGIRON_SCOPED_REGEXP_DB", &path)
            .env("PIGIRON_SCOPED_REGEXP_NEEDED", needed.to_string())
            .env("PIGIRON_SCOPED_REGEXP_FRONTIER", frontier)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "child stdout:\n{}\nchild stderr:\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr),
        );
        let store = SqliteStore::open(&path).unwrap();
        let head = store.snapshot().unwrap().unwrap();
        assert_eq!(
            (&*head.revision, &*head.format_version),
            ("matched", FORMAT)
        );
        let batch = store.batch(&head, "matched").unwrap().unwrap();
        assert_eq!(batch.len(), 1);
        assert_eq!((batch[0].tag, batch[0].ordinal), (TAG, 0));
        assert_eq!(batch[0].payload, [1, 2, 4]);
        completed(
            &mut store.begin(Some("matched")).unwrap(),
            SETTLED,
            BUDGET,
            SCHEDULE,
        );
    }

    #[test]
    #[ignore = "fresh native process for scoped RegExp replay"]
    fn replay_child() {
        let store =
            SqliteStore::open(std::env::var_os("PIGIRON_SCOPED_REGEXP_DB").unwrap()).unwrap();
        let needed: u64 = std::env::var("PIGIRON_SCOPED_REGEXP_NEEDED")
            .unwrap()
            .parse()
            .unwrap();
        let frontier = std::env::var("PIGIRON_SCOPED_REGEXP_FRONTIER").unwrap();
        let before = store.snapshot().unwrap().unwrap();
        assert_eq!(
            (&*before.revision, &*before.format_version),
            ("saved", FORMAT)
        );
        assert_eq!(before.frontier, frontier);

        let mut group = store.begin(Some("saved")).unwrap();
        let (progress, result) = evaluate(&mut group, 1, MATCH, needed - 1).unwrap();
        assert!(result.is_none(), "{result:?}");
        assert_eq!(
            progress,
            DeliveryProgress::FuelExhausted {
                fuel: FuelAccounting {
                    schedule: SCHEDULE,
                    initial: needed - 1,
                    consumed: needed - 1,
                    remaining: 0,
                },
            },
        );
        publish(group, "stopped", FORMAT);
        let stopped = store.snapshot().unwrap().unwrap();
        assert_eq!(stopped.frontier, frontier);
        assert_eq!(stopped.consumer, before.consumer);
        assert!(store.batch(&stopped, "stopped").unwrap().is_none());

        let mut group = store.begin(Some("stopped")).unwrap();
        let exact = completed(&mut group, MATCH, needed, SCHEDULE);
        assert_eq!((exact.consumed, exact.remaining), (needed, 0));
        publish(group, "matched", FORMAT);
    }
}

#[test]
fn every_short_guest_exec_grant_can_retry_from_the_same_last_index() {
    const SAVE: &str = "globalThis.scoped = /(?i:a)/g; true;";
    const ATTEMPT: &str = "scoped.exec('A')[0] === 'A' && scoped.lastIndex === 1;";
    const UNCHANGED: &str = "scoped.lastIndex === 0;";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_regexp_modifiers_compartment(&mut group, 1, &[]).unwrap();
    for source in [SAVE, ATTEMPT, UNCHANGED] {
        install(&mut group, PROFILE, source);
    }
    completed(&mut group, SAVE, BUDGET, SCHEDULE);
    publish(group, "saved", FORMAT);
    let needed = {
        let mut group = store.begin(Some("saved")).unwrap();
        let fuel = completed(&mut group, ATTEMPT, BUDGET, SCHEDULE);
        group.discard().unwrap();
        fuel.consumed
    };
    let mut group = store.begin(Some("saved")).unwrap();
    // Walk actual debit boundaries in reverse, including the reconstruction,
    // matching and projection debits before the successful guest return.
    let mut next = needed;
    while next != 0 {
        let budget = next - 1;
        let (progress, result) = evaluate(&mut group, 1, ATTEMPT, budget).unwrap();
        let DeliveryProgress::FuelExhausted { fuel } = progress else {
            panic!("grant {budget}: {progress:?}");
        };
        assert!(result.is_none(), "grant {budget}: {result:?}");
        assert_eq!(fuel.schedule, SCHEDULE);
        assert_eq!(fuel.initial, budget);
        assert_eq!(fuel.consumed + fuel.remaining, budget);
        completed(&mut group, UNCHANGED, BUDGET, SCHEDULE);
        next = fuel.consumed;
    }
    let exact = completed(&mut group, ATTEMPT, needed, SCHEDULE);
    assert_eq!((exact.consumed, exact.remaining), (needed, 0));
    publish(group, "replayed", FORMAT);
}
