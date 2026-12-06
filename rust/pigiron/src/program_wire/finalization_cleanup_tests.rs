use super::*;
use crate::{
    realm_manifest::RealmManifest,
    store::{MemoryStore, NextHead, Publication, Store, FINALIZATION_CELLS_FORMAT},
};

const PRIOR: ScriptProfile = ScriptProfile::FinalizationRegistry68;
const CLEANUP: ScriptProfile = ScriptProfile::FinalizationRegistry69;
const SOURCE: &str = "'😀';";

// check: CLEANUP69-TUPLE-1
#[test]
fn standalone_cleanup_artifact_selects_the_exact_tuple() {
    assert_eq!(ScriptProfile::from_id(69), Some(CLEANUP));
    assert!(matches!(CLEANUP.manifest(), RealmManifest::V34));
    assert_eq!(
        pigiron_intrinsic_manifest_v34::PROFILE,
        "locked-realm-bootstrap-v34"
    );
    assert_eq!(CLEANUP.schedule(), "pigiron-script-work-69");
    assert!(matches!(PRIOR.manifest(), RealmManifest::V34));
    assert_eq!(PRIOR.schedule(), "pigiron-script-work-68");

    let next = compile_artifact_for_profile(SOURCE, CLEANUP).unwrap();
    let prior = compile_artifact_for_profile(SOURCE, PRIOR).unwrap();
    assert_eq!(
        &next.bytes()[..20],
        b"PIGIRON\0\x02\0\x45\0\x01\0\0\0\0\0\0\0"
    );
    assert_eq!(
        &next.bytes()[24..56],
        &[
            0x0d, 0x7c, 0x22, 0x89, 0x57, 0x80, 0x8d, 0x39, 0x24, 0x94, 0x1a, 0x1f, 0xdf, 0x44,
            0x64, 0x3d, 0x1d, 0x47, 0xde, 0x57, 0x01, 0xea, 0xc4, 0x9b, 0xe9, 0x08, 0x4a, 0xd2,
            0x56, 0x64, 0x04, 0x4d,
        ]
    );
    assert_ne!(next.source, prior.source);
    assert_ne!(next.identity(), prior.identity());
    assert_eq!(&next.bytes()[56..], &prior.bytes()[56..]);

    let verified = load_artifact(next.bytes()).unwrap();
    assert_eq!(verified.profile(), CLEANUP);
    assert_eq!(verified.identity(), Some(next.identity()));
    assert_eq!(verified.source_digest(), Some(next.source));
    assert_eq!(verified.ops(), load_artifact(prior.bytes()).unwrap().ops());
    assert!(matches!(
        load_for_profile(next.bytes(), PRIOR),
        Err(WireError::Incompatible)
    ));
    assert!(matches!(
        load_for_profile(prior.bytes(), CLEANUP),
        Err(WireError::Incompatible)
    ));

    // Change each wire, profile, goal or reserved byte independently.
    for index in 8..20 {
        let mut crossed = next.bytes().to_vec();
        crossed[index] ^= if index == 10 { 0x80 } else { 1 };
        assert!(matches!(
            load_artifact(&crossed),
            Err(WireError::Incompatible)
        ));
    }
}

#[test]
fn cleanup_inherits_profile_68_instruction_and_operand_verification() {
    let source = r#"
        class Box {
            #value = 1n;
            read() { let capture = this.#value; return () => capture; }
        }
        const cells = new FinalizationRegistry(() => {});
        const ref = new WeakRef(new Box());
        /(?i:a)/.test('A');
    "#;
    let prior = compile_artifact_for_profile(source, PRIOR).unwrap();
    let next = compile_artifact_for_profile(source, CLEANUP).unwrap();
    assert_eq!(&next.bytes()[56..], &prior.bytes()[56..]);
    let prior_program = load_artifact(prior.bytes()).unwrap();
    let next_program = load_artifact(next.bytes()).unwrap();
    assert_eq!(prior_program.profile(), PRIOR);
    assert_eq!(next_program.profile(), CLEANUP);
    #[cfg(feature = "gc-queries")]
    {
        let arrow = next_program
            .functions()
            .iter()
            .position(|function| function.is_arrow)
            .unwrap() as u32
            + 1;
        let prior_head = prior_program.capture_path_head(arrow).unwrap();
        let next_head = next_program.capture_path_head(arrow).unwrap();
        assert_eq!(
            prior_program.capture_path_link(prior_head),
            next_program.capture_path_link(next_head)
        );
    }

    for artifact in [&prior, &next] {
        let mut invalid_opcode = artifact.bytes().to_vec();
        // The final Script instruction carries no operands.
        *invalid_opcode.last_mut().unwrap() = 0xff;
        assert!(load_artifact(&invalid_opcode).is_err());
    }
}

#[test]
fn authenticated_grant_rejects_retagged_source_and_crossed_identity() {
    let next = compile_artifact_for_profile(SOURCE, CLEANUP).unwrap();
    let prior = compile_artifact_for_profile(SOURCE, PRIOR).unwrap();
    let mut retagged = prior.bytes().to_vec();
    retagged[10] = 69;
    assert_eq!(load_artifact(&retagged).unwrap().profile(), CLEANUP);
    let wrong_source = GrantedCode {
        digest: next.source,
        id: sha256(&retagged),
        bytes: retagged,
    };
    let wrong_identity = GrantedCode {
        digest: next.source,
        id: prior.identity(),
        bytes: next.bytes().to_vec(),
    };
    for code in [wrong_source, wrong_identity] {
        assert!(matches!(
            code.verify(CLEANUP),
            Err(ProgramError::MissingCode)
        ));
    }
}

#[test]
fn standalone_cleanup_artifacts_confer_no_historical_store_authority() {
    let next = compile_artifact_for_profile(SOURCE, CLEANUP).unwrap();
    let prior = compile_artifact_for_profile(SOURCE, PRIOR).unwrap();
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();

    assert_eq!(execution_profile(&mut group).unwrap(), ScriptProfile::Core);
    assert!(matches!(
        install_for_profile(&mut group, 1, &next, CLEANUP),
        Err(ProgramError::Wire(WireError::Incompatible))
    ));
    initialize_profile(&mut group, PRIOR).unwrap();
    install_for_profile(&mut group, 1, &prior, PRIOR).unwrap();
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "prior".into(),
                format_version: FINALIZATION_CELLS_FORMAT.into(),
                consumer: Vec::new(),
            },
            &[]
        ),
        Publication::Committed(_)
    ));

    let head = store.snapshot().unwrap().unwrap();
    let mut group = store.begin(Some(&head.revision)).unwrap();
    assert!(initialize_profile(&mut group, CLEANUP).is_err());
    assert!(matches!(
        install_for_profile(&mut group, 1, &next, CLEANUP),
        Err(ProgramError::Wire(WireError::Incompatible))
    ));
    assert!(matches!(
        install_for_profile(&mut group, 1, &next, PRIOR),
        Err(ProgramError::Wire(WireError::Incompatible))
    ));
    assert!(matches!(
        resolve_for_profile(&mut group, 1, SOURCE, CLEANUP),
        Err(ProgramError::Wire(WireError::Incompatible))
    ));
    assert_eq!(execution_profile(&mut group).unwrap(), PRIOR);
    assert_eq!(
        resolve_for_profile(&mut group, 1, SOURCE, PRIOR)
            .unwrap()
            .identity(),
        Some(prior.identity())
    );
    assert!(group.read(&[code_key(&next.identity())]).unwrap()[0].is_none());
    group.discard().unwrap();
    assert_eq!(store.snapshot().unwrap(), Some(head));
}
