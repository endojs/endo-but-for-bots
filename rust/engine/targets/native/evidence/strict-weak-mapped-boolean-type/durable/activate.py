"""Point the disposable fixture at the provisional grammar reader and producer."""
from pathlib import Path
import sys

fixture = Path(sys.argv[1])
source = fixture.read_text()
a = source.index("// The historical reader binary")
b = source.index("fn produce(", a)
source = source[:a] + """fn trial_metadata(units: &[u16], code: &[u8], symbols: &[u8]) -> (u16, [u8; 32], Vec<u8>) {
    use ironhorse_vm::aot::{
        boolean_type_trial_source_digest, compiled_boolean_type_trial_metadata,
        BOOLEAN_TYPE_TRIAL_PROFILE,
    };
    assert_eq!(compiled_combined_metadata(code, symbols), Err(ironhorse_vm::aot::Refusal::Incompatible));
    (
        BOOLEAN_TYPE_TRIAL_PROFILE,
        boolean_type_trial_source_digest(units).unwrap(),
        compiled_boolean_type_trial_metadata(code, symbols).unwrap(),
    )
}

fn trial_catalog(
    inputs: &[ChildCatalogArtifact<'_>],
    grants: &[ChildGrant],
    budget: &mut ColdVerificationBudget,
) -> NativeChildCatalog {
    NativeChildCatalog::new_boolean_type_trial_with_budget(inputs, grants, budget).unwrap()
}

""" + source[b:]
fixture.write_text(source)
