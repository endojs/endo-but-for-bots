//! Trial verifier controls for the compiler's explicit terminal root throw.

use ironhorse_compile::{aot_producer::envelope, compile_atoms_goal, Goal};
use ironhorse_vm::{
    aot::{
        combined_root_throw_source_digest, combined_source_digest, compiled_combined_metadata,
        compiled_combined_root_throw_metadata, ChildCatalogArtifact, ChildGrant,
        ColdVerificationBudget, NativeChildCatalog, Refusal, SourceBinding,
        VerifiedCombinedRootThrowScript, VerifiedCombinedScript, COMBINED_PROFILE,
        COMBINED_ROOT_THROW_PROFILE, MAPPED_SCRIPT_CONTEXT, TRUSTED_SCRIPT_CONTEXT,
    },
    Opcode::*,
};

const FIFO_SOURCE: &str = "
globalThis.explicitThrowMarker = 40;
Promise.resolve().then(() => emit(new Uint8Array([explicitThrowMarker + 1])));
Promise.resolve().then(() => emit(new Uint8Array([explicitThrowMarker + 2])));
throw 93;
";

fn compile(source: &str) -> (Vec<u8>, Vec<u8>) {
    compile_atoms_goal(source, Goal::Script, true).unwrap()
}

#[test]
fn offline_terminal_throw_admission_is_distinct_from_profile_five() {
    let (literal, literal_symbols) = compile("throw 93;");
    assert_eq!(literal, [12, 0, 114, 93, 215, 169]);
    assert_eq!(literal_symbols, [1, 0]);
    let (fifo, _) = compile(FIFO_SOURCE);
    assert_eq!(fifo.len(), 186);
    assert!(fifo.ends_with(&[114, 93, 215, 169]));

    for text in [
        "throw 93;",
        "1; throw 93;",
        "let x = 93; throw x;",
        FIFO_SOURCE,
    ] {
        let units: Vec<_> = text.encode_utf16().collect();
        let old_digest = combined_source_digest(TRUSTED_SCRIPT_CONTEXT, &units).unwrap();
        let trial_digest = combined_root_throw_source_digest(&units).unwrap();
        assert_ne!(old_digest, trial_digest);

        let (code, symbols) = compile(text);
        assert_eq!(
            compiled_combined_metadata(&code, &symbols),
            Err(Refusal::Malformed)
        );
        let metadata = compiled_combined_root_throw_metadata(&code, &symbols).unwrap();
        let trial = envelope(
            COMBINED_ROOT_THROW_PROFILE,
            trial_digest,
            &code,
            &symbols,
            &metadata,
        );
        assert_eq!(
            VerifiedCombinedScript::verify(&trial).err(),
            Some(Refusal::Incompatible)
        );
        let old = envelope(COMBINED_PROFILE, old_digest, &code, &symbols, &metadata);
        assert_eq!(
            VerifiedCombinedRootThrowScript::verify(&old).err(),
            Some(Refusal::Incompatible)
        );
        assert_eq!(
            VerifiedCombinedScript::verify(&old).err(),
            Some(Refusal::Malformed)
        );

        let verified = ColdVerificationBudget::default()
            .verify_combined_root_throw_script(&trial)
            .unwrap();
        let owned = verified
            .authorize_root(
                &SourceBinding {
                    artifact_id: *verified.artifact_id(),
                    context: TRUSTED_SCRIPT_CONTEXT,
                    entry: 0,
                    source: &units,
                },
                &units,
            )
            .unwrap()
            .to_owned_entry();
        assert_eq!(owned.artifact_id(), verified.artifact_id());
        assert_eq!(owned.wire_bytes(), trial.len());

        let mut forged_metadata = metadata;
        forged_metadata[22] ^= 1;
        let forged = envelope(
            COMBINED_ROOT_THROW_PROFILE,
            trial_digest,
            &code,
            &symbols,
            &forged_metadata,
        );
        assert_eq!(
            VerifiedCombinedRootThrowScript::verify(&forged).err(),
            Some(Refusal::Malformed)
        );
    }
}

#[test]
fn terminal_throw_rejects_bad_operands_boundaries_and_epilogues() {
    let strict = XS_CODE_BEGIN_STRICT as u8;
    let int = XS_CODE_INTEGER_1 as u8;
    let throw = XS_CODE_THROW as u8;
    let ret = XS_CODE_RETURN as u8;
    let branch = XS_CODE_BRANCH_ELSE_1 as u8;
    let (_, symbols) = compile("throw 93;");
    for code in [
        &[strict, 0, throw, ret][..],
        &[strict, 0, int, 1, int, 93, throw, ret],
        &[strict, 0, int],
        &[strict, 0, int, throw, ret],
        &[strict, 0, int, 93, throw],
        &[strict, 0, int, 93, throw, XS_CODE_END as u8],
        &[strict, 0, int, 93, throw, ret, ret],
        &[strict, 0, int, 93, int, 1, branch, 0, throw, ret],
        &[strict, 0, int, 93, int, 1, branch, 1, throw, ret],
        &[strict, 0, int, 1, branch, 1, int, 93, throw, ret],
    ] {
        assert_eq!(
            compiled_combined_root_throw_metadata(code, &symbols),
            Err(Refusal::Malformed),
            "code {code:?}"
        );
    }

    for source in [
        "let x = 93; { let y = x; throw y; }",
        "throw 93; emit(new Uint8Array([9]));",
        "(() => { throw 93; })(); throw 93;",
        "try { throw 93; } catch (e) {} throw 93;",
        "1;",
    ] {
        let (code, symbols) = compile(source);
        assert_eq!(
            compiled_combined_root_throw_metadata(&code, &symbols),
            Err(Refusal::Malformed),
            "source {source}"
        );
    }
}

#[test]
fn terminal_throw_root_binding_cannot_grant_child_authority() {
    let units: Vec<_> = "throw 93;".encode_utf16().collect();
    let wrong_units: Vec<_> = "throw 94;".encode_utf16().collect();
    let (code, symbols) = compile("throw 93;");
    let metadata = compiled_combined_root_throw_metadata(&code, &symbols).unwrap();
    let wire = envelope(
        COMBINED_ROOT_THROW_PROFILE,
        combined_root_throw_source_digest(&units).unwrap(),
        &code,
        &symbols,
        &metadata,
    );
    let root = VerifiedCombinedRootThrowScript::verify(&wire).unwrap();
    let binding = SourceBinding {
        artifact_id: *root.artifact_id(),
        context: TRUSTED_SCRIPT_CONTEXT,
        entry: 0,
        source: &units,
    };
    for wrong_binding in [
        SourceBinding {
            source: &wrong_units,
            ..binding
        },
        SourceBinding {
            context: MAPPED_SCRIPT_CONTEXT,
            ..binding
        },
        SourceBinding {
            artifact_id: [0xff; 32],
            ..binding
        },
        SourceBinding {
            entry: 1,
            ..binding
        },
    ] {
        assert_eq!(
            root.authorize_root(&wrong_binding, wrong_binding.source)
                .err(),
            Some(Refusal::Authority)
        );
    }
    assert_eq!(
        root.authorize_root(&binding, &wrong_units).err(),
        Some(Refusal::Authority)
    );
    let mapped = ChildCatalogArtifact {
        wire: &wire,
        binding: SourceBinding {
            context: MAPPED_SCRIPT_CONTEXT,
            ..binding
        },
    };
    let grant = ChildGrant {
        child: 1,
        artifact_id: binding.artifact_id,
    };
    assert_eq!(
        NativeChildCatalog::new_combined_with_budget(
            &[mapped],
            &[grant],
            &mut ColdVerificationBudget::default(),
        )
        .unwrap_err(),
        Refusal::Incompatible
    );
}
