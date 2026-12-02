//! Trusted Script source lowering for the current guest execution milestone.

mod lexer;
mod parser;

use lexer::Lexer;
use parser::Parser;

pub const MAX_SOURCE_BYTES: usize = 65_536;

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
}

/// A guest function body with its compiled strict parameter names.
#[derive(Clone, Debug, PartialEq)]
pub struct Function {
    pub parameters: Vec<String>,
    pub ops: Vec<Op>,
}

/// Script instructions and their artifact-local function bodies.
#[derive(Clone, Debug, PartialEq)]
pub struct ScriptProgram {
    ops: Vec<Op>,
    functions: Vec<Function>,
    identity: Option<[u8; 32]>,
}

impl ScriptProgram {
    pub(crate) fn from_verified_parts(ops: Vec<Op>, functions: Vec<Function>) -> Self {
        Self {
            ops,
            functions,
            identity: None,
        }
    }

    pub(crate) fn with_identity(mut self, identity: [u8; 32]) -> Self {
        self.identity = Some(identity);
        self
    }

    pub fn identity(&self) -> Option<[u8; 32]> {
        self.identity
    }

    pub fn functions(&self) -> &[Function] {
        &self.functions
    }

    pub fn ops(&self) -> &[Op] {
        &self.ops
    }
}

pub fn compile_script(source: &str) -> Result<ScriptProgram, CompileError> {
    if source.len() > MAX_SOURCE_BYTES {
        return Err(CompileError::SourceLimit);
    }
    let tokens = Lexer::new(source).tokenize()?;
    let (ops, functions) = Parser::new(tokens).script()?;
    Ok(ScriptProgram {
        ops,
        functions,
        identity: None,
    })
}
