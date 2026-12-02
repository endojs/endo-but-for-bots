//! The first strict-core-v1 artifact slice: a single decimal digit Script.

mod sha256;

use std::{collections::BTreeMap, fmt};

use crate::syntax::{classify_script, ParseStatus};

pub(crate) use sha256::sha256;

const MAGIC: &[u8; 8] = b"PIGIRON\0";
const VERSION: u16 = 1;
const PROFILE: u16 = 1;
const GOAL: u16 = 1;
const HEADER_SIZE: usize = 56;
const BODY_SIZE: u32 = 63;
const ARTIFACT_SIZE: usize = HEADER_SIZE + BODY_SIZE as usize;
const MAX_SOURCE_UNITS: usize = 262_144;
const MAX_ARTIFACT_BYTES: usize = 1_048_576;
const SOURCE_DIGEST_OFFSET: usize = 24;
const CONST_OPCODE: u8 = 0x01;
const RETURN_SCRIPT_OPCODE: u8 = 0x02;
const NUMBER_TAG: u8 = 0x01;
const CONST_CODE_OFFSET: u32 = 0;
const RETURN_CODE_OFFSET: u32 = 5;

pub const FUEL_SCHEDULE: &str = "pigiron-fuel-1-1-1";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CompileError {
    SyntaxError,
    UnsupportedProfileFeature,
    SourceLimit,
}

impl fmt::Display for CompileError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::SyntaxError => "syntax-error",
            Self::UnsupportedProfileFeature => "unsupported-profile-feature",
            Self::SourceLimit => "source-limit",
        })
    }
}

impl std::error::Error for CompileError {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VerifyError {
    ArtifactLimit,
    Length,
    Magic,
    IncompatibleVersion,
    IncompatibleProfile,
    IncompatibleGoal,
    RequiredFeatures,
    ReservedHeader,
    SectionLength,
    Constant,
    Function,
    Imports,
    Code,
}

impl fmt::Display for VerifyError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "literal artifact verification failed: {self:?}")
    }
}

impl std::error::Error for VerifyError {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AdmissionError {
    UngrantedSource,
    SourceDigestMismatch,
    ArtifactIdentityMismatch,
}

impl fmt::Display for AdmissionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "literal source admission failed: {self:?}")
    }
}

impl std::error::Error for AdmissionError {}

fn literal_digit(source: &str) -> Option<u8> {
    match source.as_bytes() {
        [digit @ b'0'..=b'9', b';'] => Some(*digit),
        _ => None,
    }
}

fn source_digest(digit: u8) -> [u8; 32] {
    const DOMAIN: &[u8; 18] = b"pigiron-source-v1\0";
    let mut input = [0; 30];
    input[..18].copy_from_slice(DOMAIN);
    input[18..20].copy_from_slice(&PROFILE.to_le_bytes());
    input[20..22].copy_from_slice(&GOAL.to_le_bytes());
    input[22..26].copy_from_slice(&2_u32.to_le_bytes());
    // The two admitted source characters are ASCII encoded as exact UTF-16LE code units.
    input[26..28].copy_from_slice(&u16::from(digit).to_le_bytes());
    input[28..30].copy_from_slice(&u16::from(b';').to_le_bytes());
    sha256(&input)
}

fn function_payload() -> [u8; 24] {
    let mut payload = [0; 24];
    payload[..4].copy_from_slice(&1_u32.to_le_bytes());
    payload[8..12].copy_from_slice(&6_u32.to_le_bytes());
    payload[18..20].copy_from_slice(&1_u16.to_le_bytes());
    payload
}

fn code_payload() -> [u8; 6] {
    // CONST followed by the four-byte constant index zero, then RETURN_SCRIPT.
    [CONST_OPCODE, 0, 0, 0, 0, RETURN_SCRIPT_OPCODE]
}

fn append_section(bytes: &mut Vec<u8>, section: &[u8]) {
    bytes.extend_from_slice(&(section.len() as u32).to_le_bytes());
    bytes.extend_from_slice(section);
}

/// Compile exactly one ASCII digit immediately followed by a semicolon.
// req: AOT-LOWERING-1
// req: AOT-FORMAT-1
// req: LANG-PROFILE-1
pub fn compile_literal(source: &str) -> Result<Vec<u8>, CompileError> {
    compile_literal_with_binding(source).map(|(bytes, _)| bytes)
}

/// Compile and establish the source-to-artifact mapping at the trusted compiler boundary.
pub fn compile_literal_with_binding(
    source: &str,
) -> Result<(Vec<u8>, TrustedLiteralBinding), CompileError> {
    let digit = literal_digit(source).ok_or_else(|| {
        if source.len() > MAX_SOURCE_UNITS
            && source.encode_utf16().take(MAX_SOURCE_UNITS + 1).count() > MAX_SOURCE_UNITS
        {
            CompileError::SourceLimit
        } else if classify_script(source) == ParseStatus::SyntaxError {
            CompileError::SyntaxError
        } else {
            CompileError::UnsupportedProfileFeature
        }
    })?;
    let digest = source_digest(digit);
    let mut artifact = Vec::with_capacity(ARTIFACT_SIZE);
    artifact.extend_from_slice(MAGIC);
    artifact.extend_from_slice(&VERSION.to_le_bytes());
    artifact.extend_from_slice(&PROFILE.to_le_bytes());
    artifact.extend_from_slice(&GOAL.to_le_bytes());
    artifact.extend_from_slice(&0_u16.to_le_bytes());
    artifact.extend_from_slice(&0_u32.to_le_bytes());
    artifact.extend_from_slice(&BODY_SIZE.to_le_bytes());
    artifact.extend_from_slice(&digest);

    let mut constant = [0; 13];
    constant[..4].copy_from_slice(&1_u32.to_le_bytes());
    constant[4] = NUMBER_TAG;
    constant[5..].copy_from_slice(&f64::from(digit - b'0').to_le_bytes());
    append_section(&mut artifact, &constant);
    append_section(&mut artifact, &function_payload());
    append_section(&mut artifact, &[0; 4]);
    append_section(&mut artifact, &code_payload());

    let binding = TrustedLiteralBinding {
        digit,
        source_digest: digest,
        artifact_digest: sha256(&artifact),
    };
    Ok((artifact, binding))
}

/// An immutable, verified Script entry. Only the verifier can construct it.
#[derive(Clone, Debug)]
pub struct VerifiedLiteral {
    bytes: [u8; ARTIFACT_SIZE],
    source_digest: [u8; 32],
    artifact_digest: [u8; 32],
    number: f64,
}

impl VerifiedLiteral {
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn source_digest(&self) -> [u8; 32] {
        self.source_digest
    }

    pub fn artifact_identity(&self) -> String {
        let mut identity = String::with_capacity(64);
        for byte in self.artifact_digest {
            use fmt::Write as _;
            write!(identity, "{byte:02x}").expect("writing to a String cannot fail");
        }
        identity
    }

    /// Execute already verified code through the direct artifact entry point.
    pub fn execute(&self, budget: u64) -> Execution {
        execute_literal(self, budget)
    }
}

/// Verify the entire artifact against the bounded literal-slice grammar.
// req: AOT-FORMAT-1
// req: AOT-VERIFY-1
// req: AOT-GATES-1
pub fn verify_literal(bytes: &[u8]) -> Result<VerifiedLiteral, VerifyError> {
    if bytes.len() > MAX_ARTIFACT_BYTES {
        return Err(VerifyError::ArtifactLimit);
    }
    let bytes: &[u8; ARTIFACT_SIZE] = bytes.try_into().map_err(|_| VerifyError::Length)?;
    if &bytes[..8] != MAGIC {
        return Err(VerifyError::Magic);
    }
    if bytes[8..10] != VERSION.to_le_bytes() {
        return Err(VerifyError::IncompatibleVersion);
    }
    if bytes[10..12] != PROFILE.to_le_bytes() {
        return Err(VerifyError::IncompatibleProfile);
    }
    if bytes[12..14] != GOAL.to_le_bytes() {
        return Err(VerifyError::IncompatibleGoal);
    }
    if bytes[14..16] != [0; 2] {
        return Err(VerifyError::ReservedHeader);
    }
    if bytes[16..20] != [0; 4] {
        return Err(VerifyError::RequiredFeatures);
    }
    if bytes[20..24] != BODY_SIZE.to_le_bytes() {
        return Err(VerifyError::Length);
    }

    // Establish every fixed section boundary before reading any section records.
    if bytes[56..60] != 13_u32.to_le_bytes()
        || bytes[73..77] != 24_u32.to_le_bytes()
        || bytes[101..105] != 4_u32.to_le_bytes()
        || bytes[109..113] != 6_u32.to_le_bytes()
    {
        return Err(VerifyError::SectionLength);
    }
    if bytes[60..64] != 1_u32.to_le_bytes() || bytes[64] != NUMBER_TAG {
        return Err(VerifyError::Constant);
    }
    let number_bytes = &bytes[65..73];
    let number = (0..=9)
        .map(f64::from)
        .find(|number| number.to_le_bytes() == number_bytes)
        .ok_or(VerifyError::Constant)?;
    if bytes[77..101] != function_payload() {
        return Err(VerifyError::Function);
    }
    if bytes[105..109] != [0; 4] {
        return Err(VerifyError::Imports);
    }
    // The only valid control-flow graph pushes slot zero's Number on the empty
    // stack, then pops it and returns. The exact instruction match proves a peak of one.
    if bytes[113..] != code_payload() {
        return Err(VerifyError::Code);
    }
    let mut digest = [0; 32];
    digest.copy_from_slice(&bytes[SOURCE_DIGEST_OFFSET..HEADER_SIZE]);

    Ok(VerifiedLiteral {
        bytes: *bytes,
        source_digest: digest,
        artifact_digest: sha256(bytes),
        number,
    })
}

/// A compiler-established binding. Its fields are private to the trusted compiler boundary.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TrustedLiteralBinding {
    digit: u8,
    source_digest: [u8; 32],
    artifact_digest: [u8; 32],
}

/// Host-owned source grants for one compartment.
#[derive(Default)]
pub struct LiteralAdmission {
    grants: BTreeMap<[u8; 2], TrustedLiteralBinding>,
}

impl LiteralAdmission {
    /// Grant a compiler-established binding to this compartment.
    pub fn grant(&mut self, binding: &TrustedLiteralBinding) {
        self.grants.insert([binding.digit, b';'], binding.clone());
    }

    /// Check the exact source, fixed compilation context and verified identity.
    // req: AOT-EXECUTION-1
    // req: AOT-GATES-1
    pub fn admit(&self, source: &str, program: &VerifiedLiteral) -> Result<(), AdmissionError> {
        let binding = self
            .grants
            .get(source.as_bytes())
            .ok_or(AdmissionError::UngrantedSource)?;
        let digest = source_digest(binding.digit);
        if digest != binding.source_digest || digest != program.source_digest {
            return Err(AdmissionError::SourceDigestMismatch);
        }
        if program.artifact_digest != binding.artifact_digest {
            return Err(AdmissionError::ArtifactIdentityMismatch);
        }
        Ok(())
    }

    pub fn execute(
        &self,
        source: &str,
        program: &VerifiedLiteral,
        budget: u64,
    ) -> Result<Execution, AdmissionError> {
        self.admit(source, program)?;
        Ok(program.execute(budget))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DebitPhase {
    Instruction,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DebitResult {
    Charged,
    Exhausted,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Debit {
    pub offset: u32,
    pub phase: DebitPhase,
    pub requested: u64,
    pub before: u64,
    pub after: u64,
    pub result: DebitResult,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ExecutionOutcome {
    Normal(f64),
    FuelExhausted { offset: u32 },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Execution {
    pub schedule: &'static str,
    pub initial_budget: u64,
    pub remaining: u64,
    pub consumed: u64,
    pub trace: Vec<Debit>,
    pub outcome: ExecutionOutcome,
}

fn debit_instruction(trace: &mut Vec<Debit>, remaining: &mut u64, offset: u32) -> bool {
    let before = *remaining;
    let result = if pigiron_fuel_balance::debit(remaining, 1) {
        DebitResult::Charged
    } else {
        DebitResult::Exhausted
    };
    trace.push(Debit {
        offset,
        phase: DebitPhase::Instruction,
        requested: 1,
        before,
        after: *remaining,
        result,
    });
    result == DebitResult::Charged
}

/// Execute the two verified instructions, debiting before their operand semantics.
// req: AOT-EXECUTION-1
// req: METER-SCHEDULE-1
// req: METER-RESOURCE-1
// req: METER-BOUNDARY-1
// req: METER-HOST-1
pub fn execute_literal(program: &VerifiedLiteral, budget: u64) -> Execution {
    let mut trace = Vec::with_capacity(2);
    let mut remaining = budget;
    let outcome = if debit_instruction(&mut trace, &mut remaining, CONST_CODE_OFFSET) {
        let operand = program.number;
        if debit_instruction(&mut trace, &mut remaining, RETURN_CODE_OFFSET) {
            ExecutionOutcome::Normal(operand)
        } else {
            ExecutionOutcome::FuelExhausted {
                offset: RETURN_CODE_OFFSET,
            }
        }
    } else {
        ExecutionOutcome::FuelExhausted {
            offset: CONST_CODE_OFFSET,
        }
    };
    Execution {
        schedule: FUEL_SCHEDULE,
        initial_budget: budget,
        remaining,
        consumed: budget - remaining,
        trace,
        outcome,
    }
}
