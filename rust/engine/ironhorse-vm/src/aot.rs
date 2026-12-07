//! Compiler-free admission for the disposable strict Script artifact profiles.
//!
//! Verified handles borrow immutable unlinked bytes. Literal admission admits
//! one entry and four instructions. Closure admission verifies nested bodies
//! and lexical cells and uses the VM's ordinary linker and dispatch.

use core::mem::size_of;

use crate::sha256::Sha256;
use crate::{parse_symbols_checked, Interp, Opcode, RunOutcome, SymbolName};

mod catalog;
pub use catalog::{
    mapped_script_lookup_raw, ChildCatalogArtifact, ChildCatalogVersion, ChildGrant,
    ColdVerificationBudget, NativeChildCatalog, NativeChildScript, MAX_CATALOG_ARTIFACTS,
};
mod closures;
mod combined;
pub use combined::{
    combined_root_throw_source_digest, combined_source_digest, compiled_combined_metadata,
    compiled_combined_root_throw_metadata, AuthorizedCombinedRootThrowScript,
    AuthorizedCombinedScript, AwaitBinding, AwaitCompletion, CombinedProfile,
    CombinedRootThrowProfile, OwnedAuthorizedCombinedScript, SuspensionSite,
    VerifiedCombinedRootThrowScript, VerifiedCombinedScript, COMBINED_PROFILE,
    COMBINED_ROOT_THROW_PROFILE,
};
mod linkage;
mod rooted;
pub use linkage::{CaptureSource, ClosureCapture, ClosureEntry};

const MAGIC: &[u8; 8] = b"IHAOT001";
const VERSION: u16 = 1;
const PROFILE: u16 = 1;
pub const CLOSURE_PROFILE: u16 = 2;
pub const ROOTED_PROFILE: u16 = 3;
pub const ROOT_DRIVER_PROFILE: u16 = 4;
const GOAL: u16 = 1;
pub const MAPPED_SCRIPT_CONTEXT: u16 = 1;
pub const TRUSTED_SCRIPT_CONTEXT: u16 = 2;

const HEADER_BYTES: usize = 64;
pub const MAX_ARTIFACT_BYTES: usize = 262_144;
const MAX_CODE_BYTES: usize = 131_072;
const MAX_SYMBOL_BYTES: usize = 32_768;
const MAX_SYMBOLS: usize = 1_024;
const MAX_ENTRIES: usize = 1_024;
const MAX_DESCRIPTORS: usize = 2_048;
const MAX_FRAME_SLOTS: u16 = 256;
pub const MAX_SOURCE_UNITS: usize = 4_096;
pub const MAX_GRANTS: usize = 64;

pub const MAX_VERIFIER_WORK: usize = 1_048_576;
pub const MAX_VERIFIER_SCRATCH: usize = 8_388_608;
const MAX_INSTRUCTIONS: usize = 16_384;

// The hash has fixed stack backing in ironhorse-meter's SHA-256:
// streaming state, finalization padding and length, a compression block,
// and the compression schedule. This tracks their source-level capacity,
// excluding compiler-generated temporaries, scalar locals, and output.
const HASH_SCRATCH: usize = size_of::<Sha256>()
    + size_of::<[u8; 72]>()
    + size_of::<[u8; 8]>()
    + size_of::<[u8; 64]>()
    + size_of::<[u32; 64]>();

/// Checked logical verifier costs. Input slices and the returned handle do
/// not contribute to scratch. The closure profile counts allocated work tables.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct VerificationUsage {
    pub input_bytes_examined: usize,
    pub decoded_records: usize,
    pub instructions: usize,
    pub traversed_edges: usize,
    pub abstract_slot_accesses: usize,
    pub work: usize,
    pub peak_scratch: usize,
}

struct VerifierBudget {
    work_limit: usize,
    scratch_limit: usize,
    usage: VerificationUsage,
}

#[derive(Clone, Copy)]
enum Work {
    InputBytes,
    Record,
    Instruction,
    Edge,
    AbstractSlot,
}

impl VerifierBudget {
    fn new(work_limit: usize, scratch_limit: usize) -> Self {
        Self {
            work_limit: work_limit.min(MAX_VERIFIER_WORK),
            scratch_limit: scratch_limit.min(MAX_VERIFIER_SCRATCH),
            usage: VerificationUsage::default(),
        }
    }

    fn debit(&mut self, kind: Work, amount: usize) -> Result<(), Refusal> {
        let work = self.usage.work.checked_add(amount).ok_or(Refusal::Limit)?;
        if work > self.work_limit {
            return Err(Refusal::Limit);
        }
        let subtotal = match kind {
            Work::InputBytes => &mut self.usage.input_bytes_examined,
            Work::Record => &mut self.usage.decoded_records,
            Work::Instruction => &mut self.usage.instructions,
            Work::Edge => &mut self.usage.traversed_edges,
            Work::AbstractSlot => &mut self.usage.abstract_slot_accesses,
        };
        let count = subtotal.checked_add(amount).ok_or(Refusal::Limit)?;
        if matches!(kind, Work::Instruction) && count > MAX_INSTRUCTIONS {
            return Err(Refusal::Limit);
        }
        *subtotal = count;
        self.usage.work = work;
        Ok(())
    }

    fn scratch(&mut self, capacity: usize) -> Result<(), Refusal> {
        if capacity > self.scratch_limit {
            return Err(Refusal::Limit);
        }
        // The reconstructed table and hash scratch live in separate phases.
        self.usage.peak_scratch = self.usage.peak_scratch.max(capacity);
        Ok(())
    }

    fn equal(&mut self, input: &[u8], expected: &[u8]) -> Result<bool, Refusal> {
        if input.len() != expected.len() {
            return Ok(false);
        }
        for (actual, expected) in input.iter().zip(expected) {
            self.debit(Work::InputBytes, 1)?;
            if actual != expected {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn read_u16(&mut self, bytes: &[u8], offset: usize) -> Result<u16, Refusal> {
        self.debit(Work::InputBytes, 2)?;
        Ok(u16::from_le_bytes(
            bytes[offset..offset + 2].try_into().expect("sized field"),
        ))
    }

    fn read_u32(&mut self, bytes: &[u8], offset: usize) -> Result<u32, Refusal> {
        self.debit(Work::InputBytes, 4)?;
        Ok(u32::from_le_bytes(
            bytes[offset..offset + 4].try_into().expect("sized field"),
        ))
    }
}

/// A refusal before entry dispatch.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Refusal {
    Incompatible,
    Malformed,
    Limit,
    Authority,
}

/// Exact source association supplied by the trusted compiler catalog.
pub struct SourceBinding<'a> {
    pub artifact_id: [u8; 32],
    pub context: u16,
    pub entry: u16,
    pub source: &'a [u16],
}

/// Request presented separately from the trusted catalog and grant inputs.
pub struct MappingRequest<'a> {
    pub context: u16,
    pub entry: u16,
    pub target: u64,
    pub source: &'a [u16],
}

/// A strict literal Script verified independently of execution.
pub struct VerifiedLiteral<'a> {
    code: &'a [u8],
    artifact_id: [u8; 32],
    source_digest: [u8; 32],
}

impl<'a> VerifiedLiteral<'a> {
    /// Verify under the trial's inclusive resource caps.
    pub fn verify(wire: &'a [u8]) -> Result<Self, Refusal> {
        Self::verify_with_limits(wire, MAX_VERIFIER_WORK, MAX_VERIFIER_SCRATCH)
            .map(|(literal, _)| literal)
    }

    /// Run a fresh verification request with independently chosen limits.
    /// Limits above the trial's caps cannot raise them.
    pub fn verify_with_limits(
        wire: &'a [u8],
        work_limit: usize,
        scratch_limit: usize,
    ) -> Result<(Self, VerificationUsage), Refusal> {
        let mut budget = VerifierBudget::new(work_limit, scratch_limit);
        let literal = Self::verify_metered(wire, &mut budget)?;
        Ok((literal, budget.usage))
    }

    fn verify_metered(wire: &'a [u8], budget: &mut VerifierBudget) -> Result<Self, Refusal> {
        let Envelope {
            code,
            symbols,
            metadata,
            digest_bytes,
            ..
        } = Envelope::parse(wire, PROFILE, budget)?;
        preflight_metadata(metadata, budget)?;

        // Only the empty canonical atom belongs to this symbol-free slice.
        if !budget.equal(symbols, &1u16.to_le_bytes())? {
            return Err(Refusal::Malformed);
        }
        let (local_count, max_operands) = verify_literal_body(code, budget)?;
        {
            budget.scratch(size_of::<[u8; 28]>())?;
            let expected = literal_metadata(code.len() as u32, local_count, max_operands);
            if !budget.equal(metadata, &expected)? {
                return Err(Refusal::Malformed);
            }
        }

        let (artifact_id, source_digest) = artifact_identity(wire, digest_bytes, budget)?;
        Ok(Self {
            code,
            artifact_id,
            source_digest,
        })
    }

    pub fn artifact_id(&self) -> &[u8; 32] {
        &self.artifact_id
    }

    /// Validate the trusted association and target grant before execution.
    /// The exact comparison preserves isolated surrogates and embedded NULs.
    pub fn authorize_mapping(
        &self,
        binding: Option<&SourceBinding<'_>>,
        grants: &[u64],
        request: &MappingRequest<'_>,
    ) -> Result<(), Refusal> {
        if request.source.len() > MAX_SOURCE_UNITS || grants.len() > MAX_GRANTS {
            return Err(Refusal::Limit);
        }
        let binding = binding.ok_or(Refusal::Authority)?;
        if binding.source.len() > MAX_SOURCE_UNITS {
            return Err(Refusal::Limit);
        }
        if binding.artifact_id != self.artifact_id
            || binding.context != MAPPED_SCRIPT_CONTEXT
            || request.context != binding.context
            || binding.entry != 0
            || request.entry != binding.entry
            || request.source != binding.source
            || !grants.contains(&request.target)
            || source_digest(binding.context, binding.source)? != self.source_digest
        {
            return Err(Refusal::Authority);
        }
        Ok(())
    }

    /// Execute the single verified entry on a fresh compiler-free interpreter.
    /// The caller selects the trusted-file entry or authorizes its own mapping
    /// before calling this harness entry point.
    pub fn run(&self) -> RunOutcome {
        Interp::new().run_bounded(self.code, 5)
    }
}

struct Envelope<'a> {
    code: &'a [u8],
    symbols: &'a [u8],
    metadata: &'a [u8],
    digest_bytes: &'a [u8],
    symbol_count: usize,
}

impl<'a> Envelope<'a> {
    fn parse(wire: &'a [u8], profile: u16, budget: &mut VerifierBudget) -> Result<Self, Refusal> {
        if wire.len() > MAX_ARTIFACT_BYTES {
            return Err(Refusal::Limit);
        }
        let header = wire.get(..HEADER_BYTES).ok_or(Refusal::Malformed)?;
        if !budget.equal(&header[..8], MAGIC)?
            || budget.read_u16(header, 8)? != VERSION
            || budget.read_u16(header, 10)? != profile
            || budget.read_u16(header, 12)? != GOAL
            || budget.read_u32(header, 16)? != 0
        {
            return Err(Refusal::Incompatible);
        }
        let code_len = budget.read_u32(header, 20)? as usize;
        let symbol_len = budget.read_u32(header, 24)? as usize;
        let metadata_len = budget.read_u32(header, 28)? as usize;
        if code_len > MAX_CODE_BYTES || symbol_len > MAX_SYMBOL_BYTES {
            return Err(Refusal::Limit);
        }
        let code_end = HEADER_BYTES.checked_add(code_len).ok_or(Refusal::Limit)?;
        let symbol_end = code_end.checked_add(symbol_len).ok_or(Refusal::Limit)?;
        let metadata_end = symbol_end.checked_add(metadata_len).ok_or(Refusal::Limit)?;
        if metadata_end > MAX_ARTIFACT_BYTES {
            return Err(Refusal::Limit);
        }
        if budget.read_u16(header, 14)? != 0 || metadata_end != wire.len() {
            return Err(Refusal::Malformed);
        }

        let code = &wire[HEADER_BYTES..code_end];
        let symbols = &wire[code_end..symbol_end];
        let metadata = &wire[symbol_end..];
        let symbol_header = symbols.get(..2).ok_or(Refusal::Malformed)?;
        let symbol_count = budget.read_u16(symbol_header, 0)?;
        if usize::from(symbol_count.saturating_sub(1)) > MAX_SYMBOLS {
            return Err(Refusal::Limit);
        }
        Ok(Self {
            code,
            symbols,
            metadata,
            digest_bytes: &header[32..64],
            symbol_count: usize::from(symbol_count),
        })
    }
}

fn artifact_identity(
    wire: &[u8],
    digest_bytes: &[u8],
    budget: &mut VerifierBudget,
) -> Result<([u8; 32], [u8; 32]), Refusal> {
    // Every envelope byte has its canonical encoding with no gaps or ignored
    // bytes. The exact verified wire is the canonical round trip.
    budget.debit(Work::InputBytes, 32)?;
    let source_digest = digest_bytes.try_into().expect("sized header");
    budget.scratch(HASH_SCRATCH)?;
    budget.debit(Work::InputBytes, wire.len())?;
    let mut hash = Sha256::new();
    hash.update(wire);
    Ok((hash.finalize(), source_digest))
}

/// Proof attached to a straight-line numeric closure Script.
pub struct NumericClosureProfile {
    dispatches: u64,
}

/// Proof attached to a Script executed under the native delivery meter.
pub struct RootedProfile;

/// Proof for a trusted input using the checked root-driver instruction family.
pub struct RootDriverProfile;

pub type VerifiedRootDriver<'a> = VerifiedScript<'a, RootDriverProfile>;
pub type AuthorizedRootDriver<'v, 'a> = AuthorizedScript<'v, 'a, RootDriverProfile>;

pub type VerifiedClosureScript<'a> = VerifiedScript<'a, NumericClosureProfile>;
pub type VerifiedRootedScript<'a> = VerifiedScript<'a, RootedProfile>;
pub type AuthorizedClosureScript<'v, 'a> = AuthorizedScript<'v, 'a, NumericClosureProfile>;
pub type AuthorizedRootedScript<'v, 'a> = AuthorizedScript<'v, 'a, RootedProfile>;

/// A verified portable Script and its profile-specific execution proof.
pub struct VerifiedScript<'a, P> {
    code: &'a [u8],
    symbols: &'a [u8],
    metadata: &'a [u8],
    artifact_id: [u8; 32],
    source_digest: [u8; 32],
    profile_id: u16,
    proof: P,
}

impl<'a> VerifiedClosureScript<'a> {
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
            CLOSURE_PROFILE,
            work_limit,
            scratch_limit,
            |code, count, budget| {
                let (metadata, dispatches) = closures::closure_metadata(code, count, budget)?;
                Ok((metadata, NumericClosureProfile { dispatches }))
            },
        )
    }
}

impl<'a> VerifiedRootedScript<'a> {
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
            ROOTED_PROFILE,
            work_limit,
            scratch_limit,
            |code, count, budget| {
                Ok((rooted::rooted_metadata(code, count, budget)?, RootedProfile))
            },
        )
    }
}

impl<'a> VerifiedRootDriver<'a> {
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
            ROOT_DRIVER_PROFILE,
            work_limit,
            scratch_limit,
            |code, count, budget| {
                Ok((
                    rooted::root_driver_metadata(code, count, budget)?,
                    RootDriverProfile,
                ))
            },
        )
    }
}

impl<'a, P> VerifiedScript<'a, P> {
    fn verify_profile(
        wire: &'a [u8],
        profile_id: u16,
        work_limit: usize,
        scratch_limit: usize,
        reconstruct: impl FnOnce(&[u8], usize, &mut VerifierBudget) -> Result<(Vec<u8>, P), Refusal>,
    ) -> Result<(Self, VerificationUsage), Refusal> {
        let mut budget = VerifierBudget::new(work_limit, scratch_limit);
        let Envelope {
            code,
            symbols,
            metadata,
            digest_bytes,
            symbol_count,
        } = Envelope::parse(wire, profile_id, &mut budget)?;
        preflight_metadata(metadata, &mut budget)?;
        let count = verify_closure_symbols(symbols, symbol_count, &mut budget)?;
        let (expected, proof) = reconstruct(code, count, &mut budget)?;
        if !budget.equal(metadata, &expected)? {
            return Err(Refusal::Malformed);
        }
        drop(expected);
        let (artifact_id, source_digest) = artifact_identity(wire, digest_bytes, &mut budget)?;
        Ok((
            Self {
                code,
                symbols,
                metadata,
                artifact_id,
                source_digest,
                profile_id,
                proof,
            },
            budget.usage,
        ))
    }

    pub fn artifact_id(&self) -> &[u8; 32] {
        &self.artifact_id
    }

    /// Require the trusted root's exact catalog entry and requested UTF-16 units.
    pub fn authorize_root(
        &self,
        binding: &SourceBinding<'_>,
        request_source: &[u16],
    ) -> Result<AuthorizedScript<'_, 'a, P>, Refusal> {
        self.check_binding(binding, TRUSTED_SCRIPT_CONTEXT, request_source)?;
        Ok(AuthorizedScript(self))
    }

    fn check_binding(
        &self,
        binding: &SourceBinding<'_>,
        context: u16,
        request_source: &[u16],
    ) -> Result<(), Refusal> {
        if request_source.len() > MAX_SOURCE_UNITS || binding.source.len() > MAX_SOURCE_UNITS {
            return Err(Refusal::Limit);
        }
        if binding.artifact_id != self.artifact_id
            || binding.context != context
            || binding.entry != 0
            || request_source != binding.source
            || digest_source(self.profile_id, context, binding.source)? != self.source_digest
        {
            return Err(Refusal::Authority);
        }
        Ok(())
    }
}

/// Execution requires a verified artifact and its trusted catalog binding.
pub struct AuthorizedScript<'verified, 'wire, P>(&'verified VerifiedScript<'wire, P>);

impl<'verified, 'wire, P> AuthorizedScript<'verified, 'wire, P> {
    pub fn verified(&self) -> &'verified VerifiedScript<'wire, P> {
        self.0
    }

    fn deliver_to_child_history(
        &self,
        vm: &mut Interp,
        limits: crate::DeliveryLimits,
        control: crate::DeliveryControl,
        catalog: std::rc::Rc<NativeChildCatalog>,
    ) -> Result<crate::DeliveryOutcome, crate::DeliveryError> {
        vm.validate_native_child_history(&catalog)
            .map_err(crate::DeliveryError::UnchangedAdmission)?;
        let linked = self.linked(vm)?;
        vm.run_native_child_delivery_controlled(linked.into(), limits, control, catalog)
    }

    fn linked(&self, vm: &mut Interp) -> Result<Vec<u8>, crate::DeliveryError> {
        let names = parse_symbols_checked(self.0.symbols).expect("verified symbol atom");
        vm.relink_native_delivery(self.0.code, &names)
    }
}

impl AuthorizedClosureScript<'_, '_> {
    /// Run the numeric Script under its statically established dispatch bound.
    pub fn run(&self, vm: &mut Interp) -> Result<RunOutcome, Refusal> {
        let limit = vm
            .dispatch_count()
            .checked_add(self.0.proof.dispatches)
            .ok_or(Refusal::Limit)?;
        let linked = self.linked(vm).map_err(|_| Refusal::Authority)?;
        Ok(vm.run_bounded(&linked, limit))
    }
}

impl AuthorizedRootDriver<'_, '_> {
    /// Run an authorized root Script in an initialized shared child trial.
    pub fn run_child_delivery(
        &self,
        vm: &mut Interp,
        limits: crate::DeliveryLimits,
        catalog: std::rc::Rc<NativeChildCatalog>,
    ) -> Result<crate::DeliveryOutcome, crate::DeliveryError> {
        self.deliver_to_child_history(vm, limits, crate::DeliveryControl::default(), catalog)
    }
}

impl AuthorizedRootedScript<'_, '_> {
    /// Run an authorized root Script in an initialized shared child trial.
    pub fn run_child_delivery(
        &self,
        vm: &mut Interp,
        limits: crate::DeliveryLimits,
        catalog: std::rc::Rc<NativeChildCatalog>,
    ) -> Result<crate::DeliveryOutcome, crate::DeliveryError> {
        self.deliver_to_child_history(vm, limits, crate::DeliveryControl::default(), catalog)
    }

    /// Execute through the ordinary native delivery boundary, including its job queue
    /// and limits. The owner discards provisional state on a failed delivery.
    pub fn run_delivery(
        &self,
        vm: &mut Interp,
        limits: crate::DeliveryLimits,
    ) -> Result<crate::DeliveryOutcome, crate::DeliveryError> {
        let linked = self.linked(vm)?;
        vm.run_native_delivery(linked.into(), limits)
    }
}

/// Derive canonical closure metadata for already compiled code and symbols.
/// The loader independently verifies all the artifact's sections.
pub fn compiled_closure_metadata(code: &[u8], symbols: &[u8]) -> Result<Vec<u8>, Refusal> {
    let (count, mut budget) = compiler_symbol_count(code, symbols)?;
    closures::closure_metadata(code, count, &mut budget).map(|(metadata, _)| metadata)
}

/// Derive the profile-3 tables for the ordinary strict Script compiler output.
pub fn compiled_rooted_metadata(code: &[u8], symbols: &[u8]) -> Result<Vec<u8>, Refusal> {
    let (count, mut budget) = compiler_symbol_count(code, symbols)?;
    rooted::rooted_metadata(code, count, &mut budget)
}

/// Derive the root-driver entry, capture and handler records from compiler output.
pub fn compiled_root_driver_metadata(code: &[u8], symbols: &[u8]) -> Result<Vec<u8>, Refusal> {
    let (count, mut budget) = compiler_symbol_count(code, symbols)?;
    rooted::root_driver_metadata(code, count, &mut budget)
}

fn compiler_symbol_count(code: &[u8], symbols: &[u8]) -> Result<(usize, VerifierBudget), Refusal> {
    if code.len() > MAX_CODE_BYTES || symbols.len() > MAX_SYMBOL_BYTES {
        return Err(Refusal::Limit);
    }
    let mut budget = VerifierBudget::new(MAX_VERIFIER_WORK, MAX_VERIFIER_SCRATCH);
    let header = symbols.get(..2).ok_or(Refusal::Malformed)?;
    let count = usize::from(budget.read_u16(header, 0)?);
    let count = verify_closure_symbols(symbols, count, &mut budget)?;
    Ok((count, budget))
}

fn verify_closure_symbols(
    symbols: &[u8],
    count_with_reserved: usize,
    budget: &mut VerifierBudget,
) -> Result<usize, Refusal> {
    let count = count_with_reserved
        .checked_sub(1)
        .ok_or(Refusal::Malformed)?;
    if count > MAX_SYMBOLS {
        return Err(Refusal::Limit);
    }
    let mut rest = &symbols[2..];
    if count > rest.len() {
        return Err(Refusal::Malformed);
    }
    let mut names: Vec<&[u8]> = Vec::new();
    budget.scratch(count * size_of::<&[u8]>())?;
    names.try_reserve_exact(count).map_err(|_| Refusal::Limit)?;
    budget.scratch(names.capacity() * size_of::<&[u8]>())?;
    for _ in 0..count {
        let mut end = None;
        for (index, &byte) in rest.iter().enumerate() {
            budget.debit(Work::InputBytes, 1)?;
            if byte == 0 {
                end = Some(index);
                break;
            }
        }
        let end = end.ok_or(Refusal::Malformed)?;
        let (name, remaining) = rest.split_at(end);
        rest = &remaining[1..];
        budget.debit(Work::Record, 1)?;
        budget.debit(Work::InputBytes, name.len())?;
        if !SymbolName::is_canonical_cesu8(name) {
            return Err(Refusal::Malformed);
        }
        for prior in &names {
            budget.debit(Work::AbstractSlot, 1)?;
            if prior.len() != name.len() {
                continue;
            }
            let mut duplicate = true;
            for (old, new) in prior.iter().zip(name) {
                budget.debit(Work::InputBytes, 2)?;
                if old != new {
                    duplicate = false;
                    break;
                }
            }
            if duplicate {
                return Err(Refusal::Malformed);
            }
        }
        budget.debit(Work::AbstractSlot, 1)?;
        names.push(name);
    }
    if !rest.is_empty() {
        return Err(Refusal::Malformed);
    }
    Ok(count)
}

/// Digest the exact trusted-root Script source for the rooted delivery profile.
pub fn rooted_source_digest(source: &[u16]) -> Result<[u8; 32], Refusal> {
    digest_source(ROOTED_PROFILE, TRUSTED_SCRIPT_CONTEXT, source)
}

/// Digest the exact UTF-16 source of a trusted profile-4 input.
pub fn root_driver_source_digest(source: &[u16]) -> Result<[u8; 32], Refusal> {
    digest_source(ROOT_DRIVER_PROFILE, TRUSTED_SCRIPT_CONTEXT, source)
}

/// Digest an exact source binding for a child-mapped strict Script.
pub fn mapped_script_source_digest(source: &[u16]) -> Result<[u8; 32], Refusal> {
    digest_source(ROOTED_PROFILE, MAPPED_SCRIPT_CONTEXT, source)
}

/// Digest the exact trusted-root Script source for the closure profile.
pub fn closure_source_digest(source: &[u16]) -> Result<[u8; 32], Refusal> {
    digest_source(CLOSURE_PROFILE, TRUSTED_SCRIPT_CONTEXT, source)
}

/// Digest the exact UTF-16 units in their declared Script context.
pub fn source_digest(context: u16, source: &[u16]) -> Result<[u8; 32], Refusal> {
    digest_source(PROFILE, context, source)
}

fn digest_source(profile: u16, context: u16, source: &[u16]) -> Result<[u8; 32], Refusal> {
    if source.len() > MAX_SOURCE_UNITS {
        return Err(Refusal::Limit);
    }
    if !matches!(context, MAPPED_SCRIPT_CONTEXT | TRUSTED_SCRIPT_CONTEXT) {
        return Err(Refusal::Authority);
    }
    let mut hash = Sha256::new();
    hash.update(b"IH-AOT-TRIAL-SOURCE\0");
    hash.update(&profile.to_le_bytes());
    hash.update(&GOAL.to_le_bytes());
    hash.update(&context.to_le_bytes());
    hash.update(&(source.len() as u32).to_le_bytes());
    for unit in source {
        hash.update(&unit.to_le_bytes());
    }
    Ok(hash.finalize())
}

fn preflight_metadata(metadata: &[u8], budget: &mut VerifierBudget) -> Result<(), Refusal> {
    let counts = metadata.get(..8).ok_or(Refusal::Malformed)?;
    let entries = usize::from(budget.read_u16(counts, 0)?);
    let captures = usize::from(budget.read_u16(counts, 2)?);
    let handlers = usize::from(budget.read_u16(counts, 4)?);
    let suspends = usize::from(budget.read_u16(counts, 6)?);
    if entries > MAX_ENTRIES
        || [captures, handlers, suspends]
            .into_iter()
            .any(|n| n > MAX_DESCRIPTORS)
    {
        return Err(Refusal::Limit);
    }
    // Counts have bounded each product and their sum.
    let entries_end = 8 + entries * 20;
    if entries_end + captures * 8 + handlers * 20 + suspends * 20 != metadata.len() {
        return Err(Refusal::Malformed);
    }
    for entry in metadata[8..entries_end].chunks_exact(20) {
        // Count a row decoded during preflight even when only the three
        // frame fields are interpreted. Re-encoding a row is not decoding.
        budget.debit(Work::Record, 1)?;
        for offset in [10, 12, 14] {
            if budget.read_u16(entry, offset)? > MAX_FRAME_SLOTS {
                return Err(Refusal::Limit);
            }
        }
    }
    Ok(())
}

fn verify_literal_body(code: &[u8], budget: &mut VerifierBudget) -> Result<(u16, u16), Refusal> {
    use Opcode::{XS_CODE_BEGIN_STRICT, XS_CODE_INTEGER_1, XS_CODE_RETURN, XS_CODE_SET_RESULT};

    if code.len() != 6 {
        return Err(Refusal::Malformed);
    }
    // The fixed transfer proof has three instruction-to-instruction edges.
    // Entry and exit are control boundaries with no successor instruction.
    // The operand and result are abstract slots even though the proof can
    // eliminate their concrete backing storage for this instruction sequence.
    const TRANSFERS: [(usize, Opcode, usize); 4] = [
        (0, XS_CODE_BEGIN_STRICT, 0),
        (2, XS_CODE_INTEGER_1, 1),  // write operand
        (4, XS_CODE_SET_RESULT, 2), // read operand and write result
        (5, XS_CODE_RETURN, 1),     // read result
    ];
    for &(offset, opcode, slot_accesses) in &TRANSFERS {
        if offset != 0 {
            budget.debit(Work::Edge, 1)?;
        }
        budget.debit(Work::Instruction, 1)?;
        budget.debit(Work::InputBytes, 1)?;
        if Opcode::from_u8(code[offset]) != Some(opcode) {
            return Err(Refusal::Malformed);
        }
        match opcode {
            XS_CODE_BEGIN_STRICT => {
                budget.debit(Work::InputBytes, 1)?;
                if code[offset + 1] != 0 {
                    return Err(Refusal::Malformed);
                }
            }
            XS_CODE_INTEGER_1 => {
                budget.debit(Work::InputBytes, 1)?;
                // Every signed byte is a valid operand.
                let _integer = i8::from_le_bytes([code[offset + 1]]);
            }
            _ => {}
        }
        budget.debit(Work::AbstractSlot, slot_accesses)?;
    }
    Ok((0, 1))
}

fn literal_metadata(code_len: u32, locals: u16, max_operands: u16) -> [u8; 28] {
    let mut metadata = [0; 28];
    metadata[0..2].copy_from_slice(&1u16.to_le_bytes());
    metadata[12..16].copy_from_slice(&code_len.to_le_bytes());
    metadata[16..18].copy_from_slice(&u16::MAX.to_le_bytes());
    metadata[18..20].copy_from_slice(&locals.to_le_bytes());
    metadata[22..24].copy_from_slice(&max_operands.to_le_bytes());
    metadata
}

#[cfg(test)]
mod tests {
    use super::*;

    // 64-byte header, six code bytes, two symbol bytes and 28 metadata bytes.
    // The digest is opaque during verification, so a zero digest suffices.
    fn literal() -> [u8; 100] {
        let mut wire = [0; 100];
        wire[..8].copy_from_slice(b"IHAOT001");
        wire[8] = 1;
        wire[10] = 1;
        wire[12] = 1;
        wire[20] = 6;
        wire[24] = 2;
        wire[28] = 28;
        wire[64..72].copy_from_slice(&[12, 0, 114, 1, 187, 169, 1, 0]);
        wire[72] = 1;
        wire[84] = 6;
        wire[88..90].fill(255);
        wire[94] = 1;
        wire
    }

    // 32 header fields + 2 symbol count + 8 table counts + 6 frame fields
    // + 2 symbol comparison + 6 code + 28 table comparison + 32 digest copy
    // + 100 hash. One entry row, four instructions, three fallthrough edges,
    // and four accesses to operand/result slots complete the work denominator.
    const EXACT: VerificationUsage = VerificationUsage {
        input_bytes_examined: 216,
        decoded_records: 1,
        instructions: 4,
        traversed_edges: 3,
        abstract_slot_accesses: 4,
        work: 228,
        // 96 bytes of hash arrays, an aligned usize/u64 pair, and
        // 72 padding + 8 length + 64 chunk + 256 schedule.
        peak_scratch: if size_of::<usize>() == 8 {
            512
        } else {
            HASH_SCRATCH
        },
    };

    #[test]
    fn exact_limits_and_fresh_reverification() {
        let wire = literal();
        for _ in 0..2 {
            let (literal, usage) =
                VerifiedLiteral::verify_with_limits(&wire, 228, EXACT.peak_scratch)
                    .expect("fits the hand-counted limits");
            assert_eq!(usage, EXACT);
            assert_eq!(literal.code.as_ptr(), wire[64..].as_ptr());
            assert!(matches!(
                VerifiedLiteral::verify_with_limits(&wire, 227, EXACT.peak_scratch),
                Err(Refusal::Limit)
            ));
            assert!(matches!(
                VerifiedLiteral::verify_with_limits(&wire, 228, EXACT.peak_scratch - 1),
                Err(Refusal::Limit)
            ));
        }
    }

    #[test]
    fn repeated_byte_charge_precedes_last_metadata_comparison() {
        let mut wire = literal();
        wire[99] = 1;
        // The failing comparison needs 84 bytes examined and 12 non-byte
        // units. A first-pass-only counter would miss this one-short refusal.
        let mut exact = VerifierBudget::new(96, EXACT.peak_scratch);
        assert!(matches!(
            VerifiedLiteral::verify_metered(&wire, &mut exact),
            Err(Refusal::Malformed)
        ));
        assert_eq!(exact.usage.input_bytes_examined, 84);
        assert_eq!(exact.usage.work, 96);
        assert_eq!(exact.usage.peak_scratch, 28);
        assert!(matches!(
            VerifiedLiteral::verify_with_limits(&wire, 95, EXACT.peak_scratch),
            Err(Refusal::Limit)
        ));
    }

    #[test]
    fn closure_authority_and_dispatch_bound_after_prior_execution() {
        let source = [b'1' as u16, b';' as u16];
        let mut wire = literal();
        wire[10..12].copy_from_slice(&CLOSURE_PROFILE.to_le_bytes());
        wire[32..64].copy_from_slice(&closure_source_digest(&source).unwrap());
        assert!(matches!(
            VerifiedLiteral::verify(&wire),
            Err(Refusal::Incompatible)
        ));
        assert!(matches!(
            VerifiedClosureScript::verify(&literal()),
            Err(Refusal::Incompatible)
        ));
        let (artifact, usage) =
            VerifiedClosureScript::verify_with_limits(&wire, usize::MAX, usize::MAX).unwrap();
        assert!(matches!(
            VerifiedClosureScript::verify_with_limits(&wire, usage.work - 1, usage.peak_scratch),
            Err(Refusal::Limit)
        ));
        assert!(matches!(
            VerifiedClosureScript::verify_with_limits(&wire, usage.work, usage.peak_scratch - 1),
            Err(Refusal::Limit)
        ));
        let mut binding = SourceBinding {
            artifact_id: *artifact.artifact_id(),
            context: TRUSTED_SCRIPT_CONTEXT,
            entry: 0,
            source: &source,
        };
        let admitted = artifact.authorize_root(&binding, &source).unwrap();
        assert!(matches!(
            artifact.authorize_root(&binding, &[0xd800]),
            Err(Refusal::Authority)
        ));
        binding.context = MAPPED_SCRIPT_CONTEXT;
        assert!(matches!(
            artifact.authorize_root(&binding, &source),
            Err(Refusal::Authority)
        ));
        binding.context = TRUSTED_SCRIPT_CONTEXT;
        binding.entry = 1;
        assert!(matches!(
            artifact.authorize_root(&binding, &source),
            Err(Refusal::Authority)
        ));
        binding.entry = 0;
        binding.artifact_id[0] ^= 1;
        assert!(matches!(
            artifact.authorize_root(&binding, &source),
            Err(Refusal::Authority)
        ));

        let mut vm = Interp::new();
        assert!(vm.run_bounded(&wire[64..70], 5).completed);
        let outcome = admitted.run(&mut vm).unwrap();
        assert!(outcome.completed, "{:?}", outcome.halt);
        assert_eq!(outcome.dispatched_this_run, 4);
        assert_eq!(outcome.result, "1");
    }

    #[test]
    fn closure_symbol_duplicates_and_noncanonical_code_units_refuse() {
        let code = &[12, 0, 114, 1, 187, 169];
        let canonical = &[3, 0, 0xc0, 0x80, 0, 0xed, 0xa0, 0x80, 0];
        assert!(compiled_closure_metadata(code, canonical).is_ok());
        for invalid in [
            &[0, 0][..],
            &[3, 0, b'x', 0, b'x', 0],
            &[2, 0, 0xc1, 0x81, 0],
            &[2, 0, 0xf0, 0x9f, 0x98, 0x80, 0],
            &[1, 0, 0],
        ] {
            assert_eq!(
                compiled_closure_metadata(code, invalid),
                Err(Refusal::Malformed)
            );
        }
    }

    #[test]
    fn oversized_and_overflow_controls() {
        let oversized = vec![0; MAX_ARTIFACT_BYTES + 1];
        let mut budget = VerifierBudget::new(usize::MAX, usize::MAX);
        assert_eq!(budget.work_limit, 1_048_576);
        assert_eq!(budget.scratch_limit, 8_388_608);
        assert!(matches!(
            VerifiedLiteral::verify_metered(&oversized, &mut budget),
            Err(Refusal::Limit)
        ));
        assert_eq!(budget.usage, VerificationUsage::default());
        assert_eq!(budget.debit(Work::InputBytes, 1), Ok(()));
        assert_eq!(
            budget.debit(Work::InputBytes, usize::MAX),
            Err(Refusal::Limit)
        );
        assert_eq!(budget.usage.work, 1);
    }
}
