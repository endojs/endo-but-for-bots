use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    mem,
    rc::Rc,
};

use pigiron_switch_plan::{plan_switch, Clause, PlanError, Step};

use crate::syntax::{identifier_part, identifier_unit};

use super::{
    lexer::{DirectiveToken, Lexeme, Lexer, TemplateToken, Token},
    Binary, Binding, BindingMode, ClassName, ClassRole,
    CompileError::{
        self, ArrowSyntax, AssignmentTargetSyntax, AsyncIterationSyntax, AwaitSyntax,
        BindingSyntax, BitwiseSyntax, ClassSyntax, CoalescingSyntax, ExponentiationSyntax,
        GeneratorSyntax, ImportMetaSyntax, LogicalAssignmentSyntax, NewTargetSyntax,
        ObjectMethodSyntax, OptionalChainSyntax, ReturnContextSyntax, SourceLimit, SwitchSyntax,
        Syntax, TemplateSyntax, Unsupported,
    },
    Destination, ForInError, FormalLayout, Function, MethodKind, Op, Protection, Region,
    ScriptProfile, SpreadKind, TemplateSegment, TransferKind, Unary, UpdateMode,
    MAX_TAGGED_TEMPLATE_SEGMENTS, MAX_UNTAGGED_TEMPLATE_SEGMENTS,
};

mod class;
mod pattern;
use class::{ClassDefinition, PrivateNames};
use pattern::{Formals, Pattern, PatternLoop};

type Parsed<T> = Result<T, CompileError>;
const MAX_NESTING: usize = 64;
const BITWISE_OR_PRECEDENCE: u8 = 6;
const EQUALITY_PRECEDENCE: u8 = 9;
const RELATIONAL_PRECEDENCE: u8 = 10;
const ADDITIVE_PRECEDENCE: u8 = 12;
const MULTIPLICATIVE_PRECEDENCE: u8 = 13;
const EXPONENTIATION_PRECEDENCE: u8 = 14;

// Breaks are patched by their nearest enclosing breakable as it finishes lowering.
// The marker survives both prologue insertion and relocation of clause bodies.
const BREAK_TARGET: u32 = u32::MAX;

struct Expr {
    form: Form,
    depth: usize,
    grouped: bool,
}

enum Form {
    Literal(Op),
    Name(String),
    Member(Box<Expr>, Box<Expr>),
    PrivateMember(Box<Expr>, Vec<u16>),
    SuperMember(Box<Expr>),
    SuperCall(Vec<ListItem>),
    SuperDelete(Box<Expr>),
    GatedOptionalChain { private_target: bool },
    OptionalChain(Box<Expr>, Vec<ChainSegment>),
    DeleteChain(Box<Expr>, Vec<ChainSegment>),
    PrivateIn(Vec<u16>, Box<Expr>),
    Delete(Box<Expr>, Box<Expr>),
    DeleteValue(Box<Expr>),
    Call(Box<Expr>, Vec<ListItem>),
    Template(Option<Box<Expr>>, Vec<TemplateSegment>, Vec<Expr>),
    Construct(Box<Expr>, Vec<ListItem>),
    Unary(Unary, Box<Expr>),
    Update(UpdateMode, Box<Expr>),
    Await(Box<Expr>),
    Yield(Option<Box<Expr>>, bool),
    Binary(Binary, Box<Expr>, Box<Expr>),
    Logical(bool, Box<Expr>, Box<Expr>),
    Coalesce(Box<Expr>, Box<Expr>),
    Conditional(Box<Expr>, Box<Expr>, Box<Expr>),
    Assign(Option<Binary>, Box<Expr>, Box<Expr>),
    AssignPattern(Box<Pattern>, Box<Expr>),
    LogicalAssign(LogicalAssignment, Box<Expr>, Box<Expr>),
    Sequence(Box<Expr>, Box<Expr>),
    Object(Vec<ObjectProperty>),
    Class(ClassDefinition),
    Array(Vec<ListItem>),
}

struct ChainSegment {
    optional: bool,
    access: ChainAccess,
}

enum ChainAccess {
    Member(Expr),
    Private(Vec<u16>),
    Call(Vec<ListItem>),
}

impl ChainAccess {
    fn depth(&self) -> usize {
        match self {
            Self::Member(key) => key.depth,
            Self::Private(_) => 0,
            Self::Call(arguments) => arguments.iter().map(ListItem::depth).max().unwrap_or(0),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ChainConsumer {
    Value,
    CallTarget,
    Delete,
}

enum LiteralName {
    Static(Vec<u16>),
    Computed(Expr),
}

impl LiteralName {
    fn key_expression(self) -> Parsed<Expr> {
        match self {
            Self::Static(name) => Expr::new(Form::Literal(Op::String(name)), 0),
            Self::Computed(key) => Ok(key),
        }
    }
}

enum ObjectProperty {
    Data(Vec<u16>, Expr),
    ComputedData(Expr, Expr),
    Method(Expr, u32),
    Spread(Expr),
    Prototype(Expr),
}

impl ObjectProperty {
    fn depth(&self) -> usize {
        match self {
            Self::Data(_, value) | Self::Spread(value) | Self::Prototype(value) => value.depth,
            Self::ComputedData(key, value) => key.depth.max(value.depth),
            Self::Method(key, _) => key.depth,
        }
    }
}

enum ListItem {
    Value(Expr),
    Spread(Expr),
    Hole,
}

impl ListItem {
    fn depth(&self) -> usize {
        match self {
            Self::Value(expr) | Self::Spread(expr) => expr.depth,
            Self::Hole => 0,
        }
    }
}

impl Expr {
    fn new(form: Form, child_depth: usize) -> Parsed<Self> {
        if child_depth >= MAX_NESTING {
            return Err(SourceLimit);
        }
        Ok(Self {
            form,
            depth: child_depth + 1,
            grouped: false,
        })
    }

    fn is_ungrouped_unary(&self) -> bool {
        !self.grouped
            && matches!(
                self.form,
                Form::Unary(..)
                    | Form::Delete(..)
                    | Form::DeleteValue(_)
                    | Form::SuperDelete(_)
                    | Form::DeleteChain(..)
                    | Form::Await(_)
            )
    }

    fn is_bitwise_result(&self) -> bool {
        match self.form {
            Form::Unary(Unary::BitNot, _) => true,
            Form::Binary(operator, ..) | Form::Assign(Some(operator), ..) => operator.is_bitwise(),
            _ => false,
        }
    }

    fn member(receiver: Self, key: Self) -> Parsed<Self> {
        let depth = receiver.depth.max(key.depth);
        Self::new(Form::Member(Box::new(receiver), Box::new(key)), depth)
    }
}

enum IterationTarget {
    Lexical(Binding),
    Name(String),
    Member(Box<Expr>, Box<Expr>),
    PrivateMember(Box<Expr>, Vec<u16>),
    SuperMember(Box<Expr>),
    Pattern(Pattern, Option<Vec<Binding>>),
    Discard,
}

enum Infix {
    Binary(Binary),
    Logical(bool),
    Coalesce,
    Assign(Option<Binary>),
    LogicalAssign(LogicalAssignment),
    Sequence,
}

enum LogicalAssignment {
    And,
    Or,
    Nullish,
}

#[derive(Clone, Copy)]
enum Scope<'a> {
    Script,
    StaticBlock,
    Block,
    Catch(&'a str),
    PatternCatch(&'a BTreeSet<String>),
    Function(&'a BTreeSet<String>, FunctionKind),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FunctionKind {
    Ordinary,
    NonSimpleOrdinary,
    Arrow,
    NonSimpleArrow,
    Method(MethodKind),
    NonSimpleMethod(MethodKind),
    ClassConstructor { entry: u32, simple: bool },
}

impl FunctionKind {
    fn is_arrow(self) -> bool {
        matches!(self, Self::Arrow | Self::NonSimpleArrow)
    }

    fn method(self) -> Option<MethodKind> {
        match self {
            Self::Method(kind) | Self::NonSimpleMethod(kind) => Some(kind),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FunctionFlavor {
    Ordinary,
    Async,
    Generator,
    AsyncGenerator,
}

impl FunctionFlavor {
    fn is_async(self) -> bool {
        matches!(self, Self::Async | Self::AsyncGenerator)
    }

    fn is_generator(self) -> bool {
        matches!(self, Self::Generator | Self::AsyncGenerator)
    }
}

#[derive(Default)]
struct ListDeclarations {
    bindings: Vec<Binding>,
    lexicals: BTreeSet<String>,
    classes: BTreeSet<String>,
    functions: BTreeSet<String>,
    async_generators: BTreeSet<String>,
    hoisted: Vec<Op>,
    body_functions: BTreeMap<String, u32>,
    overwritten_functions: Vec<u32>,
}

struct SwitchClause {
    selector: Option<Expr>,
    body: Vec<Op>,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum ScopeAnchor {
    Lexical(u32),
    Catch(u32),
}

#[derive(Default)]
struct ProtectionLowering {
    scopes: Vec<ScopeAnchor>,
    saved: usize,
    next_scope: u32,
    next_transfer: u32,
    used_transfers: BTreeSet<u32>,
    labels: BTreeMap<String, (Option<u32>, Option<u32>)>,
    break_to: Option<u32>,
    continue_to: Option<u32>,
    regions: Vec<(Option<String>, bool)>,
    destinations: BTreeMap<u32, (ScopeAnchor, usize)>,
}

pub(super) struct Parser<'a> {
    regexp_source: Option<RegExpSource<'a>>,
    probing: bool,
    tokens: Vec<Lexeme>,
    closing_parens: Vec<Option<usize>>,
    closing_delimiters: Vec<Option<ProbeEnd>>,
    profile: ScriptProfile,
    private_names: Vec<PrivateNames>,
    offset: usize,
    unsupported_pattern: bool,
    nesting: usize,
    ops: Vec<Op>,
    functions: Vec<Function>,
    function_depth: usize,
    new_target_allowed: bool,
    super_allowed: bool,
    derived_receiver: bool,
    class_arguments_forbidden: bool,
    static_await_forbidden: bool,
    synthetic_home: bool,
    unsupported_field_suspension: bool,
    formal_await_forbidden: bool,
    await_allowed: bool,
    yield_allowed: bool,
    formal_yield_forbidden: bool,
    in_allowed: bool,
    for_target: bool,
    vars: Vec<String>,
    loop_depth: usize,
    block_depth: usize,
    break_depth: Option<usize>,
    protected: ProtectionLowering,
    tables: Vec<Protection>,
}

type LookaheadCache = BTreeMap<(usize, Probe, u16), Option<ProbeEnd>>;

#[derive(Clone)]
struct RegExpSource<'a> {
    text: &'a str,
    units: Rc<[u16]>,
    // One entry per UTF-8 character boundary, sorted in both dimensions.
    boundaries: Rc<[(usize, usize)]>,
    lexer: Lexer<'a>,
    active_slash: Option<usize>,
    token_base: usize,
    fuel: u64,
    lookahead: Rc<RefCell<LookaheadCache>>,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Probe {
    Formals,
    AsyncFormals,
    Assignment,
    Binding,
    ComputedName,
}

#[derive(Clone, Copy)]
struct ProbeEnd {
    punct: Option<&'static str>,
    loop_delimiter: Option<PatternLoop>,
    line_break: bool,
}

impl RegExpSource<'_> {
    fn unit_offset(&self, byte: usize) -> usize {
        let index = self
            .boundaries
            .binary_search_by_key(&byte, |&(byte, _)| byte)
            .expect("token starts on a UTF-8 boundary");
        self.boundaries[index].1
    }
}

impl ProbeEnd {
    fn from_lexeme(lexeme: &Lexeme) -> Self {
        Self {
            punct: match lexeme.token {
                Token::Punct(punct) => Some(punct),
                Token::TemplateStart(_) => Some("`"),
                _ => None,
            },
            loop_delimiter: match &lexeme.token {
                Token::Name(name, false) if name == "of" => Some(PatternLoop::Of),
                Token::Name(name, false) if name == "in" => Some(PatternLoop::In),
                _ => None,
            },
            line_break: lexeme.line_break,
        }
    }
}

impl<'a> Parser<'a> {
    pub fn new(tokens: Vec<Lexeme>, profile: ScriptProfile) -> Self {
        let mut closing_parens = vec![None; tokens.len()];
        if profile.has_bindings() {
            let mut open = Vec::new();
            for (index, lexeme) in tokens.iter().enumerate() {
                match lexeme.token {
                    Token::Punct("(") => open.push(index),
                    Token::Punct(")") => {
                        if let Some(start) = open.pop() {
                            closing_parens[start] = Some(index);
                        }
                    }
                    _ => (),
                }
            }
        }
        Self {
            regexp_source: None,
            probing: false,
            tokens,
            closing_parens,
            closing_delimiters: Vec::new(),
            profile,
            private_names: Vec::new(),
            offset: 0,
            unsupported_pattern: false,
            nesting: 0,
            ops: Vec::new(),
            functions: Vec::new(),
            function_depth: 0,
            new_target_allowed: false,
            super_allowed: false,
            derived_receiver: false,
            class_arguments_forbidden: false,
            static_await_forbidden: false,
            synthetic_home: false,
            unsupported_field_suspension: false,
            formal_await_forbidden: false,
            await_allowed: false,
            yield_allowed: false,
            formal_yield_forbidden: false,
            in_allowed: true,
            for_target: false,
            vars: Vec::new(),
            loop_depth: 0,
            block_depth: 0,
            break_depth: None,
            protected: ProtectionLowering::default(),
            tables: vec![Protection::default()],
        }
    }

    pub fn new_regexp(source: &'a str, lexer: Lexer<'a>, profile: ScriptProfile) -> Self {
        let mut parser = Self::new(Vec::new(), profile);
        let mut unit = 0;
        let mut boundaries = Vec::new();
        for (byte, ch) in source.char_indices() {
            boundaries.push((byte, unit));
            unit += ch.len_utf16();
        }
        boundaries.push((source.len(), unit));
        parser.regexp_source = Some(RegExpSource {
            text: source,
            units: source.encode_utf16().collect(),
            boundaries: boundaries.into(),
            lexer: lexer.with_templates(true),
            active_slash: None,
            token_base: 0,
            fuel: crate::regexp::TRUSTED_EVENT_LIMIT,
            lookahead: Rc::default(),
        });
        parser.fill();
        parser
    }

    fn fill(&mut self) {
        let Some(source) = &mut self.regexp_source else {
            return;
        };
        while self.tokens.len() <= self.offset + 2 {
            self.closing_delimiters.push(None);
            let previous = (self.tokens.len() > self.offset)
                .then(|| &self.tokens[self.tokens.len() - 1].token);
            let token = match previous {
                Some(
                    Token::End
                    | Token::LexicalError(_)
                    | Token::InvalidPrivateName
                    | Token::TemplateStart(None)
                    | Token::TemplateResume(None),
                ) => Token::End,
                _ if source.active_slash.is_some() => Token::End,
                _ if source.token_base + self.tokens.len() >= 8192 => {
                    Token::LexicalError(SourceLimit)
                }
                _ => match source.lexer.lexeme() {
                    Ok(lexeme) => {
                        if matches!(lexeme.token, Token::Punct("/" | "/=")) {
                            source.active_slash = Some(self.tokens.len());
                        }
                        self.tokens.push(lexeme);
                        continue;
                    }
                    Err(error) => Token::LexicalError(error),
                },
            };
            self.tokens.push(Lexeme {
                token,
                line_break: false,
                directive_token: DirectiveToken::Other,
                start: source.text.len(),
                end: source.text.len(),
            });
        }
    }

    fn fork_probe(&self, start: usize) -> Self {
        let mut source = self.regexp_source.clone().expect("RegExp parser source");
        source.active_slash = source.active_slash.map(|offset| offset - start);
        source.token_base += start;
        let mut probe = Self::new(Vec::new(), self.profile);
        probe.regexp_source = Some(source);
        probe.tokens = self.tokens[start..].to_vec();
        probe.closing_delimiters = self.closing_delimiters[start..].to_vec();
        probe.probing = true;

        // The cover parser needs the enclosing grammar parameters. Give its
        // declarations and lowering their own arenas. No instruction or
        // function lowered before this cover expression can be referenced by it.
        probe.nesting = self.nesting;
        probe.function_depth = self.function_depth;
        probe.new_target_allowed = self.new_target_allowed;
        probe.super_allowed = self.super_allowed;
        probe.derived_receiver = self.derived_receiver;
        probe.class_arguments_forbidden = self.class_arguments_forbidden;
        probe.static_await_forbidden = self.static_await_forbidden;
        probe.synthetic_home = self.synthetic_home;
        probe.await_allowed = self.await_allowed;
        probe.formal_await_forbidden = self.formal_await_forbidden;
        probe.yield_allowed = self.yield_allowed;
        probe.formal_yield_forbidden = self.formal_yield_forbidden;
        probe.in_allowed = self.in_allowed;
        probe.for_target = self.for_target;
        if !self.private_names.is_empty() {
            // Uses can be recorded here. The real parse will validate them
            // against the enclosing class declarations.
            probe.private_names.push(PrivateNames::default());
        }
        probe
    }

    // Run the actual cover production on isolated parser state when delimiter
    // lookahead reaches a slash. The eventual parse consumes the literal and
    // performs its admission once, in source order.
    fn probe_end(&self, start: usize, kind: Probe) -> Option<ProbeEnd> {
        let source = self.regexp_source.as_ref()?;
        let context = u16::from(self.await_allowed)
            | u16::from(self.yield_allowed) << 1
            | u16::from(self.formal_await_forbidden) << 2
            | u16::from(self.formal_yield_forbidden) << 3
            | u16::from(self.in_allowed) << 4
            | u16::from(self.for_target) << 5
            | u16::from(self.new_target_allowed) << 6
            | u16::from(self.super_allowed) << 7
            | u16::from(self.static_await_forbidden) << 8
            | u16::from(self.class_arguments_forbidden) << 9
            | u16::from(self.derived_receiver) << 10
            | u16::from(!self.private_names.is_empty()) << 11
            | u16::from(self.synthetic_home) << 12;
        let key = (self.tokens[start].start, kind, context);
        if let Some(result) = source.lookahead.borrow().get(&key) {
            return *result;
        }
        // Install a sentinel before descent. A nested cover probe cannot
        // re-enter this same production at the same source boundary.
        source.lookahead.borrow_mut().insert(key, None);
        let mut probe = self.fork_probe(start);
        let result = probe
            .nested(|probe| match kind {
                Probe::Formals | Probe::AsyncFormals => {
                    probe.expect("(")?;
                    probe.await_allowed |= kind == Probe::AsyncFormals;
                    probe.formal_await_forbidden |= probe.await_allowed;
                    probe.formal_yield_forbidden |= probe.yield_allowed;
                    probe.formal_parameters(true, None)?;
                    Ok(())
                }
                Probe::Assignment => probe.assignment_pattern(&mut None).map(|_| ()),
                Probe::Binding => probe.binding_pattern().map(|_| ()),
                Probe::ComputedName => {
                    probe.expect("[")?;
                    probe.expression_with_in(2)?;
                    probe.expect("]")
                }
            })
            .ok()
            .map(|()| ProbeEnd::from_lexeme(&probe.tokens[probe.offset]));
        source.lookahead.borrow_mut().insert(key, result);
        result
    }

    // Fill delimiter lookahead with ordinary tokens until a slash makes the
    // remainder depend on the grammar. Brackets inside literals are opaque.
    fn delimiter_lookahead(&mut self, start: usize, kind: Probe) -> Option<ProbeEnd> {
        if let Some(end) = self.closing_delimiters[start] {
            return Some(end);
        }
        let saved = self.offset;
        let mut open = Vec::new();
        let mut cursor = start;
        let result = loop {
            self.offset = cursor;
            self.fill();
            match self.token() {
                Token::Punct("(" | "[" | "{") => open.push(cursor),
                Token::Punct(")" | "]" | "}") => {
                    let Some(open_at) = open.pop() else {
                        break None;
                    };
                    let end = ProbeEnd::from_lexeme(&self.tokens[cursor + 1]);
                    self.closing_delimiters[open_at] = Some(end);
                    if open.is_empty() {
                        break Some(end);
                    }
                }
                Token::End | Token::LexicalError(_) => break None,
                Token::Punct("/" | "/=") => {
                    self.offset = saved;
                    break self.probe_end(start, kind);
                }
                _ => (),
            }
            cursor += 1;
        };
        self.offset = saved;
        result
    }

    fn regexp_literal(&mut self) -> Parsed<Expr> {
        let source = self.regexp_source.as_mut().expect("RegExp parser source");
        let lexeme = &mut self.tokens[self.offset];
        let position = source.unit_offset(lexeme.start);
        let suffix = &source.units[position..];
        let mut meter = crate::regexp::FrontendMeter::new(self.profile, source.fuel);
        let literal = super::regexp_literal::scan(suffix, &mut meter)
            .map_err(super::regexp_literal::source_error)?;
        let end = source
            .boundaries
            .binary_search_by_key(&(position + literal.end as usize), |&(_, unit)| unit)
            .map_err(|_| CompileError::RegExpInvariant)?;
        let end = source.boundaries[end].0;
        let after_literal = &source.text[end..];
        // The leaf stops before a backslash. A Unicode identifier escape at
        // this exact boundary is a forbidden flag escape in Script.
        if after_literal.starts_with('\\')
            && identifier_unit(after_literal).is_some_and(|(ch, _)| identifier_part(ch))
        {
            return Err(CompileError::RegExpSyntax);
        }
        let body = &suffix[literal.body.start as usize..literal.body.end as usize];
        let flags = &suffix[literal.flags.start as usize..literal.flags.end as usize];
        let (op, matcher_spent) = if self.probing {
            (Op::Undefined, 0)
        } else {
            let (verified, spent) = super::regexp_literal::compile_scanned(body, flags, &mut meter);
            (
                Op::RegExpLiteral(verified.map_err(super::regexp_literal::source_error)?),
                spent,
            )
        };
        source.fuel -= meter.spent() + matcher_spent;
        lexeme.end = end;
        source.lexer.finish_regexp(after_literal);
        self.next();
        Expr::new(Form::Literal(op), 0)
    }

    pub fn script(mut self) -> Parsed<(Vec<Op>, Vec<Function>, Vec<Protection>)> {
        let statements =
            self.statement_list(Scope::Script)
                .map_err(|error| match self.token() {
                    Token::LexicalError(lexical)
                        if matches!(lexical, SourceLimit | CompileError::NumericLiteralSyntax)
                            || matches!(error, Syntax) =>
                    {
                        lexical.clone()
                    }
                    _ => error,
                })?;
        if statements || self.protected_profile() {
            self.ops.push(Op::ReturnScript);
        }
        if self.unsupported_pattern || self.unsupported_field_suspension {
            return Err(Unsupported);
        }
        self.finish_protected(0);
        let tables = if self.protected_profile() {
            self.tables
        } else {
            Vec::new()
        };
        Ok((self.ops, self.functions, tables))
    }

    fn bigint_name(&self, literal: &super::bigint_literal::BigIntLiteral) -> Parsed<Vec<u16>> {
        self.regexp_source
            .as_ref()
            .expect("BigInt profiles use the incremental lexer")
            .lexer
            .bigint_name(literal)
    }

    fn token(&self) -> &Token {
        &self.tokens[self.offset].token
    }

    fn next(&mut self) -> Token {
        if matches!(self.token(), Token::End | Token::LexicalError(_)) {
            return self.token().clone();
        }
        let token = mem::replace(&mut self.tokens[self.offset].token, Token::End);
        if let Some(source) = &mut self.regexp_source {
            if source.active_slash == Some(self.offset) {
                source.active_slash = None;
                self.tokens.truncate(self.offset + 1);
                self.closing_delimiters.truncate(self.offset + 1);
            }
        }
        self.offset += 1;
        self.fill();
        token
    }

    fn is(&self, text: &str) -> bool {
        match self.token() {
            Token::Punct(punct) => *punct == text,
            Token::Name(name, false) => name == text,
            _ => false,
        }
    }

    fn async_function(&self) -> bool {
        self.is("async")
            && self.tokens.get(self.offset + 1).is_some_and(|next| {
                matches!(&next.token, Token::Name(name, false) if name == "function")
                    && !next.line_break
            })
    }

    fn eat(&mut self, text: &str) -> bool {
        if self.is(text) {
            self.next();
            true
        } else {
            false
        }
    }

    fn expect(&mut self, text: &str) -> Parsed<()> {
        if self.eat(text) {
            Ok(())
        } else {
            Err(Syntax)
        }
    }

    fn semicolon(&mut self) -> Parsed<()> {
        if self.eat(";") || self.can_insert_semicolon() {
            Ok(())
        } else if self.unsupported_infix() {
            Err(Unsupported)
        } else {
            Err(Syntax)
        }
    }

    fn can_insert_semicolon(&self) -> bool {
        self.is("}") || matches!(self.token(), Token::End) || self.tokens[self.offset].line_break
    }

    fn strict_binding_error(&self) -> CompileError {
        // Earlier profile entry points keep their established diagnostics.
        if self.profile.includes(ScriptProfile::Json61) {
            BindingSyntax
        } else {
            Syntax
        }
    }

    fn strict_declaration_error(&self) -> CompileError {
        if self.profile.includes(ScriptProfile::Proxy62) {
            BindingSyntax
        } else {
            Syntax
        }
    }

    fn missing_initializer(&self, classic_for: bool) -> CompileError {
        if self.is(",") || self.is(";") || !classic_for && self.can_insert_semicolon() {
            self.strict_binding_error()
        } else {
            Syntax
        }
    }

    fn nested<T>(&mut self, parse: impl FnOnce(&mut Self) -> Parsed<T>) -> Parsed<T> {
        if self.nesting == MAX_NESTING {
            return Err(SourceLimit);
        }
        self.nesting += 1;
        let result = parse(self);
        self.nesting -= 1;
        result
    }

    fn statement_list(&mut self, scope: Scope<'_>) -> Parsed<bool> {
        let enter_at = self.enter_scope(Vec::new());
        if matches!(scope, Scope::Function(..)) && self.yield_allowed {
            self.ops.push(if self.in_async_generator() {
                Op::AsyncGeneratorStart
            } else {
                Op::GeneratorStart
            });
        }
        let mut declarations = ListDeclarations::default();
        let var_start = self.vars.len();
        let reachable = self.list_items(scope, &mut declarations, false)?;
        if !declarations.lexicals.is_disjoint(&declarations.functions) {
            return Err(
                if declarations
                    .lexicals
                    .is_disjoint(&declarations.async_generators)
                {
                    self.strict_declaration_error()
                } else {
                    GeneratorSyntax
                },
            );
        }
        if let Scope::Function(parameters, kind) = scope {
            if !parameters.is_disjoint(&declarations.classes) {
                return Err(ClassSyntax);
            }
            if !parameters.is_disjoint(&declarations.lexicals) {
                return Err(if kind.is_arrow() {
                    ArrowSyntax
                } else if kind.method().is_some() {
                    ObjectMethodSyntax
                } else if self.in_async_generator() {
                    GeneratorSyntax
                } else {
                    self.strict_declaration_error()
                });
            }
            if !self.profile.has_bindings() && !parameters.is_disjoint(&declarations.functions) {
                return Err(Unsupported);
            }
        }
        if let Scope::Catch(parameter) = scope {
            if declarations.classes.contains(parameter) {
                return Err(ClassSyntax);
            }
            if declarations.lexicals.contains(parameter)
                || declarations.functions.contains(parameter)
            {
                return Err(if declarations.async_generators.contains(parameter) {
                    GeneratorSyntax
                } else {
                    self.strict_declaration_error()
                });
            }
        }
        if let Scope::PatternCatch(names) = scope {
            if !declarations.classes.is_disjoint(names) {
                return Err(ClassSyntax);
            }
            if !declarations.lexicals.is_disjoint(names)
                || !declarations.functions.is_disjoint(names)
                || self.vars[var_start..]
                    .iter()
                    .any(|name| names.contains(name))
            {
                return Err(if declarations.async_generators.is_disjoint(names) {
                    self.strict_declaration_error()
                } else {
                    GeneratorSyntax
                });
            }
        }
        self.check_var_conflicts(&declarations, var_start, self.strict_declaration_error())?;
        self.set_scope_bindings(enter_at, declarations.bindings);
        if self.profile.has_bindings()
            && matches!(
                scope,
                Scope::Script | Scope::StaticBlock | Scope::Function(..)
            )
        {
            let mut seen = declarations.functions;
            let vars = self
                .vars
                .drain(var_start..)
                .filter(|name| seen.insert(name.clone()))
                .collect();
            let mut functions: Vec<_> = declarations.body_functions.into_iter().collect();
            functions.sort_unstable_by_key(|(_, index)| *index);
            let Op::EnterScope(bindings) = &mut self.ops[enter_at] else {
                unreachable!()
            };
            self.ops[enter_at] = Op::InstantiateBody(mem::take(bindings), functions, vars);
            if !declarations.overwritten_functions.is_empty() {
                // The verifier checks lexical authority even for overridden
                // declarations whose closures never form. Keep a dead creation
                // edge at the same instantiation scope as the selected closure.
                let after_body = enter_at + 1;
                let offset = after_body
                    + usize::from(matches!(
                        self.ops.get(after_body),
                        Some(Op::GeneratorStart | Op::AsyncGeneratorStart)
                    ));
                let mut edges = vec![Op::Jump(
                    (offset + 1 + 2 * declarations.overwritten_functions.len()) as u32,
                )];
                for index in declarations.overwritten_functions {
                    edges.extend([Op::MakeFunction(index), Op::Pop]);
                }
                self.insert_prologue(offset, edges);
            }
        } else {
            self.insert_prologue(enter_at + 1, declarations.hoisted);
        }
        match scope {
            Scope::Script if !matches!(self.token(), Token::End) => return Err(Syntax),
            Scope::Script => (),
            _ => self.expect("}")?,
        }
        self.leave_scope(
            !matches!(
                scope,
                Scope::Script | Scope::StaticBlock | Scope::Function(..)
            ) && (reachable || self.profile.supports_private_class_elements()),
        );
        Ok(reachable)
    }

    // Parse every statement and collect its declarations even after an abrupt completion.
    fn list_items(
        &mut self,
        scope: Scope<'_>,
        declarations: &mut ListDeclarations,
        in_clause: bool,
    ) -> Parsed<bool> {
        let mut directives = matches!(
            scope,
            Scope::Function(
                _,
                FunctionKind::NonSimpleOrdinary
                    | FunctionKind::NonSimpleArrow
                    | FunctionKind::NonSimpleMethod(_)
                    | FunctionKind::ClassConstructor { simple: false, .. }
            )
        );
        let duplicate_name_error = if in_clause {
            SwitchSyntax
        } else {
            self.strict_declaration_error()
        };
        let mut reachable = true;
        while !(matches!(self.token(), Token::End)
            || self.is("}")
            || in_clause && (self.is("case") || self.is("default")))
        {
            let start = self.ops.len();
            let first_token = self.offset;
            let falls_through = if self.is("let") || self.is("const") {
                self.declarations(
                    &mut declarations.bindings,
                    &mut declarations.lexicals,
                    Some(&declarations.classes),
                    duplicate_name_error.clone(),
                    false,
                )?;
                self.semicolon()?;
                true
            } else if self.profile.supports_base_classes() && self.eat("class") {
                let name = self.class_binding()?;
                if !declarations.lexicals.insert(name.clone())
                    || declarations.functions.contains(&name)
                {
                    return Err(ClassSyntax);
                }
                declarations.classes.insert(name.clone());
                declarations.bindings.push(Binding {
                    name: name.clone(),
                    mutable: true,
                });
                let class = self.nested(|parser| parser.class_definition(Some(name.clone())))?;
                self.lower(class);
                self.ops.push(Op::Initialize(name));
                self.ops.push(Op::Pop);
                true
            } else if self.is("function") || self.profile.has_async() && self.async_function() {
                let is_async = self.eat("async");
                self.expect("function")?;
                // A Script declaration requires a name before its parameters.
                if self.is("(")
                    || self.is("*")
                        && self
                            .tokens
                            .get(self.offset + 1)
                            .is_some_and(|next| matches!(next.token, Token::Punct("(")))
                {
                    return Err(BindingSyntax);
                }
                let flavor = self.function_flavor(is_async)?;
                let name = self.binding_name().map_err(|error| {
                    if flavor == FunctionFlavor::AsyncGenerator
                        && matches!(error, Syntax | Unsupported)
                    {
                        GeneratorSyntax
                    } else {
                        error
                    }
                })?;
                if declarations.lexicals.contains(&name) {
                    return Err(if declarations.classes.contains(&name) {
                        ClassSyntax
                    } else if flavor == FunctionFlavor::AsyncGenerator {
                        GeneratorSyntax
                    } else {
                        duplicate_name_error
                    });
                }
                let body_function = self.profile.has_bindings()
                    && matches!(
                        scope,
                        Scope::Script | Scope::StaticBlock | Scope::Function(..)
                    );
                if !declarations.functions.insert(name.clone()) && !body_function {
                    return Err(
                        if flavor == FunctionFlavor::AsyncGenerator
                            || declarations.async_generators.contains(&name)
                        {
                            GeneratorSyntax
                        } else if matches!(
                            scope,
                            Scope::Block | Scope::Catch(_) | Scope::PatternCatch(_)
                        ) {
                            duplicate_name_error
                        } else {
                            Unsupported
                        },
                    );
                }
                if flavor == FunctionFlavor::AsyncGenerator {
                    declarations.async_generators.insert(name.clone());
                }
                let index = self.nested(|parser| parser.function(flavor))?;
                self.name_function(index, name.encode_utf16());
                if body_function {
                    let overwritten = declarations.body_functions.insert(name, index);
                    if self.profile.supports_private_class_elements() {
                        declarations.overwritten_functions.extend(overwritten);
                    }
                } else if matches!(scope, Scope::Script) {
                    declarations.hoisted.push(Op::MakeFunction(index));
                    declarations.hoisted.push(Op::DeclareGlobalFunction(name));
                } else {
                    declarations.hoisted.push(Op::MakeFunction(index));
                    declarations.hoisted.push(Op::Initialize(name.clone()));
                    declarations.hoisted.push(Op::Pop);
                    declarations.bindings.push(Binding {
                        name,
                        mutable: true,
                    });
                }
                true
            } else {
                self.nested(Self::statement)?
            };
            if directives {
                let statement_end = self.offset;
                // Consumed lexemes no longer hold their tokens. A directive has
                // exactly one expression token, optionally followed by a semicolon.
                let directive = self.tokens[first_token].directive_token;
                directives = matches!(
                    directive,
                    DirectiveToken::String | DirectiveToken::UseStrict
                ) && (statement_end == first_token + 1
                    || statement_end == first_token + 2
                        && self.tokens[first_token + 1].directive_token
                            == DirectiveToken::Semicolon);
                if directives && directive == DirectiveToken::UseStrict {
                    return Err(
                        if matches!(scope, Scope::Function(_, FunctionKind::NonSimpleArrow)) {
                            ArrowSyntax
                        } else if matches!(
                            scope,
                            Scope::Function(_, FunctionKind::NonSimpleMethod(_))
                        ) {
                            ObjectMethodSyntax
                        } else {
                            BindingSyntax
                        },
                    );
                }
            }
            if !reachable && !self.protected_profile() {
                self.ops.truncate(start);
            }
            reachable &= falls_through;
        }
        Ok(reachable)
    }

    fn check_var_conflicts(
        &self,
        declarations: &ListDeclarations,
        start: usize,
        error: CompileError,
    ) -> Parsed<()> {
        if self.vars[start..]
            .iter()
            .any(|name| declarations.classes.contains(name))
        {
            return Err(ClassSyntax);
        }
        for name in &self.vars[start..] {
            if declarations.lexicals.contains(name)
                || declarations.functions.contains(name)
                    && !declarations.body_functions.contains_key(name)
            {
                return Err(if declarations.async_generators.contains(name) {
                    GeneratorSyntax
                } else {
                    error
                });
            }
        }
        Ok(())
    }

    fn var_declarations(&mut self, classic_for: bool) -> Parsed<()> {
        self.expect("var")?;
        loop {
            if self.starts_binding_pattern() {
                let pattern = self.binding_pattern()?;
                self.vars.extend(pattern.bound_names());
                self.pattern_declarator(pattern, BindingMode::Assign, classic_for)?;
            } else {
                let name = self.binding_name()?;
                self.vars.push(name.clone());
                if self.eat("=") {
                    let mut expression = self.expression(2)?;
                    self.infer_definition_name(&mut expression, name.encode_utf16());
                    self.lower(expression);
                    self.ops.push(Op::Store(name));
                    self.ops.push(Op::Pop);
                }
            }
            if !self.eat(",") {
                return Ok(());
            }
        }
    }

    fn insert_prologue(&mut self, offset: usize, prologue: Vec<Op>) {
        if prologue.is_empty() {
            return;
        }
        let count = prologue.len() as u32;
        Self::relocate_branches(&mut self.ops[offset..], offset, count);
        self.ops.splice(offset..offset, prologue);
    }

    fn relocate_branches(ops: &mut [Op], offset: usize, count: u32) {
        let relocate = |target: &mut u32| {
            if *target != BREAK_TARGET && (*target as usize) >= offset {
                *target += count;
            }
        };
        for op in ops {
            match op {
                Op::DerivedClassBegin { end, heritage, .. } => {
                    relocate(end);
                    relocate(heritage);
                }
                Op::LogicalMemberBranch { target, .. }
                | Op::SetNameReference(target)
                | Op::Jump(target)
                | Op::JumpIfFalse(target)
                | Op::JumpIfTrue(target)
                | Op::JumpIfNotNullish(target)
                | Op::ForInAcquire(target)
                | Op::ForOfAcquire(target)
                | Op::ForAwaitAcquire(target)
                | Op::PatternAcquire(target)
                | Op::SpreadBegin(_, target)
                | Op::ObjectLiteralBegin(target)
                | Op::ClassBegin { end: target, .. }
                | Op::SuperCallBegin { end: target }
                | Op::SuperReceiverBegin { end: target } => relocate(target),
                _ => {}
            }
        }
    }

    fn statement(&mut self) -> Parsed<bool> {
        if !self.profile.has_iterators() || !self.starts_label() {
            return self.statement_core(None);
        }
        let mut labels = Vec::new();
        let ids = self.transfer_ids();
        while self.starts_label() {
            if self.nesting + labels.len() == MAX_NESTING {
                return Err(SourceLimit);
            }
            let Token::Name(name, _) = self.next() else {
                unreachable!();
            };
            self.expect(":")?;
            if self.reserved_yield_identifier(&name) {
                return Err(GeneratorSyntax);
            }
            if self.in_async_generator() && name == "await" {
                return Err(GeneratorSyntax);
            }
            if self.reserved_await_identifier(&name) {
                return Err(AwaitSyntax);
            }
            if !strict_reference_name(&name, self.await_allowed)
                || self
                    .protected
                    .labels
                    .insert(name.clone(), (ids.0, None))
                    .is_some()
            {
                return Err(Syntax);
            }
            labels.push(name);
        }
        let iteration = ["for", "while", "do"]
            .iter()
            .any(|keyword| self.is(keyword));
        if iteration {
            for name in &labels {
                self.protected.labels.insert(name.clone(), ids);
            }
        }
        // A labelled non-iteration item can transfer directly to its exit.
        self.nesting += labels.len();
        let reachable = self.statement_core(iteration.then_some(ids));
        self.nesting -= labels.len();
        let reachable = reachable?;
        for name in labels {
            self.protected.labels.remove(&name);
        }
        let exits = !iteration && self.has_transfer(ids.0);
        if exits {
            self.transfer_destination(ids.0, TransferKind::Break);
        }
        Ok(reachable || exits)
    }

    fn starts_label(&self) -> bool {
        matches!(self.token(), Token::Name(..))
            && !(self.profile.includes(ScriptProfile::ObjectEnumeration63) && self.is("return"))
            && self
                .tokens
                .get(self.offset + 1)
                .is_some_and(|next| matches!(next.token, Token::Punct(":")))
    }

    fn statement_core(&mut self, loop_ids: Option<(Option<u32>, Option<u32>)>) -> Parsed<bool> {
        if self.unambiguous_assignment_operator() {
            return Err(AssignmentTargetSyntax);
        }
        if self.eat(";") {
            return Ok(true);
        }
        if self.eat("{") {
            self.push_completion();
            self.block_depth += 1;
            let result = self.statement_list(Scope::Block);
            self.block_depth -= 1;
            let reachable = result?;
            self.merge_completion(reachable);
            return Ok(reachable);
        }
        if self.profile.has_bindings() && self.is("var") {
            self.var_declarations(false)?;
            self.semicolon()?;
            return Ok(true);
        }
        if self.is("return") {
            if self.function_depth == 0 && self.profile.includes(ScriptProfile::ObjectEnumeration63)
            {
                // Retain an earlier unsupported production even when its gate was deferred.
                if self.unsupported_pattern || self.unsupported_field_suspension {
                    return Err(Unsupported);
                }
                // Diagnose the keyword before operand lexing can affect error selection.
                return Err(ReturnContextSyntax);
            }
            self.next();
            if self.function_depth == 0 {
                return Err(Syntax);
            }
            let bare = self.is(";")
                || self.is("}")
                || matches!(self.token(), Token::End)
                || self.tokens[self.offset].line_break;
            if bare {
                self.ops.push(Op::Undefined);
            } else {
                let expression = self.expression(1)?;
                self.lower(expression);
            }
            self.semicolon()?;
            self.ops.push(if self.in_async_generator() && !bare {
                Op::AsyncGeneratorReturn
            } else {
                Op::ReturnFunction
            });
            return Ok(false);
        }
        if self.profile.has_promises() && self.eat("throw") {
            if self.tokens[self.offset].line_break {
                return Err(Syntax);
            }
            let expression = self.expression(1)?;
            self.lower(expression);
            self.semicolon()?;
            self.ops.push(Op::Throw);
            return Ok(false);
        }
        if self.eat("if") {
            self.ops.push(Op::ResetCompletion);
            let condition = self.condition()?;
            self.lower(condition);
            let alternate = self.jump(Op::JumpIfFalse(0));
            let yes = self.nested(Self::statement)?;
            if self.eat("else") {
                let end = yes.then(|| self.jump(Op::Jump(0)));
                self.patch(alternate);
                let no = self.nested(Self::statement)?;
                if let Some(end) = end {
                    self.patch(end);
                }
                return Ok(yes || no);
            }
            self.patch(alternate);
            return Ok(true);
        }
        if self.protected_profile() && self.eat("try") {
            return self.try_statement();
        }
        if self.eat("while") {
            self.ops.push(Op::ResetCompletion);
            let (break_to, continue_to) = loop_ids.unwrap_or_else(|| self.transfer_ids());
            let start = self.ops.len() as u32;
            self.transfer_destination(continue_to, TransferKind::Continue);
            let condition = self.condition()?;
            self.lower(condition);
            let end = self.jump(Op::JumpIfFalse(0));
            let body = self.ops.len();
            if self.loop_body(break_to, continue_to)? {
                self.ops.push(Op::Jump(start));
            }
            self.patch(end);
            self.transfer_destination(break_to, TransferKind::Break);
            self.patch_breaks(body);
            return Ok(true);
        }
        if self.eat("do") {
            self.ops.push(Op::ResetCompletion);
            let (break_to, continue_to) = loop_ids.unwrap_or_else(|| self.transfer_ids());
            let start = self.ops.len() as u32;
            let reachable = self.loop_body(break_to, continue_to)?;
            self.expect("while")?;
            let condition = self.condition()?;
            let test_reachable = reachable || self.has_transfer(continue_to);
            if test_reachable {
                self.transfer_destination(continue_to, TransferKind::Continue);
            }
            if test_reachable || self.profile.supports_base_classes() {
                self.lower(condition);
                self.ops.push(Op::JumpIfTrue(start));
            }
            self.eat(";");
            let exits = self.has_transfer(break_to);
            if exits {
                self.transfer_destination(break_to, TransferKind::Break);
            }
            return Ok(self.patch_breaks(start as usize) || test_reachable || exits);
        }
        if self.eat("for") {
            return self.for_statement(loop_ids);
        }
        if self.eat("switch") {
            return self.switch_statement();
        }
        if self.eat("break") {
            if self.protected_profile() {
                return self.transfer(TransferKind::Break);
            }
            let target_depth = self.break_depth.ok_or(Syntax)?;
            self.semicolon()?;
            for _ in target_depth..self.block_depth {
                self.ops.push(Op::LeaveScope);
                self.ops.push(Op::MergeCompletion);
            }
            self.ops.push(Op::Jump(BREAK_TARGET));
            return Ok(false);
        }
        if self.is("continue") {
            if self.protected_profile() {
                self.next();
                return self.transfer(TransferKind::Continue);
            }
            return Err(if self.loop_depth == 0 {
                Syntax
            } else {
                Unsupported
            });
        }
        if self.is("import")
            && self
                .tokens
                .get(self.offset + 1)
                .is_some_and(|next| matches!(next.token, Token::Punct("(")))
        {
            return Err(Unsupported);
        }
        if self.is("function") {
            return Err(self.strict_declaration_error());
        }
        if ["with", "export", "let", "const", "else"]
            .iter()
            .any(|keyword| self.is(keyword))
        {
            return Err(Syntax);
        }
        if self.profile.supports_base_classes() && self.is("class") {
            return Err(ClassSyntax);
        }
        if ["var", "class", "try", "throw", "debugger"]
            .iter()
            .any(|keyword| self.is(keyword))
        {
            return Err(Unsupported);
        }
        if self.profile.has_async() && self.async_function() {
            return Err(
                if self.profile.supports_async_generators()
                    && matches!(self.tokens[self.offset + 2].token, Token::Punct("*"))
                {
                    GeneratorSyntax
                } else {
                    self.strict_declaration_error()
                },
            );
        }
        let expression = self.expression(1)?;
        if self.is(":") && matches!(expression.form, Form::Name(_)) {
            return Err(Unsupported);
        }
        self.semicolon()?;
        self.lower(expression);
        self.ops.push(Op::SetCompletion);
        Ok(true)
    }

    fn switch_statement(&mut self) -> Parsed<bool> {
        let discriminant = self.condition()?;
        self.expect("{")?;

        // Parse headers and bodies in lexical order so functions retain source-order
        // entry indices, then lay out the fragments in dispatch order.
        let enclosing_ops = mem::take(&mut self.ops);
        let enclosing_break_depth = self.break_depth.replace(self.block_depth);
        let (break_to, _) = self.transfer_ids();
        let enclosing_break_to = mem::replace(&mut self.protected.break_to, break_to);
        let switch_scope = self.new_scope();
        let mut declarations = ListDeclarations::default();
        let var_start = self.vars.len();
        let mut clauses = Vec::new();
        let mut tags = Vec::new();
        let mut falls_through = true;
        while !self.eat("}") {
            let selector = if self.eat("case") {
                Some(self.expression(1)?)
            } else {
                self.expect("default")?;
                None
            };
            self.expect(":")?;
            falls_through = self.list_items(Scope::Block, &mut declarations, true)?;
            tags.push(if selector.is_some() {
                Clause::Case
            } else {
                Clause::Default
            });
            clauses.push(SwitchClause {
                selector,
                body: mem::take(&mut self.ops),
            });
        }
        if !declarations.lexicals.is_disjoint(&declarations.functions) {
            return Err(SwitchSyntax);
        }
        self.check_var_conflicts(&declarations, var_start, SwitchSyntax)?;
        self.ops = enclosing_ops;
        self.break_depth = enclosing_break_depth;
        self.protected.break_to = enclosing_break_to;

        let plan = plan_switch(&tags).map_err(|error| match error {
            PlanError::DuplicateDefault { .. } => SwitchSyntax,
            PlanError::Capacity => SourceLimit,
        })?;
        let exit_step = plan.steps().len() - 1;
        let mut offsets = Vec::with_capacity(plan.steps().len());
        let mut branches = Vec::new();
        let mut discriminant = Some(discriminant);
        let mut bindings = Some(declarations.bindings);
        let mut hoisted = Some(declarations.hoisted);
        let mut exit_reachable = falls_through;
        for step in plan.steps() {
            offsets.push(self.ops.len() as u32);
            match *step {
                Step::Discriminant => self.lower(discriminant.take().unwrap()),
                Step::EnterScope => {
                    self.emit_scope(switch_scope, bindings.take().unwrap());
                    self.ops.extend(hoisted.take().unwrap());
                    self.ops.push(Op::ResetCompletion);
                }
                Step::Test { clause, on_match } => {
                    // Retain the discriminant for the next test on the no-match edge.
                    self.ops.push(Op::Dup);
                    self.lower(clauses[clause].selector.take().unwrap());
                    self.ops.push(Op::Binary(Binary::StrictEqual));
                    let unmatched = self.jump(Op::JumpIfFalse(0));
                    self.ops.push(Op::Pop);
                    branches.push((self.jump(Op::Jump(0)), on_match));
                    self.patch(unmatched);
                }
                Step::Jump { to } => {
                    self.ops.push(Op::Pop);
                    branches.push((self.jump(Op::Jump(0)), to));
                    exit_reachable |= to == exit_step;
                }
                Step::Body { clause } => {
                    let mut body = mem::take(&mut clauses[clause].body);
                    Self::relocate_branches(&mut body, 0, self.ops.len() as u32);
                    for (index, op) in body.iter().enumerate() {
                        if matches!(op, Op::Jump(BREAK_TARGET)) {
                            branches.push((self.ops.len() + index, exit_step));
                            exit_reachable = true;
                        }
                    }
                    self.ops.extend(body);
                }
                // When the default and every path return, no normal exit runs.
                // Profile 38 still describes the lexical boundary to verification.
                Step::LeaveScope => {
                    if self.has_transfer(break_to) {
                        self.transfer_destination(break_to, TransferKind::Break);
                        exit_reachable = true;
                    }
                    self.leave_scope(
                        exit_reachable || self.profile.supports_private_class_elements(),
                    );
                }
            }
        }
        for (branch, target) in branches {
            self.ops[branch] = Op::Jump(offsets[target]);
        }
        Ok(exit_reachable)
    }

    fn for_statement(&mut self, loop_ids: Option<(Option<u32>, Option<u32>)>) -> Parsed<bool> {
        if self.profile.supports_async_iteration() {
            if self.is("await") {
                return self.for_await_statement(loop_ids);
            }
            if matches!(self.token(), Token::Name(name, true) if name == "await") {
                return Err(AsyncIterationSyntax);
            }
        }
        let asynchronous = self.profile.has_iterators() && self.is("await");
        if asynchronous {
            if self.static_await_forbidden {
                return Err(ClassSyntax);
            }
            if !self.profile.has_patterns() {
                return Err(Unsupported);
            }
            if !self.await_allowed {
                return Err(Syntax);
            }
            self.next();
        }
        self.expect("(")?;
        self.ops.push(Op::ResetCompletion);
        let per_iteration = self.is("let");
        let lexical = per_iteration || self.is("const");
        let mut bindings = Vec::new();
        let mut lexical_names = BTreeSet::new();
        self.in_allowed = !self.profile.has_bindings();
        // The strict declaration branch takes precedence over the assignment
        // head, including its `let [` lookahead restriction.
        let declaration = lexical || self.is("var");
        if declaration && self.profile.has_for_in() {
            if let Some(reachable) = self.for_declaration(
                lexical,
                per_iteration,
                asynchronous,
                loop_ids,
                &mut bindings,
                &mut lexical_names,
            )? {
                return Ok(reachable);
            }
        } else {
            if let Some(delimiter) = declaration.then(|| self.pattern_loop()).flatten() {
                if asynchronous && delimiter == PatternLoop::In {
                    return Err(Syntax);
                }
                self.next();
                let pattern = self.binding_pattern()?;
                let names = pattern.bound_names();
                let bindings = if lexical {
                    let mut bindings = Vec::new();
                    for name in names {
                        if !lexical_names.insert(name.clone()) {
                            return Err(Syntax);
                        }
                        bindings.push(Binding {
                            name,
                            mutable: per_iteration,
                        });
                    }
                    Some(bindings)
                } else {
                    self.vars.extend(names);
                    None
                };
                self.unsupported_pattern |= asynchronous || delimiter == PatternLoop::In;
                return self.property_or_iterator_loop(
                    IterationTarget::Pattern(pattern, bindings),
                    loop_ids,
                    delimiter,
                );
            }
            if asynchronous {
                self.unsupported_pattern = true;
            }
            if self.profile.has_iterators()
                && declaration
                && self.tokens.get(self.offset + 2).is_some_and(
                    |next| matches!(&next.token, Token::Name(name, false) if name == "of"),
                )
            {
                self.next();
                let name = self.binding_name()?;
                let target = if lexical {
                    IterationTarget::Lexical(Binding {
                        name,
                        mutable: per_iteration,
                    })
                } else {
                    self.vars.push(name.clone());
                    IterationTarget::Name(name)
                };
                return self.property_or_iterator_loop(target, loop_ids, PatternLoop::Of);
            }
            if lexical {
                let enter_at = self.enter_scope(Vec::new());
                self.declarations(&mut bindings, &mut lexical_names, None, Syntax, true)?;
                self.set_scope_bindings(enter_at, bindings.clone());
            } else if !self.is(";") {
                if self.is("var") {
                    if !self.profile.has_bindings() {
                        return Err(Unsupported);
                    }
                    self.var_declarations(true)?;
                } else {
                    let starts_async = self.is("async");
                    let start = self.offset;
                    let pattern_loop = self
                        .profile
                        .has_for_in()
                        .then(|| self.pattern_delimiter(self.offset))
                        .flatten();
                    if let Some(delimiter) = pattern_loop.filter(|kind| {
                        *kind == PatternLoop::In || self.profile.has_object_rest_spread()
                    }) {
                        let enclosing_target = mem::replace(&mut self.for_target, true);
                        let mut invalid_target = None;
                        let pattern = self.assignment_pattern(&mut invalid_target);
                        self.for_target = enclosing_target;
                        let pattern = pattern?;
                        if !self.is(match delimiter {
                            PatternLoop::In => "in",
                            PatternLoop::Of | PatternLoop::AwaitOf => "of",
                        }) {
                            return Err(Syntax);
                        }
                        if let Some((start, end)) = invalid_target {
                            return Err(if delimiter == PatternLoop::In {
                                self.for_in_error(ForInError::InvalidAssignmentTarget, start, end)
                            } else {
                                self.assignment_pattern_syntax()
                            });
                        }
                        if asynchronous && delimiter == PatternLoop::In {
                            return Err(self.for_in_error(
                                ForInError::InvalidAwait,
                                start,
                                self.offset,
                            ));
                        }
                        let target = if self.profile.supports_assignment_patterns() {
                            IterationTarget::Pattern(pattern, None)
                        } else {
                            self.unsupported_pattern = true;
                            IterationTarget::Discard
                        };
                        return self.property_or_iterator_loop(target, loop_ids, delimiter);
                    }
                    let enclosing_target =
                        mem::replace(&mut self.for_target, self.profile.has_for_in());
                    let initializer = self.expression(1);
                    self.for_target = enclosing_target;
                    let initializer = initializer?;
                    let delimiter = if self.profile.has_for_in() && self.is("in") {
                        Some(PatternLoop::In)
                    } else if self.profile.has_iterators() && self.is("of") {
                        Some(PatternLoop::Of)
                    } else {
                        None
                    };
                    if let Some(delimiter) = delimiter {
                        let for_in = delimiter == PatternLoop::In;
                        if for_in && asynchronous {
                            return Err(self.for_in_error(
                                ForInError::InvalidAwait,
                                start,
                                self.offset,
                            ));
                        }
                        let target = match initializer.form {
                            Form::Name(name)
                                if strict_binding_name(&name, self.await_allowed)
                                    && (for_in || !(starts_async && self.offset == start + 1)) =>
                            {
                                IterationTarget::Name(name)
                            }
                            Form::Member(receiver, key) => IterationTarget::Member(receiver, key),
                            Form::PrivateMember(receiver, name) => {
                                IterationTarget::PrivateMember(receiver, name)
                            }
                            Form::SuperMember(key) => IterationTarget::SuperMember(key),
                            Form::OptionalChain(..) if !for_in => return Err(OptionalChainSyntax),
                            Form::Array(_) | Form::Object(_) | Form::Literal(Op::This)
                                if !for_in
                                    && initializer.grouped
                                    && self.profile.supports_assignment_patterns() =>
                            {
                                return Err(self.assignment_pattern_syntax());
                            }
                            Form::Class(_) if !for_in => return Err(ClassSyntax),
                            Form::Template(..) => return Err(TemplateSyntax),
                            Form::Binary(Binary::Exponentiate, ..) if !for_in => {
                                return Err(ExponentiationSyntax)
                            }
                            Form::Coalesce(..) if !for_in => return Err(CoalescingSyntax),
                            _ if !for_in && initializer.is_bitwise_result() => {
                                return Err(BitwiseSyntax);
                            }
                            _ if for_in => {
                                return Err(self.for_in_error(
                                    ForInError::InvalidAssignmentTarget,
                                    start,
                                    self.offset,
                                ));
                            }
                            // Without cover refinement an ungrouped literal
                            // may be a destructuring head gated by the profile.
                            Form::Array(_) | Form::Object(_) if !initializer.grouped => {
                                return Err(Syntax);
                            }
                            _ => return Err(AssignmentTargetSyntax),
                        };
                        return self.property_or_iterator_loop(target, loop_ids, delimiter);
                    }
                    self.lower(initializer);
                    self.ops.push(Op::Pop);
                }
            }
        }
        self.in_allowed = true;
        if asynchronous {
            return Err(Syntax);
        }
        if self.is("in") || self.is("of") {
            return Err(if self.profile.has_iterators() && self.is("of") {
                Syntax
            } else {
                Unsupported
            });
        }
        self.expect(";")?;
        let condition = if self.is(";") {
            None
        } else {
            Some(self.expression(1)?)
        };
        self.expect(";")?;
        let mut update = if self.is(")") {
            None
        } else {
            Some(self.expression(1)?)
        };
        self.expect(")")?;
        let start = if per_iteration {
            self.exit_iteration_scope(&bindings, false);
            self.leave_scope(false);
            let refresh = self.ops.len() as u32;
            self.enter_scope(bindings.clone());
            for binding in bindings.iter().rev() {
                self.ops.push(Op::Initialize(binding.name.clone()));
                self.ops.push(Op::Pop);
            }
            let first = self.jump(Op::JumpIfFalse(0));
            if let Some(update) = update.take() {
                self.lower(update);
                self.ops.push(Op::Pop);
            }
            self.patch(first);
            refresh
        } else {
            self.ops.len() as u32
        };
        if let Some(condition) = condition {
            self.lower(condition);
        } else {
            self.ops.push(Op::Bool(true));
        }
        let exit = self.jump(Op::JumpIfFalse(0));
        let body = self.ops.len();
        let (break_to, continue_to) = loop_ids.unwrap_or_else(|| self.transfer_ids());
        let var_start = self.vars.len();
        let reachable = self.loop_body(break_to, continue_to)?;
        if self.vars[var_start..]
            .iter()
            .any(|name| lexical_names.contains(name))
        {
            return Err(self.strict_declaration_error());
        }
        let continues = self.has_transfer(continue_to);
        if reachable || continues {
            if continues {
                self.transfer_destination(continue_to, TransferKind::Continue);
            }
            if per_iteration {
                self.exit_iteration_scope(&bindings, true);
            } else if let Some(update) = update {
                self.lower(update);
                self.ops.push(Op::Pop);
            }
            self.ops.push(Op::Jump(start));
        } else if self.profile.supports_base_classes() {
            if let Some(update) = update {
                self.lower(update);
                self.ops.push(Op::Pop);
            }
        }
        self.patch(exit);
        self.patch_breaks(body);
        if self.has_transfer(break_to) {
            self.transfer_destination(break_to, TransferKind::Break);
        }
        if lexical {
            self.leave_scope(true);
        }
        Ok(true)
    }

    fn for_await_statement(
        &mut self,
        loop_ids: Option<(Option<u32>, Option<u32>)>,
    ) -> Parsed<bool> {
        if !self.await_allowed || self.static_await_forbidden {
            return Err(AsyncIterationSyntax);
        }
        self.next();
        self.expect("(").map_err(|_| AsyncIterationSyntax)?;
        self.ops.push(Op::ResetCompletion);
        self.in_allowed = false;
        let target = self.for_await_target().map_err(|error| match error {
            Syntax => AsyncIterationSyntax,
            other => other,
        })?;
        self.property_or_iterator_loop(target, loop_ids, PatternLoop::AwaitOf)
    }

    fn for_await_target(&mut self) -> Parsed<IterationTarget> {
        let mutable = self.is("let");
        let lexical = mutable || self.is("const");
        if lexical || self.is("var") {
            self.next();
            let pattern = self.binding_pattern()?;
            if !self.is("of") {
                return Err(AsyncIterationSyntax);
            }
            let bindings = if lexical {
                let mut names = BTreeSet::new();
                let mut bindings = Vec::new();
                for name in pattern.bound_names() {
                    if !names.insert(name.clone()) {
                        return Err(AsyncIterationSyntax);
                    }
                    bindings.push(Binding { name, mutable });
                }
                Some(bindings)
            } else {
                self.vars.extend(pattern.bound_names());
                None
            };
            return Ok(match (pattern, bindings) {
                (Pattern::Name(name), None) => IterationTarget::Name(name),
                (Pattern::Name(_), Some(mut bindings)) => {
                    IterationTarget::Lexical(bindings.pop().unwrap())
                }
                (pattern, bindings) => IterationTarget::Pattern(pattern, bindings),
            });
        }

        if self.pattern_delimiter(self.offset) == Some(PatternLoop::Of) {
            let mut invalid_target = None;
            let pattern = self.assignment_pattern(&mut invalid_target)?;
            if invalid_target.is_some() {
                return Err(AsyncIterationSyntax);
            }
            return Ok(IterationTarget::Pattern(pattern, None));
        }
        let target = self.expression(2)?;
        if !self.is("of") {
            return Err(AsyncIterationSyntax);
        }
        match target.form {
            Form::Name(name) if strict_binding_name(&name, self.await_allowed) => {
                Ok(IterationTarget::Name(name))
            }
            Form::Member(receiver, key) => Ok(IterationTarget::Member(receiver, key)),
            Form::PrivateMember(receiver, name) => {
                Ok(IterationTarget::PrivateMember(receiver, name))
            }
            Form::SuperMember(key) => Ok(IterationTarget::SuperMember(key)),
            _ => Err(AsyncIterationSyntax),
        }
    }

    fn for_in_error(&self, rule: ForInError, start: usize, end: usize) -> CompileError {
        CompileError::ForInSyntax {
            rule,
            start: self.tokens[start].start,
            end: self.tokens[end.saturating_sub(1).max(start)].end,
        }
    }

    fn for_declaration(
        &mut self,
        lexical: bool,
        mutable: bool,
        asynchronous: bool,
        loop_ids: Option<(Option<u32>, Option<u32>)>,
        bindings: &mut Vec<Binding>,
        lexical_names: &mut BTreeSet<String>,
    ) -> Parsed<Option<bool>> {
        let start = self.offset;
        self.next();
        let mut declarators = Vec::new();
        loop {
            let pattern = if matches!(self.token(), Token::Name(name, _) if strict_reference_name(name, self.await_allowed))
            {
                let Token::Name(name, _) = self.next() else {
                    unreachable!()
                };
                Pattern::Name(name)
            } else {
                self.binding_pattern()?
            };
            let initializer = if self.eat("=") {
                Some(self.expression(2)?)
            } else {
                None
            };
            declarators.push((pattern, initializer));
            if !self.eat(",") {
                break;
            }
        }

        let delimiter = if self.is("in") {
            Some(PatternLoop::In)
        } else if self.is("of") {
            Some(PatternLoop::Of)
        } else {
            None
        };
        let invalid_binding = declarators.iter().any(|(pattern, _)| {
            matches!(pattern, Pattern::Name(name) if !strict_binding_name(name, self.await_allowed))
        });
        if invalid_binding {
            return Err(if delimiter == Some(PatternLoop::In) {
                self.for_in_error(ForInError::InvalidBinding, start, self.offset)
            } else {
                self.strict_binding_error()
            });
        }
        if let Some(delimiter) = delimiter {
            let for_in = delimiter == PatternLoop::In;
            if asynchronous && for_in {
                return Err(self.for_in_error(ForInError::InvalidAwait, start, self.offset));
            }
            if declarators.len() != 1 || declarators[0].1.is_some() {
                let rule = if declarators.len() != 1 {
                    ForInError::MultipleDeclarations
                } else {
                    ForInError::DeclarationInitializer
                };
                return Err(if for_in {
                    self.for_in_error(rule, start, self.offset)
                } else {
                    Syntax
                });
            }
            self.unsupported_pattern |= asynchronous;
            let (pattern, _) = declarators.pop().unwrap();
            let iteration_bindings = if lexical {
                let mut names = BTreeSet::new();
                let mut iteration_bindings = Vec::new();
                for name in pattern.bound_names() {
                    if !names.insert(name.clone()) {
                        return Err(if for_in {
                            self.for_in_error(ForInError::DuplicateLexicalName, start, self.offset)
                        } else {
                            self.strict_declaration_error()
                        });
                    }
                    iteration_bindings.push(Binding { name, mutable });
                }
                Some(iteration_bindings)
            } else {
                self.vars.extend(pattern.bound_names());
                None
            };
            let target = match (pattern, iteration_bindings) {
                (Pattern::Name(name), None) => IterationTarget::Name(name),
                (Pattern::Name(_), Some(mut bindings)) => {
                    IterationTarget::Lexical(bindings.pop().unwrap())
                }
                (pattern, bindings) => IterationTarget::Pattern(pattern, bindings),
            };
            return self
                .property_or_iterator_loop(target, loop_ids, delimiter)
                .map(Some);
        }
        if asynchronous {
            return Err(Syntax);
        }

        let enter_at = lexical.then(|| self.enter_scope(Vec::new()));
        for (pattern, initializer) in declarators {
            let names = pattern.bound_names();
            if lexical {
                for name in names {
                    if !lexical_names.insert(name.clone()) {
                        return Err(self.strict_declaration_error());
                    }
                    bindings.push(Binding { name, mutable });
                }
            } else {
                self.vars.extend(names);
            }
            match (pattern, initializer) {
                (Pattern::Name(name), Some(mut initializer)) => {
                    self.infer_definition_name(&mut initializer, name.encode_utf16());
                    self.lower(initializer);
                    self.ops.push(if lexical {
                        Op::Initialize(name)
                    } else {
                        Op::Store(name)
                    });
                    self.ops.push(Op::Pop);
                }
                (Pattern::Name(name), None) if lexical && mutable => {
                    self.ops.push(Op::Undefined);
                    self.ops.push(Op::Initialize(name));
                    self.ops.push(Op::Pop);
                }
                (Pattern::Name(_), None) if !lexical => {}
                (pattern, Some(initializer)) => {
                    self.lower(initializer);
                    self.lower_pattern(
                        pattern,
                        if lexical {
                            BindingMode::Initialize
                        } else {
                            BindingMode::Assign
                        },
                    );
                }
                _ => return Err(self.missing_initializer(true)),
            }
        }
        if let Some(enter_at) = enter_at {
            self.set_scope_bindings(enter_at, bindings.clone());
        }
        Ok(None)
    }

    fn property_or_iterator_loop(
        &mut self,
        target: IterationTarget,
        loop_ids: Option<(Option<u32>, Option<u32>)>,
        delimiter: PatternLoop,
    ) -> Parsed<bool> {
        let delimiter_token = self.offset;
        self.in_allowed = true;
        let rhs = if delimiter == PatternLoop::In {
            self.expect("in")?;
            self.expression(1)?
        } else {
            self.expect("of")?;
            let parsed = self.expression(2);
            if delimiter == PatternLoop::AwaitOf {
                parsed.map_err(|error| match error {
                    Syntax => AsyncIterationSyntax,
                    other => other,
                })?
            } else {
                parsed?
            }
        };
        self.expect(")").map_err(|error| {
            if delimiter == PatternLoop::AwaitOf {
                AsyncIterationSyntax
            } else {
                error
            }
        })?;

        let rhs_bindings = match &target {
            IterationTarget::Lexical(binding) => Some(vec![Binding {
                name: binding.name.clone(),
                mutable: true,
            }]),
            IterationTarget::Pattern(_, Some(bindings)) if !bindings.is_empty() => Some(
                bindings
                    .iter()
                    .map(|binding| Binding {
                        name: binding.name.clone(),
                        mutable: true,
                    })
                    .collect(),
            ),
            _ => None,
        };
        if let Some(rhs_bindings) = rhs_bindings {
            self.enter_scope(rhs_bindings);
            match rhs.form {
                Form::Name(name) => {
                    self.leave_scope(false);
                    self.ops.push(Op::ForOfHeadName(name));
                }
                Form::Member(receiver, key) => {
                    self.property(*receiver, *key);
                    self.leave_scope(true);
                    self.ops.push(Op::Get);
                }
                Form::PrivateMember(receiver, name) => {
                    self.lower(*receiver);
                    self.leave_scope(true);
                    self.ops.push(Op::PrivateGet(name));
                }
                _ => {
                    self.lower(rhs);
                    self.leave_scope(true);
                }
            }
        } else {
            self.lower(rhs);
        }

        let acquire = self.jump(match delimiter {
            PatternLoop::Of => Op::ForOfAcquire(0),
            PatternLoop::AwaitOf => Op::ForAwaitAcquire(0),
            PatternLoop::In => Op::ForInAcquire(0),
        });
        self.ops.push(match delimiter {
            PatternLoop::Of => Op::ForOfStep,
            PatternLoop::AwaitOf => Op::ForAwaitStep,
            PatternLoop::In => Op::ForInStep,
        });
        self.protected.saved += 1;
        let lexical_names = match target {
            IterationTarget::Lexical(binding) => {
                let name = binding.name.clone();
                self.enter_scope(vec![binding]);
                self.ops.push(Op::Initialize(name.clone()));
                self.ops.push(Op::Pop);
                Some(vec![name])
            }
            IterationTarget::Name(name) => {
                self.ops.push(Op::Store(name));
                self.ops.push(Op::Pop);
                None
            }
            IterationTarget::Member(receiver, key) => {
                self.property(*receiver, *key);
                self.ops.push(Op::ForOfSetMember);
                None
            }
            IterationTarget::PrivateMember(receiver, name) => {
                self.lower(*receiver);
                self.ops.push(Op::PrivateSet { name, mode: 1 });
                None
            }
            IterationTarget::SuperMember(key) => {
                self.ops.push(Op::SuperHeadBegin);
                self.prepare_super(*key, 1);
                self.ops.push(Op::SuperFinish(3));
                None
            }
            IterationTarget::Discard => {
                self.ops.push(Op::Pop);
                None
            }
            IterationTarget::Pattern(pattern, bindings) => {
                let mut names = None;
                if let Some(bindings) = bindings {
                    names = Some(
                        bindings
                            .iter()
                            .map(|binding| binding.name.clone())
                            .collect(),
                    );
                    self.enter_scope(bindings);
                }
                let mode = if names.is_some() {
                    BindingMode::Initialize
                } else {
                    BindingMode::Assign
                };
                self.lower_pattern(pattern, mode);
                names
            }
        };

        let (break_to, continue_to) = loop_ids.unwrap_or_else(|| self.transfer_ids());
        let outer_break = mem::replace(&mut self.protected.break_to, break_to);
        let outer_continue = mem::replace(&mut self.protected.continue_to, continue_to);
        let var_start = self.vars.len();
        let body_start = self.offset;
        let reachable = self.nested(Self::statement)?;
        self.protected.break_to = outer_break;
        self.protected.continue_to = outer_continue;
        if let Some(names) = lexical_names {
            if self.vars[var_start..]
                .iter()
                .any(|name| names.contains(name))
            {
                return Err(
                    if delimiter == PatternLoop::In && self.profile.has_for_in() {
                        self.for_in_error(
                            ForInError::LexicalBodyConflict,
                            delimiter_token,
                            self.offset.max(body_start),
                        )
                    } else if delimiter == PatternLoop::AwaitOf {
                        AsyncIterationSyntax
                    } else {
                        self.strict_declaration_error()
                    },
                );
            }
            self.leave_scope(reachable || self.profile.supports_private_class_elements());
        }
        self.transfer_destination(continue_to, TransferKind::Continue);
        self.ops.push(match delimiter {
            PatternLoop::Of => Op::ForOfRepeat,
            PatternLoop::AwaitOf => Op::ForAwaitRepeat,
            PatternLoop::In => Op::ForInRepeat,
        });
        self.protected.saved -= 1;
        self.patch(acquire);
        self.transfer_destination(break_to, TransferKind::Break);
        Ok(true)
    }

    fn loop_body(&mut self, break_to: Option<u32>, continue_to: Option<u32>) -> Parsed<bool> {
        let enclosing_break_to = mem::replace(&mut self.protected.break_to, break_to);
        let enclosing_continue_to = mem::replace(&mut self.protected.continue_to, continue_to);
        if self.protected_profile() {
            self.push_completion();
        }
        let enclosing_break_depth = self.break_depth.replace(self.block_depth);
        self.loop_depth += 1;
        let result = self.nested(Self::statement);
        self.loop_depth -= 1;
        self.break_depth = enclosing_break_depth;
        self.protected.break_to = enclosing_break_to;
        self.protected.continue_to = enclosing_continue_to;
        let reachable = result?;
        if self.protected_profile() {
            self.merge_completion(reachable);
        }
        Ok(reachable)
    }

    fn patch_breaks(&mut self, start: usize) -> bool {
        let mut found = false;
        let target = self.ops.len() as u32;
        for op in &mut self.ops[start..] {
            if matches!(op, Op::Jump(BREAK_TARGET)) {
                *op = Op::Jump(target);
                found = true;
            }
        }
        found
    }

    fn exit_iteration_scope(&mut self, bindings: &[Binding], update: bool) {
        self.ops.push(Op::Bool(update));
        for binding in bindings {
            self.ops.push(Op::Load(binding.name.clone()));
        }
        self.ops.push(Op::LeaveScope);
    }

    fn in_async_generator(&self) -> bool {
        self.profile.supports_async_generators() && self.await_allowed && self.yield_allowed
    }

    fn function_flavor(&mut self, is_async: bool) -> Parsed<FunctionFlavor> {
        let is_generator = self.eat("*");
        // The optional BindingIdentifier follows `function` and its optional `*`.
        // Check its decoded name even when this profile cannot lower the function.
        if matches!(self.token(), Token::Name(name, _) if matches!(name.as_str(), "eval" | "arguments"))
        {
            return Err(BindingSyntax);
        }
        if is_generator {
            if is_async && self.profile.supports_async_generators() {
                return Ok(FunctionFlavor::AsyncGenerator);
            }
            if is_async || !self.profile.supports_generators() {
                return Err(Unsupported);
            }
            Ok(FunctionFlavor::Generator)
        } else if is_async {
            Ok(FunctionFlavor::Async)
        } else {
            Ok(FunctionFlavor::Ordinary)
        }
    }

    fn function(&mut self, flavor: FunctionFlavor) -> Parsed<u32> {
        let is_async = flavor.is_async();
        let enclosing_yield = mem::replace(&mut self.yield_allowed, flavor.is_generator());
        let enclosing_formal_yield =
            mem::replace(&mut self.formal_yield_forbidden, self.yield_allowed);
        let enclosing_await = mem::replace(&mut self.await_allowed, is_async);
        let enclosing_formal_await = mem::take(&mut self.formal_await_forbidden);
        let enclosing_arguments = mem::take(&mut self.class_arguments_forbidden);
        let enclosing_home = mem::take(&mut self.synthetic_home);
        self.expect("(")?;
        if self.profile.has_patterns() {
            self.formal_await_forbidden = is_async;
            let outer_new_target = mem::replace(&mut self.new_target_allowed, true);
            let enclosing_super = mem::take(&mut self.super_allowed);
            let enclosing_derived = mem::take(&mut self.derived_receiver);
            let formals = self.formal_parameters(false, None);
            self.derived_receiver = enclosing_derived;
            self.super_allowed = enclosing_super;
            let formals = formals?;
            self.new_target_allowed = outer_new_target;
            self.await_allowed = enclosing_await;
            self.formal_await_forbidden = enclosing_formal_await;
            self.yield_allowed = enclosing_yield;
            self.formal_yield_forbidden = enclosing_formal_yield;
            self.expect("{")?;
            let result = self.patterned_function(formals, flavor, false, false, None, None);
            self.synthetic_home = enclosing_home;
            self.class_arguments_forbidden = enclosing_arguments;
            return result;
        }
        let mut parameters = Vec::new();
        let mut names = BTreeSet::new();
        while !self.eat(")") {
            let parameter = self.binding_name()?;
            if !names.insert(parameter.clone()) {
                return Err(Syntax);
            }
            parameters.push(parameter);
            if self.is("=") {
                return Err(Unsupported);
            }
            if !self.eat(",") {
                self.expect(")")?;
                break;
            }
        }
        self.await_allowed = enclosing_await;
        self.formal_await_forbidden = enclosing_formal_await;
        self.yield_allowed = enclosing_yield;
        self.formal_yield_forbidden = enclosing_formal_yield;
        self.expect("{")?;
        let result = self.function_body(
            parameters,
            names,
            flavor,
            FunctionKind::Ordinary,
            false,
            None,
        );
        self.synthetic_home = enclosing_home;
        self.class_arguments_forbidden = enclosing_arguments;
        result
    }

    fn reserve_function(&mut self, class_role: Option<ClassRole>) -> u32 {
        self.tables.push(Protection::default());
        self.functions.push(Function {
            name: Vec::new(),
            parameters: Vec::new(),
            formals: None,
            ops: Vec::new(),
            is_async: false,
            is_generator: false,
            is_arrow: false,
            captures_new_target: false,
            captures_derived_receiver: false,
            has_self_binding: false,
            method: None,
            inherits_home: false,
            class_role,
        });
        self.functions.len() as u32
    }

    fn function_body(
        &mut self,
        parameters: Vec<String>,
        names: BTreeSet<String>,
        flavor: FunctionFlavor,
        kind: FunctionKind,
        concise: bool,
        formals: Option<Formals>,
    ) -> Parsed<u32> {
        let is_async = flavor.is_async();
        let is_generator = flavor.is_generator();
        let is_arrow = kind.is_arrow();
        let method = kind.method();
        let inherits_home = is_arrow && self.super_allowed;
        let (index, class_role) = if let FunctionKind::ClassConstructor { entry, .. } = kind {
            let role = if self.is_derived_constructor(entry) {
                ClassRole::ExplicitDerivedConstructor
            } else {
                ClassRole::ExplicitConstructor
            };
            (entry, Some(role))
        } else {
            (self.reserve_function(None), None)
        };
        let enclosing_in = self.in_allowed;
        self.in_allowed = !concise || enclosing_in;
        let enclosing_vars = mem::take(&mut self.vars);
        let enclosing_static_await = mem::take(&mut self.static_await_forbidden);
        let enclosing_yield = mem::replace(&mut self.yield_allowed, is_generator);
        let enclosing_formal_yield = mem::take(&mut self.formal_yield_forbidden);
        let enclosing_await = mem::replace(&mut self.await_allowed, is_async);
        let enclosing_formal_await = mem::take(&mut self.formal_await_forbidden);
        let enclosing_new_target = self.new_target_allowed;
        self.new_target_allowed |= !is_arrow;
        let derived_receiver = is_arrow && self.derived_receiver
            || class_role == Some(ClassRole::ExplicitDerivedConstructor);
        let enclosing_derived = mem::replace(&mut self.derived_receiver, derived_receiver);
        let enclosing_super = mem::replace(
            &mut self.super_allowed,
            method.is_some() || inherits_home || class_role.is_some(),
        );
        let enclosing_ops = mem::take(&mut self.ops);
        let enclosing_protected = mem::take(&mut self.protected);
        let enclosing_loop_depth = mem::take(&mut self.loop_depth);
        let enclosing_block_depth = mem::take(&mut self.block_depth);
        let enclosing_break_depth = self.break_depth.take();
        self.function_depth += 1;
        let formals = formals.map(|formals| self.lower_formals(formals));
        let reachable = if concise {
            self.concise_arrow_body()
        } else {
            self.statement_list(Scope::Function(&names, kind))
        };
        self.function_depth -= 1;
        self.new_target_allowed = enclosing_new_target;
        self.derived_receiver = enclosing_derived;
        self.super_allowed = enclosing_super;
        self.formal_await_forbidden = enclosing_formal_await;
        self.await_allowed = enclosing_await;
        self.yield_allowed = enclosing_yield;
        self.formal_yield_forbidden = enclosing_formal_yield;
        self.static_await_forbidden = enclosing_static_await;
        self.in_allowed = enclosing_in;
        self.vars = enclosing_vars;
        self.loop_depth = enclosing_loop_depth;
        self.block_depth = enclosing_block_depth;
        self.break_depth = enclosing_break_depth;
        let reachable = reachable?;
        if !concise && (reachable || self.protected_profile()) {
            self.ops.push(Op::Undefined);
            self.ops.push(Op::ReturnFunction);
        }
        self.finish_protected(index as usize);
        self.protected = enclosing_protected;
        let captures_new_target = is_arrow
            && self.ops.iter().any(|op| match op {
                Op::LoadNewTarget => true,
                Op::MakeFunction(child) | Op::ObjectLiteralMakeNamed(child) => {
                    self.functions[(*child - 1) as usize].captures_new_target
                }
                _ => false,
            });
        let captures_derived_receiver = is_arrow
            && derived_receiver
            && self.ops.iter().any(|op| match op {
                Op::This | Op::SuperReceiverBegin { .. } | Op::SuperCallBegin { .. } => true,
                Op::MakeFunction(child) | Op::ObjectLiteralMakeNamed(child) => {
                    self.functions[(*child - 1) as usize].captures_derived_receiver
                }
                _ => false,
            });
        let inherits_home = inherits_home
            && (!(derived_receiver || self.synthetic_home)
                || self.ops.iter().any(|op| match op {
                    Op::SuperReference(_) => true,
                    Op::MakeFunction(child) | Op::ObjectLiteralMakeNamed(child) => {
                        self.functions[(*child - 1) as usize].inherits_home
                    }
                    _ => false,
                }));
        self.functions[(index - 1) as usize] = Function {
            name: Vec::new(),
            parameters,
            formals,
            ops: mem::replace(&mut self.ops, enclosing_ops),
            is_async,
            is_generator,
            is_arrow,
            captures_new_target,
            captures_derived_receiver,
            has_self_binding: false,
            method,
            inherits_home,
            class_role,
        };
        Ok(index)
    }

    fn concise_arrow_body(&mut self) -> Parsed<bool> {
        let enter_at = self.enter_scope(Vec::new());
        let Op::EnterScope(bindings) = &mut self.ops[enter_at] else {
            unreachable!()
        };
        self.ops[enter_at] = Op::InstantiateBody(mem::take(bindings), Vec::new(), Vec::new());
        let expression = self.expression(2)?;
        self.lower(expression);
        self.ops.push(Op::ReturnFunction);
        self.leave_scope(false);
        Ok(false)
    }

    fn name_function(&mut self, index: u32, name: impl Iterator<Item = u16>) {
        let function = &mut self.functions[(index - 1) as usize];
        if self.profile.has_async() && !function.has_self_binding {
            function.name.extend(name);
        }
    }

    fn infer_definition_name(&mut self, expression: &mut Expr, name: impl Iterator<Item = u16>) {
        match &mut expression.form {
            Form::Literal(Op::MakeFunction(index)) => self.name_function(*index, name),
            Form::Class(class) if class.binding.is_none() => {
                class.infer_name(ClassName::Inferred(name.collect()));
            }
            _ => {}
        }
    }

    fn condition(&mut self) -> Parsed<Expr> {
        self.expect("(")?;
        let condition = self.expression(1)?;
        self.expect(")")?;
        Ok(condition)
    }

    fn declarations(
        &mut self,
        bindings: &mut Vec<Binding>,
        names: &mut BTreeSet<String>,
        class_names: Option<&BTreeSet<String>>,
        duplicate_name_error: CompileError,
        classic_for: bool,
    ) -> Parsed<()> {
        let conflict = |name: &str| {
            if class_names.is_some_and(|classes| classes.contains(name)) {
                ClassSyntax
            } else {
                duplicate_name_error.clone()
            }
        };
        let mutable = self.eat("let");
        if !mutable {
            self.expect("const")?;
        }
        loop {
            if self.starts_binding_pattern() {
                let pattern = self.binding_pattern()?;
                for name in pattern.bound_names() {
                    if !names.insert(name.clone()) {
                        return Err(conflict(&name));
                    }
                    bindings.push(Binding { name, mutable });
                }
                self.pattern_declarator(pattern, BindingMode::Initialize, classic_for)?;
                if self.eat(",") {
                    continue;
                }
                return Ok(());
            }
            let name = self.binding_name()?;
            if !names.insert(name.clone()) {
                return Err(conflict(&name));
            }
            if self.eat("=") {
                let mut initializer = self.expression(2)?;
                self.infer_definition_name(&mut initializer, name.encode_utf16());
                self.lower(initializer);
            } else if self.is("in") || self.is("of") {
                return Err(Unsupported);
            } else if mutable {
                self.ops.push(Op::Undefined);
            } else {
                return Err(self.missing_initializer(classic_for));
            }
            self.ops.push(Op::Initialize(name.clone()));
            self.ops.push(Op::Pop);
            bindings.push(Binding { name, mutable });
            if !self.eat(",") {
                return Ok(());
            }
        }
    }

    fn protected_profile(&self) -> bool {
        self.profile.has_protected()
    }

    fn new_scope(&mut self) -> Option<u32> {
        self.protected_profile().then(|| {
            let id = self.protected.next_scope;
            self.protected.next_scope += 1;
            self.protected.scopes.push(ScopeAnchor::Lexical(id));
            id
        })
    }

    fn emit_scope(&mut self, id: Option<u32>, mut bindings: Vec<Binding>) {
        // The internal anchor travels with its opener when clause fragments and
        // declaration prologues move. It is stripped before publishing any code.
        if let Some(id) = id {
            bindings.push(Binding {
                name: format!("\0{id}"),
                mutable: false,
            });
        }
        self.ops.push(Op::EnterScope(bindings));
    }

    fn enter_scope(&mut self, bindings: Vec<Binding>) -> usize {
        let pc = self.ops.len();
        let id = self.new_scope();
        self.emit_scope(id, bindings);
        pc
    }

    fn set_scope_bindings(&mut self, pc: usize, mut bindings: Vec<Binding>) {
        let Op::EnterScope(old) = &mut self.ops[pc] else {
            unreachable!()
        };
        bindings.append(old);
        *old = bindings;
    }

    fn leave_scope(&mut self, emit: bool) {
        if self.protected_profile() {
            self.protected.scopes.pop().unwrap();
        }
        if emit {
            self.ops.push(Op::LeaveScope);
        }
    }

    fn push_completion(&mut self) {
        self.protected.saved += 1;
        self.ops.push(Op::PushCompletion);
    }

    fn merge_completion(&mut self, emit: bool) {
        self.protected.saved -= 1;
        if emit {
            self.ops.push(Op::MergeCompletion);
        }
    }

    fn transfer_ids(&mut self) -> (Option<u32>, Option<u32>) {
        if !self.protected_profile() {
            return (None, None);
        }
        let id = self.protected.next_transfer;
        self.protected.next_transfer += 2;
        (Some(id), Some(id + 1))
    }

    fn transfer(&mut self, kind: TransferKind) -> Parsed<bool> {
        let start = self.offset - 1;
        let labelled =
            matches!(self.token(), Token::Name(..)) && !self.tokens[self.offset].line_break;
        let ids = if labelled {
            if !self.profile.has_iterators() {
                return Err(Unsupported);
            }
            let Token::Name(name, _) = self.next() else {
                unreachable!();
            };
            self.protected.labels.get(&name).copied()
        } else {
            Some((self.protected.break_to, self.protected.continue_to))
        };
        self.semicolon()?;
        let target = ids
            .and_then(|(break_to, continue_to)| match kind {
                TransferKind::Break => break_to,
                TransferKind::Continue => continue_to,
            })
            .ok_or_else(|| {
                if labelled && self.profile.has_for_in() {
                    self.for_in_error(ForInError::InvalidLabelledTransfer, start, self.offset)
                } else {
                    Syntax
                }
            })?;
        self.protected.used_transfers.insert(target);
        self.ops.push(match kind {
            TransferKind::Break => Op::Break(target),
            TransferKind::Continue => Op::Continue(target),
        });
        Ok(false)
    }

    fn has_transfer(&self, id: Option<u32>) -> bool {
        id.is_some_and(|id| self.protected.used_transfers.contains(&id))
    }

    fn transfer_destination(&mut self, id: Option<u32>, kind: TransferKind) {
        if let Some(id) = id {
            let scope = *self.protected.scopes.last().unwrap();
            self.protected
                .destinations
                .insert(id, (scope, self.protected.saved));
            self.ops.push(Op::ReceiveTransfer(id, kind));
        }
    }

    fn try_statement(&mut self) -> Parsed<bool> {
        self.expect("{")?;
        let id = self.protected.regions.len() as u32;
        self.protected.regions.push((None, false));
        // Branches can select this statement but must land outside its first phase.
        self.ops.push(Op::Nop);
        self.ops.push(Op::EnterTry(id));
        self.protected.saved += 1;
        self.statement_list(Scope::Block)?;
        self.ops.push(Op::EndPhase(id));

        let has_catch = self.eat("catch");
        if has_catch {
            let mut pattern = None;
            let parameter = self.eat("(");
            let binding = if parameter && self.starts_binding_pattern() {
                pattern = Some(self.binding_pattern()?);
                self.expect(")")?;
                None
            } else if parameter {
                let name = self.binding_name()?;
                self.expect(")")?;
                Some(name)
            } else {
                None
            };
            self.expect("{")?;
            self.ops.push(Op::CatchEntry(id));
            let has_pattern = pattern.is_some();
            if let Some(pattern) = pattern {
                let mut names = BTreeSet::new();
                for name in pattern.bound_names() {
                    if !names.insert(name) {
                        return Err(Syntax);
                    }
                }
                let bindings = pattern
                    .bound_names()
                    .into_iter()
                    .map(|name| Binding {
                        name,
                        mutable: true,
                    })
                    .collect();
                self.enter_scope(bindings);
                self.lower_pattern(pattern, BindingMode::Initialize);
                self.statement_list(Scope::PatternCatch(&names))?;
                self.leave_scope(false);
            } else if let Some(binding) = &binding {
                self.protected.scopes.push(ScopeAnchor::Catch(id));
                self.statement_list(Scope::Catch(binding))?;
                self.leave_scope(false);
            } else {
                self.statement_list(Scope::Block)?;
            }
            self.protected.regions[id as usize] = (binding, has_pattern);
            self.ops.push(Op::EndPhase(id));
        }
        if self.eat("finally") {
            self.expect("{")?;
            self.ops.push(Op::FinallyEntry(id));
            self.statement_list(Scope::Block)?;
            self.ops.push(Op::EndPhase(id));
        } else if !has_catch {
            return Err(Syntax);
        }
        self.protected.saved -= 1;
        // The documented region end is an ordinary instruction.
        self.ops.push(Op::Nop);
        Ok(true)
    }

    fn finish_protected(&mut self, function: usize) {
        if !self.protected_profile() {
            return;
        }
        let mut tables = Protection::default();
        let mut region_ids = BTreeMap::new();
        let mut destination_ids = BTreeMap::new();
        let mut scopes = BTreeMap::new();
        let mut active = Vec::new();
        let mut destinations = Vec::new();
        for pc in 0..self.ops.len() {
            match &mut self.ops[pc] {
                Op::EnterScope(bindings) | Op::InstantiateBody(bindings, _, _) => {
                    let anchor = bindings.pop().unwrap();
                    let id = anchor.name[1..].parse().unwrap();
                    scopes.insert(ScopeAnchor::Lexical(id), pc);
                }
                Op::EnterTry(id) => {
                    let index = tables.regions.len();
                    region_ids.insert(*id, index);
                    tables.regions.push(Region {
                        try_entry: pc,
                        catch_entry: None,
                        finally_entry: None,
                        end: 0,
                        binding: self.protected.regions[*id as usize].0.take(),
                        patterned_catch: self.protected.regions[*id as usize].1,
                        parent: active.last().copied(),
                    });
                    *id = index as u32;
                    active.push(index);
                }
                Op::CatchEntry(id) => {
                    scopes.insert(ScopeAnchor::Catch(*id), pc);
                    let index = region_ids[id];
                    tables.regions[index].catch_entry = Some(pc);
                    *id = index as u32;
                }
                Op::FinallyEntry(id) => {
                    let index = region_ids[id];
                    tables.regions[index].finally_entry = Some(pc);
                    *id = index as u32;
                }
                Op::EndPhase(id) => {
                    let original = *id;
                    let index = region_ids[id];
                    *id = index as u32;
                    if !matches!(self.ops.get(pc + 1), Some(Op::CatchEntry(next) | Op::FinallyEntry(next)) if *next == original)
                    {
                        active.pop();
                        tables.regions[index].end = pc + 1;
                    }
                }
                Op::ReceiveTransfer(id, _) => {
                    let index = destinations.len();
                    destination_ids.insert(*id, index);
                    let (scope, completions) = self.protected.destinations[id];
                    destinations.push((pc, scope, completions));
                    *id = index as u32;
                }
                _ => {}
            }
        }
        for op in &mut self.ops {
            if let Op::Break(id) | Op::Continue(id) = op {
                *id = destination_ids[id] as u32;
            }
        }
        tables.destinations = destinations
            .into_iter()
            .map(|(offset, scope, completions)| Destination {
                offset,
                scope: scopes[&scope],
                operands: 0,
                completions,
                accumulator: None,
            })
            .collect();
        self.tables[function] = tables;
    }

    fn reserved_yield_identifier(&self, name: &str) -> bool {
        name == "yield" && self.profile.supports_generators()
    }

    fn reserved_await_identifier(&self, name: &str) -> bool {
        self.profile.supports_named_async_functions() && self.await_allowed && name == "await"
    }

    fn binding_name(&mut self) -> Parsed<String> {
        match self.next() {
            Token::Name(name, _)
                if self.reserved_yield_identifier(&name)
                    || self.in_async_generator() && name == "await" =>
            {
                Err(GeneratorSyntax)
            }
            Token::Name(name, _) if self.reserved_await_identifier(&name) => Err(BindingSyntax),
            Token::Name(name, _) => {
                if strict_binding_name(&name, self.await_allowed) {
                    Ok(name)
                } else {
                    Err(self.strict_binding_error())
                }
            }
            Token::Punct("{" | "[" | "...") => Err(Unsupported),
            _ => Err(Syntax),
        }
    }

    fn expression(&mut self, minimum: u8) -> Parsed<Expr> {
        self.nested(|parser| parser.pratt(minimum))
    }

    fn expression_with_in(&mut self, minimum: u8) -> Parsed<Expr> {
        let previous = mem::replace(&mut self.in_allowed, true);
        let result = self.expression(minimum);
        self.in_allowed = previous;
        result
    }

    fn update_expression(&self, mode: UpdateMode, target: Expr) -> Parsed<Expr> {
        match &target.form {
            Form::Name(name) if strict_binding_name(name, self.await_allowed) => (),
            Form::Member(..) | Form::PrivateMember(..) | Form::SuperMember(_) => (),
            Form::OptionalChain(..) => return Err(OptionalChainSyntax),
            Form::Class(_) => return Err(ClassSyntax),
            Form::Template(..) => return Err(TemplateSyntax),
            Form::Literal(Op::LoadNewTarget) => return Err(NewTargetSyntax),
            Form::Binary(Binary::Exponentiate, ..) => return Err(ExponentiationSyntax),
            Form::Coalesce(..) => return Err(CoalescingSyntax),
            _ if target.is_bitwise_result() => return Err(BitwiseSyntax),
            _ => return Err(AssignmentTargetSyntax),
        }
        let depth = target.depth;
        Expr::new(Form::Update(mode, Box::new(target)), depth)
    }

    /// Use the arrow token to resolve the cover grammar before consuming a head.
    /// Parenthesized expressions and async calls without that token stay on the
    /// ordinary expression path.
    fn arrow_head(&mut self) -> Parsed<Option<bool>> {
        if self.regexp_source.is_some() {
            if let Some(arrow) = self.regexp_arrow_after(self.offset, Probe::Formals) {
                return if arrow.line_break {
                    Err(Syntax)
                } else {
                    Ok(Some(false))
                };
            }
            if self.is("async") {
                let start = self.offset + 1;
                let line_break = self.tokens[start].line_break;
                let paren = matches!(self.tokens[start].token, Token::Punct("("));
                if let Some(arrow) = self.regexp_arrow_after(start, Probe::AsyncFormals) {
                    if paren && line_break || !line_break && arrow.line_break {
                        return Err(Syntax);
                    }
                    if !line_break {
                        return Ok(Some(true));
                    }
                }
            }
            return Ok(None);
        }
        let followed_by_arrow = |start: usize| {
            let end = match self.tokens.get(start)?.token {
                Token::Name(..) => start,
                Token::Punct("(") => self.closing_parens[start]?,
                _ => return None,
            };
            self.tokens
                .get(end + 1)
                .filter(|token| matches!(token.token, Token::Punct("=>")))
        };
        if let Some(arrow) = followed_by_arrow(self.offset) {
            if arrow.line_break {
                return Err(Syntax);
            }
            return Ok(Some(false));
        }
        if self.is("async") {
            let start = self.offset + 1;
            let parameters = &self.tokens[start];
            if let Some(arrow) = followed_by_arrow(start) {
                if parameters.line_break {
                    // A bare identifier can start a separate arrow after ASI.
                    // Parentheses would continue the original expression as a call.
                    if matches!(parameters.token, Token::Punct("(")) {
                        return Err(Syntax);
                    }
                } else if arrow.line_break {
                    return Err(Syntax);
                } else {
                    return Ok(Some(true));
                }
            }
        }
        Ok(None)
    }

    fn regexp_arrow_after(&mut self, start: usize, kind: Probe) -> Option<ProbeEnd> {
        let end = match self.tokens[start].token {
            Token::Name(..) => ProbeEnd::from_lexeme(&self.tokens[start + 1]),
            Token::Punct("(")
                if matches!(
                    self.tokens[start + 1].token,
                    Token::Name(..) | Token::Punct("[" | "{" | "..." | ")")
                ) =>
            {
                self.delimiter_lookahead(start, kind)?
            }
            _ => return None,
        };
        (end.punct == Some("=>")).then_some(end)
    }

    fn arrow(&mut self, is_async: bool) -> Parsed<Expr> {
        let flavor = if is_async {
            FunctionFlavor::Async
        } else {
            FunctionFlavor::Ordinary
        };
        let enclosing_formal_yield = self.formal_yield_forbidden;
        self.formal_yield_forbidden |= self.yield_allowed;
        if is_async {
            self.expect("async")?;
        }
        let enclosing_await = self.await_allowed;
        let enclosing_formal_await = self.formal_await_forbidden;
        self.await_allowed |= is_async;
        self.formal_await_forbidden |= self.await_allowed;
        if self.profile.has_patterns() && self.eat("(") {
            let formals = self.formal_parameters(true, None)?;
            self.expect("=>")?;
            self.await_allowed = enclosing_await;
            self.formal_await_forbidden = enclosing_formal_await;
            self.formal_yield_forbidden = enclosing_formal_yield;
            let concise = !self.eat("{");
            let index = self.nested(|parser| {
                parser.patterned_function(formals, flavor, true, concise, None, None)
            })?;
            return Expr::new(Form::Literal(Op::MakeFunction(index)), 0);
        }
        let mut parameters = Vec::new();
        let mut names = BTreeSet::new();
        let mut simple = true;
        if self.eat("(") {
            while !self.eat(")") {
                let rest = self.eat("...");
                simple &= !rest && !matches!(self.token(), Token::Punct("{" | "["));
                self.formal_binding(&mut parameters, &mut names)?;
                if rest {
                    self.expect(")")?;
                    break;
                }
                if self.eat("=") {
                    simple = false;
                    self.expression_with_in(2)?;
                }
                if !self.eat(",") {
                    self.expect(")")?;
                    break;
                }
            }
        } else {
            self.formal_identifier(&mut parameters, &mut names)?;
        }
        self.expect("=>")?;
        self.await_allowed = enclosing_await;
        self.formal_await_forbidden = enclosing_formal_await;
        self.formal_yield_forbidden = enclosing_formal_yield;
        let concise = !self.eat("{");
        let kind = if simple {
            FunctionKind::Arrow
        } else {
            FunctionKind::NonSimpleArrow
        };
        let index = self.nested(|parser| {
            parser.function_body(parameters, names, flavor, kind, concise, None)
        })?;
        if !simple {
            return Err(Unsupported);
        }
        Expr::new(Form::Literal(Op::MakeFunction(index)), 0)
    }

    fn formal_identifier(
        &mut self,
        parameters: &mut Vec<String>,
        names: &mut BTreeSet<String>,
    ) -> Parsed<()> {
        let Token::Name(name, _) = self.next() else {
            return Err(Syntax);
        };
        if !strict_binding_name(&name, self.await_allowed) || !names.insert(name.clone()) {
            return Err(ArrowSyntax);
        }
        parameters.push(name);
        Ok(())
    }

    // Check the shape and early binding errors of unsupported non-simple heads.
    fn formal_binding(
        &mut self,
        parameters: &mut Vec<String>,
        names: &mut BTreeSet<String>,
    ) -> Parsed<()> {
        let object = self.eat("{");
        if !object && !self.eat("[") {
            return self.formal_identifier(parameters, names);
        }
        let end = if object { "}" } else { "]" };
        while !self.eat(end) {
            if !object && self.eat(",") {
                continue;
            }
            let rest = self.eat("...");
            if object && !rest {
                match self.token() {
                    Token::Name(..)
                        if !matches!(self.tokens[self.offset + 1].token, Token::Punct(":")) =>
                    {
                        self.formal_identifier(parameters, names)?
                    }
                    Token::Name(..)
                    | Token::String(..)
                    | Token::Number(..)
                    | Token::BigInt(..)
                    | Token::Punct("[") => {
                        if self.eat("[") {
                            self.expression_with_in(2)?;
                            self.expect("]")?;
                        } else {
                            self.next();
                        }
                        self.expect(":")?;
                        self.nested(|parser| parser.formal_binding(parameters, names))?;
                    }
                    _ => return Err(Syntax),
                }
            } else if object {
                self.formal_identifier(parameters, names)?;
            } else {
                self.nested(|parser| parser.formal_binding(parameters, names))?;
            }
            if rest {
                return self.expect(end);
            }
            if self.eat("=") {
                self.expression_with_in(2)?;
            }
            if !self.eat(",") {
                return self.expect(end);
            }
        }
        Ok(())
    }

    fn pratt(&mut self, minimum: u8) -> Parsed<Expr> {
        let is_yield = minimum <= 2 && self.yield_allowed && self.is("yield");
        let arrow = if !is_yield && minimum <= 2 && self.profile.has_bindings() {
            self.arrow_head()?
        } else {
            None
        };
        let mut left = if is_yield {
            self.yield_expression()?
        } else if let Some(is_async) = arrow {
            self.arrow(is_async)?
        } else if minimum <= 2
            && self.profile.has_object_rest_spread()
            && self.starts_assignment_pattern()
        {
            let mut invalid_target = None;
            let pattern = self.assignment_pattern(&mut invalid_target)?;
            if invalid_target.is_some() {
                return Err(self.assignment_pattern_syntax());
            }
            self.expect("=")?;
            let rhs = self.expression(2)?;
            if self.profile.supports_assignment_patterns() {
                let depth = rhs.depth.max(pattern.depth());
                Expr::new(Form::AssignPattern(Box::new(pattern), Box::new(rhs)), depth)?
            } else {
                self.unsupported_pattern = true;
                Expr::new(Form::Literal(Op::Undefined), 0)?
            }
        } else if matches!(self.token(), Token::PrivateName(_)) {
            // PrivateIdentifier is only an operand of the dedicated relational
            // production. Parsing at shift precedence excludes other relations.
            if minimum > RELATIONAL_PRECEDENCE || !self.in_allowed {
                return Err(ClassSyntax);
            }
            let Token::PrivateName(name) = self.next() else {
                unreachable!();
            };
            self.expect("in").map_err(|_| ClassSyntax)?;
            let name = self.private_name_use(name)?;
            let rhs = self.expression(RELATIONAL_PRECEDENCE + 1)?;
            let depth = rhs.depth;
            Expr::new(Form::PrivateIn(name, Box::new(rhs)), depth)?
        } else {
            let prefix_update = self.is("++") || self.is("--");
            let left = self.prefix()?;
            let left = if prefix_update || left.is_ungrouped_unary() {
                left
            } else {
                self.suffix(left, true)?
            };
            if self.profile.has_bindings() && !self.tokens[self.offset].line_break {
                if self.eat("++") {
                    self.update_expression(UpdateMode::PostfixIncrement, left)?
                } else if self.eat("--") {
                    self.update_expression(UpdateMode::PostfixDecrement, left)?
                } else {
                    left
                }
            } else {
                left
            }
        };
        // An ungrouped arrow or yield only participates in the outer sequence.
        if (is_yield || arrow.is_some()) && (!self.is(",") || minimum > 1) {
            if arrow.is_some() && self.unambiguous_assignment_operator() {
                return Err(AssignmentTargetSyntax);
            }
            return Ok(left);
        }
        loop {
            if minimum <= 3 && self.eat("?") {
                let yes = self.expression_with_in(2)?;
                self.expect(":")?;
                let no = self.expression(2)?;
                let depth = left.depth.max(yes.depth).max(no.depth);
                left = Expr::new(
                    Form::Conditional(Box::new(left), Box::new(yes), Box::new(no)),
                    depth,
                )?;
                continue;
            }
            let Some((operator, precedence)) = self.infix() else {
                if self.profile.has_bindings() && self.is("=>") {
                    return Err(Syntax);
                }
                if minimum <= 2 && self.unsupported_infix() {
                    if self.unsupported_assignment() {
                        match left.form {
                            Form::Template(..) => return Err(TemplateSyntax),
                            Form::Coalesce(..) => return Err(CoalescingSyntax),
                            Form::Binary(Binary::Exponentiate, ..) => {
                                return Err(ExponentiationSyntax)
                            }
                            _ if left.is_bitwise_result() => return Err(BitwiseSyntax),
                            _ => {}
                        }
                    }
                    return Err(Unsupported);
                }
                return Ok(left);
            };
            if precedence < minimum {
                return Ok(left);
            }
            if !left.grouped
                && matches!(
                    (&operator, &left.form),
                    (Infix::Coalesce, Form::Logical(..)) | (Infix::Logical(_), Form::Coalesce(..))
                )
            {
                return Err(CoalescingSyntax);
            }
            if matches!(
                operator,
                Infix::Binary(Binary::Divide) | Infix::Assign(Some(Binary::Divide))
            ) {
                if let Some(source) = &mut self.regexp_source {
                    let lexeme = &self.tokens[self.offset];
                    let start = source.unit_offset(lexeme.start);
                    super::regexp_literal::verify_division(
                        self.profile,
                        &source.units[start..],
                        lexeme.end - lexeme.start,
                        &mut source.fuel,
                    )
                    .map_err(super::regexp_literal::source_error)?;
                }
            }
            self.next();
            let exponentiation = matches!(operator, Infix::Binary(Binary::Exponentiate));
            if exponentiation && left.is_ungrouped_unary() {
                return Err(ExponentiationSyntax);
            }
            let assignment = matches!(operator, Infix::Assign(_) | Infix::LogicalAssign(_));
            if assignment {
                match &left.form {
                    Form::Name(name) if strict_binding_name(name, self.await_allowed) => (),
                    Form::Member(..) | Form::PrivateMember(..) | Form::SuperMember(_) => (),
                    Form::OptionalChain(..) => return Err(OptionalChainSyntax),
                    Form::Array(_) | Form::Object(_)
                        if self.profile.supports_assignment_patterns()
                            && left.grouped
                            && matches!(operator, Infix::Assign(None)) =>
                    {
                        return Err(self.assignment_pattern_syntax());
                    }
                    _ if matches!(operator, Infix::LogicalAssign(_))
                        && self
                            .profile
                            .supports_optional_chains_and_logical_assignment() =>
                    {
                        return Err(LogicalAssignmentSyntax);
                    }
                    Form::Class(_) => return Err(ClassSyntax),
                    Form::Template(..) => return Err(TemplateSyntax),
                    Form::Literal(Op::LoadNewTarget) => return Err(NewTargetSyntax),
                    Form::Literal(Op::MakeFunction(index))
                        if self.functions[(*index - 1) as usize].is_async
                            && self.functions[(*index - 1) as usize].is_generator =>
                    {
                        return Err(GeneratorSyntax);
                    }
                    _ if matches!(operator, Infix::Assign(Some(Binary::Exponentiate))) => {
                        return Err(ExponentiationSyntax);
                    }
                    _ if matches!(operator, Infix::Assign(Some(op)) if op.is_bitwise())
                        || left.is_bitwise_result() =>
                    {
                        return Err(BitwiseSyntax);
                    }
                    Form::Binary(Binary::Exponentiate, ..) => return Err(ExponentiationSyntax),
                    Form::Coalesce(..) => return Err(CoalescingSyntax),
                    // An ungrouped literal can be reinterpreted as an
                    // assignment pattern when the profile supports it.
                    Form::Array(_) | Form::Object(_)
                        if !left.grouped && matches!(operator, Infix::Assign(None)) =>
                    {
                        return Err(Syntax);
                    }
                    _ => return Err(AssignmentTargetSyntax),
                }
            }
            if matches!(operator, Infix::LogicalAssign(_))
                && !self
                    .profile
                    .supports_optional_chains_and_logical_assignment()
            {
                match left.form {
                    Form::Name(_) => {}
                    Form::PrivateMember(..) => {
                        // Logical assignment to a member is independently gated.
                        // Continue through the class to validate private uses.
                        self.unsupported_pattern = true;
                    }
                    _ => return Err(Unsupported),
                }
            }
            let right_associative = exponentiation || assignment;
            // Coalescing binds at the short-circuit level, but its right
            // operand begins at the bitwise-OR level.
            let right_minimum = if matches!(operator, Infix::Coalesce) {
                match self.arrow_head() {
                    Ok(None) => (),
                    Ok(Some(_)) | Err(Syntax) => return Err(CoalescingSyntax),
                    Err(error) => return Err(error),
                }
                BITWISE_OR_PRECEDENCE
            } else {
                precedence + u8::from(!right_associative)
            };
            let mut right = self.expression(right_minimum)?;
            if let (Infix::Assign(None) | Infix::LogicalAssign(_), Form::Name(name)) =
                (&operator, &left.form)
            {
                // A grouped assignment target is not an IdentifierRef. Preserve
                // the inherited function encoding for historical profiles.
                if !left.grouped || !self.profile.supports_base_classes() {
                    self.infer_definition_name(&mut right, name.encode_utf16());
                }
            }
            let depth = left.depth.max(right.depth);
            let left_box = Box::new(left);
            let right_box = Box::new(right);
            let form = match operator {
                Infix::Binary(op) => Form::Binary(op, left_box, right_box),
                Infix::Logical(op) => Form::Logical(op, left_box, right_box),
                Infix::Coalesce => Form::Coalesce(left_box, right_box),
                Infix::Assign(op) => Form::Assign(op, left_box, right_box),
                Infix::LogicalAssign(_)
                    if !self
                        .profile
                        .supports_optional_chains_and_logical_assignment()
                        && matches!(left_box.form, Form::PrivateMember(..)) =>
                {
                    Form::Literal(Op::Undefined)
                }
                Infix::LogicalAssign(op) => Form::LogicalAssign(op, left_box, right_box),
                Infix::Sequence => Form::Sequence(left_box, right_box),
            };
            left = Expr::new(form, depth)?;
        }
    }

    // At a statement boundary a slash followed by "=" can start a RegExp
    // literal. Let the expression parser choose the lexical goal there.
    fn unambiguous_assignment_operator(&self) -> bool {
        !self.is("/=")
            && matches!(
                self.infix(),
                Some((Infix::Assign(_) | Infix::LogicalAssign(_), _))
            )
    }

    fn unsupported_assignment(&self) -> bool {
        matches!(
            self.token(),
            Token::Punct(
                "**=" | "??=" | "&&=" | "||=" | "&=" | "|=" | "^=" | "<<=" | ">>=" | ">>>="
            )
        )
    }

    fn unsupported_infix(&self) -> bool {
        match self.token() {
            Token::Punct("=>") => {
                !self.profile.has_bindings() && !self.tokens[self.offset].line_break
            }
            Token::Punct("++" | "--") => !self.tokens[self.offset].line_break,
            Token::Punct("**" | "??" | "?." | "&" | "|" | "^" | "<<" | ">>" | ">>>") => true,
            Token::Name(name, false) => {
                !self.profile.has_bindings() && (name == "instanceof" || name == "in")
            }
            _ => self.unsupported_assignment(),
        }
    }

    fn infix(&self) -> Option<(Infix, u8)> {
        if self.profile.has_bindings() {
            if self.is("instanceof") {
                return Some((Infix::Binary(Binary::Instanceof), RELATIONAL_PRECEDENCE));
            }
            if self.in_allowed && self.is("in") {
                return Some((Infix::Binary(Binary::In), RELATIONAL_PRECEDENCE));
            }
        }
        let Token::Punct(text) = self.token() else {
            return None;
        };
        use Binary::*;
        let bitwise = self.profile.has_bitwise();
        Some(match *text {
            "," => (Infix::Sequence, 1),
            "=" => (Infix::Assign(None), 2),
            "&&=" if self.profile.supports_base_classes() => {
                (Infix::LogicalAssign(LogicalAssignment::And), 2)
            }
            "||=" if self.profile.supports_base_classes() => {
                (Infix::LogicalAssign(LogicalAssignment::Or), 2)
            }
            "??=" if self.profile.supports_base_classes() => {
                (Infix::LogicalAssign(LogicalAssignment::Nullish), 2)
            }
            "+=" => (Infix::Assign(Some(Add)), 2),
            "-=" => (Infix::Assign(Some(Subtract)), 2),
            "*=" => (Infix::Assign(Some(Multiply)), 2),
            "/=" => (Infix::Assign(Some(Divide)), 2),
            "%=" => (Infix::Assign(Some(Remainder)), 2),
            "**=" if self.profile.has_exponentiation() => (Infix::Assign(Some(Exponentiate)), 2),
            "&=" if bitwise => (Infix::Assign(Some(BitAnd)), 2),
            "|=" if bitwise => (Infix::Assign(Some(BitOr)), 2),
            "^=" if bitwise => (Infix::Assign(Some(BitXor)), 2),
            "<<=" if bitwise => (Infix::Assign(Some(ShiftLeft)), 2),
            ">>=" if bitwise => (Infix::Assign(Some(ShiftRight)), 2),
            ">>>=" if bitwise => (Infix::Assign(Some(UnsignedShiftRight)), 2),
            "||" => (Infix::Logical(true), 4),
            "??" if self.profile.has_coalescing() => (Infix::Coalesce, 4),
            "&&" => (Infix::Logical(false), 5),
            "|" if bitwise => (Infix::Binary(BitOr), BITWISE_OR_PRECEDENCE),
            "^" if bitwise => (Infix::Binary(BitXor), 7),
            "&" if bitwise => (Infix::Binary(BitAnd), 8),
            "==" => (Infix::Binary(Equal), EQUALITY_PRECEDENCE),
            "!=" => (Infix::Binary(NotEqual), EQUALITY_PRECEDENCE),
            "===" => (Infix::Binary(StrictEqual), EQUALITY_PRECEDENCE),
            "!==" => (Infix::Binary(StrictNotEqual), EQUALITY_PRECEDENCE),
            "<" => (Infix::Binary(Less), RELATIONAL_PRECEDENCE),
            "<=" => (Infix::Binary(LessEqual), RELATIONAL_PRECEDENCE),
            ">" => (Infix::Binary(Greater), RELATIONAL_PRECEDENCE),
            ">=" => (Infix::Binary(GreaterEqual), RELATIONAL_PRECEDENCE),
            "<<" if bitwise => (Infix::Binary(ShiftLeft), 11),
            ">>" if bitwise => (Infix::Binary(ShiftRight), 11),
            ">>>" if bitwise => (Infix::Binary(UnsignedShiftRight), 11),
            "+" => (Infix::Binary(Add), ADDITIVE_PRECEDENCE),
            "-" => (Infix::Binary(Subtract), ADDITIVE_PRECEDENCE),
            "*" => (Infix::Binary(Multiply), MULTIPLICATIVE_PRECEDENCE),
            "/" => (Infix::Binary(Divide), MULTIPLICATIVE_PRECEDENCE),
            "%" => (Infix::Binary(Remainder), MULTIPLICATIVE_PRECEDENCE),
            "**" if self.profile.has_exponentiation() => {
                (Infix::Binary(Exponentiate), EXPONENTIATION_PRECEDENCE)
            }
            _ => return None,
        })
    }

    fn yield_expression(&mut self) -> Parsed<Expr> {
        if self.formal_yield_forbidden {
            return Err(GeneratorSyntax);
        }
        self.expect("yield")?;
        let followed_by_line_break = self.tokens[self.offset].line_break;
        if followed_by_line_break && self.is("*") {
            return Err(GeneratorSyntax);
        }
        let delegate = self.eat("*");
        let starts_operand = matches!(
            self.token(),
            Token::Name(..)
                | Token::PrivateName(_)
                | Token::BigInt(_)
                | Token::Number(_)
                | Token::String(_)
                | Token::TemplateStart(_)
                | Token::Punct("(" | "{" | "[" | "+" | "-" | "!" | "~" | "++" | "--" | "/")
        ) || self.profile.has_regexp() && self.is("/=");
        let operand = if delegate
            || !followed_by_line_break
                && starts_operand
                && !(self.is("in") || self.is("instanceof"))
        {
            let operand = self.expression(2).map_err(|error| match error {
                Syntax => GeneratorSyntax,
                other => other,
            })?;
            Some(Box::new(operand))
        } else {
            if !followed_by_line_break
                && (self.is("=>")
                    || self.is("?")
                    || self.infix().is_some_and(|(_, precedence)| precedence > 1))
            {
                return Err(GeneratorSyntax);
            }
            None
        };
        let depth = operand.as_ref().map_or(0, |expr| expr.depth);
        Expr::new(Form::Yield(operand, delegate), depth)
    }

    fn prefix(&mut self) -> Parsed<Expr> {
        if self.regexp_source.is_some() && matches!(self.token(), Token::Punct("/" | "/=")) {
            return self.regexp_literal();
        }
        match self.next() {
            Token::LexicalError(
                error @ (CompileError::StringLiteralSyntax | CompileError::HashbangSyntax),
            ) => Err(error),
            Token::PrivateName(_) | Token::InvalidPrivateName => Err(ClassSyntax),
            Token::Number(number) => Expr::new(Form::Literal(Op::Number(number)), 0),
            Token::BigInt(literal) => {
                Expr::new(Form::Literal(Op::BigInt(literal.payload.clone())), 0)
            }
            Token::String(units) => Expr::new(Form::Literal(Op::String(units)), 0),
            Token::TemplateStart(Some(segment)) => self.template(None, segment),
            Token::TemplateStart(None) | Token::TemplateResume(None) => Err(TemplateSyntax),
            Token::Name(name, escaped) => {
                let op = match name.as_str() {
                    "this" if !escaped => Op::This,
                    "super" if !escaped && self.profile.has_object_methods() => {
                        return self.super_member();
                    }

                    "null" if !escaped => Op::Null,
                    "true" if !escaped => Op::Bool(true),
                    "false" if !escaped => Op::Bool(false),
                    "typeof" if !escaped => return self.unary(Unary::Typeof),
                    "void" if !escaped => return self.unary(Unary::Void),
                    "new" if !escaped => return self.nested(Self::construct),
                    "new" if self.profile.supports_new_target() && self.is(".") => {
                        return Err(NewTargetSyntax);
                    }
                    "delete" if !escaped => {
                        let target = self.unary_operand()?;
                        return match target.form {
                            Form::Name(_) => Err(Syntax),
                            Form::PrivateMember(..)
                            | Form::GatedOptionalChain {
                                private_target: true,
                            } => Err(ClassSyntax),
                            Form::OptionalChain(base, segments) => {
                                if matches!(
                                    segments.last().map(|segment| &segment.access),
                                    Some(ChainAccess::Private(_))
                                ) {
                                    return Err(ClassSyntax);
                                }
                                Expr::new(Form::DeleteChain(base, segments), target.depth)
                            }
                            Form::SuperMember(key) => {
                                Expr::new(Form::SuperDelete(key), target.depth)
                            }
                            Form::Member(receiver, key) if self.profile.has_promises() => {
                                Expr::new(Form::Delete(receiver, key), target.depth)
                            }
                            _ if self.profile.supports_new_target() => {
                                let depth = target.depth;
                                Expr::new(Form::DeleteValue(Box::new(target)), depth)
                            }
                            _ => Err(Unsupported),
                        };
                    }
                    "function" if !escaped => {
                        let flavor = self.function_flavor(false)?;
                        let name = if self.is("(") {
                            None
                        } else if self.profile.has_bindings() && !self.is("*") {
                            let Token::Name(name, _) = self.next() else {
                                return Err(Syntax);
                            };
                            if self.reserved_yield_identifier(&name) {
                                return Err(GeneratorSyntax);
                            }
                            if !strict_binding_name(&name, false) {
                                return Err(Syntax);
                            }
                            Some(name)
                        } else {
                            return Err(Unsupported);
                        };
                        let index = self.nested(|parser| parser.function(flavor))?;
                        if let Some(name) = name {
                            self.name_function(index, name.encode_utf16());
                            self.functions[(index - 1) as usize].has_self_binding = true;
                        }
                        Op::MakeFunction(index)
                    }
                    "async"
                        if self.profile.has_async()
                            && !escaped
                            && !self.tokens[self.offset].line_break
                            && self.is("function") =>
                    {
                        self.next();
                        let flavor = self.function_flavor(true)?;
                        let name = if self.is("(") {
                            None
                        } else if flavor == FunctionFlavor::AsyncGenerator {
                            let Token::Name(name, _) = self.next() else {
                                return Err(GeneratorSyntax);
                            };
                            if !strict_binding_name(&name, true) {
                                return Err(GeneratorSyntax);
                            }
                            Some(name)
                        } else if self.profile.supports_named_async_functions() {
                            let Token::Name(name, _) = self.next() else {
                                return Err(BindingSyntax);
                            };
                            if !strict_binding_name(&name, true) {
                                return Err(BindingSyntax);
                            }
                            Some(name)
                        } else {
                            return Err(Unsupported);
                        };
                        let index = self.nested(|parser| parser.function(flavor))?;
                        if let Some(name) = name {
                            self.name_function(index, name.encode_utf16());
                            self.functions[(index - 1) as usize].has_self_binding = true;
                        }
                        Op::MakeFunction(index)
                    }
                    "async"
                        if escaped
                            && self.profile.supports_async_generators()
                            && !self.tokens[self.offset].line_break
                            && self.is("function")
                            && matches!(self.tokens[self.offset + 1].token, Token::Punct("*")) =>
                    {
                        return Err(GeneratorSyntax);
                    }
                    "async"
                        if self.profile.supports_named_async_functions()
                            && !self.tokens[self.offset].line_break
                            && matches!(
                                self.token(),
                                Token::Name(name, function_escaped)
                                    if name == "function" && (escaped || *function_escaped)
                            ) =>
                    {
                        return Err(BindingSyntax);
                    }
                    // Let isolated cover probes parse the AwaitExpression
                    // to find the arrow. Only the real formals parse reports
                    // that await was forbidden in the selected production.
                    "await" if self.formal_await_forbidden && !self.probing => {
                        return Err(ArrowSyntax);
                    }
                    "await" if self.await_allowed => {
                        if escaped {
                            return Err(if self.in_async_generator() {
                                GeneratorSyntax
                            } else if self.reserved_await_identifier(&name) {
                                AwaitSyntax
                            } else {
                                Syntax
                            });
                        }
                        if !self.in_async_generator()
                            && self.reserved_await_identifier(&name)
                            && matches!(
                                self.token(),
                                Token::End | Token::Punct(";" | ")" | "]" | "}" | "," | ":")
                            )
                        {
                            return Err(AwaitSyntax);
                        }
                        let operand = self.unary_operand().map_err(|error| match error {
                            Syntax if self.in_async_generator() => GeneratorSyntax,
                            other => other,
                        })?;
                        let depth = operand.depth;
                        return Expr::new(Form::Await(Box::new(operand)), depth);
                    }
                    "class" if !escaped => {
                        if !self.profile.supports_base_classes() {
                            return Err(Unsupported);
                        }
                        let binding = if self.is("{") || self.is("extends") {
                            None
                        } else {
                            Some(self.class_binding()?)
                        };
                        return self.class_definition(binding);
                    }
                    "import" if !escaped && self.is("(") => return Err(Unsupported),
                    "import"
                        if !escaped
                            && self.is(".")
                            && matches!(
                                &self.tokens[self.offset + 1].token,
                                Token::Name(name, false) if name == "meta"
                            ) =>
                    {
                        return Err(ImportMetaSyntax);
                    }
                    "async"
                        if !escaped
                            && !self.tokens[self.offset].line_break
                            && (self.is("function")
                                || (!self.profile.has_bindings()
                                    && matches!(self.token(), Token::Name(..))
                                    && self.tokens.get(self.offset + 1).is_some_and(|next| {
                                        matches!(next.token, Token::Punct("=>")) && !next.line_break
                                    }))) =>
                    {
                        return Err(Unsupported)
                    }
                    "yield" if self.profile.supports_generators() => return Err(GeneratorSyntax),
                    "arguments" if self.class_arguments_forbidden => return Err(ClassSyntax),
                    _ if reserved(&name) => return Err(Syntax),
                    _ => return Expr::new(Form::Name(name), 0),
                };
                Expr::new(Form::Literal(op), 0)
            }
            Token::Punct(token @ ("++" | "--")) if self.profile.has_bindings() => {
                let target = self.nested(Self::prefix)?;
                let target = self.suffix(target, true)?;
                self.update_expression(
                    if token == "++" {
                        UpdateMode::PrefixIncrement
                    } else {
                        UpdateMode::PrefixDecrement
                    },
                    target,
                )
            }
            Token::Punct("+") => self.unary(Unary::Plus),
            Token::Punct("-") => self.unary(Unary::Minus),
            Token::Punct("!") => self.unary(Unary::Not),
            Token::Punct("(") => {
                if self.eat(")") {
                    return Err(if self.is("=>") && !self.profile.has_bindings() {
                        Unsupported
                    } else {
                        Syntax
                    });
                }
                let mut expression = self.expression_with_in(1)?;
                self.expect(")")?;
                expression.grouped = true;
                Ok(expression)
            }
            Token::Punct("{") => self.object(),
            Token::Punct("[") => self.array(),
            Token::Punct("~") if self.profile.has_bitwise() => self.unary(Unary::BitNot),
            Token::Punct("~") if self.profile.has_exponentiation() => {
                // Recognize the unary production's early error before rejecting
                // the unsupported bitwise operation.
                self.unary_operand()?;
                Err(Unsupported)
            }
            Token::Punct("~" | "++" | "--" | "/" | "...") => Err(Unsupported),
            _ => Err(Syntax),
        }
    }

    fn super_member(&mut self) -> Parsed<Expr> {
        if self
            .profile
            .supports_optional_chains_and_logical_assignment()
            && self.is("?.")
        {
            return Err(OptionalChainSyntax);
        }
        if self.profile.supports_derived_classes() && self.eat("(") {
            if !self.derived_receiver {
                return Err(ClassSyntax);
            }
            let arguments = self.arguments()?;
            let depth = arguments.iter().map(ListItem::depth).max().unwrap_or(0);
            return Expr::new(Form::SuperCall(arguments), depth);
        }
        if !self.super_allowed {
            return Err(ObjectMethodSyntax);
        }
        let key = if self.eat(".") {
            if self
                .profile
                .supports_optional_chains_and_logical_assignment()
                && matches!(
                    self.token(),
                    Token::PrivateName(_) | Token::InvalidPrivateName
                )
            {
                return Err(ClassSyntax);
            }
            let Token::Name(name, _) = self.next() else {
                return Err(Syntax);
            };
            Expr::new(Form::Literal(Op::String(name.encode_utf16().collect())), 0)?
        } else if self.eat("[") {
            let key = self.expression_with_in(1)?;
            self.expect("]")?;
            key
        } else {
            return Err(ObjectMethodSyntax);
        };
        let depth = key.depth;
        Expr::new(Form::SuperMember(Box::new(key)), depth)
    }

    fn unary_operand(&mut self) -> Parsed<Expr> {
        let operand = self.expression(EXPONENTIATION_PRECEDENCE + 1)?;
        if self.profile.has_exponentiation() && (self.is("**") || self.is("**=")) {
            return Err(ExponentiationSyntax);
        }
        Ok(operand)
    }

    fn unary(&mut self, op: Unary) -> Parsed<Expr> {
        let operand = self.unary_operand()?;
        let depth = operand.depth;
        Expr::new(Form::Unary(op, Box::new(operand)), depth)
    }

    fn construct(&mut self) -> Parsed<Expr> {
        if self.profile.has_bindings() && self.eat(".") {
            if self.profile.supports_new_target() {
                if !self.eat("target") || !self.new_target_allowed {
                    return Err(NewTargetSyntax);
                }
                return Expr::new(Form::Literal(Op::LoadNewTarget), 0);
            }
            self.expect("target")?;
            return Err(if self.new_target_allowed {
                Unsupported
            } else {
                Syntax
            });
        }
        if matches!(
            self.token(),
            Token::Punct("." | "+" | "-" | "!" | "~" | "++" | "--")
        ) || (self.await_allowed && self.is("await"))
            || ["typeof", "void", "delete"]
                .iter()
                .any(|keyword| self.is(keyword))
        {
            return Err(Syntax);
        }
        let target = self.prefix()?;
        if !target.grouped && matches!(target.form, Form::SuperCall(_)) {
            return Err(ClassSyntax);
        }
        let target = self.suffix(target, false)?;
        let arguments = if self.eat("(") {
            self.arguments()?
        } else {
            Vec::new()
        };
        let depth = target
            .depth
            .max(arguments.iter().map(ListItem::depth).max().unwrap_or(0));
        Expr::new(Form::Construct(Box::new(target), arguments), depth)
    }

    fn suffix(&mut self, mut receiver: Expr, calls: bool) -> Parsed<Expr> {
        let mut optional = false;
        let mut private_target = false;
        loop {
            if self.eat(".") {
                private_target = false;
                match self.next() {
                    Token::Name(name, _) => {
                        let key =
                            Expr::new(Form::Literal(Op::String(name.encode_utf16().collect())), 0)?;
                        receiver = Expr::member(receiver, key)?;
                    }
                    Token::PrivateName(name) => {
                        private_target = true;
                        let name = self.private_name_use(name)?;
                        let depth = receiver.depth;
                        receiver = Expr::new(Form::PrivateMember(Box::new(receiver), name), depth)?;
                    }
                    Token::InvalidPrivateName => return Err(ClassSyntax),
                    _ => return Err(Syntax),
                }
            } else if self.eat("[") {
                private_target = false;
                let key = self.expression_with_in(1)?;
                self.expect("]")?;
                receiver = Expr::member(receiver, key)?;
            } else if calls && self.eat("(") {
                private_target = false;
                let arguments = self.arguments()?;
                let depth = receiver
                    .depth
                    .max(arguments.iter().map(ListItem::depth).max().unwrap_or(0));
                receiver = Expr::new(Form::Call(Box::new(receiver), arguments), depth)?;
            } else if matches!(self.token(), Token::TemplateStart(_)) {
                if optional {
                    return Err(TemplateSyntax);
                }
                let Token::TemplateStart(Some(segment)) = self.next() else {
                    return Err(TemplateSyntax);
                };
                receiver = self.template(Some(receiver), segment)?;
            } else if (calls && (self.for_target || self.profile.has_bitwise())
                || self.profile.supports_template_literals())
                && self.eat("?.")
            {
                if self
                    .profile
                    .supports_optional_chains_and_logical_assignment()
                {
                    return if calls {
                        self.optional_chain(receiver)
                    } else {
                        Err(OptionalChainSyntax)
                    };
                }
                // Defer unsupported-feature disposition until the parser has
                // checked whether the chain constitutes an assignment target.
                self.unsupported_pattern = true;
                optional = true;
                private_target = false;
                if matches!(self.token(), Token::TemplateStart(_)) {
                    return Err(TemplateSyntax);
                }
                if self.eat("(") {
                    self.arguments()?;
                } else if self.eat("[") {
                    self.expression_with_in(1)?;
                    self.expect("]")?;
                } else {
                    match self.next() {
                        Token::Name(..) => {}
                        Token::PrivateName(name) => {
                            self.private_name_use(name)?;
                            private_target = true;
                        }
                        Token::InvalidPrivateName => return Err(ClassSyntax),
                        _ => return Err(Syntax),
                    }
                }
            } else {
                return if optional {
                    Expr::new(Form::GatedOptionalChain { private_target }, receiver.depth)
                } else {
                    Ok(receiver)
                };
            }
        }
    }

    // The first optional punctuator has already been consumed. Each segment
    // belongs to this chain until the next grammar production takes over.
    fn optional_chain(&mut self, base: Expr) -> Parsed<Expr> {
        if matches!(&base.form, Form::Name(name) if name == "eval") && self.is("(") {
            // The reserved intrinsic would be indirect eval in optional call.
            // Finish syntax and lexical checks before reporting the gate.
            self.unsupported_pattern = true;
        }
        let mut segments = Vec::new();
        let mut optional = true;
        let mut dot = false;
        let mut depth = base.depth;
        loop {
            let access = if !dot && self.eat("(") {
                let arguments = self
                    .arguments()
                    .map_err(|error| self.chain_operand_error(error))?;
                ChainAccess::Call(arguments)
            } else if !dot && self.eat("[") {
                let key = self
                    .expression_with_in(1)
                    .map_err(|error| self.chain_operand_error(error))?;
                self.expect("]").map_err(|_| OptionalChainSyntax)?;
                ChainAccess::Member(key)
            } else {
                match self.next() {
                    Token::Name(name, _) => ChainAccess::Member(Expr::new(
                        Form::Literal(Op::String(name.encode_utf16().collect())),
                        0,
                    )?),
                    Token::PrivateName(name) => ChainAccess::Private(self.private_name_use(name)?),
                    Token::InvalidPrivateName => return Err(ClassSyntax),
                    Token::TemplateStart(_) => return Err(TemplateSyntax),
                    _ => return Err(OptionalChainSyntax),
                }
            };
            depth = depth.max(access.depth()) + 1;
            if depth > MAX_NESTING {
                return Err(SourceLimit);
            }
            segments.push(ChainSegment { optional, access });

            optional = self.eat("?.");
            dot = !optional && self.eat(".");
            if !optional && !dot {
                match self.token() {
                    Token::Punct("[" | "(") => {}
                    Token::TemplateStart(_) => return Err(TemplateSyntax),
                    _ => break,
                }
            }
        }
        Ok(Expr {
            form: Form::OptionalChain(Box::new(base), segments),
            depth,
            grouped: false,
        })
    }

    fn chain_operand_error(&self, error: CompileError) -> CompileError {
        if error == Syntax && matches!(self.token(), Token::End) {
            return OptionalChainSyntax;
        }
        error
    }

    fn template(&mut self, tag: Option<Expr>, mut segment: TemplateToken) -> Parsed<Expr> {
        let limit = if tag.is_some() {
            MAX_TAGGED_TEMPLATE_SEGMENTS
        } else {
            MAX_UNTAGGED_TEMPLATE_SEGMENTS
        };
        let mut depth = tag.as_ref().map_or(0, |expr| expr.depth);
        let mut segments = Vec::new();
        let mut substitutions = Vec::new();
        loop {
            if tag.is_none() && segment.cooked.is_none() {
                return Err(TemplateSyntax);
            }
            if segments.len() == limit {
                return Err(SourceLimit);
            }
            segments.push((segment.cooked, segment.raw));
            if segment.tail {
                break;
            }
            let expression = self.expression_with_in(1).map_err(|error| match error {
                Syntax => TemplateSyntax,
                other => other,
            })?;
            depth = depth.max(expression.depth);
            substitutions.push(expression);
            let Token::TemplateResume(Some(next)) = self.next() else {
                return Err(TemplateSyntax);
            };
            segment = next;
        }
        Expr::new(
            Form::Template(tag.map(Box::new), segments, substitutions),
            depth,
        )
    }

    fn arguments(&mut self) -> Parsed<Vec<ListItem>> {
        self.list(")", false)
    }

    fn array(&mut self) -> Parsed<Expr> {
        let elements = self.list("]", true)?;
        let depth = elements.iter().map(ListItem::depth).max().unwrap_or(0);
        Expr::new(Form::Array(elements), depth)
    }

    fn list(&mut self, end: &str, allow_holes: bool) -> Parsed<Vec<ListItem>> {
        let mut items = Vec::new();
        while !self.eat(end) {
            if allow_holes && self.eat(",") {
                items.push(ListItem::Hole);
                continue;
            }
            let spread = self.profile.has_spread() && self.eat("...");
            if spread && self.is("...") {
                return Err(Syntax);
            }
            let value = self.expression_with_in(2)?;
            items.push(if spread {
                ListItem::Spread(value)
            } else {
                ListItem::Value(value)
            });
            if !self.eat(",") {
                self.expect(end)?;
                break;
            }
        }
        Ok(items)
    }

    fn object(&mut self) -> Parsed<Expr> {
        let mut properties = Vec::new();
        let mut seen_proto_setter = false;
        while !self.eat("}") {
            let property = if self.profile.has_object_rest_spread() && self.eat("...") {
                if self.is("...") {
                    return Err(Syntax);
                }
                ObjectProperty::Spread(self.expression_with_in(2)?)
            } else {
                self.object_property(&mut seen_proto_setter)?
            };
            properties.push(property);
            if !self.eat(",") {
                self.expect("}")?;
                break;
            }
        }
        let depth = properties
            .iter()
            .map(ObjectProperty::depth)
            .max()
            .unwrap_or(0);
        Expr::new(Form::Object(properties), depth)
    }

    fn object_property(&mut self, seen_proto_setter: &mut bool) -> Parsed<ObjectProperty> {
        let has_methods = self.profile.has_object_methods();
        let mut prefix = None;
        if has_methods {
            if self.eat("*") {
                if !self.profile.supports_generators() {
                    return Err(Unsupported);
                }
                prefix = Some((MethodKind::Ordinary, FunctionFlavor::Generator));
            } else if let Some(next) = self.tokens.get(self.offset + 1).filter(|next| {
                matches!(
                    next.token,
                    Token::Name(..)
                        | Token::PrivateName(_)
                        | Token::String(_)
                        | Token::BigInt(_)
                        | Token::Number(_)
                        | Token::Punct("[" | "*")
                )
            }) {
                let modifier = if self.is("get") {
                    Some((MethodKind::Getter, FunctionFlavor::Ordinary))
                } else if self.is("set") {
                    Some((MethodKind::Setter, FunctionFlavor::Ordinary))
                } else if self.profile.supports_async_generators()
                    && matches!(self.token(), Token::Name(name, true) if name == "async")
                    && matches!(next.token, Token::Punct("*"))
                {
                    return Err(GeneratorSyntax);
                } else if self.is("async") {
                    if next.line_break {
                        return Err(ObjectMethodSyntax);
                    }
                    if matches!(next.token, Token::Punct("*")) {
                        if !self.profile.supports_async_generators() {
                            return Err(
                                if matches!(
                                    self.tokens[self.offset + 2].token,
                                    Token::PrivateName(_)
                                ) {
                                    ClassSyntax
                                } else {
                                    Unsupported
                                },
                            );
                        }
                        Some((MethodKind::Ordinary, FunctionFlavor::AsyncGenerator))
                    } else {
                        Some((MethodKind::Ordinary, FunctionFlavor::Async))
                    }
                } else {
                    None
                };
                if modifier.is_some() {
                    self.next();
                    if matches!(modifier, Some((_, FunctionFlavor::AsyncGenerator))) {
                        self.expect("*")?;
                    }
                    prefix = modifier;
                }
            }
        }
        let key_token = self.offset;
        let (key, shorthand) = match self.next() {
            Token::PrivateName(_) | Token::InvalidPrivateName => return Err(ClassSyntax),
            Token::Name(name, _) => (
                LiteralName::Static(name.encode_utf16().collect()),
                Some(name),
            ),
            Token::String(key) => (LiteralName::Static(key), None),
            Token::BigInt(literal) => (LiteralName::Static(self.bigint_name(&literal)?), None),
            Token::Number(number) if has_methods => (
                LiteralName::Static(
                    crate::number::decimal(number, self.profile)
                        .encode_utf16()
                        .collect(),
                ),
                None,
            ),
            Token::Punct("[") if has_methods => {
                let key = self.expression_with_in(2)?;
                self.expect("]")?;
                (LiteralName::Computed(key), None)
            }
            Token::Number(_) | Token::Punct("[" | "...") => return Err(Unsupported),
            _ => return Err(Syntax),
        };

        if has_methods && (prefix.is_some() || self.is("(")) {
            let (method, flavor) =
                prefix.unwrap_or((MethodKind::Ordinary, FunctionFlavor::Ordinary));
            self.expect("(")?;
            let index = self.nested(|parser| parser.method_definition(method, flavor, None))?;
            return Ok(ObjectProperty::Method(key.key_expression()?, index));
        }
        if self.eat(":") {
            return match key {
                LiteralName::Static(key) if key.iter().copied().eq("__proto__".encode_utf16()) => {
                    if !self.profile.has_object_rest_spread() {
                        return Err(Unsupported);
                    }
                    if *seen_proto_setter {
                        let token = &self.tokens[key_token];
                        return Err(CompileError::DuplicateProtoSetter {
                            start: token.start,
                            end: token.end,
                        });
                    }
                    *seen_proto_setter = true;
                    Ok(ObjectProperty::Prototype(self.expression_with_in(2)?))
                }
                LiteralName::Static(key) => {
                    let mut value = self.expression_with_in(2)?;
                    self.infer_definition_name(&mut value, key.iter().copied());
                    Ok(ObjectProperty::Data(key, value))
                }
                LiteralName::Computed(key) => Ok(ObjectProperty::ComputedData(
                    key,
                    self.expression_with_in(2)?,
                )),
            };
        }
        if self.is("(")
            || self.is("[")
            || shorthand
                .as_deref()
                .is_some_and(|name| matches!(name, "get" | "set" | "async"))
                && matches!(self.token(), Token::Name(..))
        {
            return Err(Unsupported);
        }
        if let (Some(name), LiteralName::Static(key)) = (shorthand, key) {
            if self.class_arguments_forbidden && name == "arguments" {
                return Err(ClassSyntax);
            }
            if !reserved(&name)
                && (!self.profile.has_bindings()
                    || !(self.await_allowed || self.formal_await_forbidden)
                    || name != "await")
            {
                return Ok(ObjectProperty::Data(key, Expr::new(Form::Name(name), 0)?));
            }
        }
        Err(Syntax)
    }

    fn is_derived_constructor(&self, entry: u32) -> bool {
        self.functions[(entry - 1) as usize].class_role
            == Some(ClassRole::DefaultDerivedConstructor)
    }

    fn method_definition(
        &mut self,
        method: MethodKind,
        flavor: FunctionFlavor,
        constructor: Option<u32>,
    ) -> Parsed<u32> {
        let is_async = flavor.is_async();
        let enclosing_yield = mem::replace(&mut self.yield_allowed, flavor.is_generator());
        let enclosing_formal_yield =
            mem::replace(&mut self.formal_yield_forbidden, self.yield_allowed);
        let enclosing_super = mem::replace(&mut self.super_allowed, true);
        let enclosing_await = mem::replace(&mut self.await_allowed, is_async);
        let enclosing_formal_await = mem::replace(&mut self.formal_await_forbidden, is_async);
        let enclosing_new_target = mem::replace(&mut self.new_target_allowed, true);
        let derived_receiver = constructor.is_some_and(|entry| self.is_derived_constructor(entry));
        let enclosing_derived = mem::replace(&mut self.derived_receiver, derived_receiver);
        let enclosing_arguments = mem::take(&mut self.class_arguments_forbidden);
        let enclosing_home = mem::take(&mut self.synthetic_home);
        let formals = self.formal_parameters(false, Some(method));
        self.derived_receiver = enclosing_derived;
        self.super_allowed = enclosing_super;
        self.await_allowed = enclosing_await;
        self.formal_await_forbidden = enclosing_formal_await;
        self.yield_allowed = enclosing_yield;
        self.formal_yield_forbidden = enclosing_formal_yield;
        self.new_target_allowed = enclosing_new_target;
        let formals = formals?;
        self.expect("{")?;
        let result =
            self.patterned_function(formals, flavor, false, false, Some(method), constructor);
        self.synthetic_home = enclosing_home;
        self.class_arguments_forbidden = enclosing_arguments;
        result
    }

    fn jump(&mut self, op: Op) -> usize {
        let index = self.ops.len();
        self.ops.push(op);
        index
    }

    fn patch(&mut self, index: usize) {
        let next = self.ops.len() as u32;
        match &mut self.ops[index] {
            Op::LogicalMemberBranch { target, .. }
            | Op::Jump(target)
            | Op::JumpIfFalse(target)
            | Op::JumpIfTrue(target)
            | Op::JumpIfNotNullish(target)
            | Op::ForInAcquire(target)
            | Op::ForOfAcquire(target)
            | Op::ForAwaitAcquire(target)
            | Op::PatternAcquire(target)
            | Op::SpreadBegin(_, target)
            | Op::ObjectLiteralBegin(target)
            | Op::ClassBegin { end: target, .. }
            | Op::DerivedClassBegin { end: target, .. }
            | Op::SuperCallBegin { end: target }
            | Op::SuperReceiverBegin { end: target } => *target = next,
            _ => unreachable!("only branches have targets"),
        }
    }

    fn keep_private_finish_sequential(&mut self, begin: usize) {
        let finish = self.ops.len() as u32;
        if self.ops[begin + 1..].iter().any(|op| {
            matches!(op, Op::Jump(target) | Op::JumpIfFalse(target) | Op::JumpIfTrue(target)
                | Op::JumpIfNotNullish(target) | Op::LogicalMemberBranch { target, .. }
                if *target == finish)
        }) {
            self.ops.push(Op::Nop);
        }
    }

    fn lower_call_target(&mut self, target: Expr) {
        match target.form {
            Form::OptionalChain(base, segments) => {
                self.lower_chain(*base, segments, ChainConsumer::CallTarget);
            }
            Form::Member(receiver, key) => {
                self.lower(*receiver);
                self.ops.push(Op::Dup);
                self.lower(*key);
                self.ops.push(Op::Get);
            }
            Form::PrivateMember(receiver, name) => {
                self.lower(*receiver);
                self.ops.push(Op::Dup);
                self.ops.push(Op::PrivateGet(name));
            }
            Form::SuperMember(key) => {
                self.prepare_super(*key, 0);
                self.ops.push(Op::SuperGet(1));
            }
            _ => {
                self.ops.push(Op::Undefined);
                self.lower(target);
            }
        }
    }

    fn lower(&mut self, expression: Expr) {
        match expression.form {
            Form::Literal(op) => self.ops.push(op),
            Form::GatedOptionalChain { .. } => self.ops.push(Op::Undefined),
            Form::OptionalChain(base, segments) => {
                self.lower_chain(*base, segments, ChainConsumer::Value);
            }
            Form::DeleteChain(base, segments) => {
                self.lower_chain(*base, segments, ChainConsumer::Delete);
            }
            Form::PrivateIn(name, receiver) => {
                self.lower(*receiver);
                self.ops.push(Op::PrivateIn(name));
            }
            Form::PrivateMember(receiver, name) => {
                self.lower(*receiver);
                self.ops.push(Op::PrivateGet(name));
            }
            Form::Name(name) => self.ops.push(Op::Load(name)),
            Form::Member(receiver, key) => {
                self.property(*receiver, *key);
                self.ops.push(Op::Get);
            }
            Form::SuperMember(key) => {
                self.prepare_super(*key, 0);
                self.ops.push(Op::SuperGet(0));
            }
            Form::SuperCall(arguments) => {
                let begin = self.jump(Op::SuperCallBegin { end: 0 });
                self.lower_list(SpreadKind::SuperCall, arguments);
                let finish = (self.ops.len() - 1) as u32;
                let Op::SuperCallBegin { end } = &mut self.ops[begin] else {
                    unreachable!()
                };
                *end = finish;
            }
            Form::SuperDelete(key) => {
                self.prepare_super(*key, 0);
                self.ops.push(Op::SuperFinish(2));
            }
            Form::Delete(receiver, key) => {
                self.lower(*receiver);
                self.lower(*key);
                self.ops.push(Op::Delete);
            }
            Form::DeleteValue(target) => {
                self.lower(*target);
                self.ops.push(Op::Pop);
                self.ops.push(Op::Bool(true));
            }
            Form::Call(target, arguments) => {
                self.lower_call_target(*target);
                self.lower_list(SpreadKind::Call, arguments);
            }
            Form::Template(Some(tag), segments, substitutions) => {
                let arity = segments.len() as u32;
                self.lower_call_target(*tag);
                self.ops.push(Op::TemplateObject(segments));
                for substitution in substitutions {
                    self.lower(substitution);
                }
                self.ops.push(Op::Call(arity));
            }
            Form::Template(None, segments, substitutions) => {
                let count = segments.len() as u32;
                let mut segments = segments.into_iter();
                let (leading, _) = segments.next().expect("at least one segment");
                self.ops
                    .push(Op::String(leading.expect("validated cooked text")));
                for (substitution, (cooked, _)) in substitutions.into_iter().zip(segments) {
                    self.lower(substitution);
                    self.ops.push(Op::TemplateToString);
                    self.ops
                        .push(Op::String(cooked.expect("validated cooked text")));
                }
                if count > 1 {
                    self.ops.push(Op::TemplateConcat(count));
                }
            }
            Form::Construct(target, arguments) => {
                self.lower(*target);
                self.lower_list(SpreadKind::Construct, arguments);
            }
            Form::Yield(operand, delegate) => {
                if let Some(operand) = operand {
                    self.lower(*operand);
                } else {
                    self.ops.push(Op::Undefined);
                }
                self.ops.push(match (self.in_async_generator(), delegate) {
                    (true, true) => Op::AsyncGeneratorDelegate,
                    (true, false) => Op::AsyncGeneratorYield,
                    (false, true) => Op::YieldDelegate,
                    (false, false) => Op::Yield,
                });
            }
            Form::Await(operand) => {
                self.lower(*operand);
                self.ops.push(Op::Await);
            }
            Form::Unary(Unary::Typeof, value) if matches!(value.form, Form::Name(_)) => {
                let Form::Name(name) = value.form else {
                    unreachable!("matched a name")
                };
                self.ops.push(Op::ResolveTypeof(name));
            }
            Form::Unary(op, value) => {
                self.lower(*value);
                self.ops.push(Op::Unary(op));
            }
            Form::Update(mode, target) => match target.form {
                Form::Name(name) => self.ops.push(Op::UpdateName(mode, name)),
                Form::Member(receiver, key) => {
                    self.property(*receiver, *key);
                    self.ops.push(Op::UpdateMember(mode));
                }
                Form::PrivateMember(receiver, name) => {
                    self.lower(*receiver);
                    let mode = match mode {
                        UpdateMode::PrefixIncrement => 0,
                        UpdateMode::PrefixDecrement => 1,
                        UpdateMode::PostfixIncrement => 2,
                        UpdateMode::PostfixDecrement => 3,
                    };
                    self.ops.push(Op::PrivateUpdate { name, mode });
                }
                Form::SuperMember(key) => {
                    self.prepare_super(*key, 0);
                    self.ops.push(Op::SuperGet(2));
                    if self.profile.supports_bigint_arithmetic() {
                        self.ops.push(Op::SuperFinish(mode.super_finish_mode()));
                        return;
                    }
                    self.ops.push(Op::Unary(Unary::Plus));
                    let postfix = matches!(
                        mode,
                        UpdateMode::PostfixIncrement | UpdateMode::PostfixDecrement
                    );
                    if postfix {
                        self.ops.push(Op::Dup);
                    }
                    self.ops.push(Op::Number(1.0));
                    self.ops.push(Op::Binary(match mode {
                        UpdateMode::PrefixIncrement | UpdateMode::PostfixIncrement => Binary::Add,
                        UpdateMode::PrefixDecrement | UpdateMode::PostfixDecrement => {
                            Binary::Subtract
                        }
                    }));
                    self.ops.push(Op::SuperFinish(if postfix { 4 } else { 0 }));
                }
                _ => unreachable!("update target was checked"),
            },
            Form::Binary(op, left, right) => {
                self.lower(*left);
                self.lower(*right);
                self.ops.push(Op::Binary(op));
            }
            Form::Logical(or, left, right) => {
                self.lower(*left);
                self.ops.push(Op::Dup);
                let branch = self.jump(if or {
                    Op::JumpIfTrue(0)
                } else {
                    Op::JumpIfFalse(0)
                });
                self.ops.push(Op::Pop);
                self.lower(*right);
                self.patch(branch);
            }
            Form::Coalesce(left, right) => {
                self.lower(*left);
                let branch = self.jump(Op::JumpIfNotNullish(0));
                self.ops.push(Op::Pop);
                self.lower(*right);
                self.patch(branch);
            }
            Form::Conditional(condition, yes, no) => {
                self.lower(*condition);
                let alternate = self.jump(Op::JumpIfFalse(0));
                self.lower(*yes);
                let end = self.jump(Op::Jump(0));
                self.patch(alternate);
                self.lower(*no);
                self.patch(end);
            }
            Form::AssignPattern(pattern, rhs) => {
                self.lower(*rhs);
                self.ops.push(Op::Dup);
                self.lower_pattern(*pattern, BindingMode::Assign);
            }
            Form::Assign(operator, target, value) => match target.form {
                Form::Name(name) => {
                    if let Some(operator) = operator {
                        if self.profile.supports_bigint_arithmetic()
                            && operator.is_basic_arithmetic()
                        {
                            let get = self.ops.len() as u32;
                            self.ops.push(Op::GetNameReference(name));
                            self.lower(*value);
                            self.ops.push(Op::Binary(operator));
                            self.ops.push(Op::SetNameReference(get));
                            return;
                        }
                        self.ops.push(Op::Load(name.clone()));
                        self.lower(*value);
                        self.ops.push(Op::Binary(operator));
                    } else {
                        self.lower(*value);
                    }
                    self.ops.push(Op::Store(name));
                }
                Form::Member(receiver, key)
                    if operator.is_some_and(|op| {
                        op == Binary::Exponentiate
                            || op.is_bitwise()
                            || self.profile.supports_bigint_arithmetic() && op.is_basic_arithmetic()
                    }) =>
                {
                    self.property(*receiver, *key);
                    self.ops.push(Op::GetMemberReference);
                    self.lower(*value);
                    self.ops
                        .push(Op::Binary(operator.expect("compound assignment")));
                    self.ops.push(Op::SetMemberReference);
                }
                Form::Member(receiver, key) => {
                    self.property(*receiver, *key);
                    if let Some(operator) = operator {
                        self.ops.push(Op::Dup2);
                        self.ops.push(Op::Get);
                        self.lower(*value);
                        self.ops.push(Op::Binary(operator));
                    } else {
                        self.lower(*value);
                    }
                    self.ops.push(Op::Set);
                }
                Form::PrivateMember(receiver, name) => {
                    self.lower(*receiver);
                    if let Some(operator) = operator {
                        self.ops.push(Op::Dup);
                        self.ops.push(Op::PrivateGet(name.clone()));
                        self.lower(*value);
                        self.ops.push(Op::Binary(operator));
                    } else {
                        self.lower(*value);
                    }
                    self.ops.push(Op::PrivateSet { name, mode: 0 });
                }
                Form::SuperMember(key) => {
                    self.prepare_super(*key, 0);
                    if let Some(operator) = operator {
                        self.ops.push(Op::SuperGet(2));
                        self.lower(*value);
                        self.ops.push(Op::Binary(operator));
                    } else {
                        self.lower(*value);
                    }
                    self.ops.push(Op::SuperFinish(0));
                }
                _ => unreachable!("assignment target was checked"),
            },
            Form::LogicalAssign(operator, target, value) => {
                self.lower_logical_assignment(operator, *target, *value);
            }
            Form::Sequence(left, right) => {
                self.lower(*left);
                self.ops.push(Op::Pop);
                self.lower(*right);
            }
            Form::Object(properties) => self.lower_object(properties),
            Form::Class(class) => self.lower_class(class),
            Form::Array(elements) => self.lower_list(SpreadKind::Array, elements),
        }
    }

    fn lower_chain(&mut self, base: Expr, segments: Vec<ChainSegment>, consumer: ChainConsumer) {
        // Consecutive calls consume plain Values after the first invocation.
        // Reserve their undefined receivers beneath the chain operands so no
        // stack shuffle or transient Reference is needed.
        let call = |segment: &ChainSegment| matches!(segment.access, ChainAccess::Call(_));
        let mut saved = segments
            .windows(2)
            .filter(|pair| call(&pair[0]) && call(&pair[1]))
            .count()
            + usize::from(
                consumer == ChainConsumer::CallTarget && segments.last().is_some_and(call),
            );
        let has_saved_receivers = saved != 0;
        self.ops.extend((0..saved).map(|_| Op::Undefined));
        let mut segments = segments.into_iter().peekable();
        if segments.peek().is_some_and(call) {
            self.lower_call_target(base);
        } else {
            self.lower(base);
        }

        let mut saved_call_receiver = false;
        let mut short_exits = Vec::new();
        while let Some(segment) = segments.next() {
            let is_call = matches!(segment.access, ChainAccess::Call(_));
            if segment.optional {
                let proceed = self.jump(Op::JumpIfNotNullish(0));
                self.ops.push(Op::Pop);
                if is_call {
                    self.ops.push(Op::Pop);
                }
                if !has_saved_receivers {
                    self.push_chain_short_result(consumer);
                }
                short_exits.push((
                    saved - usize::from(saved_call_receiver),
                    self.jump(Op::Jump(0)),
                ));
                self.patch(proceed);
            }
            let terminal = segments.peek().is_none();
            let save_receiver = segments
                .peek()
                .map_or(consumer == ChainConsumer::CallTarget, call);
            if saved_call_receiver {
                saved -= 1;
            }
            saved_call_receiver = is_call && save_receiver;
            match segment.access {
                ChainAccess::Member(key) => {
                    if save_receiver {
                        self.ops.push(Op::Dup);
                    }
                    self.lower(key);
                    self.ops
                        .push(if terminal && consumer == ChainConsumer::Delete {
                            Op::Delete
                        } else {
                            Op::Get
                        });
                }
                ChainAccess::Private(name) => {
                    if save_receiver {
                        self.ops.push(Op::Dup);
                    }
                    self.ops.push(Op::PrivateGet(name));
                }
                ChainAccess::Call(arguments) => {
                    self.lower_list(SpreadKind::Call, arguments);
                    if terminal && consumer == ChainConsumer::Delete {
                        self.ops.push(Op::Pop);
                        self.ops.push(Op::Bool(true));
                    }
                }
            }
        }
        if !has_saved_receivers {
            for (_, exit) in short_exits {
                self.patch(exit);
            }
            return;
        }
        let done = self.jump(Op::Jump(0));
        // Saved receivers decrease monotonically on the live path. Share a
        // pop suffix across short exits with differing live stack depths.
        let mut cleanup = short_exits.first().expect("optional segment").0;
        for (remaining, exit) in short_exits {
            self.ops.extend((remaining..cleanup).map(|_| Op::Pop));
            self.patch(exit);
            cleanup = remaining;
        }
        self.ops.extend((0..cleanup).map(|_| Op::Pop));
        self.push_chain_short_result(consumer);
        self.patch(done);
    }

    fn push_chain_short_result(&mut self, consumer: ChainConsumer) {
        self.ops.push(if consumer == ChainConsumer::Delete {
            Op::Bool(true)
        } else {
            Op::Undefined
        });
        if consumer == ChainConsumer::CallTarget {
            self.ops.push(Op::Undefined);
        }
    }

    fn lower_logical_assignment(&mut self, operator: LogicalAssignment, target: Expr, value: Expr) {
        let (kind, setter) = match target.form {
            Form::Name(name) => {
                self.ops.push(Op::Load(name.clone()));
                let test = match operator {
                    LogicalAssignment::And => Op::JumpIfFalse(0),
                    LogicalAssignment::Or => Op::JumpIfTrue(0),
                    LogicalAssignment::Nullish => Op::JumpIfNotNullish(0),
                };
                if !matches!(operator, LogicalAssignment::Nullish) {
                    self.ops.push(Op::Dup);
                }
                let short_circuit = self.jump(test);
                self.ops.push(Op::Pop);
                self.lower(value);
                self.ops.push(Op::Store(name));
                self.patch(short_circuit);
                return;
            }
            Form::Member(receiver, key) => {
                self.property(*receiver, *key);
                self.ops.push(Op::GetMemberReference);
                (0, Op::SetMemberReference)
            }
            Form::SuperMember(key) => {
                self.prepare_super(*key, 0);
                self.ops.push(Op::SuperGet(2));
                (1, Op::SuperFinish(0))
            }
            Form::PrivateMember(receiver, name) => {
                self.lower(*receiver);
                self.ops.push(Op::Dup);
                self.ops.push(Op::PrivateGet(name.clone()));
                (2, Op::PrivateSet { name, mode: 0 })
            }
            _ => unreachable!("logical assignment target was checked"),
        };
        let condition = match operator {
            LogicalAssignment::And => 0,
            LogicalAssignment::Or => 1,
            LogicalAssignment::Nullish => 2,
        };
        let branch = self.jump(Op::LogicalMemberBranch {
            mode: 3 * kind + condition,
            target: 0,
        });
        self.lower(value);
        // A branched RHS must join before the protected sequential setter.
        self.ops.push(Op::Nop);
        self.ops.push(setter);
        self.patch(branch);
    }

    fn lower_object(&mut self, properties: Vec<ObjectProperty>) {
        let uses_private_target = properties
            .iter()
            .any(|property| !matches!(property, ObjectProperty::Data(..)));
        let begin = if uses_private_target {
            Some(self.jump(Op::ObjectLiteralBegin(0)))
        } else {
            self.ops.push(Op::Object);
            None
        };
        for property in properties {
            match property {
                ObjectProperty::Data(key, value) => {
                    self.lower(value);
                    self.ops.push(if uses_private_target {
                        Op::ObjectLiteralDefine(key)
                    } else {
                        Op::Define(key)
                    });
                }
                ObjectProperty::ComputedData(key, value) => {
                    self.lower(key);
                    self.ops.push(Op::ObjectLiteralKey);
                    if let Form::Literal(Op::MakeFunction(index)) = value.form {
                        let function = &self.functions[(index - 1) as usize];
                        if function.name.is_empty() && !function.has_self_binding {
                            self.ops.push(Op::ObjectLiteralMakeNamed(index));
                        } else {
                            self.ops.push(Op::MakeFunction(index));
                        }
                    } else {
                        let mut value = value;
                        if let Form::Class(class) = &mut value.form {
                            class.infer_name(ClassName::Computed);
                        }
                        self.lower(value);
                    }
                    self.ops.push(Op::ObjectLiteralDefineComputed);
                }
                ObjectProperty::Method(key, index) => {
                    self.lower(key);
                    self.ops.push(Op::ObjectLiteralKey);
                    self.ops.push(Op::ObjectLiteralMethod(index));
                }
                ObjectProperty::Spread(value) => {
                    self.lower(value);
                    self.ops.push(Op::ObjectLiteralSpread);
                }
                ObjectProperty::Prototype(value) => {
                    self.lower(value);
                    self.ops.push(Op::ObjectLiteralSetPrototype);
                }
            }
        }
        if let Some(begin) = begin {
            self.patch(begin);
            self.ops.push(Op::ObjectLiteralEnd);
        }
    }

    fn lower_list(&mut self, kind: SpreadKind, items: Vec<ListItem>) {
        if items.iter().any(|item| matches!(item, ListItem::Spread(_))) {
            let begin = self.jump(Op::SpreadBegin(kind, 0));
            for item in items {
                match item {
                    ListItem::Value(value) => {
                        self.lower(value);
                        self.ops.push(Op::SpreadAppend);
                    }
                    ListItem::Spread(value) => {
                        self.lower(value);
                        self.ops.push(Op::SpreadIterate);
                    }
                    ListItem::Hole => self.ops.push(Op::SpreadHoles(1)),
                }
            }
            self.patch(begin);
            self.ops.push(Op::SpreadEnd);
            return;
        }
        let argument_start = self.ops.len();
        let length = items.len() as u32;
        if kind == SpreadKind::Array {
            self.ops.push(Op::Array(length));
        }
        for (index, item) in items.into_iter().enumerate() {
            if let ListItem::Value(value) = item {
                self.lower(value);
                if kind == SpreadKind::Array {
                    self.ops
                        .push(Op::Define(index.to_string().encode_utf16().collect()));
                }
            }
        }
        match kind {
            SpreadKind::Call => self.ops.push(Op::Call(length)),
            SpreadKind::Construct => self.ops.push(Op::Construct(length)),
            SpreadKind::SuperCall => {
                self.keep_private_finish_sequential(argument_start - 1);
                self.ops.push(Op::SuperCall(length));
            }
            SpreadKind::Array => {}
        }
    }

    fn prepare_super(&mut self, key: Expr, mode: u8) {
        let begin = self
            .derived_receiver
            .then(|| self.jump(Op::SuperReceiverBegin { end: 0 }));
        self.lower(key);
        if let Some(begin) = begin {
            self.keep_private_finish_sequential(begin);
            self.patch(begin);
        }
        self.ops.push(Op::SuperReference(mode));
    }

    fn property(&mut self, receiver: Expr, key: Expr) {
        self.lower(receiver);
        self.lower(key);
    }
}

pub(crate) fn strict_binding_name(name: &str, is_async: bool) -> bool {
    strict_reference_name(name, is_async) && !matches!(name, "eval" | "arguments")
}

pub(crate) fn strict_reference_name(name: &str, is_async: bool) -> bool {
    !(reserved(name) || is_async && name == "await")
}

fn reserved(name: &str) -> bool {
    matches!(
        name,
        "break"
            | "case"
            | "catch"
            | "class"
            | "const"
            | "continue"
            | "debugger"
            | "default"
            | "delete"
            | "do"
            | "else"
            | "enum"
            | "export"
            | "extends"
            | "false"
            | "finally"
            | "for"
            | "function"
            | "if"
            | "implements"
            | "import"
            | "in"
            | "instanceof"
            | "interface"
            | "let"
            | "new"
            | "null"
            | "package"
            | "private"
            | "protected"
            | "public"
            | "return"
            | "static"
            | "super"
            | "switch"
            | "this"
            | "throw"
            | "true"
            | "try"
            | "typeof"
            | "var"
            | "void"
            | "while"
            | "with"
            | "yield"
    )
}

#[cfg(test)]
mod named_async_syntax_tests {
    use super::super::compile_script_for_profile;
    use super::{AwaitSyntax, BindingSyntax, ScriptProfile};

    #[test]
    fn async_function_keywords_cannot_contain_escapes() {
        let profile = ScriptProfile::NamedAsyncFunctions52;
        for source in [
            r"void \u0061sync function named() {}",
            r"void \u0061sync function() {}",
            r"void async \u0066unction named() {}",
            r"async \u0066unction named() {}",
        ] {
            assert_eq!(
                compile_script_for_profile(source, profile).unwrap_err(),
                BindingSyntax,
                "{source}",
            );
        }
        for source in [
            "let async = 1; \\u0061sync /*\u{2028}*/ function ordinary() {}",
            r"let object = { async \u0066unction() {} }; object.\u0066unction();",
            r"let \u0061sync = async function named() {}; \u0061sync();",
        ] {
            compile_script_for_profile(source, profile).unwrap_or_else(|error| {
                panic!("{source}: {error:?}");
            });
        }
    }

    #[test]
    fn async_body_reserves_await_and_requires_its_operand() {
        let profile = ScriptProfile::NamedAsyncFunctions52;
        for (body, expected) in [
            ("var await;", BindingSyntax),
            (r"let {\u0061wait} = {};", BindingSyntax),
            ("void await;", AwaitSyntax),
            (r"void \u0061wait;", AwaitSyntax),
            ("await: ;", AwaitSyntax),
            (r"\u0061wait: ;", AwaitSyntax),
        ] {
            let source = format!("(async function named() {{ return; {body} }});");
            assert_eq!(
                compile_script_for_profile(&source, profile).unwrap_err(),
                expected,
                "{body}",
            );
        }
    }

    #[test]
    fn async_formals_preserve_context_and_validate_rest_and_duplicates() {
        let profile = ScriptProfile::NamedAsyncFunctions52;
        for formals in ["x = 0, x", "...x = []", "...x,"] {
            let source = format!("(async function named({formals}) {{}});");
            assert_eq!(
                compile_script_for_profile(&source, profile).unwrap_err(),
                BindingSyntax,
                "{formals}",
            );
        }

        let source = r"
            let \u0061wait = 1;
            await: { void await; }
            (async function named(x = { await: 2 }, ...rest) {
                function ordinary(await) { return await; }
                let arrow = () => { let await = 3; return await; };
                return await ordinary(x.await) + arrow() + rest.length;
            });
        ";
        compile_script_for_profile(source, profile).unwrap();
    }
}

#[cfg(test)]
mod regexp_lookahead_tests {
    use super::*;

    #[test]
    fn repeated_cover_probes_copy_only_the_unconsumed_slice() {
        for sites in [4, 512] {
            let text = "(a = /a/);".repeat(sites);
            let mut parser = Parser::new_regexp(&text, Lexer::new(&text), ScriptProfile::RegExp43);
            for index in 0..sites {
                let start = parser.offset;
                assert_eq!(start, index * 6);
                assert!(parser.arrow_head().unwrap().is_none());
                let probe = parser.fork_probe(start);
                assert_eq!(probe.tokens.len(), 6);
                assert_eq!(probe.regexp_source.unwrap().token_base, start);
                assert!(probe.ops.is_empty());
                assert!(probe.functions.is_empty());
                let value = parser.expression(1).unwrap();
                parser.lower(value);
                parser.expect(";").unwrap();
            }
            assert_eq!(parser.ops.len(), sites * 2);
        }
    }

    #[test]
    fn nested_groups_with_a_literal_need_no_arrow_cover_probes() {
        let depth = 32;
        let text = format!("{} /a/ {}", "(".repeat(depth), ")".repeat(depth));
        let mut parser = Parser::new_regexp(&text, Lexer::new(&text), ScriptProfile::RegExp43);
        let value = parser.expression(1).unwrap();
        assert!(matches!(value.form, Form::Literal(Op::RegExpLiteral(_))));
        assert!(parser.regexp_source.unwrap().lookahead.borrow().is_empty());
    }

    #[test]
    fn token_limit_remains_administrative_inside_a_class() {
        let text = format!("{}class C {{}}", ";".repeat(8190));
        assert_eq!(
            super::super::compile_script_for_profile(&text, ScriptProfile::RegExp43).unwrap_err(),
            SourceLimit,
        );
    }

    #[test]
    fn one_slash_free_walk_records_nested_delimiter_matches() {
        for depth in [4, 48] {
            let text = format!("{}a{}", "(".repeat(depth), ")".repeat(depth));
            let mut parser = Parser::new_regexp(&text, Lexer::new(&text), ScriptProfile::RegExp43);
            assert!(parser.delimiter_lookahead(0, Probe::Formals).is_some());
            assert_eq!(parser.closing_delimiters.iter().flatten().count(), depth);
            for start in 0..depth {
                assert!(parser.delimiter_lookahead(start, Probe::Formals).is_some());
            }
            assert_eq!(parser.closing_delimiters.iter().flatten().count(), depth);
        }
    }
}
