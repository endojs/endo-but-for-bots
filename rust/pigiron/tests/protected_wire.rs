use pigiron::compiler::{CompletionKind, Op, PendingSignature, Phase};
use pigiron::program_wire::{
    compile_artifact_for_profile, load_artifact, ProgramError, ScriptProfile, WireError,
};

fn artifact(source: &str) -> pigiron::program_wire::CompiledArtifact {
    compile_artifact_for_profile(source, ScriptProfile::Exception)
        .unwrap_or_else(|error| panic!("{source}\n{error:?}"))
}

#[test]
fn lowers_protected_forms_and_rejects_early_errors_in_dead_source() {
    for source in [
        "try { throw {}; } catch (e) { e = 0; } finally { 3; }",
        "let e = 1; let f; try { try { throw 2; } catch (e) { f = function () { return e; }; e = 3; throw 4; } finally { e; } } catch { f(); }",
        "while (false) { try { continue; } finally { 99; } }",
        "do { try { continue; } finally { 99; } } while (false);",
        "for (let i = 0; i < 3; i = i + 1) { try { switch (i) { case 0: continue; } if (i === 1) break; 99; } finally { i + 1; } }",
        "try {} catch (x) { { let x; } }",
        "function f() { if (true) try { return 3; } finally { while (true) { break; } } else return; }",
        "function f() { return 3; try { throw 1; } catch { 2; } }",
        "function f() { switch (1) { case 1: try { return 0; } finally { 2; } default: return; } }",
        "for (const i = 1; i > 0; ) { switch (i) { default: try { continue; } finally {} } }",
    ] {
        let program = load_artifact(artifact(source).bytes()).unwrap();
        assert_eq!(program.profile(), ScriptProfile::Exception);
    }

    for source in [
        "try {}",
        "try {} catch (eval) {}",
        "try {} catch (arguments) {}",
        "try {} catch (x) { let x; }",
        "try {} catch (x) { function x() {} }",
        "throw 1; try {} catch (x) { const x = 0; }",
        "while (false) { function f() { continue; } }",
        "switch (0) { default: continue; }",
        "async function f() { try {} catch (await) {} }",
    ] {
        assert!(
            matches!(
                compile_artifact_for_profile(source, ScriptProfile::Exception),
                Err(ProgramError::Compile(_))
            ),
            "{source}",
        );
    }
}

fn read_u32(bytes: &[u8], offset: usize) -> usize {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap()) as usize
}

fn first_record(bytes: &[u8]) -> usize {
    60 + read_u32(bytes, 56) + 4 + 4
}

fn code_start(bytes: &[u8]) -> usize {
    let mut offset = 56;
    for _ in 0..3 {
        offset += 4 + read_u32(bytes, offset);
    }
    offset + 4
}

#[test]
fn verifies_region_and_destination_records_independently_of_source() {
    let compiled =
        artifact("while (true) { try { try { break; } catch (e) { throw e; } } finally { 1; } }");
    let bytes = compiled.bytes();
    let record = first_record(bytes);
    let region_table = record + 20 + 4;
    let transfer_table = region_table + 2 * 28 + 4;
    let code = code_start(bytes);
    let break_record = (0..read_u32(bytes, transfer_table - 4))
        .map(|index| transfer_table + 20 * index)
        .find(|&record| bytes[code + read_u32(bytes, record) + 5] == 0)
        .unwrap();
    for (field, value) in [
        (region_table + 28 + 20, u32::MAX), // nested region's parent
        (region_table + 12, 0),             // outer region's end
        (region_table + 28 + 4, 0),         // inner region's catch entry
        (region_table + 24, 1),             // reserved field
        (transfer_table + 8, 1),            // retained operands
        (transfer_table + 4, 1),            // retained scope in the middle of an instruction
        (transfer_table + 16, 0),           // absent saved accumulator
    ] {
        let mut mutated = bytes.to_vec();
        mutated[field..field + 4].copy_from_slice(&value.to_le_bytes());
        assert!(load_artifact(&mutated).is_err(), "accepted field {field}");
    }

    let sink = code + read_u32(bytes, break_record);
    assert_eq!(bytes[sink], 0x3c);
    let mut mutated = bytes.to_vec();
    mutated[sink + 5] = 1;
    assert_eq!(load_artifact(&mutated), Err(WireError::ControlFlow));

    let mut earlier = bytes.to_vec();
    earlier[10] = 3;
    earlier[16] = 7;
    assert!(load_artifact(&earlier).is_err());
    assert!(matches!(
        compile_artifact_for_profile("try {} finally {}", ScriptProfile::Async),
        Err(ProgramError::Compile(_))
    ));
    assert_eq!(
        load_artifact(&bytes[..bytes.len() - 1]),
        Err(WireError::Format)
    );
}

#[test]
fn verifies_exact_pending_combinations_for_each_await() {
    let compiled = artifact(
        "async function f() {
            while (true) {
                try {
                    if (flag) continue;
                    break;
                } finally {
                    try { await p; } catch {}
                    await q;
                }
            }
        }",
    );
    let program = load_artifact(compiled.bytes()).unwrap();
    let destinations = program.destinations(1);
    let ops = &program.functions()[0].ops;
    let target = |kind| {
        destinations
            .iter()
            .position(|d| matches!(ops[d.offset], Op::ReceiveTransfer(_, actual) if actual == kind))
            .unwrap()
    };
    let sites = ops
        .iter()
        .enumerate()
        .filter(|(_, op)| matches!(op, Op::Await))
        .map(|(i, _)| program.await_site(1, i).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(sites.len(), 2);
    for site in &sites {
        assert_eq!(site.active_regions[0].phase, Phase::Finally);
        for (kind, target) in [
            (
                CompletionKind::Break,
                target(pigiron::compiler::TransferKind::Break),
            ),
            (
                CompletionKind::Continue,
                target(pigiron::compiler::TransferKind::Continue),
            ),
        ] {
            let slot = PendingSignature {
                region: 0,
                kind,
                target: Some(target),
            };
            assert!(site.allows_pending(&[slot]));
            assert!(!site.allows_pending(&[PendingSignature { region: 1, ..slot }]));
            assert!(!site.allows_pending(&[PendingSignature {
                kind: CompletionKind::Return,
                target: None,
                ..slot
            }]));
        }
        assert!(site.allows_pending(&[PendingSignature {
            region: 0,
            kind: CompletionKind::Throw,
            target: None
        }]));
        assert!(!site.allows_pending(&[]));
    }
    assert_eq!(sites[0].active_regions.len(), 2);
    assert_eq!(sites[1].active_regions.len(), 1);
}

#[test]
fn forbids_ordinary_edges_that_enter_handlers_or_bypass_finally() {
    let compiled = artifact("try { if (a) 1; } catch {} finally { 2; }");
    let bytes = compiled.bytes();
    let record = first_record(bytes);
    let region = record + 20 + 4;
    let code = code_start(bytes);
    let branch = code + bytes[code..].iter().position(|&tag| tag == 0x27).unwrap();
    for target in [region + 4, region + 8, region + 12] {
        let mut mutated = bytes.to_vec();
        mutated[branch + 1..branch + 5].copy_from_slice(&bytes[target..target + 4]);
        assert_eq!(load_artifact(&mutated), Err(WireError::ControlFlow));
    }
}

#[test]
fn verifies_await_successor_layout() {
    let compiled = artifact("async function f() { try { return 1; } finally { await 2; } }");
    let bytes = compiled.bytes();
    let program = load_artifact(bytes).unwrap();
    let ops = &program.functions()[0].ops;
    let await_index = ops.iter().position(|op| matches!(op, Op::Await)).unwrap();
    let site = program.await_site(1, await_index).unwrap();
    let function_start = code_start(bytes) + read_u32(bytes, first_record(bytes) + 4);
    let at = function_start + site.byte_offset as usize;
    assert_eq!(&bytes[at..at + 2], &[0x35, 0x2e]);
    let mut mutated = bytes.to_vec();
    mutated[at + 1] = 0x2c; // Consume the region's saved surrounding completion.
    assert_eq!(load_artifact(&mutated), Err(WireError::ControlFlow));
}
