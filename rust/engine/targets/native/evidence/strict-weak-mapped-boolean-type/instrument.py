"""Install the disposable Boolean/type grammar in an archive of the pinned VM."""
import sys
from pathlib import Path

vm = Path(sys.argv[1]) / "ironhorse-vm/src"


def edit(file, changes):
    path = vm / file
    code = path.read_text()
    for old, new in changes:
        assert code.count(old) == 1, (path, old)
        code = code.replace(old, new)
    path.write_text(code)


edit("aot/rooted.rs", [
    ("    combined: bool,\n    root_terminal_throw: bool,\n    suspends:", "    combined: bool,\n    boolean_type: bool,\n    root_terminal_throw: bool,\n    suspends:"),
    ("            XS_CODE_AWAIT if self.combined => 1,", """            XS_CODE_FALSE | XS_CODE_NOT | XS_CODE_TYPEOF if self.boolean_type => 1,
            XS_CODE_AWAIT if self.combined => 1,"""),
    ("                _ if self.combined => values::transfer(op, bytes, operand, &mut state)?,", """                XS_CODE_FALSE if self.boolean_type => state.push(Operand::Value)?,
                XS_CODE_NOT | XS_CODE_TYPEOF if self.boolean_type => {
                    state.replace_values(1, Operand::Value)?;
                }
                _ if self.combined => values::transfer(op, bytes, operand, &mut state)?,"""),
    ("    metadata(code, symbol_count, budget, false, false, false)", "    metadata(code, symbol_count, budget, false, false, false, false)"),
    ("    metadata(code, symbol_count, budget, true, false, false)", "    metadata(code, symbol_count, budget, true, false, false, false)"),
    ("    metadata(code, symbol_count, budget, true, true, false)", """    metadata(code, symbol_count, budget, true, true, false, false)
}

pub(super) fn combined_boolean_type_metadata(
    code: &[u8],
    symbol_count: usize,
    budget: &mut VerifierBudget,
) -> Check<Vec<u8>> {
    metadata(code, symbol_count, budget, true, true, true, false)"""),
    ("    metadata(code, symbol_count, budget, true, true, true)", "    metadata(code, symbol_count, budget, true, true, false, true)"),
    ("    combined: bool,\n    root_terminal_throw: bool,\n) -> Check<Vec<u8>>", "    combined: bool,\n    boolean_type: bool,\n    root_terminal_throw: bool,\n) -> Check<Vec<u8>>"),
    ("        combined,\n        root_terminal_throw,", "        combined,\n        boolean_type,\n        root_terminal_throw,"),
])
edit("aot.rs", [
    ("mod combined;", """mod combined;
pub use combined::{boolean_type_trial_source_digest, compiled_boolean_type_trial_metadata,
    BOOLEAN_TYPE_TRIAL_PROFILE};"""),
])
edit("aot/combined.rs", [
    ("pub const COMBINED_PROFILE: u16 = 5;", """pub const COMBINED_PROFILE: u16 = 5;

// Disposable discriminator, not a production profile allocation.
pub const BOOLEAN_TYPE_TRIAL_PROFILE: u16 = 0x7fff;
pub(super) struct BooleanTypeTrial;

pub fn compiled_boolean_type_trial_metadata(code: &[u8], symbols: &[u8]) -> Result<Vec<u8>, Refusal> {
    let (count, mut budget) = compiler_symbol_count(code, symbols)?;
    rooted::combined_boolean_type_metadata(code, count, &mut budget)
}

pub fn boolean_type_trial_source_digest(units: &[u16]) -> Result<[u8; 32], Refusal> {
    digest_source(BOOLEAN_TYPE_TRIAL_PROFILE, super::MAPPED_SCRIPT_CONTEXT, units)
}

impl<'a> VerifiedScript<'a, BooleanTypeTrial> {
    pub(super) fn verify_with_limits(
        wire: &'a [u8], work_limit: usize, scratch_limit: usize,
    ) -> Result<(Self, VerificationUsage), Refusal> {
        Self::verify_profile(wire, BOOLEAN_TYPE_TRIAL_PROFILE, work_limit, scratch_limit,
            |code, count, budget| {
                Ok((rooted::combined_boolean_type_metadata(code, count, budget)?, BooleanTypeTrial))
            })
    }
}"""),
])
edit("aot/catalog.rs", [
    ("    fn build<'a, P>(", """    /// Admit only the disposable trial's context-1 artifacts.
    pub fn new_boolean_type_trial_with_budget(
        inputs: &[ChildCatalogArtifact<'_>],
        grants: &[ChildGrant],
        budget: &mut ColdVerificationBudget,
    ) -> Result<Self, Refusal> {
        Self::build(inputs, grants, budget,
            |budget, wire| budget.admit(
                wire,
                super::VerifiedScript::<super::combined::BooleanTypeTrial>::verify_with_limits,
            ),
            true, ChildCatalogVersion::V2)
    }

    fn build<'a, P>("""),
])
