//! Independent byte-level witnesses for the native BigInt Code ABI.

use std::ops::Range;

use pigiron::{
    program_wire::{
        compile_artifact_for_profile, install_for_profile, load_artifact, resolve_for_profile,
        CompiledArtifact, ProgramError, ScriptProfile, WireError,
    },
    store::{Change, MemoryStore, PointKey, Space, Store, StoreGroup},
    vm::{create_bigint_primitive_compartment, create_string_code_units_compartment},
};

#[path = "../src/artifact/sha256.rs"]
mod sha256;
use sha256::sha256;

const PROFILE: ScriptProfile = ScriptProfile::BigIntPrimitive46;
const PREDECESSOR: ScriptProfile = ScriptProfile::StringCodeUnits45;
const HEADER_LEN: usize = 56;
const MAX_MAGNITUDE: usize = 131_071;
const MAX_EXPANSION: usize = 1_048_576;

fn compile(source: &str) -> CompiledArtifact {
    compile_artifact_for_profile(source, PROFILE)
        .unwrap_or_else(|error| panic!("compile {source:?}: {error:?}"))
}

fn little_u32(bytes: &[u8]) -> usize {
    u32::from_le_bytes(bytes.try_into().unwrap()) as usize
}

fn field(value: usize) -> [u8; 4] {
    u32::try_from(value).unwrap().to_le_bytes()
}

fn section(bytes: &[u8], index: usize) -> Range<usize> {
    let mut start = HEADER_LEN;
    for _ in 0..index {
        start += 4 + little_u32(&bytes[start..start + 4]);
    }
    let end = start + 4 + little_u32(&bytes[start..start + 4]);
    start + 4..end
}

fn constants(bytes: &[u8]) -> Vec<&[u8]> {
    let mut remaining = &bytes[section(bytes, 0)];
    let count = little_u32(&remaining[..4]);
    remaining = &remaining[4..];
    let records = (0..count)
        .map(|_| {
            let length = match remaining[0] {
                1 => 9,
                2 => 5 + 2 * little_u32(&remaining[1..5]),
                3 => 5 + little_u32(&remaining[1..5]),
                tag => panic!("unknown constant tag {tag}"),
            };
            let (record, rest) = remaining.split_at(length);
            remaining = rest;
            record
        })
        .collect();
    assert!(remaining.is_empty());
    records
}

fn constant(payload: &[u8]) -> Vec<u8> {
    [&[3][..], &field(payload.len()), payload].concat()
}

fn replace_constants(bytes: &[u8], entries: &[&[u8]]) -> Vec<u8> {
    let old = section(bytes, 0);
    let length = 4 + entries.iter().map(|record| record.len()).sum::<usize>();
    let mut replaced = bytes[..HEADER_LEN].to_vec();
    replaced.extend(field(length));
    replaced.extend(field(entries.len()));
    for entry in entries {
        replaced.extend_from_slice(entry);
    }
    replaced.extend_from_slice(&bytes[old.end..]);
    let body_length = replaced.len() - HEADER_LEN;
    replaced[20..24].copy_from_slice(&field(body_length));
    replaced
}

fn source_digest(source: &str, profile: u16) -> [u8; 32] {
    let units: Vec<_> = source.encode_utf16().collect();
    let mut preimage = b"pigiron-source-v1\0".to_vec();
    preimage.extend(profile.to_le_bytes());
    preimage.extend(1u16.to_le_bytes());
    preimage.extend(field(units.len()));
    preimage.extend(units.into_iter().flat_map(u16::to_le_bytes));
    sha256(&preimage)
}

#[test]
fn canonical_literals_use_one_positive_constant_across_radices() {
    let source = "0n; 0x0n; 4n; -4n; 0b100n; 0O4n; 0x0004n; 128n; 0x80n;
        1024n; 0b100_0000_0000n; 0x400n; 9007199254740993n; 0x20_0000_0000_0001n;
        18446744073709551616n; 0x1_0000_0000_0000_0000n;";
    let artifact = compile(source);
    let bytes = artifact.bytes();
    assert_eq!(&bytes[..20], b"PIGIRON\0\x02\0\x2e\0\x01\0\0\0\0\0\0\0");
    assert_eq!(&bytes[24..56], &source_digest(source, 46));
    assert_eq!(artifact.identity(), sha256(bytes));
    assert_eq!(load_artifact(bytes).unwrap().profile(), PROFILE);

    let expected = [
        constant(&[0]),
        constant(&[0, 4]),
        constant(&[0, 128]),
        constant(&[0, 4, 0]),
        constant(&[0, 0x20, 0, 0, 0, 0, 0, 1]),
        constant(&[0, 1, 0, 0, 0, 0, 0, 0, 0, 0]),
    ];
    assert_eq!(constants(bytes), expected);
    let instructions = &bytes[section(bytes, 3)];
    assert_eq!(
        instructions
            .windows(5)
            .filter(|op| *op == [1, 1, 0, 0, 0])
            .count(),
        5,
    );
    assert!(instructions.windows(2).any(|op| op == [0x24, 2]));
    let again = compile(source);
    assert_eq!(again.bytes(), bytes);
}

#[test]
fn malformed_bigint_constants_and_ill_typed_operands_are_rejected() {
    let artifact = compile("function dormant() { witness; witness; return 4n; } 0n;");
    let bytes = artifact.bytes();
    let entries = constants(bytes);
    let first_bigint = entries.iter().position(|entry| entry[0] == 3).unwrap();
    assert_eq!(entries[first_bigint], &[3, 1, 0, 0, 0, 0]);
    assert_eq!(entries[first_bigint + 1], &[3, 2, 0, 0, 0, 0, 4]);
    for invalid in [
        vec![3, 0, 0, 0, 0],
        constant(&[1]),
        constant(&[1, 4]),
        constant(&[2, 4]),
        constant(&[0, 0, 4]),
        vec![3, 8, 0, 0, 0, 0, 4],
    ] {
        let mut changed = entries.clone();
        changed[first_bigint + 1] = &invalid;
        assert!(
            load_artifact(&replace_constants(bytes, &changed)).is_err(),
            "{invalid:?}"
        );
    }
    let mut unordered = entries.clone();
    unordered.swap(first_bigint, first_bigint + 1);
    assert!(load_artifact(&replace_constants(bytes, &unordered)).is_err());
    let mut duplicate = entries.clone();
    duplicate[first_bigint + 1] = entries[first_bigint];
    assert!(load_artifact(&replace_constants(bytes, &duplicate)).is_err());

    let witness: Vec<_> = "witness"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    let name = [&[2][..], &field(7), &witness].concat();
    let name_index = entries.iter().position(|entry| *entry == name).unwrap();
    let load = [&[0x17][..], &field(name_index)].concat();
    let code = section(bytes, 3);
    let loads: Vec<_> = bytes[code.clone()]
        .windows(load.len())
        .enumerate()
        .filter_map(|(offset, instruction)| (instruction == load).then_some(code.start + offset))
        .collect();
    assert_eq!(loads.len(), 2);
    let mut typed = bytes.to_vec();
    typed[loads[0] + 1..loads[0] + 5].copy_from_slice(&field(first_bigint));
    assert!(load_artifact(&typed).is_err());
    typed[loads[0] + 1..loads[0] + 5].copy_from_slice(&field(entries.len()));
    assert!(load_artifact(&typed).is_err());
}

#[test]
fn standalone_verifier_checks_value_width_and_total_operand_expansion() {
    let artifact = compile("0x100n;");
    for width in [MAX_MAGNITUDE, MAX_MAGNITUDE + 1] {
        let mut payload = vec![0; width + 1];
        payload[1] = 0x80;
        *payload.last_mut().unwrap() = 1;
        let bytes = replace_constants(artifact.bytes(), &[&constant(&payload)]);
        if width == MAX_MAGNITUDE {
            assert_eq!(load_artifact(&bytes).unwrap().profile(), PROFILE);
        } else {
            assert_eq!(load_artifact(&bytes).unwrap_err(), WireError::Bounds);
        }
    }

    let accepted = "
        function a() { 0x1000000000000n; 0x1000000000000n; 0x1000000000000n; 0x1000000000000n; 0x100000000n; }
        function b() { 0x1000000000000n; 0x1000000000000n; 0x1000000000000n; 0x1000000000000n; 1n; 1n; 1n; }
    ";
    // Two functions use the same 131,068-byte magnitude eight times.
    // The final four operands leave the accepted artifact exactly at the cap.
    assert_eq!(8 * (131_068 + 1) + 9 + 3 * 5, MAX_EXPANSION);
    let mut wide_payload = vec![0; 131_068 + 1];
    wide_payload[1] = 0x80;
    let wide = constant(&wide_payload);
    for (source, over) in [(accepted, false), (&format!("{accepted} 0n;"), true)] {
        let template = compile(source);
        let mut entries = constants(template.bytes());
        let old = constant(&[0, 1, 0, 0, 0, 0, 0, 0]);
        let position = entries.iter().position(|entry| *entry == old).unwrap();
        // The wire sorts little-endian length bytes before payload bytes.
        assert_eq!(position + 1, entries.len());
        entries[position] = &wide;
        assert!(entries.windows(2).all(|pair| pair[0] < pair[1]));
        let bytes = replace_constants(template.bytes(), &entries);
        if over {
            assert_eq!(load_artifact(&bytes).unwrap_err(), WireError::Bounds);
        } else {
            assert_eq!(load_artifact(&bytes).unwrap().profile(), PROFILE);
        }
    }
}

#[test]
fn static_bigint_names_fold_to_ordinary_string_operands() {
    let artifact = compile(
        "let { 0x20_0000_0000_0001n: answer } = { 9007199254740993n: true };
         class C { 0b100n() { return answer; } }",
    );
    let bytes = artifact.bytes();
    assert!(load_artifact(bytes).is_ok());
    let entries = constants(bytes);
    assert!(entries.iter().all(|entry| entry[0] != 3));
    for expected in ["4", "9007199254740993"] {
        let units: Vec<_> = expected.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let record = [&[2][..], &field(expected.len()), &units].concat();
        assert!(entries.iter().any(|entry| *entry == record), "{expected}");
    }
}

#[test]
fn exact_source_and_profile_are_required_even_for_verified_code() {
    let source = "9007199254740993n;\r\n";
    let lookalike = "9007199254740993n;\n";
    let artifact = compile(source);
    let other = compile(lookalike);
    assert_ne!(artifact.identity(), other.identity());
    assert!(compile_artifact_for_profile(source, PREDECESSOR).is_err());
    let mut relabeled = artifact.bytes().to_vec();
    relabeled[10..12].copy_from_slice(&45u16.to_le_bytes());
    assert!(load_artifact(&relabeled).is_err());
    for (offset, value) in [(8, 1), (12, 2), (14, 1), (16, 1)] {
        let mut wrong_header = artifact.bytes().to_vec();
        wrong_header[offset] = value;
        assert!(
            load_artifact(&wrong_header).is_err(),
            "header byte {offset}"
        );
    }

    let store45 = MemoryStore::new();
    let mut group45 = store45.begin(None).unwrap();
    create_string_code_units_compartment(&mut group45, 1, &[]).unwrap();
    assert!(install_for_profile(&mut group45, 1, &artifact, PROFILE).is_err());
    let prior = compile_artifact_for_profile("4;", PREDECESSOR).unwrap();
    assert_eq!(load_artifact(prior.bytes()).unwrap().profile(), PREDECESSOR);
    install_for_profile(&mut group45, 1, &prior, PREDECESSOR).unwrap();

    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_bigint_primitive_compartment(&mut group, 1, &[]).unwrap();
    create_bigint_primitive_compartment(&mut group, 2, &[]).unwrap();
    assert!(install_for_profile(&mut group, 1, &prior, PROFILE).is_err());
    install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    assert!(resolve_for_profile(&mut group, 1, source, PROFILE).is_ok());
    assert!(matches!(
        resolve_for_profile(&mut group, 1, lookalike, PROFILE),
        Err(ProgramError::Ungranted)
    ));
    assert!(matches!(
        resolve_for_profile(&mut group, 2, source, PROFILE),
        Err(ProgramError::Ungranted)
    ));
}

#[test]
fn valid_content_address_does_not_admit_wrong_source_or_malformed_bigint() {
    let source = "4n;";
    let genuine = compile(source);
    let wrong_program = compile("5n;");
    let noncanonical = replace_constants(genuine.bytes(), &[&constant(&[0, 0, 4])]);
    assert!(load_artifact(wrong_program.bytes()).is_ok());
    let mut invented = wrong_program.bytes().to_vec();
    invented[24..56].copy_from_slice(&source_digest(source, 46));
    assert!(load_artifact(&invented).is_ok());
    let ungranted = MemoryStore::new();
    let mut group = ungranted.begin(None).unwrap();
    create_bigint_primitive_compartment(&mut group, 1, &[]).unwrap();
    group
        .stage_group(&[Change::Put(
            PointKey {
                space: Space::Code,
                key: sha256(&invented).to_vec(),
            },
            invented,
        )])
        .unwrap();
    assert!(matches!(
        resolve_for_profile(&mut group, 1, source, PROFILE),
        Err(ProgramError::Ungranted)
    ));

    for (replaced, digest) in [
        (wrong_program.bytes(), wrong_program.identity()),
        (&noncanonical, sha256(&noncanonical)),
        (genuine.bytes(), wrong_program.identity()),
    ] {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        create_bigint_primitive_compartment(&mut group, 1, &[]).unwrap();
        install_for_profile(&mut group, 1, &genuine, PROFILE).unwrap();
        let execution = [
            &b"admit:"[..],
            &1u64.to_be_bytes(),
            &source_digest(source, 46),
        ]
        .concat();
        group
            .stage_group(&[
                Change::Put(
                    PointKey {
                        space: Space::Code,
                        key: digest.to_vec(),
                    },
                    replaced.to_vec(),
                ),
                Change::Put(
                    PointKey {
                        space: Space::Execution,
                        key: execution,
                    },
                    digest.to_vec(),
                ),
            ])
            .unwrap();
        assert!(resolve_for_profile(&mut group, 1, source, PROFILE).is_err());
    }
}
