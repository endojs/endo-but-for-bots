//! Native restart and rollback for the profile 44 RegExp tuple.
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use std::{env, path::Path, process::Command};

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{NextHead, Publication, StoreGroup, REGEXP_LOOKAHEAD_FORMAT},
    vm::{create_regexp_lookahead_compartment, run_delivery, DeliveryProgress, Endowment},
};

#[allow(dead_code)]
#[path = "support/checkpoint_points.rs"]
mod checkpoint_points;
#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const PROFILE: ScriptProfile = ScriptProfile::RegExpLookahead44;
const SCHEDULE: &str = "pigiron-script-work-44";
const LIMIT: u64 = 1_000_000;
const TAG: u32 = 35;
const REFERENCE: &str = r"(?=(a))\1";
const EMPTY_UNICODE: &str = "(?=(.))";

fn setup(pattern: &str) -> String {
    format!(
        r#"
        globalThis.history = "";
        globalThis.start = {{ valueOf() {{ history += "v"; return 0; }} }};
        globalThis.make = function () {{ return /{pattern}/dgu; }};
        globalThis.item = /{pattern}/dgu;
        globalThis.alias = item;
        globalThis.saved = RegExp.prototype.exec;
        item.lastIndex = start;
        "#
    )
}

fn execute(input: &str, full: &str, capture: &str, end: u8, capture_end: u8) -> String {
    format!(
        r#"
        if (item !== alias || item.lastIndex !== start || item.exec !== saved ||
            saved !== RegExp.prototype.exec ||
            Object.getPrototypeOf(item) !== RegExp.prototype) throw 1;
        const d = Object.getOwnPropertyDescriptor(alias, "lastIndex");
        if (d.value !== start || !d.writable || d.enumerable || d.configurable) throw 2;
        const found = saved.call(alias, "{input}");
        if (found.length !== 2 || found[0] !== "{full}" || found[1] !== "{capture}" ||
            found.input !== "{input}" || found.index !== 0 || found.groups !== undefined ||
            found.indices.groups !== undefined || found.indices[0] === found.indices[1] ||
            found.indices[0][0] !== 0 || found.indices[0][1] !== {end} ||
            found.indices[1][0] !== 0 || found.indices[1][1] !== {capture_end}) throw 3;
        if (history !== "v" || alias.lastIndex !== {end} || 1 / alias.lastIndex !== 1 / {end}) throw 4;
        globalThis.result = found;
        out(new Uint8Array([found[0].length, found[1].length, alias.lastIndex]));
        "#
    )
}

fn verify(input: &str, capture: &str, end: u8, capture_end: u8) -> String {
    format!(
        r#"
        if (item !== alias || alias.lastIndex !== {end} || 1 / alias.lastIndex !== 1 / {end} ||
            result[1] !== "{capture}" || result.indices[0][1] !== {end} ||
            result.indices[1][1] !== {capture_end} || history !== "v") throw 5;
        const another = make();
        if (another === item || another.source !== item.source || another.exec !== saved ||
            another.lastIndex !== 0 || Object.getPrototypeOf(another) !== RegExp.prototype) throw 6;
        const again = another.exec("{input}");
        if (again === result || again[1] !== "{capture}" ||
            again.indices[1][1] !== {capture_end} || another.lastIndex !== {end}) throw 7;
        out(new Uint8Array([43]));
        "#
    )
}

struct Witness {
    setup: String,
    execute: String,
    verify: String,
    output: [u8; 3],
}

fn witness(vector: &str) -> Witness {
    let (pattern, input, full, capture, end, capture_end) = match vector {
        "reference" => (REFERENCE, "a", "a", "a", 1, 1),
        "empty-unicode" => (EMPTY_UNICODE, r"\uD83D\uDE00", "", r"\uD83D\uDE00", 0, 2),
        _ => panic!("unknown restart vector {vector}"),
    };
    Witness {
        setup: setup(pattern),
        execute: execute(input, full, capture, end, capture_end),
        verify: verify(input, capture, end, capture_end),
        output: [end, capture_end, end],
    }
}

fn publish(group: impl StoreGroup, revision: &str) {
    assert_eq!(group.checkpoint_format(), REGEXP_LOOKAHEAD_FORMAT);
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version: REGEXP_LOOKAHEAD_FORMAT.into(),
                consumer: vec![],
            },
            &[],
        ),
        Publication::Committed(_)
    ));
}

fn seed(path: &Path, witness: &Witness) -> SqliteStore {
    let store = SqliteStore::open(path).unwrap();
    let mut group = store.begin(None).unwrap();
    create_regexp_lookahead_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "out".into(),
            tag: TAG,
        }],
    )
    .unwrap();
    for source in [&witness.setup, &witness.execute, &witness.verify] {
        let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
        install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    }
    let progress = run_delivery(&mut group, 1, &witness.setup, LIMIT).unwrap();
    assert!(
        matches!(progress, DeliveryProgress::Quiescent { .. }),
        "{progress:?}"
    );
    publish(group, "parked");
    store
}

fn step(store: &SqliteStore, witness: &Witness, mode: &str, budget: u64) -> u64 {
    let head = store.snapshot().unwrap().unwrap();
    let mut group = store.begin(Some(&head.revision)).unwrap();
    let (source, expected, revision) = match mode {
        "short" | "match" => (&witness.execute, &witness.output[..], "matched"),
        "verify" => (&witness.verify, &[43][..], "verified"),
        _ => panic!("unknown restart step {mode}"),
    };
    #[cfg(feature = "conformance-cli")]
    let progress = {
        let (progress, completion) = pigiron::vm::evaluate(&mut group, 1, source, budget).unwrap();
        if let Some(completion) = completion {
            assert!(
                matches!(completion, pigiron::vm::Evaluation::Completed(_)),
                "{mode}: {completion:?}"
            );
        }
        progress
    };
    #[cfg(not(feature = "conformance-cli"))]
    let progress = run_delivery(&mut group, 1, source, budget).unwrap();
    assert!(store.batch(&head, revision).unwrap().is_none());
    if mode == "short" {
        assert!(
            matches!(progress, DeliveryProgress::FuelExhausted { .. }),
            "{progress:?}"
        );
        group.discard().unwrap();
        assert_eq!(store.snapshot().unwrap(), Some(head));
        return 0;
    }
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("{mode} stopped at {budget}: {progress:?}");
    };
    assert_eq!(fuel.schedule, SCHEDULE);
    publish(group, revision);
    let head = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&head, revision).unwrap().unwrap();
    assert_eq!(batch.len(), 1);
    assert_eq!((batch[0].tag, batch[0].ordinal), (TAG, 0));
    assert_eq!(batch[0].payload, expected);
    fuel.consumed
}

#[test]
#[ignore = "fresh native process for profile 44 checkpoint replay"]
fn regexp44_child() {
    let store = SqliteStore::open(env::var_os("PIGIRON_REGEXP44_DB").unwrap()).unwrap();
    let witness = witness(&env::var("PIGIRON_REGEXP44_VECTOR").unwrap());
    let mode = env::var("PIGIRON_REGEXP44_STEP").unwrap();
    let budget = env::var("PIGIRON_REGEXP44_BUDGET")
        .unwrap()
        .parse()
        .unwrap();
    let used = step(&store, &witness, &mode, budget);
    assert_eq!(used, if mode == "short" { 0 } else { budget });
}

fn child(path: &Path, vector: &str, mode: &str, budget: u64) {
    let result = Command::new(env::current_exe().unwrap())
        .args(["--exact", "regexp44_child", "--ignored", "--nocapture"])
        .env("PIGIRON_REGEXP44_DB", path)
        .env("PIGIRON_REGEXP44_VECTOR", vector)
        .env("PIGIRON_REGEXP44_STEP", mode)
        .env("PIGIRON_REGEXP44_BUDGET", budget.to_string())
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{vector}/{mode}/{budget}: {}\n{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
fn lookahead_and_reference_survive_warm_and_cold_deliveries() {
    for vector in ["reference", "empty-unicode"] {
        let specimen = witness(vector);
        let warm = cold::Fixture::new();
        let cold = cold::Fixture::new();
        let warm_store = seed(&warm.path(), &specimen);
        drop(seed(&cold.path(), &specimen));
        let parked = checkpoint_points::points(&warm.path());
        assert_eq!(checkpoint_points::points(&cold.path()), parked);

        assert_eq!(step(&warm_store, &specimen, "short", 0), 0);
        assert_eq!(checkpoint_points::points(&warm.path()), parked);
        let exact = step(&warm_store, &specimen, "match", LIMIT);
        let matched = checkpoint_points::points(&warm.path());
        let verify_exact = step(&warm_store, &specimen, "verify", LIMIT);
        let verified = checkpoint_points::points(&warm.path());

        for budget in [0, exact - 1] {
            child(&cold.path(), vector, "short", budget);
            assert_eq!(checkpoint_points::points(&cold.path()), parked);
        }
        child(&cold.path(), vector, "match", exact);
        assert_eq!(checkpoint_points::points(&cold.path()), matched);
        child(&cold.path(), vector, "verify", verify_exact);
        assert_eq!(checkpoint_points::points(&cold.path()), verified);
        assert_eq!(
            SqliteStore::open(cold.path()).unwrap().snapshot().unwrap(),
            warm_store.snapshot().unwrap()
        );
        println!(
            "{vector}: match {exact}, verify {verify_exact} credits; matched {}, verified {}",
            checkpoint_points::point_digest(&matched),
            checkpoint_points::point_digest(&verified)
        );
    }
}

#[test]
fn constructor_depth_stop_rolls_back_hook_but_syntax_error_commits_it() {
    const SETUP: &str = r#"
        globalThis.staged = 0;
        globalThis.construct = function (pattern) {
            try {
                new RegExp({
                    toString() {
                        staged++;
                        out(new Uint8Array([42]));
                        return pattern;
                    }
                });
                throw 1;
            } catch (error) {
                if (error.name !== "SyntaxError" || staged !== 1) throw 2;
                out(new Uint8Array([43]));
            }
        };
    "#;
    const SYNTAX: &str = r#"construct("(?=");"#;
    const VERIFY: &str = r#"
        if (staged !== 1) throw 3;
        out(new Uint8Array([staged]));
    "#;
    let pattern = "(?=".repeat(257) + &")".repeat(257);
    let depth = format!("construct(\"{pattern}\");");
    let fixture = cold::Fixture::new();
    let path = fixture.path();
    let store = SqliteStore::open(&path).unwrap();
    let mut group = store.begin(None).unwrap();
    create_regexp_lookahead_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "out".into(),
            tag: TAG,
        }],
    )
    .unwrap();
    for source in [SETUP, &depth, SYNTAX, VERIFY] {
        let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
        install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    }
    assert!(matches!(
        run_delivery(&mut group, 1, SETUP, LIMIT).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    publish(group, "parked");
    let head = store.snapshot().unwrap().unwrap();
    let parked = checkpoint_points::points(&path);
    let mut group = store.begin(Some("parked")).unwrap();
    let progress = run_delivery(&mut group, 1, &depth, LIMIT).unwrap();
    let DeliveryProgress::ResourceExhausted {
        resource: "regexp-depth",
        fuel,
    } = progress
    else {
        panic!("expected the constructor depth stop: {progress:?}");
    };
    assert_eq!(fuel.schedule, SCHEDULE);
    group.discard().unwrap();
    assert_eq!(store.snapshot().unwrap().unwrap(), head);
    assert_eq!(checkpoint_points::points(&path), parked);

    let mut group = store.begin(Some("parked")).unwrap();
    let exact = run_delivery(&mut group, 1, &depth, fuel.consumed).unwrap();
    assert!(
        matches!(
            exact,
            DeliveryProgress::ResourceExhausted { resource: "regexp-depth", fuel }
                if fuel.remaining == 0
        ),
        "{exact:?}"
    );
    let progress = run_delivery(&mut group, 1, &depth, fuel.consumed - 1).unwrap();
    assert!(
        matches!(progress, DeliveryProgress::FuelExhausted { .. }),
        "{progress:?}"
    );
    // A following delivery in the same group observes the seed. If the failed
    // hook leaked its increment or its output, this batch cannot be [42], [43].
    let progress = run_delivery(&mut group, 1, SYNTAX, LIMIT).unwrap();
    assert!(
        matches!(progress, DeliveryProgress::Quiescent { .. }),
        "{progress:?}"
    );
    publish(group, "syntax");
    let head = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&head, "syntax").unwrap().unwrap();
    assert_eq!(batch.len(), 2);
    assert_eq!(
        (batch[0].tag, batch[0].ordinal, batch[0].payload.as_slice()),
        (TAG, 0, &[42][..])
    );
    assert_eq!(
        (batch[1].tag, batch[1].ordinal, batch[1].payload.as_slice()),
        (TAG, 1, &[43][..])
    );

    let mut group = store.begin(Some("syntax")).unwrap();
    assert!(matches!(
        run_delivery(&mut group, 1, VERIFY, LIMIT).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    publish(group, "verified");
    let head = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&head, "verified").unwrap().unwrap();
    assert_eq!(batch.len(), 1);
    assert_eq!(batch[0].payload, [1]);
    println!("regexp-depth cut {}", fuel.consumed);
}
