//! Independent expected catch ranges for the five ordinary strict Script inputs.
use ironhorse_compile::{aot_producer::envelope, compile_atoms_goal, Goal};
use ironhorse_vm::aot::{
    compiled_root_driver_metadata, root_driver_source_digest, Refusal, SourceBinding,
    VerifiedRootDriver, VerifiedRootedScript, ROOT_DRIVER_PROFILE, TRUSTED_SCRIPT_CONTEXT,
};

type Handler = (u16, u16, u32, u32, u32, u16, u16);
const INPUTS: &[(&str, &[Handler])] = &[
    (
        include_str!("../../targets/native/fixtures/native-aot-child-delivery/seed.js"),
        &[(0, 0, 238, 261, 262, 0, 7), (0, 1, 264, 356, 357, 0, 7)],
    ),
    (
        include_str!("../../targets/native/fixtures/native-aot-child-delivery/invoke.js"),
        &[(0, 0, 491, 531, 532, 0, 11), (0, 1, 534, 615, 616, 0, 11)],
    ),
    (
        include_str!("../../targets/native/fixtures/native-aot-child-delivery/refusals.js"),
        &[
            (0, 0, 164, 189, 190, 0, 9),
            (0, 1, 193, 274, 275, 0, 9),
            (0, 0, 325, 348, 349, 0, 9),
            (0, 1, 351, 400, 401, 0, 9),
            (0, 0, 433, 468, 469, 0, 9),
            (0, 1, 471, 520, 521, 0, 9),
            (0, 0, 553, 583, 584, 0, 9),
            (0, 1, 586, 635, 636, 0, 9),
            (0, 0, 705, 722, 723, 0, 9),
            (0, 1, 725, 798, 799, 0, 9),
        ],
    ),
    (
        include_str!("../../targets/native/fixtures/native-aot-child-delivery/authority.js"),
        &[
            (0, 0, 73, 107, 108, 0, 9),
            (0, 1, 111, 192, 193, 0, 9),
            (0, 0, 267, 296, 297, 0, 9),
            (0, 1, 299, 348, 349, 0, 9),
            (0, 0, 674, 691, 692, 0, 9),
            (0, 1, 694, 775, 776, 0, 9),
            (2, 0, 449, 460, 461, 0, 7),
            (2, 1, 463, 534, 535, 0, 7),
        ],
    ),
    (
        include_str!("../../targets/native/fixtures/native-aot-child-delivery/second.js"),
        &[],
    ),
];

fn short(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes(bytes[offset..offset + 2].try_into().unwrap())
}
fn word(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

#[test]
fn handler_ranges_and_entry_groups_match_the_ordinary_bytecode() {
    let entry_and_capture_counts = [(1, 0), (1, 0), (3, 2), (7, 3), (1, 0)];
    for ((source, expected), counts) in INPUTS.iter().zip(entry_and_capture_counts) {
        let (code, symbols) = compile_atoms_goal(source, Goal::Script, true).unwrap();
        let metadata = compiled_root_driver_metadata(&code, &symbols).unwrap();
        let entries = usize::from(short(&metadata, 0));
        let captures = usize::from(short(&metadata, 2));
        assert_eq!((entries, captures), counts);
        assert_eq!(usize::from(short(&metadata, 4)), expected.len());
        assert_eq!(short(&metadata, 6), 0);
        for entry in 0..entries {
            let first = short(&metadata, 8 + 20 * entry + 18);
            assert_eq!(
                usize::from(first),
                expected.partition_point(|row| usize::from(row.0) < entry)
            );
        }
        let offset = 8 + 20 * entries + 8 * captures;
        assert_eq!(metadata.len(), offset + 20 * expected.len());
        for (row, &wanted) in metadata[offset..].chunks_exact(20).zip(*expected) {
            assert_eq!(
                (
                    short(row, 0),
                    short(row, 2),
                    word(row, 4),
                    word(row, 8),
                    word(row, 12),
                    short(row, 16),
                    short(row, 18)
                ),
                wanted
            );
        }

        let source: Vec<_> = source.encode_utf16().collect();
        let wire = envelope(
            ROOT_DRIVER_PROFILE,
            root_driver_source_digest(&source).unwrap(),
            &code,
            &symbols,
            &metadata,
        );
        let (verified, usage) =
            VerifiedRootDriver::verify_with_limits(&wire, usize::MAX, usize::MAX).unwrap();
        VerifiedRootDriver::verify_with_limits(&wire, usage.work, usage.peak_scratch).unwrap();
        for (work, scratch) in [
            (usage.work - 1, usage.peak_scratch),
            (usage.work, usage.peak_scratch - 1),
        ] {
            assert!(matches!(
                VerifiedRootDriver::verify_with_limits(&wire, work, scratch),
                Err(Refusal::Limit)
            ));
        }
        let binding = SourceBinding {
            artifact_id: *verified.artifact_id(),
            context: TRUSTED_SCRIPT_CONTEXT,
            entry: 0,
            source: &source,
        };
        verified.authorize_root(&binding, &source).unwrap();
        assert!(matches!(
            verified.authorize_root(&binding, &source[..source.len() - 1]),
            Err(Refusal::Authority)
        ));
        assert!(matches!(
            VerifiedRootedScript::verify(&wire),
            Err(Refusal::Incompatible)
        ));
        let mut changed = wire.clone();
        if !expected.is_empty() {
            for field in [0, 2, 4, 8, 12, 16, 18] {
                let at = wire.len() - metadata.len() + offset + field;
                changed[at] ^= 1;
                assert!(matches!(
                    VerifiedRootDriver::verify(&changed),
                    Err(Refusal::Malformed)
                ));
                changed[at] ^= 1;
            }
        }
    }
}
