//! The disposable combined strict Script profile and checked await table.
use super::{
    compiler_symbol_count, digest_source, parse_symbols_checked, rooted, AuthorizedScript, Refusal,
    VerificationUsage, VerifiedScript, MAX_VERIFIER_SCRATCH, MAX_VERIFIER_WORK,
};

pub const COMBINED_PROFILE: u16 = 5;
pub struct CombinedProfile;
pub type VerifiedCombinedScript<'a> = VerifiedScript<'a, CombinedProfile>;
pub type AuthorizedCombinedScript<'v, 'a> = AuthorizedScript<'v, 'a, CombinedProfile>;

pub fn compiled_combined_metadata(code: &[u8], symbols: &[u8]) -> Result<Vec<u8>, Refusal> {
    let (count, mut budget) = compiler_symbol_count(code, symbols)?;
    rooted::combined_metadata(code, count, &mut budget)
}

pub fn combined_source_digest(context: u16, units: &[u16]) -> Result<[u8; 32], Refusal> {
    digest_source(COMBINED_PROFILE, context, units)
}

/// A saved instruction boundary reconstructed by the verifier. Coordinates
/// are relative to the beginning of the artifact's unlinked code segment.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SuspensionSite {
    pub entry: u16,
    pub pending_mask: u8,
    pub instruction: u32,
    pub resume: u32,
    pub operands: u16,
    pub locals: u16,
    pub handlers: u16,
}

impl<'a> VerifiedCombinedScript<'a> {
    pub fn verify(wire: &'a [u8]) -> Result<Self, Refusal> {
        Self::verify_with_limits(wire, MAX_VERIFIER_WORK, MAX_VERIFIER_SCRATCH)
            .map(|(script, _)| script)
    }

    pub fn verify_with_limits(
        wire: &'a [u8],
        work_limit: usize,
        scratch_limit: usize,
    ) -> Result<(Self, VerificationUsage), Refusal> {
        Self::verify_profile(
            wire,
            COMBINED_PROFILE,
            work_limit,
            scratch_limit,
            |code, count, budget| {
                Ok((
                    rooted::combined_metadata(code, count, budget)?,
                    CombinedProfile,
                ))
            },
        )
    }

    pub fn suspension_sites(&self) -> impl ExactSizeIterator<Item = SuspensionSite> + '_ {
        let count = usize::from(super::linkage::field16(self.metadata, 6));
        self.metadata[self.metadata.len() - count * 20..]
            .chunks_exact(20)
            .map(|row| {
                use super::linkage::{field16, field32};
                SuspensionSite {
                    entry: field16(row, 0),
                    pending_mask: row[3],
                    instruction: field32(row, 4),
                    resume: field32(row, 8),
                    operands: field16(row, 12),
                    locals: field16(row, 14),
                    handlers: field16(row, 16),
                }
            })
    }
}

impl AuthorizedCombinedScript<'_, '_> {
    pub fn run_child_delivery(
        &self,
        vm: &mut crate::Interp,
        limits: crate::DeliveryLimits,
        catalog: std::rc::Rc<super::NativeChildCatalog>,
    ) -> Result<crate::DeliveryOutcome, crate::DeliveryError> {
        self.run_child_delivery_controlled(vm, limits, crate::DeliveryControl::default(), catalog)
    }

    /// Replay an authorized Script under its original fuel and a host dispatch ceiling.
    pub fn run_child_delivery_controlled(
        &self,
        vm: &mut crate::Interp,
        limits: crate::DeliveryLimits,
        control: crate::DeliveryControl,
        catalog: std::rc::Rc<super::NativeChildCatalog>,
    ) -> Result<crate::DeliveryOutcome, crate::DeliveryError> {
        self.deliver_to_child_history(vm, limits, control, catalog)
    }

    /// Execute this authorized Script under the store owner's backing authority.
    /// The indexed session supplies its typed storage-fault predicate for relink
    /// and delivery and discards the provisional machine after a fault.
    pub fn run_indexed_child_delivery(
        &self,
        vm: &mut crate::Interp,
        authority: &crate::BackingCommitAuthority,
        limits: crate::DeliveryLimits,
        control: crate::DeliveryControl,
        catalog: std::rc::Rc<super::NativeChildCatalog>,
        store_fault: fn(&(dyn std::any::Any + Send)) -> bool,
    ) -> Result<crate::DeliveryOutcome, crate::DeliveryError> {
        let names = parse_symbols_checked(self.0.symbols).expect("verified symbol atom");
        vm.run_indexed_native_child_delivery(
            authority,
            (self.0.code, &names),
            limits,
            control,
            catalog,
            store_fault,
        )
    }
}

/// Completion carried into an await by the combined history's input branch.
#[derive(Clone, Copy, Debug)]
pub enum AwaitCompletion {
    Normal,
    Return(crate::Slot),
    Throw(crate::Slot),
}

/// Independently identified guest roots and pending completion for one await.
#[derive(Clone, Copy, Debug)]
pub struct AwaitBinding {
    pub child: crate::SlotIndex,
    pub child_identity: u32,
    pub awaited_resolver: crate::SlotIndex,
    pub result_promise: crate::SlotIndex,
    pub completion: AwaitCompletion,
}

impl VerifiedCombinedScript<'_> {
    /// (Target PC, saved operand depth, saved lexical depth) in table order.
    pub(crate) fn handlers_at(
        &self,
        site: SuspensionSite,
    ) -> impl Iterator<Item = (u32, u16, u16)> + '_ {
        use super::linkage::{field16, field32};
        let start = 8
            + usize::from(field16(self.metadata, 0)) * 20
            + usize::from(field16(self.metadata, 2)) * 8;
        let end = start + usize::from(field16(self.metadata, 4)) * 20;
        self.metadata[start..end]
            .chunks_exact(20)
            .filter_map(move |row| {
                (field16(row, 0) == site.entry
                    && (field32(row, 4)..field32(row, 8)).contains(&site.instruction))
                .then(|| (field32(row, 12), field16(row, 16), field16(row, 18)))
            })
    }
}
