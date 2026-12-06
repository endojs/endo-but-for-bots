//! Immutable, bounded catalog for child-mapped strict Scripts.
use super::{
    parse_symbols_checked, Refusal, Sha256, SourceBinding, SymbolName, VerifiedRootedScript,
    MAPPED_SCRIPT_CONTEXT, MAX_ARTIFACT_BYTES, MAX_GRANTS, MAX_SOURCE_UNITS, MAX_VERIFIER_SCRATCH,
    MAX_VERIFIER_WORK,
};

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

/// Owned mappings and pregrants shared by deliveries in one trial history.
#[derive(Debug)]
pub struct NativeChildCatalog {
    artifacts: Vec<Artifact>,
    grants: Vec<ChildGrant>,
    digest: [u8; 32],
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
        if inputs.len() > 64 || grants.len() > MAX_GRANTS {
            return Err(Refusal::Limit);
        }
        let mut bytes = MAX_ARTIFACT_BYTES;
        for input in inputs {
            bytes = bytes.checked_sub(input.wire.len()).ok_or(Refusal::Limit)?;
        }
        let mut remaining_work = MAX_VERIFIER_WORK;
        let mut artifacts = Vec::with_capacity(inputs.len());
        for input in inputs {
            let (verified, usage) = VerifiedRootedScript::verify_with_limits(
                input.wire,
                remaining_work,
                MAX_VERIFIER_SCRATCH,
            )?;
            remaining_work = remaining_work
                .checked_sub(usage.work)
                .ok_or(Refusal::Limit)?;
            verified.check_binding(&input.binding, MAPPED_SCRIPT_CONTEXT, input.binding.source)?;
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
        hash.update(b"IH-AOT-CHILD-CATALOG-1\0");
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
            artifacts,
            grants,
            digest: hash.finalize(),
        })
    }

    pub fn digest(&self) -> [u8; 32] {
        self.digest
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
