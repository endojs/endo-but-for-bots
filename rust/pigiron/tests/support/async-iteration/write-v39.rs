//! Standalone fixture writer linked against the frozen profile-39 native rlib.
#![forbid(unsafe_code)]

use std::{env, fs, num::NonZeroU128, path::Path};

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{NextHead, Publication, StoreGroup},
    vm::{
        create_optional_chains_and_logical_assignment_compartment, initialize_consumer_for_profile, open_consumer,
        recover_resolver, retain_resolver, run_delivery, run_resolver_delivery, DeliveryProgress,
        Endowment, Lineage, Origin, PinEntropy, Scalar,
    },
};

const PROFILE: ScriptProfile = ScriptProfile::OptionalChainsAndLogicalAssignment;
const LINEAGE: Lineage = Lineage::new([40; 32]);
const ORIGIN: Origin = Origin::new(LINEAGE, 1);
const SEED: &str = include_str!("v39-seed.js");
const RESOLVE: &str = "out(new Uint8Array([42])); reply(29);";
const CLEAR: &str = "reply = undefined;";
const LIMIT: u64 = 1_000_000;

fn publish(group: impl StoreGroup, revision: &str) {
    let format_version = group.checkpoint_format().into();
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version,
                consumer: vec![],
            },
            &[],
        ),
        Publication::Committed(_)
    ));
}

fn work(progress: DeliveryProgress) -> u64 {
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("{progress:?}");
    };
    fuel.consumed
}

fn write(path: &Path, retained: bool) {
    let store = SqliteStore::open(path).unwrap();
    let mut group = store.begin(None).unwrap();
    if retained {
        initialize_consumer_for_profile(&mut group, LINEAGE, PROFILE).unwrap();
    }
    create_optional_chains_and_logical_assignment_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "out".into(),
            tag: 40,
        }],
    )
    .unwrap();
    for source in [SEED, if retained { CLEAR } else { RESOLVE }] {
        let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
        install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    }
    let seed_work = work(run_delivery(&mut group, 1, SEED, LIMIT).unwrap());
    if retained {
        let pin = retain_resolver(
            &mut group,
            ORIGIN,
            &"reply".encode_utf16().collect::<Vec<_>>(),
            PinEntropy::new([40; 16]),
            "parked",
        )
        .unwrap()
        .unwrap();
        assert_eq!(pin.serial().get(), 1);
        work(run_delivery(&mut group, 1, CLEAR, LIMIT).unwrap());
    }
    publish(group, "parked");
    assert_eq!(store.snapshot().unwrap().unwrap().revision, "parked");
    println!("seed {seed_work}");
}

fn replay(path: &Path, retained: bool) {
    let store = SqliteStore::open(path).unwrap();
    let head = store.snapshot().unwrap().unwrap();
    let replay_work = if retained {
        let pin = recover_resolver(&store, &head, ORIGIN, NonZeroU128::new(1).unwrap())
            .unwrap()
            .unwrap();
        let mut group = open_consumer(&store, &head, LINEAGE).unwrap();
        let work = work(
            run_resolver_delivery(
                &mut group,
                ORIGIN,
                &pin,
                Scalar::NumberBits(29.0f64.to_bits()),
                LIMIT,
            )
            .unwrap(),
        );
        publish(group, "settled");
        work
    } else {
        let mut group = store.begin(Some("parked")).unwrap();
        let work = work(run_delivery(&mut group, 1, RESOLVE, LIMIT).unwrap());
        publish(group, "settled");
        work
    };
    let head = store.snapshot().unwrap().unwrap();
    let outputs = store.batch(&head, "settled").unwrap().unwrap();
    println!("replay {replay_work} {outputs:?}");
}

fn main() {
    let base = env::args_os().nth(1).unwrap();
    for (retained, name) in [(false, "bare"), (true, "retained")] {
        let parked = Path::new(&base).join(format!("v39-{name}.sqlite"));
        let settled = Path::new(&base).join(format!("v39-{name}-settled.sqlite"));
        println!("{name}");
        write(&parked, retained);
        fs::copy(parked, &settled).unwrap();
        replay(&settled, retained);
    }
}
