//! Immutable, bounded catalog for child-mapped strict Scripts.
use super::{
    parse_symbols_checked, Refusal, Sha256, SourceBinding, SymbolName, VerificationUsage,
    VerifiedRootDriver, VerifiedRootedScript, MAPPED_SCRIPT_CONTEXT, MAX_ARTIFACT_BYTES,
    MAX_GRANTS, MAX_SOURCE_UNITS, MAX_VERIFIER_SCRATCH, MAX_VERIFIER_WORK,
};

use std::sync::Arc;

/// Maximum number of mapped artifacts in one admitted catalog.
pub const MAX_CATALOG_ARTIFACTS: usize = 64;

/// Remaining verification resources for one cold open. Reusing verified handles
/// has no verification cost. A rejected verification exhausts this admission.
pub struct ColdVerificationBudget {
    remaining_bytes: usize,
    remaining_work: usize,
}

impl Default for ColdVerificationBudget {
    fn default() -> Self {
        Self {
            remaining_bytes: MAX_ARTIFACT_BYTES,
            remaining_work: MAX_VERIFIER_WORK,
        }
    }
}

impl ColdVerificationBudget {
    fn admit<'a, T>(
        &mut self,
        wire: &'a [u8],
        verify: impl FnOnce(&'a [u8], usize, usize) -> Result<(T, VerificationUsage), Refusal>,
    ) -> Result<T, Refusal> {
        let remaining_work = std::mem::take(&mut self.remaining_work);
        self.remaining_bytes = self
            .remaining_bytes
            .checked_sub(wire.len())
            .ok_or(Refusal::Limit)?;
        let (artifact, usage) = verify(wire, remaining_work, MAX_VERIFIER_SCRATCH)?;
        self.remaining_work = remaining_work
            .checked_sub(usage.work)
            .ok_or(Refusal::Limit)?;
        Ok(artifact)
    }

    pub fn verify_combined_script<'a>(
        &mut self,
        wire: &'a [u8],
    ) -> Result<super::VerifiedCombinedScript<'a>, Refusal> {
        self.admit(wire, super::VerifiedCombinedScript::verify_with_limits)
    }

    pub fn verify_combined_root_throw_script<'a>(
        &mut self,
        wire: &'a [u8],
    ) -> Result<super::VerifiedCombinedRootThrowScript<'a>, Refusal> {
        self.admit(
            wire,
            super::VerifiedCombinedRootThrowScript::verify_with_limits,
        )
    }

    pub fn verify_root_driver<'a>(
        &mut self,
        wire: &'a [u8],
    ) -> Result<VerifiedRootDriver<'a>, Refusal> {
        self.admit(wire, VerifiedRootDriver::verify_with_limits)
    }

    pub fn verify_rooted_script<'a>(
        &mut self,
        wire: &'a [u8],
    ) -> Result<VerifiedRootedScript<'a>, Refusal> {
        self.admit(wire, VerifiedRootedScript::verify_with_limits)
    }
}

/// An offline Script envelope and its independently supplied exact source binding.
pub struct ChildCatalogArtifact<'a> {
    pub wire: &'a [u8],
    pub binding: SourceBinding<'a>,
}

/// A mapped artifact admitted for one guest compartment creation occurrence.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct ChildGrant {
    pub child: u32,
    pub artifact_id: [u8; 32],
}

#[derive(Debug)]
struct Artifact {
    source: Box<[u16]>,
    id: [u8; 32],
    code: Box<[u8]>,
    names: Vec<SymbolName>,
}

/// Verified code and positional names for linkage in the selected child environment.
pub struct NativeChildScript<'a> {
    pub bytecode: &'a [u8],
    pub names: &'a [SymbolName],
    pub artifact_id: [u8; 32],
}

/// Execution semantics bound by the child catalog digest and checkpoint.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ChildCatalogVersion {
    /// Historical weak-constructor refusal.
    V1,
    /// Guest TypeError for registered symbols in dense weak constructors.
    V2,
}

impl ChildCatalogVersion {
    fn digest_domain(self) -> &'static [u8] {
        match self {
            Self::V1 => b"IH-AOT-CHILD-CATALOG-1\0",
            Self::V2 => b"IH-AOT-CHILD-CATALOG-2\0",
        }
    }
}

/// Owned mappings and pregrants shared by deliveries in one trial history.
#[derive(Clone, Debug)]
pub struct NativeChildCatalog {
    artifacts: Arc<[Artifact]>,
    grants: Arc<[ChildGrant]>,
    digest: [u8; 32],
    version: ChildCatalogVersion,
    combined_profile: bool,
    max_linkage_bytes_per_lookup_raw: usize,
    admitted_wire_bytes: usize,
    retained_source_bytes: usize,
}

/// Receipt for a hit or miss, in raw fuel units, charged before source matching.
pub fn mapped_script_lookup_raw(units: usize) -> Result<u64, Refusal> {
    if units > MAX_SOURCE_UNITS {
        return Err(Refusal::Limit);
    }
    Ok(16 + 16 * units as u64)
}

impl NativeChildCatalog {
    /// Verify the complete cold catalog before exposing any mappings.
    pub fn new(
        inputs: &[ChildCatalogArtifact<'_>],
        grants: &[ChildGrant],
    ) -> Result<Self, Refusal> {
        Self::new_with_budget(inputs, grants, &mut ColdVerificationBudget::default())
    }

    /// Share the per-open packet limit with the verified root and restore inputs.
    pub fn new_with_budget(
        inputs: &[ChildCatalogArtifact<'_>],
        grants: &[ChildGrant],
        budget: &mut ColdVerificationBudget,
    ) -> Result<Self, Refusal> {
        Self::new_versioned_with_budget(ChildCatalogVersion::V1, inputs, grants, budget)
    }

    /// Verify a rooted catalog and bind its selected execution semantics.
    pub fn new_versioned_with_budget(
        version: ChildCatalogVersion,
        inputs: &[ChildCatalogArtifact<'_>],
        grants: &[ChildGrant],
        budget: &mut ColdVerificationBudget,
    ) -> Result<Self, Refusal> {
        Self::build(
            inputs,
            grants,
            budget,
            ColdVerificationBudget::verify_rooted_script,
            false,
            version,
        )
    }

    /// Construct the combined-history catalog with context-1 profile-5 inputs.
    pub fn new_combined_with_budget(
        inputs: &[ChildCatalogArtifact<'_>],
        grants: &[ChildGrant],
        budget: &mut ColdVerificationBudget,
    ) -> Result<Self, Refusal> {
        Self::new_combined_versioned_with_budget(ChildCatalogVersion::V1, inputs, grants, budget)
    }

    /// Verify a combined catalog and bind its selected execution semantics.
    pub fn new_combined_versioned_with_budget(
        version: ChildCatalogVersion,
        inputs: &[ChildCatalogArtifact<'_>],
        grants: &[ChildGrant],
        budget: &mut ColdVerificationBudget,
    ) -> Result<Self, Refusal> {
        Self::build(
            inputs,
            grants,
            budget,
            ColdVerificationBudget::verify_combined_script,
            true,
            version,
        )
    }

    fn build<'a, P>(
        inputs: &[ChildCatalogArtifact<'a>],
        grants: &[ChildGrant],
        budget: &mut ColdVerificationBudget,
        verify: impl Fn(
            &mut ColdVerificationBudget,
            &'a [u8],
        ) -> Result<super::VerifiedScript<'a, P>, Refusal>,
        combined_profile: bool,
        version: ChildCatalogVersion,
    ) -> Result<Self, Refusal> {
        if inputs.len() > MAX_CATALOG_ARTIFACTS || grants.len() > MAX_GRANTS {
            return Err(Refusal::Limit);
        }
        let mut bytes = budget.remaining_bytes;
        for input in inputs {
            bytes = bytes.checked_sub(input.wire.len()).ok_or(Refusal::Limit)?;
        }
        let admitted_wire_bytes = budget.remaining_bytes - bytes;
        let mut artifacts = Vec::with_capacity(inputs.len());
        let mut max_linkage_bytes_per_lookup_raw = 0;
        let mut retained_source_bytes = 0;
        for input in inputs {
            let verified = verify(budget, input.wire)?;
            verified.check_binding(&input.binding, MAPPED_SCRIPT_CONTEXT, input.binding.source)?;
            let lookup_raw = mapped_script_lookup_raw(input.binding.source.len())? as usize;
            retained_source_bytes += size_of_val(input.binding.source);
            let linkage_bytes = verified.code.len() + verified.symbols.len();
            max_linkage_bytes_per_lookup_raw =
                max_linkage_bytes_per_lookup_raw.max(linkage_bytes.div_ceil(lookup_raw));
            let id = *verified.artifact_id();
            if artifacts
                .iter()
                .any(|a: &Artifact| a.id == id || &*a.source == input.binding.source)
            {
                return Err(Refusal::Authority);
            }
            artifacts.push(Artifact {
                id,
                source: input.binding.source.into(),
                code: verified.code.into(),
                names: parse_symbols_checked(verified.symbols).map_err(|_| Refusal::Malformed)?,
            });
        }
        artifacts.sort_unstable_by(|a, b| a.source.cmp(&b.source));
        let mut grants = grants.to_vec();
        grants.sort_unstable();
        if grants.windows(2).any(|p| p[0] == p[1])
            || grants
                .iter()
                .any(|g| g.child == 0 || !artifacts.iter().any(|a| a.id == g.artifact_id))
        {
            return Err(Refusal::Authority);
        }
        let mut hash = Sha256::new();
        hash.update(version.digest_domain());
        hash.update(&(artifacts.len() as u16).to_le_bytes());
        for a in &artifacts {
            hash.update(&a.id);
            hash.update(&(a.source.len() as u32).to_le_bytes());
            for unit in &a.source {
                hash.update(&unit.to_le_bytes());
            }
        }
        hash.update(&(grants.len() as u16).to_le_bytes());
        for g in &grants {
            hash.update(&g.child.to_le_bytes());
            hash.update(&g.artifact_id);
        }
        Ok(Self {
            artifacts: artifacts.into(),
            grants: grants.into(),
            digest: hash.finalize(),
            version,
            combined_profile,
            max_linkage_bytes_per_lookup_raw,
            admitted_wire_bytes,
            retained_source_bytes,
        })
    }

    pub fn digest(&self) -> [u8; 32] {
        self.digest
    }

    /// Selected execution semantics, committed by the digest.
    pub fn version(&self) -> ChildCatalogVersion {
        self.version
    }

    /// Whether the catalog was admitted using the combined Script verifier.
    pub fn has_combined_profile(&self) -> bool {
        self.combined_profile
    }

    /// An upper bound on encoded linkage bytes per raw lookup unit for any hit.
    /// A catalog with no mapped artifacts needs no mapped linkage allowance.
    pub fn max_linkage_bytes_per_lookup_raw(&self) -> usize {
        self.max_linkage_bytes_per_lookup_raw
    }

    /// Number of verified mappings in this catalog.
    pub fn mapped_artifact_count(&self) -> usize {
        self.artifacts.len()
    }

    /// Sum of the verified canonical mapped envelopes, including metadata.
    pub fn admitted_wire_bytes(&self) -> usize {
        self.admitted_wire_bytes
    }

    /// Bytes of exact UTF-16 source bindings retained for dynamic lookup.
    pub fn retained_source_bytes(&self) -> usize {
        self.retained_source_bytes
    }

    pub fn lookup(&self, child: u32, source: &[u16]) -> Option<NativeChildScript<'_>> {
        if source.len() > MAX_SOURCE_UNITS {
            return None;
        }
        let a = self.artifacts.iter().find(|a| &*a.source == source)?;
        self.grants
            .binary_search(&ChildGrant {
                child,
                artifact_id: a.id,
            })
            .ok()?;
        Some(NativeChildScript {
            bytecode: &a.code,
            names: &a.names,
            artifact_id: a.id,
        })
    }
}
