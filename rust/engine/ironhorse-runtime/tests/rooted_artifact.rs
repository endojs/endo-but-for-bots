//! Compare admission with the independent ordinary compiler disassembly.

use ironhorse_compile::{aot_producer::envelope, compile_atoms_goal, Goal};
use ironhorse_vm::aot::{
    rooted_source_digest, CaptureSource, Refusal, VerifiedClosureScript, VerifiedRootedScript,
    ROOTED_PROFILE,
};
use ironhorse_vm::{parse_symbols_checked, Interp, SymbolName};

const SEED: &str =
    include_str!("../../targets/native/fixtures/native-aot-closure-restart/ordinary-seed.js");
const INVOKE: &str =
    include_str!("../../targets/native/fixtures/native-aot-closure-restart/ordinary-invoke.js");

// start, end, parent, locals, captures, maximum operands, first capture, first handler
const SEED_ENTRIES: [[u16; 8]; 4] = [
    [0, 215, u16::MAX, 1, 0, 6, 0, 0],
    [26, 139, 0, 5, 0, 3, 0, 0],
    [57, 74, 1, 0, 1, 2, 0, 0],
    [86, 106, 1, 0, 1, 2, 1, 0],
];
const INVOKE_ENTRIES: [[u16; 8]; 1] = [[0, 366, u16::MAX, 7, 0, 6, 0, 0]];

fn ordinary_packet(source: &str, entries: &[[u16; 8]], captures: &[[u16; 4]]) -> Vec<u8> {
    let (code, symbols) = compile_atoms_goal(source, Goal::Script, true).unwrap();
    let mut metadata = Vec::new();
    for n in [entries.len() as u16, captures.len() as u16, 0, 0] {
        metadata.extend(n.to_le_bytes());
    }
    for &[start, end, a, b, c, d, e, f] in entries {
        metadata.extend(u32::from(start).to_le_bytes());
        metadata.extend(u32::from(end).to_le_bytes());
        for field in [a, b, c, d, e, f] {
            metadata.extend(field.to_le_bytes());
        }
    }
    for row in captures {
        for field in row {
            metadata.extend(field.to_le_bytes());
        }
    }
    let source: Vec<_> = source.encode_utf16().collect();
    envelope(
        ROOTED_PROFILE,
        rooted_source_digest(&source).unwrap(),
        &code,
        &symbols,
        &metadata,
    )
}

#[test]
fn rooted_entries_match_the_ordinary_functions_and_capture_sources() {
    let seed = ordinary_packet(SEED, &SEED_ENTRIES, &[[2, 1, 0, 1], [3, 1, 0, 1]]);
    let invoke = ordinary_packet(INVOKE, &INVOKE_ENTRIES, &[]);
    for wire in [&seed, &invoke] {
        let (_, usage) =
            VerifiedRootedScript::verify_with_limits(wire, usize::MAX, usize::MAX).unwrap();
        VerifiedRootedScript::verify_with_limits(wire, usage.work, usage.peak_scratch).unwrap();
        for (work, scratch) in [
            (usage.work - 1, usage.peak_scratch),
            (usage.work, usage.peak_scratch - 1),
        ] {
            assert!(matches!(
                VerifiedRootedScript::verify_with_limits(wire, work, scratch),
                Err(Refusal::Limit)
            ));
        }
        assert!(matches!(
            VerifiedClosureScript::verify(wire),
            Err(Refusal::Incompatible)
        ));
    }
    let seed = VerifiedRootedScript::verify(&seed).unwrap();
    assert!(seed.entry_for_body(0, 215).is_none());
    assert!(seed.entry_for_body(u64::MAX, 1).is_none());
    assert!(seed.entry_for_body(57, 18).is_none());
    assert!(seed.entry(4).is_none());
    for (index, start, len) in [(2, 57, 17), (3, 86, 20)] {
        let body = seed.entry_for_body(start, len).unwrap();
        assert_eq!(body.index, index);
        assert_eq!(body.parent, Some(1));
        assert_eq!(body.captures().len(), 1);
        let cell = body.captures().next().unwrap();
        assert_eq!(
            (cell.source_entry, cell.source),
            (1, CaptureSource::Local(1))
        );
    }
}

#[test]
fn readonly_relocation_matches_live_linker_with_reordered_and_duplicate_names() {
    let (code, atom) = compile_atoms_goal(SEED, Goal::Script, true).unwrap();
    let wire = ordinary_packet(SEED, &SEED_ENTRIES, &[[2, 1, 0, 1], [3, 1, 0, 1]]);
    let seed = VerifiedRootedScript::verify(&wire).unwrap();
    let names = parse_symbols_checked(&atom).unwrap();
    let mut restored: Vec<_> = names.iter().rev().cloned().collect();
    restored.insert(0, SymbolName::from("existing"));
    restored.push(names[0].clone());
    let mut vm = Interp::new();
    vm.link_intrinsics(&restored);
    let linked = vm.relink_native_delivery(&code, &names).unwrap();
    assert_ne!(linked, code);
    assert_eq!(
        seed.restore_linked(vm.program_symbol_names()).unwrap(),
        linked
    );
    restored.retain(|name| name != &names[0]);
    assert_eq!(seed.restore_linked(&restored), Err(Refusal::Incompatible));
}
