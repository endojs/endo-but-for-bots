//! Trusted Script source lowering for the current guest execution milestone.

mod lexer;
mod parser;

use std::collections::BTreeMap;

use lexer::Lexer;
use parser::Parser;

pub const MAX_SOURCE_BYTES: usize = 65_536;

/// The Script artifact profile determines the instruction set and work schedule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScriptProfile {
    Core,
    Promise,
    Async,
}

impl ScriptProfile {
    pub const fn has_promises(self) -> bool {
        matches!(self, Self::Promise | Self::Async)
    }

    pub const fn schedule(self) -> &'static str {
        match self {
            Self::Core => "pigiron-script-work-1",
            Self::Promise => "pigiron-script-work-2",
            Self::Async => "pigiron-script-work-3",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum CompileError {
    Syntax,
    Unsupported,
    SourceLimit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unary {
    Not,
    Plus,
    Minus,
    Void,
    Typeof,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Binary {
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    StrictEqual,
    StrictNotEqual,
    Equal,
    NotEqual,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    pub name: String,
    pub mutable: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    Undefined,
    Null,
    Bool(bool),
    Number(f64),
    String(Vec<u16>),
    This,
    EnterScope(Vec<Binding>),
    LeaveScope,
    Load(String),
    ResolveTypeof(String),
    Initialize(String),
    Store(String),
    Object,
    Array(u32),
    Key,
    Get,
    Set,
    Delete,
    Define(Vec<u16>),
    Dup,
    Dup2,
    Pop,
    Unary(Unary),
    Binary(Binary),
    Jump(u32),
    JumpIfFalse(u32),
    JumpIfTrue(u32),
    Call(u32),
    Construct(u32),
    PushCompletion,
    MergeCompletion,
    ResetCompletion,
    SetCompletion,
    ReturnScript,
    MakeFunction(u32),
    DeclareGlobalFunction(String),
    ReturnFunction,
    Throw,
    Await,
}

/// A guest function body with its compiled strict parameter names.
#[derive(Clone, Debug, PartialEq)]
pub struct Function {
    /// The profile 3 display name in JavaScript string code units.
    pub name: Vec<u16>,
    pub parameters: Vec<String>,
    pub is_async: bool,
    pub ops: Vec<Op>,
}

/// Verified layout of an activation suspended just after consuming Await's operand.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AwaitSite {
    pub op_index: usize,
    pub byte_offset: u32,
    pub operand_count: usize,
    pub saved_completion_count: usize,
    /// Local EnterScope instruction indexes, ordered outermost to innermost.
    pub scope_entries: Vec<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Suspension {
    pub(crate) op_index: usize,
    pub(crate) byte_offset: u32,
    pub(crate) operand_count: usize,
    pub(crate) saved_completion_count: usize,
    pub(crate) scope: Option<usize>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct SuspensionMap {
    pub(crate) sites: Vec<Suspension>,
    pub(crate) scope_parents: BTreeMap<usize, Option<usize>>,
}

impl SuspensionMap {
    fn materialize(&self, index: usize) -> AwaitSite {
        let site = &self.sites[index];
        let mut scope = site.scope;
        let mut scope_entries = Vec::new();
        while let Some(entry) = scope {
            scope_entries.push(entry);
            scope = self.scope_parents[&entry];
        }
        scope_entries.reverse();
        AwaitSite {
            op_index: site.op_index,
            byte_offset: site.byte_offset,
            operand_count: site.operand_count,
            saved_completion_count: site.saved_completion_count,
            scope_entries,
        }
    }
}

/// Script instructions and their artifact-local function bodies.
#[derive(Clone, Debug, PartialEq)]
pub struct ScriptProgram {
    ops: Vec<Op>,
    functions: Vec<Function>,
    identity: Option<[u8; 32]>,
    profile: ScriptProfile,
    suspensions: BTreeMap<usize, SuspensionMap>,
}

impl ScriptProgram {
    pub(crate) fn from_verified_parts(
        ops: Vec<Op>,
        functions: Vec<Function>,
        profile: ScriptProfile,
        suspensions: BTreeMap<usize, SuspensionMap>,
    ) -> Self {
        Self {
            ops,
            functions,
            identity: None,
            profile,
            suspensions,
        }
    }

    pub(crate) fn with_identity(mut self, identity: [u8; 32]) -> Self {
        self.identity = Some(identity);
        self
    }

    pub fn identity(&self) -> Option<[u8; 32]> {
        self.identity
    }

    pub fn profile(&self) -> ScriptProfile {
        self.profile
    }

    pub fn functions(&self) -> &[Function] {
        &self.functions
    }

    /// Find a suspension in a verified artifact by its one-based function index and
    /// instruction index.
    pub fn await_site(&self, function: usize, op_index: usize) -> Option<AwaitSite> {
        let suspensions = self.suspensions.get(&function)?;
        let index = suspensions
            .sites
            .binary_search_by_key(&op_index, |site| site.op_index)
            .ok()?;
        Some(suspensions.materialize(index))
    }

    /// Find a suspension in a verified artifact by its function-relative wire offset.
    pub fn await_site_at_offset(&self, function: usize, byte_offset: u32) -> Option<AwaitSite> {
        let suspensions = self.suspensions.get(&function)?;
        let index = suspensions
            .sites
            .binary_search_by_key(&byte_offset, |site| site.byte_offset)
            .ok()?;
        Some(suspensions.materialize(index))
    }

    pub fn ops(&self) -> &[Op] {
        &self.ops
    }
}

pub fn compile_script(source: &str) -> Result<ScriptProgram, CompileError> {
    compile_script_for_profile(source, ScriptProfile::Core)
}

pub fn compile_script_for_profile(
    source: &str,
    profile: ScriptProfile,
) -> Result<ScriptProgram, CompileError> {
    if source.len() > MAX_SOURCE_BYTES {
        return Err(CompileError::SourceLimit);
    }
    let tokens = Lexer::new(source).tokenize()?;
    let (ops, functions) = Parser::new(tokens, profile).script()?;
    Ok(ScriptProgram::from_verified_parts(
        ops,
        functions,
        profile,
        BTreeMap::new(),
    ))
}
