//! Portable AOT compiler output, structural verification and persistent compartment grants.
//! See spec/registries/script-wire.md.
mod flow;
mod instructions;

use crate::artifact::sha256;
use crate::compiler::{compile_script, CompileError, Function, ScriptProgram};
use crate::store::{Change, PointKey, Space, StoreError, StoreGroup};
use instructions::{collect_constants, decode_code, encode_code};
use std::collections::BTreeMap;

const MAX_BYTES: usize = 1 << 20;
const MAX_OPS: usize = 65536;
const MAX_CONSTANTS: usize = 8192;
const MAGIC: &[u8] = b"PIGIRON\0";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WireError {
    Format,
    Incompatible,
    Bounds,
    ControlFlow,
    Noncanonical,
}

#[derive(Debug)]
pub enum ProgramError {
    Compile(CompileError),
    Wire(WireError),
    Store(StoreError),
    Ungranted,
    MissingCode,
}

impl From<WireError> for ProgramError {
    fn from(e: WireError) -> Self {
        Self::Wire(e)
    }
}
impl From<StoreError> for ProgramError {
    fn from(e: StoreError) -> Self {
        Self::Store(e)
    }
}

struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], WireError> {
        let (head, tail) = self.0.split_at_checked(n).ok_or(WireError::Format)?;
        self.0 = tail;
        Ok(head)
    }
    fn byte(&mut self) -> Result<u8, WireError> {
        Ok(self.take(1)?[0])
    }
    fn u32(&mut self) -> Result<u32, WireError> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn u16(&mut self) -> Result<u16, WireError> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }
    fn section(&mut self) -> Result<Reader<'a>, WireError> {
        let len = self.u32()? as usize;
        Ok(Reader(self.take(len)?))
    }
    fn end(self) -> Result<(), WireError> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(WireError::Format)
        }
    }
}

fn count(output: &mut Vec<u8>, n: usize) {
    output.extend_from_slice(&(n as u32).to_le_bytes());
}
fn section(output: &mut Vec<u8>, bytes: &[u8]) {
    count(output, bytes.len());
    output.extend_from_slice(bytes);
}

fn source_digest(source: &str) -> Result<[u8; 32], WireError> {
    let n = source.encode_utf16().take(262145).count();
    if n > 262144 {
        return Err(WireError::Bounds);
    }
    let mut bytes = b"pigiron-source-v1\0".to_vec();
    bytes.extend_from_slice(&[1, 0, 1, 0]);
    count(&mut bytes, n);
    for unit in source.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes())
    }
    Ok(sha256(&bytes))
}

/// Immutable compiler-established source to bytecode binding. Installing one is a host power.
pub struct CompiledArtifact {
    bytes: Vec<u8>,
    source: [u8; 32],
    identity: [u8; 32],
}
impl CompiledArtifact {
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
    pub fn identity(&self) -> [u8; 32] {
        self.identity
    }
}

/// req: AOT-LOWERING-1, AOT-FORMAT-1, AOT-VERIFY-1
pub fn compile_artifact(source: &str) -> Result<CompiledArtifact, ProgramError> {
    let program = compile_script(source).map_err(ProgramError::Compile)?;
    let source = source_digest(source)?;
    let bytes = encode(&program, &source)?;
    let identity = sha256(&bytes);
    Ok(CompiledArtifact {
        bytes,
        source,
        identity,
    })
}

fn encode(program: &ScriptProgram, source: &[u8; 32]) -> Result<Vec<u8>, WireError> {
    let bodies = std::iter::once((&[][..], program.ops())).chain(
        program
            .functions()
            .iter()
            .map(|f| (f.parameters.as_slice(), f.ops.as_slice())),
    );
    let entries = 1 + program.functions().len();
    if entries > 1024 {
        return Err(WireError::Bounds);
    }
    let mut keys = std::collections::BTreeSet::new();
    let mut op_total = 0;
    for (params, ops) in bodies.clone() {
        if params.len() > 1024 {
            return Err(WireError::Bounds);
        }
        keys.extend(
            params
                .iter()
                .map(|p| instructions::text_key(p.encode_utf16())),
        );
        keys.extend(collect_constants(ops)?);
        op_total += ops.len();
        if keys.len() > MAX_CONSTANTS || op_total > MAX_OPS {
            return Err(WireError::Bounds);
        }
    }
    let mut constants = Vec::new();
    count(&mut constants, keys.len());
    let mut indexes = BTreeMap::new();
    for (i, k) in keys.into_iter().enumerate() {
        constants.extend_from_slice(&k);
        indexes.insert(k, i as u32);
    }
    let mut functions = Vec::new();
    count(&mut functions, entries);
    let mut code = Vec::new();
    for (index, (params, ops)) in bodies.enumerate() {
        let depth = flow::verify(ops, index, entries - 1)?;
        let body = encode_code(ops, &indexes)?;
        count(&mut functions, code.len());
        count(&mut functions, body.len());
        functions.extend_from_slice(&(params.len() as u16).to_le_bytes());
        functions.extend_from_slice(&[0; 4]);
        functions.extend_from_slice(&depth.to_le_bytes());
        functions.extend_from_slice(&[0; 4]);
        for p in params {
            functions.extend_from_slice(
                &indexes[&instructions::text_key(p.encode_utf16())].to_le_bytes(),
            );
        }
        code.extend_from_slice(&body);
    }
    let mut body = Vec::new();
    for field in [&constants[..], &functions[..], &[0; 4], &code[..]] {
        section(&mut body, field);
    }
    if body.len() + 56 > MAX_BYTES {
        return Err(WireError::Bounds);
    }
    let mut out = MAGIC.to_vec();
    out.extend_from_slice(&[1, 0, 1, 0, 1, 0, 0, 0, 1, 0, 0, 0]);
    count(&mut out, body.len());
    out.extend_from_slice(source);
    out.extend_from_slice(&body);
    Ok(out)
}

/// req: AOT-EXECUTION-1, AOT-VERIFY-1. An arbitrary header can never establish an admission.
pub fn load_artifact(bytes: &[u8]) -> Result<ScriptProgram, WireError> {
    if bytes.len() > MAX_BYTES {
        return Err(WireError::Bounds);
    }
    let mut r = Reader(bytes);
    if r.take(8)? != MAGIC || r.take(12)? != [1, 0, 1, 0, 1, 0, 0, 0, 1, 0, 0, 0] {
        return Err(WireError::Incompatible);
    }
    let body = r.u32()? as usize;
    let source: &[u8; 32] = r.take(32)?.try_into().unwrap();
    if r.0.len() != body {
        return Err(WireError::Format);
    }
    let mut constants = r.section()?;
    let n = constants.u32()? as usize;
    if n > MAX_CONSTANTS {
        return Err(WireError::Bounds);
    }
    let mut table = Vec::new();
    for _ in 0..n {
        let initial = constants.0;
        match constants.byte()? {
            1 => {
                constants.take(8)?;
            }
            2 => {
                let n = constants.u32()? as usize;
                constants.take(n.checked_mul(2).ok_or(WireError::Bounds)?)?;
            }
            _ => return Err(WireError::Format),
        }
        table.push(&initial[..initial.len() - constants.0.len()]);
    }
    constants.end()?;
    let mut f = r.section()?;
    let entries = f.u32()? as usize;
    if !(1..=1024).contains(&entries) {
        return Err(WireError::Bounds);
    }
    let mut remaining = MAX_BYTES;
    let mut ranges = Vec::new();
    let mut offset = 0usize;
    for id in 0..entries {
        if f.u32()? as usize != offset {
            return Err(WireError::Format);
        }
        let len = f.u32()? as usize;
        let end = offset.checked_add(len).ok_or(WireError::Bounds)?;
        let arity = f.u16()? as usize;
        if len == 0 || arity > 1024 || (id == 0 && arity != 0) || f.take(4)? != [0; 4] {
            return Err(WireError::Format);
        }
        let depth = f.u16()?;
        if f.take(4)? != [0; 4] {
            return Err(WireError::Format);
        }
        let mut parameters = Vec::new();
        let mut names = std::collections::BTreeSet::new();
        for _ in 0..arity {
            let key = table.get(f.u32()? as usize).ok_or(WireError::Format)?;
            let name = instructions::read_name(key, &mut remaining)?;
            if !names.insert(name.clone()) {
                return Err(WireError::Format);
            }
            parameters.push(name);
        }
        ranges.push((offset..end, parameters, depth));
        offset = end;
    }
    f.end()?;
    if r.section()?.0 != [0; 4] {
        return Err(WireError::Format);
    }
    let code = r.section()?.0;
    r.end()?;
    if code.len() != offset {
        return Err(WireError::Format);
    }
    let mut script = Vec::new();
    let mut functions = Vec::new();
    let mut total = 0;
    for (index, (range, parameters, depth)) in ranges.into_iter().enumerate() {
        let ops = decode_code(&code[range], &table, &mut remaining)?;
        total += ops.len();
        if total > MAX_OPS {
            return Err(WireError::Bounds);
        }
        if flow::verify(&ops, index, entries - 1)? != depth {
            return Err(WireError::ControlFlow);
        }
        if index == 0 {
            script = ops
        } else {
            functions.push(Function { parameters, ops });
        }
    }
    let program = ScriptProgram::from_verified_parts(script, functions);
    if encode(&program, source)? != bytes {
        return Err(WireError::Noncanonical);
    }
    Ok(program.with_identity(sha256(bytes)))
}

fn grant_key(compartment: u64, source: &[u8; 32]) -> PointKey {
    let mut key = b"admit:".to_vec();
    key.extend_from_slice(&compartment.to_be_bytes());
    key.extend_from_slice(source);
    PointKey {
        space: Space::Execution,
        key,
    }
}

fn code_key(identity: &[u8; 32]) -> PointKey {
    PointKey {
        space: Space::Code,
        key: identity.to_vec(),
    }
}

/// Install at a trusted administrative safe point with no active delivery.
pub fn install(
    group: &mut impl StoreGroup,
    compartment: u64,
    artifact: &CompiledArtifact,
) -> Result<(), StoreError> {
    group.stage_group(&[
        Change::Put(code_key(&artifact.identity), artifact.bytes.clone()),
        Change::Put(
            grant_key(compartment, &artifact.source),
            artifact.identity.to_vec(),
        ),
    ])
}

/// Resolve the authentic compiler binding, then verify its exact code on a cold load.
pub fn resolve(
    group: &mut impl StoreGroup,
    compartment: u64,
    source: &str,
) -> Result<ScriptProgram, ProgramError> {
    let digest = source_digest(source)?;
    let id = group
        .read(&[grant_key(compartment, &digest)])?
        .pop()
        .flatten()
        .ok_or(ProgramError::Ungranted)?;
    let id: [u8; 32] = id.try_into().map_err(|_| ProgramError::MissingCode)?;
    let code = group
        .read(&[code_key(&id)])?
        .pop()
        .flatten()
        .ok_or(ProgramError::MissingCode)?;
    if code.get(24..56) != Some(&digest[..]) || sha256(&code) != id {
        return Err(ProgramError::MissingCode);
    }
    Ok(load_artifact(&code)?)
}

/// Recover verified executable code for an existing durable closure.
pub(crate) fn resolve_identity(
    group: &mut impl StoreGroup,
    id: &[u8; 32],
) -> Result<ScriptProgram, ProgramError> {
    let code = group
        .read(&[code_key(id)])?
        .pop()
        .flatten()
        .ok_or(ProgramError::MissingCode)?;
    if sha256(&code) != *id {
        return Err(ProgramError::MissingCode);
    }
    Ok(load_artifact(&code)?)
}
