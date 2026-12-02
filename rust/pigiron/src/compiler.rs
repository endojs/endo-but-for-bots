//! Trusted Script source lowering for the current guest execution milestone.

mod lexer;
mod protected;
pub(crate) use parser::{strict_binding_name, strict_reference_name};
pub use protected::*;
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
    Exception,
    Bindings,
    Iterators,
    MapIteration,
}

impl ScriptProfile {
    pub const fn has_promises(self) -> bool {
        matches!(
            self,
            Self::Promise
                | Self::Async
                | Self::Exception
                | Self::Bindings
                | Self::Iterators
                | Self::MapIteration
        )
    }

    pub const fn has_async(self) -> bool {
        matches!(
            self,
            Self::Async | Self::Exception | Self::Bindings | Self::Iterators | Self::MapIteration
        )
    }

    pub const fn has_protected(self) -> bool {
        matches!(
            self,
            Self::Exception | Self::Bindings | Self::Iterators | Self::MapIteration
        )
    }

    pub const fn has_bindings(self) -> bool {
        matches!(self, Self::Bindings | Self::Iterators | Self::MapIteration)
    }

    pub const fn has_iterators(self) -> bool {
        matches!(self, Self::Iterators | Self::MapIteration)
    }

    pub(crate) const fn manifest(self) -> crate::realm_manifest::RealmManifest {
        if matches!(self, Self::MapIteration) {
            crate::realm_manifest::RealmManifest::V3
        } else if self.has_iterators() {
            crate::realm_manifest::RealmManifest::V2
        } else {
            crate::realm_manifest::RealmManifest::V1
        }
    }

    pub const fn schedule(self) -> &'static str {
        match self {
            Self::Core => "pigiron-script-work-1",
            Self::Promise => "pigiron-script-work-2",
            Self::Async => "pigiron-script-work-3",
            Self::Exception => "pigiron-script-work-4",
            Self::Bindings => "pigiron-script-work-5",
            Self::Iterators => "pigiron-script-work-6",
            Self::MapIteration => "pigiron-script-work-7",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum CompileError {
    Syntax,
    /// A syntax error proved by the recognized arrow production.
    ArrowSyntax,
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
    Instanceof,
    In,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateMode {
    PrefixIncrement,
    PrefixDecrement,
    PostfixIncrement,
    PostfixDecrement,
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
    /// Lexical declarations, selected hoisted functions, and remaining var names.
    InstantiateBody(Vec<Binding>, Vec<(String, u32)>, Vec<String>),
    UpdateName(UpdateMode, String),
    UpdateMember(UpdateMode),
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
    EnterTry(u32),
    CatchEntry(u32),
    FinallyEntry(u32),
    EndPhase(u32),
    Break(u32),
    Continue(u32),
    ReceiveTransfer(u32, TransferKind),
    ForOfAcquire(u32),
    ForOfStep,
    ForOfRepeat,
    ForOfHeadName(String),
    ForOfSetMember,
    Nop,
}

/// A guest function body with its compiled strict parameter names.
#[derive(Clone, Debug, PartialEq)]
pub struct Function {
    /// The display name for async-capable profiles in JavaScript string code units.
    pub name: Vec<u16>,
    pub parameters: Vec<String>,
    pub is_async: bool,
    /// Whether calls use the lexical receiver and omit an implicit arguments binding.
    pub is_arrow: bool,
    /// Whether the name creates an immutable binding in the closure's capture.
    pub has_self_binding: bool,
    pub ops: Vec<Op>,
}

/// Verified layout of an activation suspended just after consuming Await's operand.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AwaitSite {
    pub op_index: usize,
    pub byte_offset: u32,
    pub operand_count: usize,
    pub saved_completion_count: usize,
    /// Local InstantiateBody, EnterScope, and binding CatchEntry indexes, outermost first.
    pub scope_entries: Vec<usize>,
    pub active_regions: Vec<ActiveRegion>,
    pub active_loops: Vec<ActiveLoop>,
    pending: Option<PendingRelation>,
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
    pub(crate) protected: BTreeMap<usize, (Option<usize>, PendingRelation)>,
    pub(crate) phase_layouts: Vec<Option<(Option<usize>, ActiveRegion)>>,
    pub(crate) loop_paths: BTreeMap<usize, usize>,
    pub(crate) loop_layouts: BTreeMap<usize, (Option<usize>, ActiveLoop)>,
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
        let protected = self.protected.get(&site.op_index);
        let mut phase = protected.and_then(|(phase, _)| *phase);
        let mut active_regions = Vec::new();
        while let Some(id) = phase {
            let (parent, region) = self.phase_layouts[id].unwrap();
            active_regions.push(region);
            phase = parent;
        }
        active_regions.reverse();
        let mut active_loops = Vec::new();
        let mut path = self.loop_paths.get(&site.op_index).copied();
        while let Some(id) = path {
            let (parent, layout) = self.loop_layouts[&id];
            active_loops.push(layout);
            path = parent;
        }
        active_loops.reverse();
        AwaitSite {
            op_index: site.op_index,
            byte_offset: site.byte_offset,
            operand_count: site.operand_count,
            saved_completion_count: site.saved_completion_count,
            scope_entries,
            active_regions,
            active_loops,
            pending: protected.map(|(_, relation)| relation.clone()),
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
    protected: Vec<Protection>,
}

impl ScriptProgram {
    pub(crate) fn from_verified_parts(
        ops: Vec<Op>,
        functions: Vec<Function>,
        profile: ScriptProfile,
        suspensions: BTreeMap<usize, SuspensionMap>,
        protected: Vec<Protection>,
    ) -> Self {
        Self {
            ops,
            functions,
            identity: None,
            profile,
            suspensions,
            protected,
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

    pub fn regions(&self, function: usize) -> &[Region] {
        self.protected
            .get(function)
            .map_or(&[], |tables| &tables.regions)
    }

    pub fn for_of_loop(&self, function: usize, acquire: usize) -> Option<&ForOfLoop> {
        self.protected.get(function)?.loops.get(&acquire)
    }

    pub fn destinations(&self, function: usize) -> &[Destination] {
        self.protected
            .get(function)
            .map_or(&[], |tables| &tables.destinations)
    }

    pub fn destination_scope_depth(&self, function: usize, destination: usize) -> Option<usize> {
        self.protected
            .get(function)?
            .destination_depths
            .get(destination)
            .copied()
            .flatten()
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
    let (ops, functions, protected) = Parser::new(tokens, profile).script()?;
    Ok(ScriptProgram::from_verified_parts(
        ops,
        functions,
        profile,
        BTreeMap::new(),
        protected,
    ))
}
