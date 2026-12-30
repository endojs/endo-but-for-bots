//! The parser — a transliteration of the expression grammar in
//! `c/moddable/xs/sources/xsSyntaxical.c` at the oracle pin. It drives
//! the [`Lexer`] pull-style and builds XS's exact
//! AST ([`crate::Item`] and [`crate::Node`]) on a node stack, statement-for-statement with
//! XS so the scoper and coder built on top (later stage-5 children)
//! see the tree shapes the byte-identity bar depends on.
//!
//! Scope of this child (stage-5 child 2, expression grammar): the full
//! operator precedence cascade (`fxCommaExpression` down to
//! `fxLiteralExpression`), primary expressions, member / call / new /
//! optional-chaining / tagged-template postfix chains, array and object
//! **data** literals, template literals, `new.target` / `import.meta` /
//! dynamic `import()`, and `yield` / `await` in expression position with
//! XS's parser-state flags. Constructs whose bodies are statement or
//! declaration grammar — arrow / function / generator / class
//! expressions, object method / accessor shorthand, and the
//! destructuring binding-conversion subsystem — are deferred to the
//! statement-grammar child and reported as [`ParseErrorKind::Unsupported`]
//! rather than mis-parsed (see the crate report).
//!
//! Errors are fail-fast, mirroring XS's `fxReportParserError`, which
//! `longjmp`s out on the first error when a console is attached: the
//! first [`ParseError`] short-circuits the parse. No byte sequence
//! panics the parser (the fuzz target in a later child depends on this).

use crate::ast::{flags, node_name, Children, Item, Node, Value};
use crate::error::LexError;
use crate::lexer::{Lexeme, Lexer};
use crate::meter::ParseMeter;
use crate::token::Token;
use crate::token_flags::has_flag;
use crate::token_flags::{
    ADDITIVE_EXPRESSION, ASSIGN_EXPRESSION, BEGIN_EXPRESSION, CALL_EXPRESSION, EQUAL_EXPRESSION,
    EXPONENTIATION_EXPRESSION, IDENTIFIER_NAME, MULTIPLICATIVE_EXPRESSION, POSTFIX_EXPRESSION,
    PREFIX_EXPRESSION, RELATIONAL_EXPRESSION, SHIFT_EXPRESSION, UNARY_EXPRESSION,
};
use ironhorse_text::SymbolName;

/// A parser error, classified and located as XS's `fxReportParserError`
/// sites are. Carries the 1-based line and a message mirroring XS's
/// wording where practical.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseError {
    /// Source line (`parser->states[0].line`).
    pub line: u32,
    /// The classified condition.
    pub kind: ParseErrorKind,
    /// Human-readable message, matching XS's wording where practical.
    pub message: String,
}

/// The classified parse failure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ParseErrorKind {
    /// Host compilation work allowance exhausted; not a SyntaxError.
    MeterLimit,
    /// A lexing error surfaced while pulling a token.
    Lex(LexError),
    /// A `SyntaxError` XS raises in the parser (an early error) — the
    /// catch-all for the grammar's own `fxReportParserError` sites.
    Syntax,
    /// A construct valid in JS but not yet ported in this child (arrow /
    /// function / class expressions, object methods/accessors,
    /// destructuring). Deferred to the statement-grammar child; never
    /// raised on input the folded features do not reach.
    Unsupported,
}

impl core::fmt::Display for ParseError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for ParseError {}

impl From<LexError> for ParseError {
    fn from(e: LexError) -> ParseError {
        ParseError {
            line: e.line,
            kind: if e.kind == crate::error::LexErrorKind::MeterLimit {
                ParseErrorKind::MeterLimit
            } else {
                ParseErrorKind::Lex(e.clone())
            },
            message: e.kind.to_string(),
        }
    }
}

type PResult<T> = Result<T, ParseError>;

/// Run `$body`, a production's body, as one recursion point of `$cost` budget
/// units of `$parser` (see [`PARSER_STACK_BUDGET`]): refuse with
/// `fxCheckParserStack`'s `"stack overflow"` when the charge would exceed the
/// budget, else charge it and release it on every return of the body, an
/// error's included.
///
/// A refusal `return`s it from the enclosing function. A macro rather than a
/// helper taking a closure: a generic `nested(cost, closure)` left the helper
/// or the closure a frame of its own on wasm (STACK-DEPTH-REFACTOR.md D3).
/// Each charged production is an `#[inline(never)]` wrapper whose body, a
/// `*_inner` function it alone calls, the optimizer inlines into it, so an
/// optimized build spends one frame per recursion point and no caller's frame
/// grows by the body. The refusal is built in place: an out-of-line refusal
/// changed what the optimizer inlined into `statement`, by 16 bytes a level.
macro_rules! charged {
    ($parser:ident, $cost:expr, $body:expr) => {{
        if $parser.depth + $cost > $crate::parser::PARSER_STACK_BUDGET {
            return Err($parser.error("stack overflow"));
        }
        $parser.depth += $cost;
        let result = $body;
        $parser.depth -= $cost;
        result
    }};
}
pub(crate) use charged;

/// The parser's native-recursion budget, in the units `charged!`
/// charges.
///
/// XS's recursive-descent parser guards its C stack with
/// `fxCheckParserStack`, a stack-address margin that varies with the host,
/// the thread and the build profile — so the same source is accepted on one
/// thread and rejected on another, and a source this port accepted with
/// optimizations aborted the whole process without them (4,000 nested
/// parentheses, about 8 KB of text). This parser instead charges every
/// recursion point a fixed cost by frame class and refuses past this ceiling
/// with XS's own `SyntaxError` wording (`"stack overflow"`), so the depth at
/// which a program is rejected is a property of the program alone and part of
/// the release-versioned contract.
///
/// The classes, and what the budget admits of each on its own:
///
/// - a full expression-cascade re-entry — a parenthesized or bracketed
///   operand, an array or object literal element, a call's arguments, a
///   template substitution, an arrow body — costs [`CASCADE_COST`] plus the
///   operand charges the cascade passes on the way down: the whole
///   precedence cascade is re-entered, about 18 KiB of frames per level
///   unoptimized, so about 90 levels (91 nested parentheses compile, 92 do
///   not);
/// - a nested statement, a `new` or a destructuring-pattern level costs
///   [`STATEMENT_COST`]: 512 levels (3-8 KiB each unoptimized; the `new`s of
///   a chain are consumed in a loop and hold no frame of their own);
/// - an assignment, unary, exponentiation or conditional operand — the cheap
///   right-recursive chains such as `a ? b : c ? d : …`, `2 ** 2 ** …` or
///   `!!!!x` — costs [`OPERAND_COST`]: about 1,000 levels (about 2 KiB each).
///
/// Every corner stays under 6 MiB of host stack unoptimized and under 2 MiB
/// optimized. A flat sequence the grammar folds into a left-nested tree
/// (`a + a + … + a`) never recurses here; the tree it builds is bounded
/// instead, at [`crate::ast::TREE_DEPTH_LIMIT`], as each node is built.
/// `tests/recursion_bounds.rs` pins every boundary.
pub const PARSER_STACK_BUDGET: u32 = 1024;
/// Budget units for one expression-cascade re-entry (see
/// [`PARSER_STACK_BUDGET`]).
pub const CASCADE_COST: u32 = 8;
/// Budget units for one nested statement, `new` operand or binding-pattern
/// level (see [`PARSER_STACK_BUDGET`]).
pub const STATEMENT_COST: u32 = 2;
/// Budget units for one assignment, unary or conditional operand level (see
/// [`PARSER_STACK_BUDGET`]).
pub const OPERAND_COST: u32 = 1;

/// The rungs of XS's binary ladder, from `fxCoalesceExpression` (rung 0) to
/// `fxMultiplicativeExpression` (rung 10), each parsing the one above it for
/// its operands; [`Parser::binary_expression`] climbs them.
const RUNGS: usize = 11;
/// `fxRelationalExpression`'s rung.
const RELATIONAL_RUNG: usize = 7;

/// Whether `token` continues rung `rung` of the binary ladder: the test of
/// the rung's operator loop.
fn continues_rung(token: Token, rung: usize) -> bool {
    match rung {
        0 => token == Token::Coalesce,
        1 => token == Token::Or,
        2 => token == Token::And,
        3 => token == Token::BitOr,
        4 => token == Token::BitXor,
        5 => token == Token::BitAnd,
        6 => has_flag(token, EQUAL_EXPRESSION),
        RELATIONAL_RUNG => has_flag(token, RELATIONAL_EXPRESSION),
        8 => has_flag(token, SHIFT_EXPRESSION),
        9 => has_flag(token, ADDITIVE_EXPRESSION),
        10 => has_flag(token, MULTIPLICATIVE_EXPRESSION),
        _ => unreachable!("the binary ladder has {RUNGS} rungs"),
    }
}

/// Where the `fxRelationalExpression` of a binary climb stands.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Relational {
    /// Entered, its first operand not yet returned: the `for`-header test
    /// comes next.
    Entered,
    /// In its operator loop.
    Looping,
    /// Not looping: entered at `#x in`, which parses its right operand and
    /// returns, or returned by the `for`-header test.
    NotLooping,
}

/// Return the line of the second `__proto__:` setter in an object literal.
/// Converted assignment/parameter covers are `ObjectBinding` nodes, so only
/// nodes that remain `Object` are subject to Annex B.3.1.
fn duplicate_proto_setter_line(root: &Item) -> Option<u32> {
    // The recursion's pre-order search as a worklist (STACK-DEPTH-REFACTOR.md
    // D1b): children are pushed in reverse, so the first duplicate found is
    // the same one.
    let mut stack: Vec<&Item> = vec![root];
    while let Some(item) = stack.pop() {
        match item {
            Item::Node(node) => {
                if node.token == Token::Object {
                    let mut found = false;
                    if let Some(Item::List(properties)) = node.children.first() {
                        for property in properties {
                            if let Item::Node(property) = property {
                                let is_proto_setter = property.token == Token::Property
                                    && property.flags & flags::SHORTHAND == 0
                                    && matches!(
                                        property.children.first(),
                                        Some(Item::Symbol(symbol)) if SymbolName::from_units(symbol) == "__proto__"
                                    );
                                if is_proto_setter {
                                    if found {
                                        return Some(property.line);
                                    }
                                    found = true;
                                }
                            }
                        }
                    }
                }
                stack.extend(node.children.iter().rev());
            }
            Item::List(items) => stack.extend(items.iter().rev()),
            Item::Symbol(_) | Item::Null => {}
        }
    }
    None
}

/// The parser: the token window (`states[0]`/`states[1]`), the mode-flag
/// word (`parser->flags`), and the node-build stack (`parser->root`).
pub struct Parser<'a> {
    // Interior mutability also serves off-stack cover-grammar constructors.
    // None records exhaustion; no tree with exhausted identities is published.
    next_node_id: std::cell::Cell<Option<u32>>,
    lexer: Lexer<'a>,
    /// `parser->states[0]` — the current token.
    cur: Lexeme,
    /// `parser->states[1..=2]` — the token lookahead window. Most grammar
    /// productions need one token; explicit-resource-management's
    /// `for (using of of iterable)` disambiguation needs two.
    ahead: Option<Lexeme>,
    ahead2: Option<Lexeme>,
    /// `parser->flags` (mode bits; see [`crate::ast::flags`]).
    flags: u32,
    /// The node-build stack (`parser->root`, top = last pushed).
    stack: Vec<Item>,
    /// `fxPropertyName`'s `*flag` out-parameter (`mxAsyncFlag` for an
    /// `async` method key), read by the object/class member loops after a
    /// [`Self::property_name`] call.
    property_name_async_flag: u32,
    /// Budget units in use by the recursion points currently on the native
    /// stack (see [`PARSER_STACK_BUDGET`] and `charged!`), and by the
    /// `new`s of a chain [`Self::new_expression`] has entered.
    depth: u32,
}

impl<'a> Parser<'a> {
    /// A parser over `source`. `strict` seeds `mxStrictFlag`; `module`
    /// seeds the module context (`await` reserved at top level via the
    /// async flag, as XS does for a module program).
    pub fn new(source: &str, strict: bool, module: bool) -> PResult<Parser<'a>> {
        Self::with_meter(source, strict, module, ParseMeter::new())
    }

    pub(crate) fn with_meter(
        source: &str,
        strict: bool,
        module: bool,
        meter: ParseMeter<'a>,
    ) -> PResult<Parser<'a>> {
        Self::with_lexer(Lexer::with_meter(source, meter), strict, module)
    }

    pub(crate) fn with_units(
        source: &[u16],
        strict: bool,
        module: bool,
        meter: ParseMeter<'a>,
    ) -> PResult<Parser<'a>> {
        Self::with_lexer(Lexer::with_units(source, meter), strict, module)
    }

    fn with_lexer(mut lexer: Lexer<'a>, strict: bool, module: bool) -> PResult<Parser<'a>> {
        let mut flags = 0u32;
        if strict {
            flags |= flags::STRICT;
        }
        if module {
            flags |= flags::STRICT | flags::ASYNC;
        }
        lexer.set_strict(flags & flags::STRICT != 0);
        lexer.set_async(flags & flags::ASYNC != 0);
        lexer.set_generator(flags & flags::GENERATOR != 0);
        // `fxParserTree` skips a leading `#!` hashbang before fetching
        // the first token, for both the program and module goals.
        lexer.skip_shebang();
        let cur = lexer.next()?;
        Ok(Parser {
            next_node_id: std::cell::Cell::new(Some(0)),
            lexer,
            cur,
            ahead: None,
            ahead2: None,
            flags,
            stack: Vec::new(),
            property_name_async_flag: 0,
            depth: 0,
        })
    }

    /// Seed the program-level flags a direct eval inherits from its caller
    /// (`super`, `new.target`): XS's `fxRunEval` passes them to the parse.
    pub(crate) fn add_flags(&mut self, flags: u32) {
        self.flags |= flags;
    }

    /// Whether the parsed program refers to `arguments` outside any
    /// non-arrow function.
    pub(crate) fn uses_arguments(&self) -> bool {
        self.flags & flags::ARGUMENTS != 0
    }

    /// Allocate identities at every construction site, including nodes built
    /// off the stack. IDs need not be contiguous after cover-grammar rewrites.
    fn new_node(
        &self,
        token: Token,
        line: u32,
        flags: u32,
        children: impl Into<Children>,
        value: Value,
    ) -> Node {
        let id = self.next_node_id.get().unwrap_or(u32::MAX);
        self.next_node_id.set(id.checked_add(1));
        let mut node = Node::new(token, line, flags, children, value);
        node.id = id;
        node
    }

    fn finish_tree(&self, root: Item) -> PResult<Item> {
        if self.next_node_id.get().is_none() {
            return Err(self.error("too many AST nodes"));
        }
        Ok(root)
    }

    /// Parse a single expression (an `AssignmentExpression` — XS's
    /// `fxAssignmentExpression`), the entry point the fixture tests use.
    /// Returns the sole tree item; errors if input remains.
    pub fn parse_assignment_expression(&mut self) -> PResult<Item> {
        self.assignment_expression()?;
        self.expect_eof()?;
        let root = self.pop();
        self.finish_tree(root)
    }

    /// Parse a full comma expression (`fxCommaExpression`) to end of
    /// input.
    pub fn parse_comma_expression(&mut self) -> PResult<Item> {
        self.comma_expression()?;
        self.expect_eof()?;
        let root = self.pop();
        self.finish_tree(root)
    }

    /// The parse meter (ironhorse's own frozen cost table), for telemetry
    /// after a parse.
    pub fn meter(&self) -> &ParseMeter<'a> {
        self.lexer.meter()
    }

    fn expect_eof(&mut self) -> PResult<()> {
        if self.cur.token != Token::Eof {
            return Err(self.error("missing eof"));
        }
        Ok(())
    }

    // --- errors ---

    fn error(&self, message: &str) -> ParseError {
        ParseError {
            line: self.cur.line,
            kind: ParseErrorKind::Syntax,
            message: message.to_string(),
        }
    }

    fn unsupported_error(&self, message: &str) -> ParseError {
        ParseError {
            line: self.cur.line,
            kind: ParseErrorKind::Unsupported,
            message: format!("unsupported: {message}"),
        }
    }

    /// Preserve every UTF-16 code unit in a literal property name.
    fn string_property_name(&self) -> PResult<SymbolName> {
        Ok(SymbolName::from_units(
            self.cur.string.as_deref().unwrap_or_default(),
        ))
    }

    // --- token window (fxGetNextToken / fxLookAheadOnce / fxMatchToken) ---

    fn get_next_token(&mut self) -> PResult<()> {
        if let Some(next) = self.ahead.take() {
            self.cur = next;
            self.ahead = self.ahead2.take();
        } else {
            self.sync_lexer_flags();
            self.cur = self.lexer.next()?;
        }
        Ok(())
    }

    fn look_ahead_once(&mut self) -> PResult<()> {
        if self.ahead.is_none() {
            self.sync_lexer_flags();
            self.ahead = Some(self.lexer.next()?);
        }
        Ok(())
    }

    fn look_ahead_twice(&mut self) -> PResult<()> {
        self.look_ahead_once()?;
        if self.ahead2.is_none() {
            self.sync_lexer_flags();
            self.ahead2 = Some(self.lexer.next()?);
        }
        Ok(())
    }

    /// The lexer classifies `await`/`yield` and strict reserved words
    /// from its own flag copies; XS reads `parser->flags` directly, so
    /// keep the two in sync before every scan.
    fn sync_lexer_flags(&mut self) {
        self.lexer.set_strict(self.flags & flags::STRICT != 0);
        self.lexer.set_async(self.flags & flags::ASYNC != 0);
        self.lexer.set_generator(self.flags & flags::GENERATOR != 0);
    }

    fn match_token(&mut self, expected: Token) -> PResult<()> {
        if self.cur.token == expected {
            if self.cur.escaped {
                return Err(self.error("escaped keyword"));
            }
            self.get_next_token()
        } else {
            Err(self.error(&format!("missing {}", token_debug(expected))))
        }
    }

    /// `fxIsKeyword` — is the current token an (unescaped) identifier
    /// spelled `word`?
    fn is_keyword(&self, word: &str) -> PResult<bool> {
        if self.cur.token == Token::Identifier
            && self.cur.symbol.as_ref().and_then(SymbolName::as_str) == Some(word)
        {
            if self.cur.escaped {
                return Err(self.error("escaped keyword"));
            }
            Ok(true)
        } else {
            Ok(false)
        }
    }

    // --- node stack (fxPushNode / fxPopNode / fxPushNodeStruct / …) ---

    fn push(&mut self, item: Item) {
        self.stack.push(item);
    }

    fn pop(&mut self) -> Item {
        self.stack.pop().expect("node stack underflow")
    }

    fn push_null(&mut self) {
        self.stack.push(Item::Null);
    }

    fn push_symbol(&mut self, symbol: impl Into<SymbolName>) {
        let symbol = symbol.into();
        self.stack.push(Item::Symbol(symbol.to_units()));
    }

    #[inline(never)]
    fn push_integer(&mut self, value: i32, line: u32) {
        self.push(Item::Node(Box::new(self.new_node(
            Token::Integer,
            line,
            0,
            Vec::new(),
            Value::Integer(value),
        ))));
    }

    #[inline(never)]
    fn push_number(&mut self, value: f64, line: u32) {
        self.push(Item::Node(Box::new(self.new_node(
            Token::Number,
            line,
            0,
            Vec::new(),
            Value::Number(value),
        ))));
    }

    fn push_string(&mut self, value: Vec<u16>, line: u32, escaped: bool) {
        self.push_string_flagged(value, line, escaped, false);
    }

    /// A plain string literal node that additionally carries
    /// `mxStringLegacyFlag` (bit 2) when its escape scan saw a legacy
    /// octal or `\8`/`\9`. `fxStringNodeHoist` turns that into a
    /// SyntaxError in a strict scope; sloppy code keeps the value.
    #[inline(never)]
    fn push_string_legacy(&mut self, value: Vec<u16>, line: u32, escaped: bool, legacy: bool) {
        let mut flags = if escaped { 1 } else { 0 };
        if legacy {
            flags |= flags::STRING_LEGACY;
        }
        self.push(Item::Node(Box::new(self.new_node(
            Token::String,
            line,
            flags,
            Vec::new(),
            Value::Str(Box::new(value)),
        ))));
    }

    /// `fxPushStringNode` sets `flags = states[0].escaped`
    /// (`mxStringEscapeFlag`, bit 0). A template cooked value additionally
    /// carries `mxStringErrorFlag` (bit 1) when its escape scan failed, so
    /// the coder can turn it into `undefined` (tagged) or a SyntaxError
    /// (everywhere else). Kept faithful; not surfaced in the dump.
    #[inline(never)]
    fn push_string_flagged(&mut self, value: Vec<u16>, line: u32, escaped: bool, error: bool) {
        let mut flags = if escaped { 1 } else { 0 };
        if error {
            flags |= flags::STRING_ERROR;
        }
        self.push(Item::Node(Box::new(self.new_node(
            Token::String,
            line,
            flags,
            Vec::new(),
            Value::Str(Box::new(value)),
        ))));
    }

    /// An untagged template's cooked value is coded through `fxStringNodeCode`,
    /// which raises `invalid escape sequence` when the string carries
    /// `mxStringErrorFlag` (a truncated/illegal `\x`/`\u` escape, or a legacy
    /// octal in template position). A *tagged* template never codes the cooked
    /// slot (it emits `undefined` instead), so this fires only for the untagged
    /// primary-position template just built on the stack top.
    #[inline(never)]
    fn reject_untagged_template_cooked_error(&self) -> PResult<()> {
        let Some(Item::Node(node)) = self.stack.last() else {
            return Ok(());
        };
        let Some(Item::List(items)) = node.children.get(1) else {
            return Ok(());
        };
        for item in items {
            if let Item::Node(mid) = item {
                if mid.token == Token::TemplateMiddle {
                    if let Some(Item::Node(cooked)) = mid.children.first() {
                        if cooked.flags & flags::STRING_ERROR != 0 {
                            return Err(self.error("invalid escape sequence"));
                        }
                    }
                }
            }
        }
        Ok(())
    }

    #[inline(never)]
    fn push_raw(&mut self, value: Vec<u16>, line: u32) {
        self.push(Item::Node(Box::new(self.new_node(
            Token::String,
            line,
            0,
            Vec::new(),
            Value::Str(Box::new(value)),
        ))));
    }

    #[inline(never)]
    fn push_bigint(&mut self, value: crate::lexer::BigIntLiteral, line: u32) {
        self.push(Item::Node(Box::new(self.new_node(
            Token::Bigint,
            line,
            0,
            Vec::new(),
            Value::BigInt(Box::new(value)),
        ))));
    }

    /// `fxPushNodeStruct` — pop `count` stack items and build a node of
    /// `token`, its children in push order (`children[0]` = first
    /// pushed). Inherits `mxStrictFlag | mxGeneratorFlag | mxAsyncFlag`
    /// from `parser->flags`, as XS does.
    fn push_node_struct(&mut self, count: usize, token: Token, line: u32) -> PResult<()> {
        if count > self.stack.len() {
            return Err(self.error(&format!("invalid {}", node_name(token))));
        }
        let children = if count == 1 {
            Children::one(self.stack.pop().expect("one stack item"))
        } else {
            Children::from(self.take_stack_top(count))
        };
        let node = self.new_node(
            token,
            line,
            self.flags & flags::INHERITED,
            children,
            Value::None,
        );
        // The tree-depth invariant: no node deeper than
        // [`crate::ast::TREE_DEPTH_LIMIT`] is ever built, so no later pass —
        // nor the tree's own drop glue — recurses past it. This is where a
        // flat run the grammar folds into a left-nested chain (the binary
        // rungs, member and call chains) grows one level per operand without
        // any parser recursion to charge.
        if node.depth > crate::ast::TREE_DEPTH_LIMIT {
            return Err(self.error("stack overflow"));
        }
        self.push(Item::Node(Box::new(node)));
        Ok(())
    }

    /// `fxPushNodeList` — pop `count` stack items into a list, in source
    /// order.
    fn push_node_list(&mut self, count: usize) -> PResult<()> {
        if count > self.stack.len() {
            return Err(self.error("invalid list"));
        }
        let items = self.take_stack_top(count);
        self.push(Item::List(items));
        Ok(())
    }

    /// Pop the top `count` stack items, in stack order. Taking the whole
    /// stack moves its buffer rather than copying it, so a program's
    /// top-level statement list does not hold a second copy of the items
    /// while the stack keeps the first for the rest of the compile.
    fn take_stack_top(&mut self, count: usize) -> Vec<Item> {
        let start = self.stack.len() - count;
        if start == 0 {
            std::mem::take(&mut self.stack)
        } else {
            self.stack.split_off(start)
        }
    }

    /// `fxSwapNodes` — swap the top two stack items.
    fn swap_nodes(&mut self) {
        let n = self.stack.len();
        self.stack.swap(n - 1, n - 2);
    }

    /// Set flags on the top-of-stack node (`parser->root->flags |= …`).
    fn set_top_flags(&mut self, add: u32) {
        if let Some(Item::Node(node)) = self.stack.last_mut() {
            node.flags |= add;
        }
    }

    /// Overwrite the top-of-stack node's flags word
    /// (`parser->root->flags = …`, as the function/class/program tails do).
    fn set_root_flags(&mut self, value: u32) {
        if let Some(Item::Node(node)) = self.stack.last_mut() {
            node.flags = value;
        }
    }

    /// Build a fresh childful node stamped with the inherited flag subset,
    /// exactly as `fxPushNodeStruct` would (used by the off-stack
    /// cover-grammar binding conversions).
    fn new_inherited_node(&self, token: Token, line: u32, children: Vec<Item>) -> Item {
        Item::Node(Box::new(self.new_node(
            token,
            line,
            self.flags & flags::INHERITED,
            children,
            Value::None,
        )))
    }

    /// `fxDefineNodeNew(DEFINE, symbol)` + `node->initializer = pop`: pop
    /// the function/value on top and wrap it in a `Define` node keyed by
    /// `symbol`.
    fn push_define(&mut self, symbol: impl Into<SymbolName>, line: u32) {
        let symbol = symbol.into();
        let init = self.pop();
        self.push(Item::Node(Box::new(self.new_node(
            Token::Define,
            line,
            0,
            vec![Item::Symbol(symbol.to_units()), init],
            Value::None,
        ))));
    }

    /// Push an already-collected list of items as a `List` slot (the
    /// module declarations collect their specifiers off-stack).
    fn push_node_list_from(&mut self, items: Vec<Item>) -> PResult<()> {
        self.push(Item::List(items));
        Ok(())
    }

    /// `parser->states[1].token` — the one-token lookahead's kind, or
    /// [`Token::NoToken`] if no lookahead is buffered.
    fn ahead_token(&self) -> Token {
        self.ahead
            .as_ref()
            .map(|s| s.token)
            .unwrap_or(Token::NoToken)
    }

    /// `parser->states[1].crlf` — whether a line terminator precedes the
    /// buffered lookahead token.
    fn ahead_crlf(&self) -> bool {
        self.ahead.as_ref().map(|s| s.crlf).unwrap_or(false)
    }

    fn ahead2_token(&self) -> Token {
        self.ahead2
            .as_ref()
            .map(|s| s.token)
            .unwrap_or(Token::NoToken)
    }

    /// The symbol of the top-of-stack `Access` node (its `child[0]`), if
    /// any.
    fn top_access_symbol(&self) -> Option<SymbolName> {
        let top = self.stack.last().map(|item| {
            if crate::coder::xs_bytes() {
                item
            } else {
                item.without_parentheses()
            }
        });
        if let Some(Item::Node(node)) = top {
            if node.token == Token::Access {
                if let Some(Item::Symbol(s)) = node.children.first() {
                    return Some(SymbolName::from_units(s));
                }
            }
        }
        None
    }

    /// The kind of the top-of-stack node, or `None` if it is not a node.
    fn top_token(&self) -> Option<Token> {
        match self.stack.last() {
            Some(Item::Node(node)) => Some(node.token),
            _ => None,
        }
    }

    // --- fxCheckReference / fxCheckArrowFunction / fxCheckStrictSymbol ---

    /// `fxCheckReference` — is the top-of-stack a valid assignment
    /// target for `token`? Unwraps a single-item `Expressions` cover to
    /// its reference, as XS does. Plain assignment also converts Array/Object
    /// covers into assignment patterns; compound assignment does not.
    fn check_reference(&mut self, token: Token) -> PResult<bool> {
        // Unwrap a parenthesized single reference: (x) = …
        if self.top_token() == Some(Token::Expressions) {
            self.unwrap_reference_cover();
        }
        let t = self.top_token();
        match t {
            Some(Token::Access) => {
                // Static Semantics: it is an early Syntax Error to delete an
                // IdentifierReference from strict-mode code. Parenthesized
                // identifiers have already been unwrapped above, so the same
                // check covers `delete ((name))` recursively.
                if token == Token::Delete && self.flags & flags::STRICT != 0 {
                    return Err(self.error("invalid delete (strict mode)"));
                }
                if let Some(sym) = self.top_access_symbol() {
                    self.check_strict_symbol(&sym)?;
                }
                Ok(true)
            }
            Some(Token::Member)
            | Some(Token::MemberAt)
            | Some(Token::PrivateMember)
            | Some(Token::Undefined) => Ok(true),
            _ => {
                if token == Token::Assign {
                    if t == Some(Token::Array) {
                        if self.array_binding_from_expression(Token::Access)? {
                            return Ok(true);
                        }
                    } else if t == Some(Token::Object) {
                        if self.object_binding_from_expression(Token::Access)? {
                            return Ok(true);
                        }
                    }
                }
                if token == Token::Delete {
                    return Ok(true);
                }
                Ok(false)
            }
        }
    }

    /// Collapse `Expressions[ref]` (a single reference in parentheses)
    /// down to the reference itself, iterating through nested covers, as
    /// `fxCheckReference` does.
    fn unwrap_reference_cover(&mut self) {
        loop {
            let single = match self.stack.last() {
                Some(Item::Node(node)) if node.token == Token::Expressions => {
                    match node.children.first() {
                        Some(Item::List(items)) if items.len() == 1 => Some(items[0].clone()),
                        _ => None,
                    }
                }
                _ => None,
            };
            let Some(item) = single else { return };
            let inner_token = match &item {
                Item::Node(n) => Some(n.token),
                _ => None,
            };
            match inner_token {
                Some(Token::Access)
                | Some(Token::Member)
                | Some(Token::MemberAt)
                | Some(Token::PrivateMember)
                | Some(Token::Undefined) => {
                    self.pop();
                    self.push(item);
                    return;
                }
                Some(Token::Expressions) => {
                    self.pop();
                    self.push(item);
                    // loop again to unwrap the nested cover
                }
                _ => return,
            }
        }
    }

    /// `fxCheckArrowFunction` — none of the top `count` nodes may carry
    /// `mxArrowFlag` (a bare arrow cannot be an operand). Arrows are
    /// deferred here, so an arrow operand cannot arise; kept as a
    /// faithful guard.
    fn check_arrow_function(&mut self, count: usize) -> PResult<()> {
        let n = self.stack.len();
        for i in 0..count {
            if let Some(Item::Node(node)) = self.stack.get(n - 1 - i) {
                if node.flags & flags::ARROW != 0 {
                    return Err(self.error("invalid arrow function"));
                }
            }
        }
        Ok(())
    }

    /// `fxCheckStrictSymbol` — `arguments`/`eval`/`yield` are invalid
    /// reference names in strict mode; `yield` also in a generator.
    fn check_strict_symbol(&self, symbol: impl Into<SymbolName>) -> PResult<()> {
        let symbol = symbol.into();
        if self.flags & flags::STRICT != 0 {
            match symbol.as_str() {
                Some("arguments") => return Err(self.error("invalid arguments (strict mode)")),
                Some("eval") => return Err(self.error("invalid eval (strict mode)")),
                Some("yield") => return Err(self.error("invalid yield (strict mode)")),
                _ => {}
            }
        } else if self.flags & flags::YIELD != 0 && symbol == "yield" {
            return Err(self.error("invalid yield"));
        }
        Ok(())
    }

    // ================= expression cascade =================

    /// `fxCommaExpression`.
    fn comma_expression(&mut self) -> PResult<()> {
        let mut count = 0usize;
        let line = self.cur.line;
        if has_flag(self.cur.token, BEGIN_EXPRESSION) {
            self.assignment_expression()?;
            count += 1;
            while self.cur.token == Token::Comma {
                self.get_next_token()?;
                self.assignment_expression()?;
                count += 1;
            }
        }
        if count > 1 {
            self.push_node_list(count)?;
            self.push_node_struct(1, Token::Expressions, line)?;
        } else if count == 0 {
            self.push_null();
            return Err(self.error("missing expression"));
        }
        Ok(())
    }

    /// `fxAssignmentExpression`. One [`OPERAND_COST`] recursion point: the
    /// right-recursive chains (`a = b = c`, `a ? b : c ? d : e`, the
    /// element/argument/substitution positions) all pass through here.
    #[inline(never)]
    fn assignment_expression(&mut self) -> PResult<()> {
        charged!(self, OPERAND_COST, self.assignment_expression_inner())
    }

    fn assignment_expression_inner(&mut self) -> PResult<()> {
        if self.cur.token == Token::Yield {
            return self.yield_expression();
        }
        self.conditional_expression()?;
        while has_flag(self.cur.token, ASSIGN_EXPRESSION) {
            let token = self.cur.token;
            let line = self.cur.line;
            if !self.check_reference(token)? {
                return Err(self.error("no reference"));
            }
            self.get_next_token()?;
            self.assignment_expression()?;
            self.push_node_struct(2, token, line)?;
        }
        Ok(())
    }

    /// `fxConditionalExpression`.
    fn conditional_expression(&mut self) -> PResult<()> {
        self.binary_expression()?;
        if self.cur.token == Token::QuestionMark {
            let line = self.cur.line;
            self.check_arrow_function(1)?;
            self.get_next_token()?;
            let saved = self.flags & flags::FOR;
            self.flags &= !flags::FOR;
            self.assignment_expression()?;
            self.flags |= saved;
            self.match_token(Token::Colon)?;
            self.assignment_expression()?;
            self.push_node_struct(3, Token::QuestionMark, line)?;
        }
        Ok(())
    }

    /// `fxCoalesceExpression` through `fxMultiplicativeExpression`, XS's 11
    /// left-associative rungs, climbed in one loop (STACK-DEPTH-REFACTOR.md
    /// D3).
    ///
    /// In XS each rung is a production that parses the rung above it, then
    /// loops while the current token continues it, consuming the operator,
    /// parsing another operand of the rung above, checking for an arrow and
    /// folding a 2-child node. So an operand of the ladder held 11 frames.
    /// Here `pending[r]` is the operator rung `r`'s loop holds while its right
    /// operand is parsed, the only state a rung's frame carried, and after
    /// each operand the loop returns through the rungs from the top down as
    /// the frames did: each folds its pending operator, then the first rung
    /// the current token continues consumes it and its right operand enters
    /// the rungs above it. Every token, fold, arrow check and error comes in
    /// the ladder's order, and none of the rungs is charged, as none was.
    ///
    /// `fxRelationalExpression`'s two quirks are kept. Entered at a `#x`, it
    /// parses `#x in ShiftExpression` and returns without looping. In a `for`
    /// header (`mxForFlag`), it returns after its first operand when an `in`
    /// or `of` follows, though its loop consumes an `in` after a relational
    /// operator.
    #[inline(never)]
    fn binary_expression(&mut self) -> PResult<()> {
        let mut pending: [Option<(Token, u32)>; RUNGS] = [None; RUNGS];
        // The rung whose production the next operand is parsed for: rungs
        // `entry..` are entered, and the ones below it hold their place.
        let mut entry = 0;
        let mut relational = Relational::Entered;
        loop {
            if entry <= RELATIONAL_RUNG {
                relational = Relational::Entered;
                if self.cur.token == Token::PrivateIdentifier {
                    let line = self.cur.line;
                    let sym = self.cur.symbol.clone().unwrap_or_default();
                    self.push_symbol(sym);
                    self.get_next_token()?;
                    self.match_token(Token::In)?;
                    if self.flags & flags::FOR != 0 {
                        return Err(self.error("invalid in"));
                    }
                    // The `ShiftExpression` is parsed as a right operand of
                    // the relational rung, and folded there.
                    pending[RELATIONAL_RUNG] = Some((Token::PrivateIdentifier, line));
                    relational = Relational::NotLooping;
                }
            }
            self.exponentiation_expression()?;
            let token = self.cur.token;
            let mut rung = RUNGS;
            entry = loop {
                if rung == 0 {
                    return Ok(());
                }
                rung -= 1;
                if let Some((operator, line)) = pending[rung].take() {
                    self.check_arrow_function(2)?;
                    self.push_node_struct(2, operator, line)?;
                }
                if rung == RELATIONAL_RUNG {
                    if relational == Relational::Entered {
                        relational = Relational::Looping;
                        if self.flags & flags::FOR != 0
                            && (token == Token::In || self.is_keyword("of")?)
                        {
                            relational = Relational::NotLooping;
                        }
                    }
                    if relational == Relational::NotLooping {
                        continue;
                    }
                }
                if continues_rung(token, rung) {
                    let line = self.cur.line;
                    if rung == RELATIONAL_RUNG {
                        self.match_token(token)?;
                    } else {
                        self.get_next_token()?;
                    }
                    pending[rung] = Some((token, line));
                    break rung + 1;
                }
            };
        }
    }

    /// `fxExponentiationExpression` — right-associative, and a leading
    /// unary operand cannot be an exponentiation base (`-x ** y` is an
    /// early error handled by routing to `fxUnaryExpression`).
    /// `fxExponentiationExpression`. One [`OPERAND_COST`] recursion point:
    /// `**` is right-associative, so `2 ** 2 ** …` recurses here per operand
    /// — after the charged operand production has already returned, so this
    /// production must charge for itself.
    #[inline(never)]
    fn exponentiation_expression(&mut self) -> PResult<()> {
        charged!(self, OPERAND_COST, self.exponentiation_expression_inner())
    }

    fn exponentiation_expression_inner(&mut self) -> PResult<()> {
        if has_flag(self.cur.token, UNARY_EXPRESSION) {
            self.unary_expression()
        } else {
            self.prefix_expression()?;
            if has_flag(self.cur.token, EXPONENTIATION_EXPRESSION) {
                let token = self.cur.token;
                let line = self.cur.line;
                self.get_next_token()?;
                self.exponentiation_expression()?;
                self.check_arrow_function(2)?;
                self.push_node_struct(2, token, line)?;
            }
            Ok(())
        }
    }

    /// `fxUnaryExpression` — `+ - ! ~ typeof void delete await`. One
    /// [`OPERAND_COST`] recursion point (`!!!!x` recurses here per operator).
    #[inline(never)]
    fn unary_expression(&mut self) -> PResult<()> {
        charged!(self, OPERAND_COST, self.unary_expression_inner())
    }

    fn unary_expression_inner(&mut self) -> PResult<()> {
        if has_flag(self.cur.token, UNARY_EXPRESSION) {
            let token = self.cur.token;
            let line = self.cur.line;
            self.match_token(token)?;
            self.unary_expression()?;
            self.check_arrow_function(1)?;
            match token {
                Token::Add => self.push_node_struct(1, Token::Plus, line)?,
                Token::Subtract => self.push_node_struct(1, Token::Minus, line)?,
                Token::Delete => {
                    if !self.check_reference(token)? {
                        return Err(self.error("no reference"));
                    }
                    self.push_node_struct(1, token, line)?;
                }
                Token::Await => {
                    if self.flags & flags::GENERATOR != 0 && self.flags & flags::YIELD == 0 {
                        return Err(self.error("invalid await"));
                    }
                    self.flags |= flags::AWAITING;
                    self.push_node_struct(1, token, line)?;
                }
                _ => self.push_node_struct(1, token, line)?,
            }
            Ok(())
        } else {
            self.prefix_expression()
        }
    }

    /// `fxPrefixExpression` — `++ --`. One [`OPERAND_COST`] recursion point.
    #[inline(never)]
    fn prefix_expression(&mut self) -> PResult<()> {
        charged!(self, OPERAND_COST, self.prefix_expression_inner())
    }

    fn prefix_expression_inner(&mut self) -> PResult<()> {
        if has_flag(self.cur.token, PREFIX_EXPRESSION) {
            let token = self.cur.token;
            let line = self.cur.line;
            self.get_next_token()?;
            self.prefix_expression()?;
            self.check_arrow_function(1)?;
            if !self.check_reference(token)? {
                return Err(self.error("no reference"));
            }
            self.push_node_struct(1, token, line)?;
            self.set_top_flags(flags::EXPRESSION_NO_VALUE);
            Ok(())
        } else {
            self.postfix_expression()
        }
    }

    /// `fxPostfixExpression` — `x++ x--` (no line terminator before).
    fn postfix_expression(&mut self) -> PResult<()> {
        self.call_expression()?;
        if !self.cur.crlf && has_flag(self.cur.token, POSTFIX_EXPRESSION) {
            let token = self.cur.token;
            let line = self.cur.line;
            self.check_arrow_function(1)?;
            if !self.check_reference(token)? {
                return Err(self.error("no reference"));
            }
            self.push_node_struct(1, token, line)?;
            self.get_next_token()?;
        }
        Ok(())
    }

    /// `fxCallExpression` — the member / call / optional-chaining /
    /// tagged-template postfix loop. The [`CASCADE_COST`] recursion point:
    /// every descent of the precedence cascade reaches here exactly once
    /// before a primary expression re-enters the cascade (a parenthesized
    /// operand, a literal element, an argument, a template substitution, an
    /// arrow body), so this is where a nesting level's full cascade of frames
    /// is charged.
    #[inline(never)]
    fn call_expression(&mut self) -> PResult<()> {
        charged!(self, CASCADE_COST, self.call_expression_inner())
    }

    fn call_expression_inner(&mut self) -> PResult<()> {
        let chain_line = self.cur.line;
        self.literal_expression(false)?;
        if has_flag(self.cur.token, CALL_EXPRESSION) {
            let mut chain_flag = false;
            self.check_arrow_function(1)?;
            loop {
                let line = self.cur.line;
                match self.cur.token {
                    Token::Dot => {
                        self.get_next_token()?;
                        if self.cur.token == Token::Identifier {
                            let sym = self.cur.symbol.clone().unwrap_or_default();
                            self.push_symbol(sym);
                            self.push_node_struct(2, Token::Member, line)?;
                            self.get_next_token()?;
                        } else if self.cur.token == Token::PrivateIdentifier {
                            let sym = self.cur.symbol.clone().unwrap_or_default();
                            self.push_symbol(sym);
                            self.swap_nodes();
                            self.push_node_struct(2, Token::PrivateMember, line)?;
                            self.get_next_token()?;
                        } else {
                            return Err(self.error("missing property"));
                        }
                    }
                    Token::LeftBracket => {
                        // `MemberExpression [ Expression[+In] ]`.
                        let saved = self.flags & flags::FOR;
                        self.flags &= !flags::FOR;
                        self.get_next_token()?;
                        self.comma_expression()?;
                        self.flags |= saved;
                        self.push_node_struct(2, Token::MemberAt, line)?;
                        self.match_token(Token::RightBracket)?;
                    }
                    Token::LeftParenthesis => {
                        // `fxPostfixExpression` (xsSyntaxical.c): a call whose
                        // callee is a bare `Access` to `eval` sets `mxEvalFlag`
                        // on `parser->flags`. The flag then bubbles out of any
                        // enclosing arrow (`fxArrowExpression`) onto the nearest
                        // non-arrow function node — the parse-time half of the
                        // enclosing-function synthetic capture-closure fold. The
                        // scoper's hoist `Call` arm sets the *scope* eval poison; this
                        // sets the *node* flag the scoper never wired.
                        if self
                            .top_access_symbol()
                            .as_ref()
                            .and_then(SymbolName::as_str)
                            == Some("eval")
                        {
                            self.flags |= flags::EVAL;
                        }
                        self.parameters()?;
                        self.push_node_struct(2, Token::Call, line)?;
                    }
                    Token::Template => {
                        if chain_flag {
                            return Err(self.error("invalid template"));
                        }
                        let (s, r) = self.cur_template_strings();
                        let err = self.cur.string_error;
                        self.push_string_flagged(s, line, false, err);
                        self.push_raw(r, line);
                        self.push_node_struct(2, Token::TemplateMiddle, line)?;
                        self.get_next_token()?;
                        self.push_node_list(1)?;
                        self.push_node_struct(2, Token::Template, line)?;
                    }
                    Token::TemplateHead => {
                        if chain_flag {
                            return Err(self.error("invalid template"));
                        }
                        self.template_expression()?;
                        self.push_node_struct(2, Token::Template, line)?;
                    }
                    Token::Chain => {
                        self.get_next_token()?;
                        chain_flag = true;
                        match self.cur.token {
                            Token::Identifier => {
                                self.push_node_struct(1, Token::Option, line)?;
                                let sym = self.cur.symbol.clone().unwrap_or_default();
                                self.push_symbol(sym);
                                self.push_node_struct(2, Token::Member, line)?;
                                self.get_next_token()?;
                            }
                            Token::PrivateIdentifier => {
                                self.push_node_struct(1, Token::Option, line)?;
                                let sym = self.cur.symbol.clone().unwrap_or_default();
                                self.push_symbol(sym);
                                self.swap_nodes();
                                self.push_node_struct(2, Token::PrivateMember, line)?;
                                self.get_next_token()?;
                            }
                            Token::LeftBracket => {
                                // `OptionalChain [ Expression[+In] ]`.
                                let saved = self.flags & flags::FOR;
                                self.flags &= !flags::FOR;
                                self.push_node_struct(1, Token::Option, line)?;
                                self.get_next_token()?;
                                self.comma_expression()?;
                                self.flags |= saved;
                                self.push_node_struct(2, Token::MemberAt, line)?;
                                self.match_token(Token::RightBracket)?;
                            }
                            Token::LeftParenthesis => {
                                self.push_node_struct(1, Token::Option, line)?;
                                self.parameters()?;
                                self.push_node_struct(2, Token::Call, line)?;
                            }
                            _ => return Err(self.error("invalid ?.")),
                        }
                    }
                    _ => break,
                }
            }
            if chain_flag {
                self.push_node_struct(1, Token::Chain, chain_line)?;
            }
        }
        Ok(())
    }

    /// `fxLiteralExpression` — primary expressions. `no_call` is XS's
    /// `flag` (set from `fxNewExpression`, suppressing `import(` as a
    /// call).
    fn literal_expression(&mut self, no_call: bool) -> PResult<()> {
        let line = self.cur.line;
        match self.cur.token {
            Token::Null | Token::True | Token::False => {
                let token = self.cur.token;
                self.push_node_struct(0, token, line)?;
                self.match_token(token)?;
            }
            Token::Import => self.import_literal(no_call, line)?,
            Token::Super => self.super_literal(line)?,
            Token::This => {
                self.push_node_struct(0, Token::This, line)?;
                self.set_top_flags(self.flags & flags::DERIVED);
                self.match_token(Token::This)?;
            }
            Token::Integer => {
                self.push_integer(self.cur.integer, line);
                self.get_next_token()?;
            }
            Token::Number => {
                self.push_number(self.cur.number, line);
                self.get_next_token()?;
            }
            Token::Bigint => {
                let b = self
                    .cur
                    .bigint
                    .clone()
                    .expect("bigint lexeme carries a literal");
                self.push_bigint(b, line);
                self.get_next_token()?;
            }
            Token::Divide | Token::DivideAssign => {
                let divide_assign = self.cur.token == Token::DivideAssign;
                let rx = match self.lexer.read_regexp(divide_assign) {
                    Ok(rx) => rx,
                    Err(e) => return Err(self.regexp_error(e)),
                };
                self.cur = rx;
                let modifier = self.cur.modifier.clone().unwrap_or_default();
                let body = self.cur.string.clone().unwrap_or_default();
                self.push_string(crate::ast::str_to_units(&modifier), line, false);
                self.push_string(body, line, false);
                self.push_node_struct(2, Token::Regexp, line)?;
                self.get_next_token()?;
            }
            Token::String => {
                let s = self.cur.string.clone().unwrap_or_default();
                let escaped = self.cur.escaped;
                // A plain string literal (unlike a *tagged* template's cooked
                // slot) is coded through `fxStringNodeCode`, which rejects a
                // string carrying `mxStringErrorFlag` — a truncated/illegal
                // `\x`/`\u` escape. That is context-independent (illegal in
                // sloppy mode too), so reject it here. A legacy octal /
                // `\8`/`\9` (`mxStringLegacyFlag`) is a sloppy-mode allowance
                // whose strict-mode illegality is decided later, once the
                // enclosing scope's strictness is known; carry the flag to
                // the node so `hoist_string` can rule on it.
                if self.cur.string_error {
                    return Err(self.error("invalid escape sequence"));
                }
                let legacy = self.cur.legacy_octal;
                self.push_string_legacy(s, line, escaped, legacy);
                self.get_next_token()?;
            }
            Token::Identifier => self.identifier_literal(line)?,
            Token::Class => {
                let saved = self.flags & flags::FOR;
                self.flags &= !flags::FOR;
                self.class_expression(line, None)?;
                self.flags |= saved;
            }
            Token::Function => {
                self.match_token(Token::Function)?;
                if self.cur.token == Token::Multiply {
                    self.get_next_token()?;
                    self.generator_expression(line, None, 0)?;
                } else {
                    self.function_expression(line, None, 0)?;
                }
            }
            Token::New => self.new_expression()?,
            Token::LeftBrace => {
                let saved = self.flags & flags::FOR;
                self.flags &= !flags::FOR;
                self.object_expression()?;
                self.flags |= saved;
            }
            Token::LeftBracket => {
                let saved = self.flags & flags::FOR;
                self.flags &= !flags::FOR;
                self.array_expression()?;
                self.flags |= saved;
            }
            Token::LeftParenthesis => {
                // `( Expression[+In] )` — a parenthesized expression resets
                // `[In]`, so `for ((a in b);;)` is legal. Same save/clear/
                // restore the class/object/array arms above use (F063).
                let saved = self.flags & flags::FOR;
                self.flags &= !flags::FOR;
                self.group_expression(0)?;
                self.flags |= saved;
            }
            Token::Template => {
                self.push_null();
                let (s, r) = self.cur_template_strings();
                let err = self.cur.string_error;
                self.push_string_flagged(s, line, false, err);
                self.push_raw(r, line);
                self.push_node_struct(2, Token::TemplateMiddle, line)?;
                self.get_next_token()?;
                self.push_node_list(1)?;
                self.push_node_struct(2, Token::Template, line)?;
                self.reject_untagged_template_cooked_error()?;
            }
            Token::TemplateHead => {
                self.push_null();
                self.template_expression()?;
                self.push_node_struct(2, Token::Template, line)?;
                self.reject_untagged_template_cooked_error()?;
            }
            _ => {
                self.push_node_struct(0, Token::Undefined, line)?;
                return Err(self.error("missing expression"));
            }
        }
        Ok(())
    }

    /// The cooked / raw strings of the current `Template`/`TemplateHead`
    /// lexeme.
    #[inline(never)]
    fn cur_template_strings(&self) -> (Vec<u16>, Vec<u16>) {
        (
            self.cur.string.clone().unwrap_or_default(),
            self.cur.raw.clone().unwrap_or_default(),
        )
    }

    /// `import` in expression position: dynamic `import(...)` or
    /// `import.meta`.
    #[inline(never)]
    fn import_literal(&mut self, no_call: bool, line: u32) -> PResult<()> {
        self.match_token(Token::Import)?;
        if !no_call && self.cur.token == Token::LeftParenthesis {
            let saved = self.flags & flags::FOR;
            self.get_next_token()?;
            self.flags &= !flags::FOR;
            self.assignment_expression()?;
            if self.cur.token == Token::Comma {
                self.get_next_token()?;
                if has_flag(self.cur.token, BEGIN_EXPRESSION) {
                    self.assignment_expression()?;
                    if self.cur.token == Token::Comma {
                        self.get_next_token()?;
                    }
                } else {
                    self.push_null();
                }
            } else {
                self.push_null();
            }
            self.flags |= saved;
            self.match_token(Token::RightParenthesis)?;
            self.push_node_struct(2, Token::ImportCall, line)?;
        } else if self.cur.token == Token::Dot {
            self.get_next_token()?;
            // XS 8.3.1 predates source-phase imports, so `import.source` is
            // the "invalid import." of any other `import.` form.
            if self.cur.token == Token::Identifier
                && self.cur.symbol.as_ref().and_then(SymbolName::as_str) == Some("meta")
                && !self.cur.escaped
            {
                self.get_next_token()?;
                // `import.meta` is an early Syntax Error unless the goal is
                // Module. XS gates on `mxProgramFlag` (set for the script/eval
                // goal, preserved across nested functions via `mxParserFlags`,
                // never set for the module goal), rejecting `import.meta` when
                // present. Mirror that gate on `flags::PROGRAM`.
                if self.flags & flags::PROGRAM != 0 {
                    return Err(self.error("invalid import.meta"));
                }
                self.push_node_struct(0, Token::ImportMeta, line)?;
            } else {
                return Err(self.error("invalid import."));
            }
        } else {
            return Err(self.error("invalid import"));
        }
        Ok(())
    }

    /// `super(...)` / `super.x` / `super[e]`.
    #[inline(never)]
    fn super_literal(&mut self, line: u32) -> PResult<()> {
        self.match_token(Token::Super)?;
        if self.cur.token == Token::LeftParenthesis {
            if self.flags & flags::DERIVED != 0 {
                self.parameters()?;
                self.push_node_struct(1, Token::Super, line)?;
            } else {
                self.push_node_struct(0, Token::Undefined, line)?;
                return Err(self.error("invalid super"));
            }
        } else if self.cur.token == Token::Dot || self.cur.token == Token::LeftBracket {
            if self.flags & flags::SUPER != 0 {
                self.push_node_struct(0, Token::This, line)?;
                self.set_top_flags(self.flags & (flags::DERIVED | flags::SUPER));
            } else {
                self.push_node_struct(0, Token::Undefined, line)?;
                return Err(self.error("invalid super"));
            }
        } else {
            return Err(self.error("invalid super"));
        }
        self.flags |= flags::SUPER;
        Ok(())
    }

    /// An identifier in primary position: `x` → `Access`, the async
    /// covers (`async function` / `async (…)` / `async x =>`), or a bare
    /// single-identifier arrow head (`x =>`). Transliterates the
    /// `XS_TOKEN_IDENTIFIER` arm of `fxLiteralExpression`.
    #[inline(never)]
    fn identifier_literal(&mut self, line: u32) -> PResult<()> {
        let escaped = self.cur.escaped;
        let mut symbol = self.cur.symbol.clone().unwrap_or_default();
        self.get_next_token()?;
        let mut flag = 0u32;
        if symbol == "async" && !escaped && !self.cur.crlf {
            if self.cur.token == Token::Function {
                self.match_token(Token::Function)?;
                if self.cur.token == Token::Multiply {
                    self.get_next_token()?;
                    self.generator_expression(line, None, flags::ASYNC)?;
                } else {
                    self.function_expression(line, None, flags::ASYNC)?;
                }
                return Ok(());
            }
            if self.cur.token == Token::LeftParenthesis {
                self.group_expression(flags::ASYNC)?;
                return Ok(());
            }
            if self.cur.token == Token::Identifier {
                symbol = self.cur.symbol.clone().unwrap_or_default();
                self.get_next_token()?;
                flag = flags::ASYNC;
            }
        }
        if symbol == "await" {
            self.flags |= flags::AWAITING;
        }
        if !self.cur.crlf && self.cur.token == Token::Arrow {
            self.check_strict_symbol(&symbol)?;
            if flag != 0 && symbol == "await" {
                return Err(self.error("invalid await"));
            }
            // Build a single-parameter ParamsBinding, then the arrow body.
            self.push_symbol(symbol);
            self.push_null();
            self.push_node_struct(2, Token::Arg, line)?;
            self.push_node_list(1)?;
            self.push_node_struct(1, Token::ParamsBinding, line)?;
            // `x => ...` — a single identifier, so this arrow's parameter list
            // is always SIMPLE. The check in `parser/stmt.rs` reads the shared
            // flag, so without clearing it an enclosing non-simple list makes
            // the arrow's own `"use strict"` a SyntaxError:
            //
            //     function outer(...rest) { var g = a => { "use strict"; }; }
            //
            // which node and XS both accept — the early error is on
            // ArrowParameters, and these are simple.
            let enclosing_non_simple = self.flags & flags::NOT_SIMPLE_PARAMETERS;
            self.flags &= !flags::NOT_SIMPLE_PARAMETERS;
            self.arrow_expression(flag)?;
            self.flags = (self.flags & !flags::NOT_SIMPLE_PARAMETERS) | enclosing_non_simple;
            return Ok(());
        }
        if symbol == "arguments" {
            self.flags |= flags::ARGUMENTS;
        }
        // Move the symbol onto the stack and wrap as Access.
        let sym = std::mem::take(&mut symbol);
        self.push_symbol(sym);
        self.push_node_struct(1, Token::Access, line)?;
        Ok(())
    }

    /// `fxArrayExpression` — array literal (elision, spread, elements).
    #[inline(never)]
    fn array_expression(&mut self) -> PResult<()> {
        let mut count = 0usize;
        let mut elision = true;
        let line = self.cur.line;
        let mut spread_flag = false;
        self.match_token(Token::LeftBracket)?;
        while self.cur.token == Token::Comma
            || self.cur.token == Token::Spread
            || has_flag(self.cur.token, BEGIN_EXPRESSION)
        {
            let item_line = self.cur.line;
            if self.cur.token == Token::Comma {
                self.get_next_token()?;
                if elision {
                    self.push_node_struct(0, Token::Elision, item_line)?;
                    count += 1;
                } else {
                    elision = true;
                }
            } else if self.cur.token == Token::Spread {
                self.get_next_token()?;
                if !elision {
                    return Err(self.error("missing ,"));
                }
                self.assignment_expression()?;
                self.push_node_struct(1, Token::Spread, item_line)?;
                count += 1;
                elision = false;
                spread_flag = true;
            } else {
                if !elision {
                    return Err(self.error("missing ,"));
                }
                self.assignment_expression()?;
                count += 1;
                elision = false;
            }
        }
        self.match_token(Token::RightBracket)?;
        self.push_node_list(count)?;
        self.push_node_struct(1, Token::Array, line)?;
        if count > 0 && elision {
            self.set_top_flags(flags::ELISION);
        }
        if spread_flag {
            self.set_top_flags(flags::SPREAD);
        }
        Ok(())
    }

    /// `fxObjectExpression` — object literal: data properties (`k: v`,
    /// shorthand `{k}`, cover default `{k = v}`, computed `[e]: v`,
    /// string/number keys, `...spread`) and method / accessor / generator
    /// / async shorthand (`{ m() {} }`, `{ get x() {} }`, `{ *g() {} }`,
    /// `{ async f() {} }`).
    #[inline(never)]
    fn object_expression(&mut self) -> PResult<()> {
        let mut count = 0usize;
        let line = self.cur.line;
        // A comma after a final `...spread` is a valid literal but no
        // pattern: `{...rest,} = o` is an early SyntaxError (ObjectAssignmentPattern
        // admits no comma after its AssignmentRestProperty).
        let mut spread_then_comma = false;
        self.match_token(Token::LeftBrace)?;
        loop {
            let prop_line = self.cur.line;
            if self.cur.token == Token::RightBrace {
                break;
            }
            let is_spread = self.cur.token == Token::Spread;
            if is_spread {
                self.get_next_token()?;
                self.assignment_expression()?;
                self.push_node_struct(1, Token::Spread, prop_line)?;
            } else {
                let (symbol, token0, token1, token2) = self.property_name()?;
                let mut prop_flags = self.property_name_async_flag;
                if token1 == Token::PrivateProperty {
                    return Err(self.error("invalid private property"));
                } else if token2 == Token::Getter || token2 == Token::Setter {
                    prop_flags |= flags::SHORTHAND;
                    if token2 == Token::Getter {
                        prop_flags |= flags::GETTER;
                    } else {
                        prop_flags |= flags::SETTER;
                    }
                    if self.cur.token == Token::LeftParenthesis {
                        self.function_expression(prop_line, None, flags::SUPER)?;
                    } else {
                        return Err(self.error("missing ("));
                    }
                } else if token2 == Token::Generator {
                    prop_flags |= flags::SHORTHAND | flags::METHOD;
                    if self.cur.token == Token::LeftParenthesis {
                        self.generator_expression(prop_line, None, flags::SUPER | prop_flags)?;
                    } else {
                        return Err(self.error("missing ("));
                    }
                } else if token2 == Token::Function {
                    prop_flags |= flags::SHORTHAND | flags::METHOD;
                    if self.cur.token == Token::LeftParenthesis {
                        self.function_expression(prop_line, None, flags::SUPER | prop_flags)?;
                    } else {
                        return Err(self.error("missing ("));
                    }
                } else if self.cur.token == Token::LeftParenthesis {
                    prop_flags |= flags::SHORTHAND | flags::METHOD;
                    self.function_expression(prop_line, None, flags::SUPER | prop_flags)?;
                } else if self.cur.token == Token::Colon {
                    self.get_next_token()?;
                    self.assignment_expression()?;
                } else if token1 == Token::Property {
                    prop_flags |= flags::SHORTHAND;
                    let sym = symbol.clone().unwrap_or_default();
                    self.push_symbol(sym);
                    if self.cur.token == Token::Assign {
                        self.push_node_struct(1, Token::Access, prop_line)?;
                        self.get_next_token()?;
                        self.assignment_expression()?;
                        self.push_node_struct(2, Token::Binding, prop_line)?;
                    } else if token0 == Token::Identifier {
                        self.push_node_struct(1, Token::Access, prop_line)?;
                    } else {
                        self.push_node_struct(0, Token::Undefined, prop_line)?;
                        return Err(self.error("invalid identifier"));
                    }
                } else {
                    self.push_node_struct(0, Token::Undefined, prop_line)?;
                    return Err(self.error("missing :"));
                }
                self.push_node_struct(2, token1, prop_line)?;
                self.set_top_flags(prop_flags);
            }
            count += 1;
            if self.cur.token == Token::RightBrace {
                break;
            }
            self.match_token(Token::Comma)?;
            spread_then_comma = is_spread;
        }
        self.match_token(Token::RightBrace)?;
        self.push_node_list(count)?;
        self.push_node_struct(1, Token::Object, line)?;
        if spread_then_comma {
            self.set_top_flags(flags::ELISION);
        }
        Ok(())
    }

    /// `fxPropertyName` — parse a property key, returning
    /// `(symbol, token0, token1, token2)` and leaving the key on the
    /// stack (a symbol for named/`Property`, an index node for
    /// `PropertyAt`). The accessor/generator/async lookahead
    /// (`token2`) is recognized so callers can reject the deferred
    /// method forms precisely.
    #[inline(never)]
    fn property_name(&mut self) -> PResult<(Option<SymbolName>, Token, Token, Token)> {
        let mut symbol: Option<SymbolName> = None;
        let mut token1 = Token::NoToken;
        let mut token2 = Token::NoToken;
        let line = self.cur.line;
        self.property_name_async_flag = 0;
        self.look_ahead_once()?;
        let token0 = self.cur.token;
        if has_flag(token0, IDENTIFIER_NAME) {
            symbol = self.cur.symbol.clone();
            let ahead_token = self
                .ahead
                .as_ref()
                .map(|s| s.token)
                .unwrap_or(Token::NoToken);
            let ahead_crlf = self.ahead.as_ref().map(|s| s.crlf).unwrap_or(false);
            if ahead_token == Token::Colon {
                self.push_symbol(symbol.clone().unwrap_or_default());
                token1 = Token::Property;
            } else if self.is_keyword("async")? && !ahead_crlf {
                self.property_name_async_flag = flags::ASYNC;
                self.get_next_token()?;
                if self.cur.token == Token::Multiply {
                    token2 = Token::Generator;
                    self.get_next_token()?;
                } else {
                    token2 = Token::Function;
                }
            } else if self.is_keyword("get")? {
                token2 = Token::Getter;
                self.get_next_token()?;
            } else if self.is_keyword("set")? {
                token2 = Token::Setter;
                self.get_next_token()?;
            } else {
                self.push_symbol(symbol.clone().unwrap_or_default());
                token1 = Token::Property;
            }
        } else if self.cur.token == Token::Multiply {
            token2 = Token::Generator;
            self.get_next_token()?;
        } else if self.cur.token == Token::PrivateIdentifier {
            symbol = self.cur.symbol.clone();
            self.push_symbol(symbol.clone().unwrap_or_default());
            token1 = Token::PrivateProperty;
        } else if self.cur.token == Token::Integer {
            match self.push_property_index_integer(self.cur.integer, line) {
                None => token1 = Token::PropertyAt,
                Some(s) => {
                    symbol = Some(s);
                    token1 = Token::Property;
                }
            }
        } else if self.cur.token == Token::Number {
            match self.push_property_index_number(self.cur.number, line) {
                None => token1 = Token::PropertyAt,
                Some(s) => {
                    symbol = Some(s);
                    token1 = Token::Property;
                }
            }
        } else if self.cur.token == Token::String {
            let s = self.string_property_name()?;
            // `fxStringToIndex`: a string key that is a canonical array
            // index ("0", "1", … up to 2^32-2) codes through the
            // integer-index (`PropertyAt`) path, exactly as XS does; a
            // non-canonical string ("01", "1.0", "x") stays a symbol.
            if let Some(index) = s.as_str().and_then(string_key_to_index) {
                self.push_property_index(index, line);
                token1 = Token::PropertyAt;
            } else {
                self.push_symbol(s.clone());
                symbol = Some(s);
                token1 = Token::Property;
            }
        } else if self.cur.token == Token::LeftBracket {
            self.get_next_token()?;
            self.comma_expression()?;
            if self.cur.token != Token::RightBracket {
                return Err(self.error("missing ]"));
            }
            token1 = Token::PropertyAt;
        } else {
            self.push_null();
            return Err(self.error("missing identifier"));
        }

        if token2 != Token::NoToken {
            // A `get`/`set`/`async`/`*` marker was consumed; parse the
            // real method key that follows.
            if has_flag(self.cur.token, IDENTIFIER_NAME) {
                symbol = self.cur.symbol.clone();
                self.push_symbol(symbol.clone().unwrap_or_default());
                token1 = Token::Property;
                self.get_next_token()?;
            } else if self.cur.token == Token::PrivateIdentifier {
                symbol = self.cur.symbol.clone();
                self.push_symbol(symbol.clone().unwrap_or_default());
                token1 = Token::PrivateProperty;
                self.get_next_token()?;
            } else if self.cur.token == Token::Integer {
                match self.push_property_index_integer(self.cur.integer, line) {
                    None => token1 = Token::PropertyAt,
                    Some(s) => {
                        symbol = Some(s);
                        token1 = Token::Property;
                    }
                }
                self.get_next_token()?;
            } else if self.cur.token == Token::Number {
                match self.push_property_index_number(self.cur.number, line) {
                    None => token1 = Token::PropertyAt,
                    Some(s) => {
                        symbol = Some(s);
                        token1 = Token::Property;
                    }
                }
                self.get_next_token()?;
            } else if self.cur.token == Token::String {
                let s = self.string_property_name()?;
                if let Some(index) = s.as_str().and_then(string_key_to_index) {
                    self.push_property_index(index, line);
                    token1 = Token::PropertyAt;
                } else {
                    self.push_symbol(s.clone());
                    symbol = Some(s);
                    token1 = Token::Property;
                }
                self.get_next_token()?;
            } else if self.cur.token == Token::LeftBracket {
                self.get_next_token()?;
                self.comma_expression()?;
                if self.cur.token != Token::RightBracket {
                    return Err(self.error("missing ]"));
                }
                token1 = Token::PropertyAt;
                self.get_next_token()?;
            } else if token2 == Token::Getter || token2 == Token::Setter {
                // `get` / `set` used as a plain property name.
                self.push_symbol(symbol.clone().unwrap_or_default());
                token1 = Token::Property;
                token2 = Token::NoToken;
            } else {
                self.push_null();
                return Err(self.error("missing identifier"));
            }
        } else {
            // XS's `else fxGetNextToken(parser)` — consume the key token
            // (or the computed-key `]`, or a literal key) so the caller
            // sees the following `:` / `,` / `}` / `=` in `states[0]`.
            self.get_next_token()?;
        }
        Ok((symbol, token0, token1, token2))
    }

    /// XS's `fxPropertyName` integer-key handling: `fxIntegerToIndex`
    /// keeps a non-negative integer as an array index (`fxPushIndexNode`
    /// → `PropertyAt`); otherwise the key canonicalizes to its
    /// `fxIntegerToString` symbol (`Property`). Returns `Some(symbol)`
    /// when a symbol was pushed, `None` when an index node was pushed.
    /// Integer tokens are always non-negative from the lexer, so the
    /// symbol branch is the faithful-but-unreached fallback.
    fn push_property_index_integer(&mut self, value: i32, line: u32) -> Option<SymbolName> {
        if value >= 0 {
            self.push_property_index(value as u32, line);
            None
        } else {
            let s = SymbolName::from(value.to_string());
            self.push_symbol(s.clone());
            Some(s)
        }
    }

    /// XS's `fxPropertyName` numeric-key handling: `fxNumberToIndex`
    /// keeps a canonical array index as an index node (`fxPushIndexNode`
    /// → `PropertyAt`); a non-index number (`.1`, `0.0000001`, a value
    /// at/above 2^32-1) canonicalizes to its `fxNumberToString` symbol
    /// (`Property`). Returns `Some(symbol)` when a symbol was pushed,
    /// `None` when an index node was pushed.
    fn push_property_index_number(&mut self, value: f64, line: u32) -> Option<SymbolName> {
        if let Some(index) = number_to_index(value) {
            self.push_property_index(index, line);
            None
        } else {
            let s = number_to_ecma_string(value);
            self.push_symbol(s.clone());
            Some(s.into())
        }
    }

    /// `fxPushIndexNode`: a `txIndex` that fits a signed integer (below
    /// 2^31) becomes an `Integer` node; a larger index becomes a `Number`
    /// node. Used for the string-key integer-index path (`fxStringToIndex`).
    fn push_property_index(&mut self, index: u32, line: u32) {
        if (index as i32) >= 0 {
            self.push_integer(index as i32, line);
        } else {
            self.push_number(index as f64, line);
        }
    }

    /// `fxTemplateExpression` — a template with substitutions
    /// (`TemplateHead` … `${ expr }` … `TemplateTail`). Leaves a node
    /// list of the items on the stack.
    #[inline(never)]
    fn template_expression(&mut self) -> PResult<()> {
        let mut count = 0usize;
        let line = self.cur.line;
        let (s, r) = self.cur_template_strings();
        let err = self.cur.string_error;
        self.push_string_flagged(s, line, false, err);
        self.push_raw(r, line);
        self.push_node_struct(2, Token::TemplateMiddle, line)?;
        count += 1;
        // `${ Expression[+In] }` — a substitution resets `[In]`, so
        // `for (`${a in b}`;;)` is legal (F063).
        let saved_for = self.flags & flags::FOR;
        self.flags &= !flags::FOR;
        loop {
            self.get_next_token()?;
            // `TemplateSubstitutionTail` requires an `Expression`, so `${}` is
            // a spec early error. `fxTemplateExpression` instead SKIPS the
            // expression when the substitution is empty and pushes the next
            // `TemplateMiddle` straight after the previous one, which both
            // accepts invalid source and breaks the alternation
            // `code_tagged_template` derives its string count from. Rejecting
            // it is a deliberate divergence from the pinned oracle's parser,
            // in the direction of the spec, and the alternation becomes an
            // invariant the parser holds rather than one it happens to
            // produce (F063).
            if self.cur.token == Token::RightBrace {
                return Err(self.error("missing expression"));
            }
            self.comma_expression()?;
            count += 1;
            if self.cur.token != Token::RightBrace {
                return Err(self.error("missing }"));
            }
            // Continue the template string after the closing `}`.
            let part = self.lexer.next_template_part()?;
            self.cur = part;
            let (s, r) = self.cur_template_strings();
            let err = self.cur.string_error;
            self.push_string_flagged(s, line, false, err);
            self.push_raw(r, line);
            self.push_node_struct(2, Token::TemplateMiddle, line)?;
            count += 1;
            if self.cur.token == Token::TemplateTail {
                self.get_next_token()?;
                break;
            }
        }
        self.flags |= saved_for;
        self.push_node_list(count)?;
        Ok(())
    }

    /// `fxYieldExpression`.
    fn yield_expression(&mut self) -> PResult<()> {
        let line = self.cur.line;
        if self.flags & flags::YIELD == 0 {
            return Err(self.error("invalid yield"));
        }
        self.flags |= flags::YIELDING;
        self.match_token(Token::Yield)?;
        if !self.cur.crlf && self.cur.token == Token::Multiply {
            self.get_next_token()?;
            self.assignment_expression()?;
            self.push_node_struct(1, Token::Delegate, line)?;
            return Ok(());
        }
        if !self.cur.crlf && has_flag(self.cur.token, BEGIN_EXPRESSION) {
            self.assignment_expression()?;
        } else {
            self.push_node_struct(0, Token::Undefined, line)?;
        }
        self.push_node_struct(1, Token::Yield, line)?;
        Ok(())
    }

    /// `fxParameters` — a parenthesized argument list (`( a, b, ...c )`),
    /// yielding a `Params` node wrapping the argument list.
    #[inline(never)]
    fn parameters(&mut self) -> PResult<()> {
        let mut count = 0usize;
        let line = self.cur.line;
        let mut spread_flag = false;
        // `Arguments : ( ArgumentList[+In] )` — an argument list resets `[In]`,
        // so `for (f(a in b);;)` is legal (F063).
        let saved_for = self.flags & flags::FOR;
        self.flags &= !flags::FOR;
        self.match_token(Token::LeftParenthesis)?;
        while self.cur.token == Token::Spread || has_flag(self.cur.token, BEGIN_EXPRESSION) {
            let param_line = self.cur.line;
            if self.cur.token == Token::Spread {
                self.get_next_token()?;
                self.assignment_expression()?;
                self.push_node_struct(1, Token::Spread, param_line)?;
                spread_flag = true;
            } else {
                self.assignment_expression()?;
            }
            count += 1;
            if self.cur.token != Token::RightParenthesis {
                self.match_token(Token::Comma)?;
            }
        }
        self.match_token(Token::RightParenthesis)?;
        self.flags |= saved_for;
        self.push_node_list(count)?;
        self.push_node_struct(1, Token::Params, line)?;
        if spread_flag {
            self.set_top_flags(flags::SPREAD);
        }
        Ok(())
    }

    /// `fxNewExpression` — `new X(...)`, member chains after `new`, and
    /// `new.target`. One [`STATEMENT_COST`] recursion point per `new`.
    ///
    /// In XS, `new new new f` recurses here once per `new` without passing
    /// through the cascade: each `new`'s primary expression is the next
    /// `new`, which returns before the enclosing one parses its member chain
    /// and arguments. So the leading `new`s are consumed in a loop instead,
    /// each charged into `depth` where its recursion was, and finished
    /// innermost first, each releasing its charge where its recursion returned
    /// (STACK-DEPTH-REFACTOR.md D3).
    #[inline(never)]
    fn new_expression(&mut self) -> PResult<()> {
        // The recursion released every charge as it unwound, an error's
        // included; on success the loop has released them all already.
        let depth = self.depth;
        let result = self.new_expression_chain();
        self.depth = depth;
        result
    }

    /// The body of [`Self::new_expression`], which restores `depth` when this
    /// returns an error with `new`s still charged.
    fn new_expression_chain(&mut self) -> PResult<()> {
        // The lines of the `new`s enclosing the innermost, outermost first.
        let mut enclosing = Vec::new();
        let innermost = loop {
            // `charged!`'s check and charge, for a recursion point released
            // when its `new` is finished.
            if self.depth + STATEMENT_COST > PARSER_STACK_BUDGET {
                return Err(self.error("stack overflow"));
            }
            self.depth += STATEMENT_COST;
            let line = self.cur.line;
            self.match_token(Token::New)?;
            if self.cur.token == Token::Dot {
                self.get_next_token()?;
                if self.is_keyword("target")? {
                    if self.flags & flags::TARGET == 0 {
                        return Err(self.error("invalid new.target"));
                    }
                    self.get_next_token()?;
                    self.push_node_struct(0, Token::Target, line)?;
                } else {
                    return Err(self.error("missing target"));
                }
                // `new.target` is complete as it stands.
                break None;
            }
            if self.cur.token != Token::New {
                self.literal_expression(true)?;
                break Some(line);
            }
            enclosing.push(line);
        };
        if let Some(line) = innermost {
            self.new_expression_tail(line)?;
        }
        self.depth -= STATEMENT_COST;
        while let Some(line) = enclosing.pop() {
            self.new_expression_tail(line)?;
            self.depth -= STATEMENT_COST;
        }
        Ok(())
    }

    /// The rest of a `new` once its primary expression is on the stack: the
    /// member chain, the arguments and the `New` node.
    fn new_expression_tail(&mut self, line: u32) -> PResult<()> {
        self.check_arrow_function(1)?;
        loop {
            let member_line = self.cur.line;
            match self.cur.token {
                Token::Dot => {
                    self.get_next_token()?;
                    if self.cur.token == Token::Identifier {
                        let sym = self.cur.symbol.clone().unwrap_or_default();
                        self.push_symbol(sym);
                        self.push_node_struct(2, Token::Member, member_line)?;
                        self.get_next_token()?;
                    } else if self.cur.token == Token::PrivateIdentifier {
                        let sym = self.cur.symbol.clone().unwrap_or_default();
                        self.push_symbol(sym);
                        self.swap_nodes();
                        self.push_node_struct(2, Token::PrivateMember, member_line)?;
                        self.get_next_token()?;
                    } else {
                        return Err(self.error("missing property"));
                    }
                }
                Token::LeftBracket => {
                    // `MemberExpression [ Expression[+In] ]`.
                    let saved = self.flags & flags::FOR;
                    self.flags &= !flags::FOR;
                    self.get_next_token()?;
                    self.comma_expression()?;
                    self.flags |= saved;
                    self.push_node_struct(2, Token::MemberAt, member_line)?;
                    self.match_token(Token::RightBracket)?;
                }
                Token::Template => {
                    let (s, r) = self.cur_template_strings();
                    let err = self.cur.string_error;
                    self.push_string_flagged(s, line, false, err);
                    self.push_raw(r, line);
                    self.push_node_struct(2, Token::TemplateMiddle, line)?;
                    self.get_next_token()?;
                    self.push_node_list(1)?;
                    self.push_node_struct(2, Token::Template, line)?;
                }
                Token::TemplateHead => {
                    self.template_expression()?;
                    self.push_node_struct(2, Token::Template, line)?;
                }
                _ => break,
            }
        }
        if self.cur.token == Token::LeftParenthesis {
            self.parameters()?;
        } else {
            self.push_node_list(0)?;
            self.push_node_struct(1, Token::Params, line)?;
        }
        self.push_node_struct(2, Token::New, line)?;
        Ok(())
    }

    /// `fxGroupExpression` — a parenthesized expression, and the two
    /// cover grammars it resolves: an arrow head (`( a, b ) => …`,
    /// reparsed via [`Self::parameters_binding_from_expressions`]) and,
    /// when `flag` (async) is set but no `=>` follows, an `async(args)`
    /// call.
    #[inline(never)]
    fn group_expression(&mut self, flag: u32) -> PResult<()> {
        let mut comma_flag = false;
        let mut spread_flag = false;
        let mut count = 0usize;
        let saved_await_yield = self.flags & (flags::AWAITING | flags::YIELDING);
        self.flags &= !(flags::AWAITING | flags::YIELDING);
        self.match_token(Token::LeftParenthesis)?;
        let mut line;
        while self.cur.token == Token::Spread || has_flag(self.cur.token, BEGIN_EXPRESSION) {
            line = self.cur.line;
            comma_flag = false;
            if self.cur.token == Token::Spread {
                self.get_next_token()?;
                self.assignment_expression()?;
                self.push_node_struct(1, Token::Spread, line)?;
                spread_flag = true;
            } else {
                self.assignment_expression()?;
            }
            count += 1;
            if self.cur.token != Token::Comma {
                break;
            }
            self.get_next_token()?;
            comma_flag = true;
        }
        line = self.cur.line;
        self.match_token(Token::RightParenthesis)?;
        if !self.cur.crlf && self.cur.token == Token::Arrow {
            self.push_node_list(count)?;
            self.push_node_struct(1, Token::Expressions, line)?;
            if comma_flag && spread_flag {
                return Err(self.error("invalid parameters"));
            }
            // `parameters_binding_from_expressions` raises
            // `NOT_SIMPLE_PARAMETERS` on the SHARED parser flags, and
            // `arrow_expression` snapshots `self.flags` into its `saved`
            // AFTER that — so on exit it restores the flag it was handed and
            // the arrow's own parameter shape escapes into the enclosing
            // scope. The next `"use strict"` directive anywhere after it then
            // fails the `fxBody` non-simple-parameter check that belongs to
            // this arrow (`parser/stmt.rs`, "invalid directive"):
            //
            //     var f = (...args) => 1;
            //     var g = a => { "use strict"; };  // wrongly a SyntaxError
            //
            // A declared function parses its parameters INSIDE its own
            // save/restore, which is why only arrows leak. Restore the
            // enclosing function's own value across the arrow.
            let enclosing_non_simple = self.flags & flags::NOT_SIMPLE_PARAMETERS;
            self.flags &= !flags::NOT_SIMPLE_PARAMETERS;
            if !self.parameters_binding_from_expressions()? {
                return Err(self.error("no parameters"));
            }
            self.check_strict_binding_top();
            self.set_top_flags(flag);
            let mut carry = saved_await_yield;
            if self.flags & flags::AWAITING != 0 {
                if flag != 0 || self.flags & flags::ASYNC != 0 {
                    return Err(self.error("invalid await"));
                }
                carry |= flags::AWAITING;
            }
            if self.flags & flags::YIELDING != 0 {
                return Err(self.error("invalid yield"));
            }
            self.arrow_expression(flag)?;
            self.flags = (self.flags & !flags::NOT_SIMPLE_PARAMETERS) | enclosing_non_simple;
            self.flags |= carry;
            return Ok(());
        }
        if flag != 0 {
            // `async ( args )` that is NOT an arrow head: an ordinary call
            // of the identifier `async`.
            self.push_node_list(count)?;
            self.push_node_struct(1, Token::Params, line)?;
            if spread_flag {
                self.set_top_flags(flags::SPREAD);
            }
            self.push_symbol("async".to_string());
            self.push_node_struct(1, Token::Access, line)?;
            self.swap_nodes();
            self.push_node_struct(2, Token::Call, line)?;
            self.flags |= saved_await_yield;
            return Ok(());
        }
        if count == 0 || comma_flag {
            self.push_null();
            self.flags |= saved_await_yield;
            return Err(self.error("missing expression"));
        }
        // Spread belongs to arguments, array/object literals, or an arrow's
        // rest parameter. The arrow and async-call interpretations returned
        // above; an ordinary parenthesized expression has no spread form.
        if spread_flag {
            return Err(self.error("invalid spread"));
        }
        self.push_node_list(count)?;
        self.push_node_struct(1, Token::Expressions, line)?;
        self.flags |= saved_await_yield;
        Ok(())
    }
}

impl Parser<'_> {
    /// A regexp literal's lex error, with the regexp compiler's diagnostic as
    /// its message when it has one. Out of line, with every message built
    /// here, so the recursive productions keep their frames.
    #[cold]
    #[inline(never)]
    fn regexp_error(&mut self, e: LexError) -> ParseError {
        let mut error = ParseError::from(e);
        if let Some(reason) = self.lexer.take_regexp_diagnostic() {
            error.message = reason;
        }
        error
    }

    /// XS's `invalid token %s`, out of line for the same reason.
    #[cold]
    #[inline(never)]
    pub(crate) fn invalid_token(&self) -> ParseError {
        self.error(&format!("invalid token {}", self.cur.token.xs_name()))
    }
}

/// A token's spelling in error messages, as XS's `gxTokenNames` gives it.
fn token_debug(token: Token) -> &'static str {
    token.xs_name()
}

/// `fxStringToIndex` (`xsCommon.c`): whether a property-key string is a
/// canonical array-index representation, returning that index. XS parses
/// the string to a number, casts to a `txIndex`, bounds it below
/// 2^32-1, and confirms the number renders back to the *exact* original
/// string (so "01", "1.0", "+1", " 1" are rejected — they do not
/// round-trip). For the property-key surface that reduces to: a
/// non-empty run of ASCII digits, no leading zero (except "0" itself),
/// with value below 2^32-1. Matches `ironhorse_vm::string_to_index`.
fn string_key_to_index(s: &str) -> Option<u32> {
    if s.is_empty() || s.len() > 10 {
        return None;
    }
    let bytes = s.as_bytes();
    if bytes[0] == b'0' && s.len() > 1 {
        return None; // no leading zeros
    }
    if !bytes.iter().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let n: u64 = s.parse().ok()?;
    if n < 4_294_967_295 {
        Some(n as u32)
    } else {
        None
    }
}

/// `fxNumberToIndex`: a number is a canonical array index when it equals
/// its own `(txIndex)` (u32) truncation and is strictly below the
/// 2^32-1 sentinel. So `.1` / `0.0000001` / a value at or above the
/// sentinel are NOT indices; `0`, `1`, `4294967294` are.
fn number_to_index(number: f64) -> Option<u32> {
    // C's `(txIndex)number` truncates toward zero into a u32; `as u32`
    // matches for the finite non-negative in-range values that reach an
    // affirmative result, and saturates harmlessly otherwise (the
    // equality re-check below rejects any saturated value).
    let integer = number as u32;
    if number == integer as f64 && integer < 4_294_967_295 {
        Some(integer)
    } else {
        None
    }
}

/// The ECMAScript `Number::toString(10)` rendering (spec 6.1.6.1.20) —
/// XS's `fxNumberToString` / dtoa. Mirrors
/// `ironhorse_vm::value::number_to_ecma_string` (ironhorse-compile does not
/// depend on ironhorse-vm), producing the canonical string a non-index
/// numeric property key becomes (`fxNewParserSymbol(fxNumberToString…)`).
fn number_to_ecma_string(n: f64) -> String {
    if n.is_nan() {
        return "NaN".to_string();
    }
    if n.is_infinite() {
        return if n < 0.0 { "-Infinity" } else { "Infinity" }.to_string();
    }
    if n == 0.0 {
        // Covers +0 and -0; JS String(-0) === "0".
        return "0".to_string();
    }
    let sign = if n < 0.0 { "-" } else { "" };
    let abs = n.abs();
    // Rust's `{:e}` gives the shortest round-tripping mantissa (one digit
    // before the point, trailing zeros stripped) and its base-10 exponent.
    let exp = format!("{:e}", abs);
    let (mantissa, exp10) = match exp.split_once('e') {
        Some((m, e)) => (m, e.parse::<i32>().unwrap_or(0)),
        None => return format!("{}{}", sign, abs),
    };
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    let s = digits.trim_end_matches('0');
    let s = if s.is_empty() { "0" } else { s };
    let k = s.len() as i32;
    let point = exp10 + 1;
    let body = if k <= point && point <= 21 {
        let mut out = String::from(s);
        out.push_str(&"0".repeat((point - k) as usize));
        out
    } else if 0 < point && point <= 21 {
        format!("{}.{}", &s[..point as usize], &s[point as usize..])
    } else if -6 < point && point <= 0 {
        format!("0.{}{}", "0".repeat((-point) as usize), s)
    } else {
        let e = point - 1;
        let esign = if e >= 0 { "+" } else { "-" };
        let head = if k == 1 {
            s.to_string()
        } else {
            format!("{}.{}", &s[..1], &s[1..])
        };
        format!("{}e{}{}", head, esign, e.abs())
    };
    format!("{}{}", sign, body)
}

mod stmt;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod node_identity_tests;
