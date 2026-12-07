//! Admit a single context-1 artifact in a fresh stock cold verification budget.
use std::{env, fs, process::ExitCode};

use ironhorse_vm::aot::{
    ChildCatalogArtifact, ChildCatalogVersion, ColdVerificationBudget, NativeChildCatalog,
    SourceBinding, MAPPED_SCRIPT_CONTEXT,
};

fn main() -> ExitCode {
    let args: Vec<_> = env::args().skip(1).collect();
    let [profile, source_path, wire_path, identity] = args.as_slice() else {
        panic!("expected PROFILE UTF16LE WIRE ARTIFACT_SHA256");
    };
    let source_bytes = fs::read(source_path).unwrap();
    assert_eq!(source_bytes.len() % 2, 0);
    let source: Vec<_> = source_bytes
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect();
    let wire = fs::read(wire_path).unwrap();
    assert_eq!(identity.len(), 64);
    let artifact_id =
        std::array::from_fn(|i| u8::from_str_radix(&identity[i * 2..i * 2 + 2], 16).unwrap());
    let input = ChildCatalogArtifact {
        wire: &wire,
        binding: SourceBinding {
            artifact_id,
            context: MAPPED_SCRIPT_CONTEXT,
            entry: 0,
            source: &source,
        },
    };
    let inputs = &[input];
    let version = ChildCatalogVersion::V2;
    let mut budget = ColdVerificationBudget::default();
    let catalog = match profile.as_str() {
        "combined" => NativeChildCatalog::new_combined_versioned_with_budget(
            version,
            inputs,
            &[],
            &mut budget,
        ),
        "rooted" => {
            NativeChildCatalog::new_versioned_with_budget(version, inputs, &[], &mut budget)
        }
        _ => panic!("unknown profile"),
    };
    match catalog {
        Ok(catalog) => {
            assert_eq!(catalog.mapped_artifact_count(), 1);
            assert_eq!(catalog.retained_source_bytes(), source_bytes.len());
            assert_eq!(catalog.admitted_wire_bytes(), wire.len());
            assert_eq!(catalog.has_combined_profile(), profile == "combined");
            assert!(catalog.lookup(1, &source).is_none());
            ExitCode::SUCCESS
        }
        Err(refusal) => {
            eprintln!("{refusal:?}");
            ExitCode::FAILURE
        }
    }
}
