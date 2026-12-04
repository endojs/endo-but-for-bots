use super::{
    spread_tests::{fixture_for_profile, offset},
    *,
};

const PROFILE: ScriptProfile = ScriptProfile::NewTarget;

#[test]
fn wire_two_is_an_exact_registered_header() {
    let fixture = "
        50 49 47 49 52 4f 4e 00 02 00 21 00 01 00 00 00
        00 00 00 00 55 00 00 00 0c aa 61 61 d5 b8 68 64
        37 8d d4 e6 c0 40 ab 71 b0 74 29 3b c9 95 85 c9
        01 4f c1 b5 c9 81 4a 39 0d 00 00 00 01 00 00 00
        01 00 00 00 00 00 00 f0 3f 20 00 00 00 01 00 00
        00 00 00 00 00 14 00 00 00 00 00 00 00 00 00 01
        00 00 00 00 00 00 00 00 00 00 00 00 00 04 00 00
        00 00 00 00 00 14 00 00 00 3e 00 00 00 00 00 00
        00 00 00 00 00 00 01 00 00 00 00 2e 2f";
    let fixture: Vec<_> = fixture
        .split_ascii_whitespace()
        .map(|byte| u8::from_str_radix(byte, 16).unwrap())
        .collect();
    let artifact = compile_artifact_for_profile("1;", PROFILE).unwrap();
    assert_eq!(artifact.bytes(), fixture);
    assert_eq!(
        artifact
            .identity()
            .map(|byte| format!("{byte:02x}"))
            .concat(),
        "81d4fa3e7bc90967100c2ff116a664277ee86697f7e0785897a098e4e187df5b"
    );
    assert_eq!(load_artifact(&fixture).unwrap().profile(), PROFILE);
    let legacy = compile_artifact_for_profile("1;", ScriptProfile::BaseClasses).unwrap();
    assert_eq!(&legacy.bytes()[8..20], &BASE_CLASSES_HEADER);
    assert!(matches!(
        load_for_profile(&fixture, ScriptProfile::BaseClasses),
        Err(WireError::Incompatible)
    ));
    assert!(matches!(
        load_for_profile(legacy.bytes(), PROFILE),
        Err(WireError::Incompatible)
    ));
    for at in [0, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20] {
        let mut invalid = fixture.clone();
        invalid[at] ^= 1;
        assert!(load_artifact(&invalid).is_err(), "header offset {at}");
    }
    // The low byte alone would select 33.
    assert_eq!(ScriptProfile::from_id(289), None);
    let mut wrong_row = fixture.clone();
    wrong_row[56] = 0; // Malformed body must never be parsed under the wrong row.
    assert!(matches!(
        load_for_profile(&wrong_row, ScriptProfile::BaseClasses),
        Err(WireError::Incompatible)
    ));
    let mut mixed = fixture.clone();
    mixed[10] = 32;
    assert!(matches!(
        load_artifact(&mixed),
        Err(WireError::Incompatible)
    ));
    let mut mixed = legacy.bytes().to_vec();
    mixed[10] = 33;
    assert!(matches!(
        load_artifact(&mixed),
        Err(WireError::Incompatible)
    ));
    assert!(load_artifact(&fixture[..fixture.len() - 1]).is_err());
    let mut trailing = fixture;
    trailing.extend_from_slice(&[0; 4]);
    trailing[20] += 4;
    assert!(load_artifact(&trailing).is_err());
}

#[test]
fn an_isolated_extended_id_round_trips_the_wire_two_envelope() {
    // The registered profile's low byte collides with NewTarget.
    const WIDE_ID: u16 = 0x0121;
    const WIDE_HEADER: [u8; 12] = [2, 0, 33, 1, 1, 0, 0, 0, 0, 0, 0, 0];
    let test_rows = |id| match id {
        WIDE_ID => Some((id, &WIDE_HEADER)),
        33 => Some((id, &NEW_TARGET_HEADER)),
        _ => None,
    };
    let artifact = compile_artifact_for_profile("1;", PROFILE).unwrap();
    let source = source_digest_for_header("1;", &WIDE_HEADER).unwrap();
    assert_ne!(&source, &artifact.bytes()[24..56]);
    let wide = encode_envelope(&WIDE_HEADER, &source, &artifact.bytes()[56..]).unwrap();

    let (profile, decoded_source, body) = read_envelope(&wide, test_rows).unwrap();
    assert_eq!(profile, WIDE_ID);
    assert_eq!(*decoded_source, source);
    let canonical_header = test_rows(profile).unwrap().1;
    assert_eq!(
        encode_envelope(canonical_header, decoded_source, body.0).unwrap(),
        wide
    );
    assert!(matches!(load_artifact(&wide), Err(WireError::Incompatible)));

    let mut unknown = wide;
    unknown[10] += 1; // 0x0122 is absent even from the isolated registry.
    assert!(matches!(
        read_envelope(&unknown, test_rows),
        Err(WireError::Incompatible)
    ));
}

#[test]
fn script_and_dead_script_loads_fail_even_with_unchanged_stack_effects() {
    for profile in [ScriptProfile::BaseClasses, PROFILE] {
        let (bytes, code, ops) = fixture_for_profile("true ? true : null;", profile);
        let null = offset(&ops, |op| *op == Op::Null);
        for opcode in [0x75, 0x76] {
            let mut invalid = bytes.clone();
            invalid[code + null] = opcode;
            assert!(load_artifact(&invalid).is_err());
        }
        let branch = offset(&ops, |op| matches!(op, Op::JumpIfFalse(_)));
        let mut misaligned = bytes.clone();
        misaligned[code + branch + 1..code + branch + 5]
            .copy_from_slice(&((branch + 1) as u32).to_le_bytes());
        assert!(matches!(
            load_artifact(&misaligned),
            Err(WireError::ControlFlow)
        ));

        let mut dead = bytes;
        let condition = offset(&ops, |op| *op == Op::Bool(true));
        dead[code + condition] = 0x3d; // Nop
        dead[code + branch] = 0x26; // Jump
        dead[code + branch + 1..code + branch + 5]
            .copy_from_slice(&((branch + 5) as u32).to_le_bytes());
        load_artifact(&dead).unwrap();
        dead[code + null] = 0x75;
        assert!(load_artifact(&dead).is_err());
    }
}

fn closure_fixture() -> (Vec<u8>, Vec<usize>, Vec<usize>) {
    let artifact = compile_artifact_for_profile(
        "function F() { return [() => [new.target, () => [new.target, function() {}]], function() {}]; }",
        PROFILE,
    )
    .unwrap();
    let bytes = artifact.bytes().to_vec();
    let address = |at: &Reader<'_>| bytes.len() - at.0.len();
    let mut envelope = Reader(&bytes[56..]);
    let constants = envelope.section().unwrap();
    let mut functions = envelope.section().unwrap();
    let base = constants.0.len() + 56 + 4 + 4;
    let section_len = functions.0.len();
    let count = functions.u32().unwrap();
    assert_eq!(count, 6);
    let mut offsets = Vec::new();
    let mut flags = Vec::new();
    for _ in 0..count {
        offsets.push(functions.u32().unwrap() as usize);
        let len = functions.u32().unwrap() as usize;
        functions.take(10).unwrap(); // Arity, name, depth and reserved.
        assert!(functions.u16().unwrap() & FORMALS_FLAG == 0);
        flags.push(base + section_len - functions.0.len() - 2);
        protection::WireProtection::read(&mut functions, len).unwrap();
    }
    functions.end().unwrap();
    envelope.section().unwrap();
    let code = address(&envelope) + 4;
    (
        bytes,
        offsets.into_iter().map(|at| at + code).collect(),
        flags,
    )
}

#[test]
fn capture_metadata_requires_one_acyclic_lexical_creation_site() {
    let (bytes, offsets, flags) = closure_fixture();
    assert_eq!(bytes[flags[2] + 1] & 0x40, 0x40);
    assert_eq!(bytes[flags[3] + 1] & 0x40, 0x40);
    for (entry, flag) in [(2, 0x40), (3, 0x40), (3, 0x80), (4, 0x40)] {
        let mut invalid = bytes.clone();
        invalid[flags[entry] + 1] ^= flag;
        assert!(matches!(load_artifact(&invalid), Err(WireError::Format)));
    }

    let make = |entry: usize, target: u32| {
        let pattern = [vec![0x30], target.to_le_bytes().to_vec()].concat();
        offsets[entry]
            + bytes[offsets[entry]..offsets[entry + 1]]
                .windows(5)
                .position(|window| window == pattern)
                .expect("fixture MakeFunction")
            + 1
    };
    let mut duplicate = bytes.clone();
    let second = make(1, 5);
    duplicate[second..second + 4].copy_from_slice(&2u32.to_le_bytes());
    assert!(matches!(load_artifact(&duplicate), Err(WireError::Format)));

    let mut cycle = bytes.clone();
    let root = make(1, 2);
    cycle[root..root + 4].copy_from_slice(&5u32.to_le_bytes());
    let nested = make(3, 4);
    cycle[nested..nested + 4].copy_from_slice(&2u32.to_le_bytes());
    assert!(matches!(load_artifact(&cycle), Err(WireError::Format)));
}

#[test]
fn admission_rejects_cross_row_code_and_forged_source_bindings() {
    use crate::store::{MemoryStore, Store};

    let old = ScriptProfile::BaseClasses;
    let source = "1;";
    for (governing, other) in [(PROFILE, old), (old, PROFILE)] {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        initialize_profile(&mut group, governing).unwrap();

        let own = compile_artifact_for_profile(source, governing).unwrap();
        let foreign = compile_artifact_for_profile(source, other).unwrap();
        assert!(matches!(
            install_for_profile(&mut group, 1, &foreign, governing),
            Err(ProgramError::Wire(WireError::Incompatible))
        ));
        install_for_profile(&mut group, 1, &own, governing).unwrap();
        assert_eq!(
            resolve_for_profile(&mut group, 1, source, governing)
                .unwrap()
                .identity(),
            Some(own.identity())
        );
        group
            .stage_group(&[Change::Put(
                code_key(&foreign.identity),
                foreign.bytes.clone(),
            )])
            .unwrap();
        assert!(matches!(
            resolve_identity_for_profile(&mut group, &foreign.identity, governing),
            Err(ProgramError::Wire(WireError::Incompatible))
        ));

        // Same source text hashes differently under the foreign profile.
        group
            .stage_group(&[Change::Put(
                compartment_grant_key(1, &own.source, false),
                foreign.identity.to_vec(),
            )])
            .unwrap();
        assert!(matches!(
            resolve_for_profile(&mut group, 1, source, governing),
            Err(ProgramError::MissingCode)
        ));

        // Matching source digest and a real Code digest still do not authorize
        // the foreign row. Use the admitted Code's source digest in its header.
        let mut relabelled = foreign.bytes;
        relabelled[24..56].copy_from_slice(&own.source);
        let digest = sha256(&relabelled);
        group
            .stage_group(&[
                Change::Put(code_key(&digest), relabelled),
                Change::Put(
                    compartment_grant_key(1, &own.source, false),
                    digest.to_vec(),
                ),
            ])
            .unwrap();
        assert!(matches!(
            resolve_for_profile(&mut group, 1, source, governing),
            Err(ProgramError::Wire(WireError::Incompatible))
        ));

        let wrong_source = "2;";
        group
            .stage_group(&[Change::Put(
                compartment_grant_key(1, &source_digest(wrong_source, governing).unwrap(), false),
                own.identity.to_vec(),
            )])
            .unwrap();
        assert!(matches!(
            resolve_for_profile(&mut group, 1, wrong_source, governing),
            Err(ProgramError::MissingCode)
        ));
    }
}
