//! The statement / declaration grammar — the second half of the parser
//! (stage-5 child 3), a transliteration of the statement, binding,
//! function, class, and module productions in `xsSyntaxical.c` at the
//! oracle pin. It builds directly on the expression grammar in the parent
//! module ([`super`]); the node stack, token window, and mode-flag
//! discipline are shared.
//!
//! Scope: program / module goals with directive prologue and strict-mode
//! propagation; blocks, `var`/`let`/`const`, expression statements, `if`,
//! every loop form (`for`, `for-in`, `for-of`, `for await-of`, `while`,
//! `do`), `switch`, labels, `break`/`continue`, `return`, `throw`,
//! `try`/`catch`/`finally`, `with`, `debugger`, the empty statement;
//! function / generator declarations and expressions (plain / async);
//! arrow functions (single-identifier and the group cover reparse);
//! the destructuring binding subsystem (`fxBinding` and the
//! `…FromExpression` cover conversions); classes; and `import` / `export`
//! in every form the pin supports.
//!
//! One deliberate fold, documented for the coder child (byte-identity is
//! its bar, not this child's):
//!   * the class field / static-block → init-function surgery
//!     (`fxClassExpression`'s second half) rearranges parsed members into
//!     synthesized `constructorInit` / `instanceInit` function bodies via
//!     C pointer aliasing. We parse every member faithfully (identical
//!     early errors and token consumption) and keep them in the class
//!     `items` list in source order, leaving the init slots null; the
//!     desugaring moves to the coder.

use crate::ast::str_to_units;
use ironhorse_text::SymbolName;

use crate::ast::{flags, Item, Value};
use crate::parser::{charged, ParseError, ParseErrorKind, Parser, STATEMENT_COST};
use crate::token::{classify_word, Token};
use crate::token_flags::{
    has_flag, BEGIN_BINDING, BEGIN_EXPRESSION, BEGIN_STATEMENT, END_STATEMENT, IDENTIFIER_NAME,
};

type PResult<T> = Result<T, ParseError>;

/// The token of an `Item` if it is a real node, else `None`.
fn item_token(item: &Item) -> Option<Token> {
    match item {
        Item::Node(n) => Some(n.token),
        _ => None,
    }
}

/// What a `for` head's declaration list turned out to be, for the two
/// questions `for_statement` cannot answer from the node stack alone.
#[derive(Clone, Copy)]
pub(crate) struct HeadBindings {
    /// Some binding was a destructuring pattern with NO initializer.
    pub(crate) bare_pattern: bool,
    /// The list is exactly `var <BindingIdentifier> = <expr>`, the one shape
    /// Annex B B.3.5 permits an initializer on in a `for-in` head.
    pub(crate) annex_b_var_initializer: bool,
}

impl Parser<'_> {
    // ================= entry points =================

    /// Parse a whole **Script** (`fxProgram`), returning the `Program`
    /// node. `strict` seeds `mxStrictFlag` (e.g. an indirect eval already
    /// in strict context); a `"use strict"` prologue upgrades it.
    pub fn parse_program(&mut self, strict: bool) -> PResult<Item> {
        if strict {
            self.flags |= flags::STRICT;
        }
        self.flags |= flags::PROGRAM;
        self.program()?;
        self.expect_eof()?;
        let program = self.pop();
        if let Some(line) = super::duplicate_proto_setter_line(&program) {
            return Err(ParseError {
                line,
                kind: ParseErrorKind::Syntax,
                message: "duplicate __proto__ property".into(),
            });
        }
        self.finish_tree(program)
    }

    /// Parse a whole **Module** (`fxModule`), returning the `Module` node.
    /// A module is always strict and async at top level.
    pub fn parse_module(&mut self) -> PResult<Item> {
        self.flags |= flags::STRICT | flags::ASYNC;
        self.module_program()?;
        self.expect_eof()?;
        let module = self.pop();
        if let Some(line) = super::duplicate_proto_setter_line(&module) {
            return Err(ParseError {
                line,
                kind: ParseErrorKind::Syntax,
                message: "duplicate __proto__ property".into(),
            });
        }
        self.finish_tree(module)
    }

    // ================= program / module / body =================

    /// `fxProgram`.
    fn program(&mut self) -> PResult<()> {
        let count0 = self.stack.len();
        let line = self.cur.line;
        // Directive prologue: parse statements while each is a string
        // directive; `"use strict"` flips strict mode.
        while self.cur.token != Token::Eof {
            self.statement(-1)?;
            if !self.consume_directive()? {
                break;
            }
        }
        while self.cur.token != Token::Eof {
            self.statement(-1)?;
        }
        let count = self.stack.len() - count0;
        self.wrap_statements(count, line)?;
        self.push_node_struct(1, Token::Program, line)?;
        let root_flags = self.flags & flags::STRICT;
        self.set_root_flags(root_flags);
        Ok(())
    }

    /// `fxModule` — the module top level (goal-sensitive: `import` /
    /// `export` declarations, otherwise ordinary statements, with
    /// top-level `return` / `yield` rejected).
    fn module_program(&mut self) -> PResult<()> {
        let count0 = self.stack.len();
        let line = self.cur.line;
        while self.cur.token != Token::Eof {
            match self.cur.token {
                Token::Export => self.export_declaration()?,
                Token::Import => {
                    self.look_ahead_once()?;
                    let ahead = self.ahead_token();
                    if ahead == Token::Dot || ahead == Token::LeftParenthesis {
                        self.statement(1)?;
                    } else {
                        self.import_declaration()?;
                    }
                }
                Token::Return => {
                    let e = self.error("invalid return");
                    return Err(e);
                }
                Token::Yield => {
                    let e = self.error("invalid yield");
                    return Err(e);
                }
                _ => self.statement(1)?,
            }
        }
        let count = self.stack.len() - count0;
        self.wrap_statements(count, line)?;
        self.push_node_struct(1, Token::Module, line)?;
        let root_flags = self.flags & (flags::STRICT | flags::AWAITING);
        self.set_root_flags(root_flags);
        Ok(())
    }

    /// `fxBody` — a function body: statements with a directive prologue,
    /// leaving a single body-content node (a `Statements`, a lone
    /// statement, or a `Statement(Undefined)`) on the stack.
    fn body(&mut self) -> PResult<()> {
        let count0 = self.stack.len();
        let line = self.cur.line;
        while self.cur.token != Token::Eof && self.cur.token != Token::RightBrace {
            self.statement(1)?;
            if !self.consume_directive()? {
                break;
            }
        }
        while self.cur.token != Token::Eof && self.cur.token != Token::RightBrace {
            self.statement(1)?;
        }
        let count = self.stack.len() - count0;
        self.wrap_body(count, line)?;
        Ok(())
    }

    /// `fxStatements` — a `{ … }` interior: always wrapped in a
    /// `Statements` node (even for zero or one statement).
    fn statements(&mut self) -> PResult<()> {
        let count0 = self.stack.len();
        let line = self.cur.line;
        while self.cur.token != Token::Eof && self.cur.token != Token::RightBrace {
            self.statement(1)?;
        }
        let count = self.stack.len() - count0;
        self.push_node_list(count)?;
        self.push_node_struct(1, Token::Statements, line)?;
        Ok(())
    }

    /// `fxBlock` — `{ statements }` → `Block`.
    fn block(&mut self) -> PResult<()> {
        let line = self.cur.line;
        self.match_token(Token::LeftBrace)?;
        self.statements()?;
        self.match_token(Token::RightBrace)?;
        self.push_node_struct(1, Token::Block, line)
    }

    /// The directive-prologue check shared by `fxProgram` / `fxBody`: the
    /// statement just parsed is on the stack top; if it is a
    /// `Statement(String)` that is unescaped `"use strict"`, flip strict
    /// mode. Returns `true` while the prologue continues.
    fn consume_directive(&mut self) -> PResult<bool> {
        let is_use_strict = match self.stack.last() {
            Some(Item::Node(stmt)) if stmt.token == Token::Statement => match stmt.children.first()
            {
                Some(Item::Node(expr)) if expr.token == Token::String => {
                    // `mxStringEscapeFlag` is bit 0 of the String node.
                    let escaped = expr.flags & 1 != 0;
                    !escaped
                        && matches!(&expr.value, Value::Str(s) if crate::ast::units_to_string(s) == "use strict")
                }
                _ => return Ok(false),
            },
            _ => return Ok(false),
        };
        if is_use_strict {
            // `fxBody`: the non-simple-parameter-list check fires on every
            // `"use strict"` directive, INDEPENDENT of whether strict mode is
            // already on — a class/method body is already strict, yet a
            // non-simple parameter list plus a `"use strict"` prologue is
            // still a Syntax Error. (`fxProgram` never sets the flag, so the
            // shared helper stays faithful for the top-level program.)
            if self.flags & flags::NOT_SIMPLE_PARAMETERS != 0 {
                return Err(self.error("invalid directive"));
            }
            if self.flags & flags::STRICT == 0 {
                self.flags |= flags::STRICT;
                if self.cur.token == Token::Identifier {
                    self.check_strict_keyword()?;
                }
            }
        }
        Ok(true)
    }

    /// `fxCheckStrictKeyword` — once strict turns on mid-prologue, an
    /// identifier that is a strict reserved word must be reclassified.
    fn check_strict_keyword(&mut self) -> PResult<()> {
        if let Some(sym) = self.cur.symbol.clone() {
            let t = classify_word(sym.as_str().unwrap_or(""), true, false, false);
            if t != Token::Identifier {
                self.cur.token = t;
            }
        }
        if self.cur.escaped {
            return Err(self.error("escaped keyword"));
        }
        Ok(())
    }

    /// `count>1` → `Statements`; `count==0` → `Statement(Undefined)`;
    /// `count==1` leaves the single statement. (`fxBody` / `fxProgram` /
    /// `fxModule` tail.)
    fn wrap_body(&mut self, count: usize, line: u32) -> PResult<()> {
        if count > 1 {
            self.push_node_list(count)?;
            self.push_node_struct(1, Token::Statements, line)?;
        } else if count == 0 {
            self.push_node_struct(0, Token::Undefined, line)?;
            self.push_node_struct(1, Token::Statement, line)?;
        }
        Ok(())
    }

    /// Same as [`Self::wrap_body`]; named for the program/module tails.
    fn wrap_statements(&mut self, count: usize, line: u32) -> PResult<()> {
        self.wrap_body(count, line)
    }

    // ================= statements =================

    /// `fxStatement`. `block_it` mirrors XS: `1` = a block context (lexical
    /// declarations allowed), `0` = a single-statement slot (loop/if body,
    /// label), `-1` = program/case body. One [`STATEMENT_COST`] recursion
    /// point: blocks, `if`/loop bodies, labels, `switch` cases, `try`
    /// clauses and function bodies all nest through here.
    #[inline(never)]
    pub(crate) fn statement(&mut self, block_it: i32) -> PResult<()> {
        charged!(self, STATEMENT_COST, self.statement_inner(block_it))
    }

    fn statement_inner(&mut self, block_it: i32) -> PResult<()> {
        let line = self.cur.line;
        match self.cur.token {
            Token::Semicolon => {
                self.get_next_token()?;
                if block_it == 0 {
                    self.push_node_struct(0, Token::Undefined, line)?;
                    self.push_node_struct(1, Token::Statement, line)?;
                }
            }
            Token::Break => {
                self.break_statement()?;
                self.semicolon()?;
            }
            Token::Continue => {
                self.continue_statement()?;
                self.semicolon()?;
            }
            Token::Debugger => {
                let l = self.cur.line;
                self.match_token(Token::Debugger)?;
                self.push_node_struct(0, Token::Debugger, l)?;
                self.semicolon()?;
            }
            Token::Class => {
                if block_it == 0 {
                    return Err(self.error("no block"));
                }
                let mut symbol = None;
                self.class_expression(line, Some(&mut symbol))?;
                if let Some(sym) = symbol {
                    self.push_symbol(sym);
                    self.push_node_struct(1, Token::Let, line)?;
                    self.swap_nodes();
                    self.push_node_struct(2, Token::Binding, line)?;
                } else {
                    return Err(self.error("missing identifier"));
                }
            }
            Token::Const => {
                if block_it == 0 {
                    return Err(self.error("no block"));
                }
                self.variable_statement(Token::Const, 0, false)?;
                self.semicolon()?;
            }
            Token::Let => {
                if block_it == 0 {
                    return Err(self.error("no block"));
                }
                self.variable_statement(Token::Let, 0, false)?;
                self.semicolon()?;
            }
            Token::Var => {
                self.variable_statement(Token::Var, 0, false)?;
                self.semicolon()?;
            }
            Token::Do => self.do_statement()?,
            Token::For => self.for_statement()?,
            Token::Function => self.function_statement(block_it, 0, line)?,
            Token::If => self.if_statement()?,
            Token::Return => {
                if self.flags & (flags::ARROW | flags::FUNCTION | flags::GENERATOR) == 0 {
                    return Err(self.error("invalid return"));
                }
                self.return_statement()?;
                self.semicolon()?;
            }
            Token::LeftBrace => self.block()?,
            Token::Switch => self.switch_statement()?,
            Token::Throw => {
                self.throw_statement()?;
                self.semicolon()?;
            }
            Token::Try => self.try_statement()?,
            Token::While => self.while_statement()?,
            Token::With => {
                if self.flags & flags::STRICT != 0 {
                    return Err(self.error("with (strict code)"));
                }
                self.with_statement()?;
            }
            Token::Await => {
                self.look_ahead_once()?;
                let is_await_using = !self.ahead_crlf()
                    && self.ahead_token() == Token::Identifier
                    && self
                        .ahead
                        .as_ref()
                        .and_then(|s| s.symbol.as_ref().and_then(SymbolName::as_str))
                        == Some("using")
                    && !self.ahead.as_ref().is_some_and(|s| s.escaped);
                if is_await_using {
                    self.look_ahead_twice()?;
                }
                let has_binding = is_await_using
                    && !self.ahead2.as_ref().is_some_and(|s| s.crlf)
                    && matches!(
                        self.ahead2_token(),
                        Token::Identifier | Token::Await | Token::Yield
                    );
                if has_binding {
                    self.get_next_token()?;
                    self.cur.token = Token::Using;
                    if block_it <= 0 {
                        return Err(self.error("no block"));
                    }
                    self.variable_statement(Token::Using, flags::AWAITING, false)?;
                    self.flags |= flags::AWAITING;
                    self.semicolon()?;
                } else {
                    self.expression_statement(line)?;
                }
            }
            Token::Identifier => self.identifier_statement(block_it, line)?,
            _ => self.expression_statement(line)?,
        }
        Ok(())
    }

    /// The `XS_TOKEN_IDENTIFIER` arm of `fxStatement`: labeled statements,
    /// `async function` declarations, and the `let`-as-declaration
    /// disambiguation, else an expression statement.
    fn identifier_statement(&mut self, block_it: i32, line: u32) -> PResult<()> {
        self.look_ahead_once()?;
        if self.ahead_token() == Token::Colon {
            let sym = self.cur.symbol.clone().unwrap_or_default();
            self.push_symbol(sym);
            self.get_next_token()?;
            self.match_token(Token::Colon)?;
            if self.cur.token == Token::Function {
                return Err(self.error("labeled function"));
            }
            self.statement(0)?;
            self.push_node_struct(2, Token::Label, line)?;
            return Ok(());
        }
        let sym = self.cur.symbol.clone().unwrap_or_default();
        let escaped = self.cur.escaped;
        if sym == "async" && !escaped && !self.ahead_crlf() && self.ahead_token() == Token::Function
        {
            self.get_next_token()?;
            return self.function_statement(block_it, flags::ASYNC, line);
        }
        if sym == "let" && !escaped {
            let ahead = self.ahead_token();
            let ahead_crlf = self.ahead_crlf();
            if (has_flag(ahead, BEGIN_BINDING) || ahead == Token::Await || ahead == Token::Yield)
                && (block_it != 0 || !ahead_crlf || ahead == Token::LeftBracket)
            {
                self.cur.token = Token::Let;
                if block_it == 0 {
                    return Err(self.error("no block"));
                }
                self.variable_statement(Token::Let, 0, false)?;
                self.semicolon()?;
                return Ok(());
            }
        }
        if sym == "using"
            && !escaped
            && !self.ahead_crlf()
            && matches!(
                self.ahead_token(),
                Token::Identifier | Token::Await | Token::Yield
            )
        {
            self.cur.token = Token::Using;
            if block_it <= 0 {
                return Err(self.error("no block"));
            }
            self.variable_statement(Token::Using, 0, false)?;
            self.semicolon()?;
            return Ok(());
        }
        self.expression_statement(line)
    }

    /// An expression statement (`fxCommaExpression; Statement; ;`).
    fn expression_statement(&mut self, line: u32) -> PResult<()> {
        if has_flag(self.cur.token, BEGIN_EXPRESSION) {
            self.comma_expression()?;
            self.push_node_struct(1, Token::Statement, line)?;
            self.semicolon()
        } else {
            Err(self.invalid_token())
        }
    }

    /// A `function` declaration (`again:` target of `fxStatement`), shared
    /// by the plain and `async` (`flag`) forms.
    fn function_statement(&mut self, block_it: i32, flag: u32, line: u32) -> PResult<()> {
        if block_it == 0 {
            return Err(self.error("no block (strict code)"));
        }
        self.match_token(Token::Function)?;
        let mut symbol = None;
        if self.cur.token == Token::Multiply {
            self.get_next_token()?;
            self.generator_expression(line, Some(&mut symbol), flag)?;
        } else {
            self.function_expression(line, Some(&mut symbol), flag)?;
        }
        if let Some(sym) = symbol {
            self.push_define(sym, line);
            Ok(())
        } else {
            Err(self.error("missing identifier"))
        }
    }

    /// `fxSemicolon` — automatic semicolon insertion at a statement end.
    fn semicolon(&mut self) -> PResult<()> {
        if self.cur.crlf || has_flag(self.cur.token, END_STATEMENT) {
            if self.cur.token == Token::Semicolon {
                self.get_next_token()?;
            }
            Ok(())
        } else {
            Err(self.error("missing ;"))
        }
    }

    fn break_statement(&mut self) -> PResult<()> {
        let line = self.cur.line;
        self.match_token(Token::Break)?;
        if !self.cur.crlf && self.cur.token == Token::Identifier {
            let sym = self.cur.symbol.clone().unwrap_or_default();
            self.push_symbol(sym);
            self.get_next_token()?;
        } else {
            self.push_null();
        }
        self.push_node_struct(1, Token::Break, line)
    }

    fn continue_statement(&mut self) -> PResult<()> {
        let line = self.cur.line;
        self.match_token(Token::Continue)?;
        if !self.cur.crlf && self.cur.token == Token::Identifier {
            let sym = self.cur.symbol.clone().unwrap_or_default();
            self.push_symbol(sym);
            self.get_next_token()?;
        } else {
            self.push_null();
        }
        self.push_node_struct(1, Token::Continue, line)
    }

    fn do_statement(&mut self) -> PResult<()> {
        let line = self.cur.line;
        self.push_null();
        self.match_token(Token::Do)?;
        self.statement(0)?;
        self.match_token(Token::While)?;
        self.match_token(Token::LeftParenthesis)?;
        self.comma_expression()?;
        self.match_token(Token::RightParenthesis)?;
        if self.cur.token == Token::Semicolon {
            self.get_next_token()?;
        }
        self.push_node_struct(2, Token::Do, line)?;
        self.push_node_struct(2, Token::Label, line)
    }

    /// `fxIfStatement`. An `else if` chain is parsed in a loop rather than
    /// by recursing `statement(0)` → `if_statement` once per branch: each
    /// branch would otherwise hold a [`STATEMENT_COST`] frame for the whole
    /// chain, and generated dispatch code reaches hundreds of branches. The
    /// open levels' `if` lines are kept on a side stack and the right-nested
    /// `If` nodes are folded innermost-first once the chain's tail is on the
    /// node stack — exactly the tree, lines and flags the recursion built.
    fn if_statement(&mut self) -> PResult<()> {
        let mut open_lines: Vec<u32> = Vec::new();
        loop {
            let line = self.cur.line;
            self.match_token(Token::If)?;
            self.match_token(Token::LeftParenthesis)?;
            self.comma_expression()?;
            self.match_token(Token::RightParenthesis)?;
            self.statement(0)?;
            open_lines.push(line);
            if self.cur.token == Token::Else {
                self.match_token(Token::Else)?;
                if self.cur.token == Token::If {
                    // `else if`: the alternate is the next level of the chain
                    // (`statement(0)` would dispatch straight back here).
                    continue;
                }
                self.statement(0)?;
            } else {
                self.push_null();
            }
            break;
        }
        // Each level's `[condition, consequent, alternate]` are the top three
        // stack items once the level below it has been folded into one node.
        while let Some(line) = open_lines.pop() {
            self.push_node_struct(3, Token::If, line)?;
        }
        Ok(())
    }

    fn return_statement(&mut self) -> PResult<()> {
        let line = self.cur.line;
        self.match_token(Token::Return)?;
        if !self.cur.crlf && has_flag(self.cur.token, BEGIN_EXPRESSION) {
            self.comma_expression()?;
        } else {
            self.push_null();
        }
        self.push_node_struct(1, Token::Return, line)
    }

    fn throw_statement(&mut self) -> PResult<()> {
        let line = self.cur.line;
        self.match_token(Token::Throw)?;
        if !self.cur.crlf && has_flag(self.cur.token, BEGIN_EXPRESSION) {
            self.comma_expression()?;
        } else {
            return Err(self.error("missing expression"));
        }
        self.push_node_struct(1, Token::Throw, line)
    }

    fn switch_statement(&mut self) -> PResult<()> {
        let line = self.cur.line;
        let mut count = 0usize;
        let mut default_flag = false;
        self.match_token(Token::Switch)?;
        self.match_token(Token::LeftParenthesis)?;
        self.comma_expression()?;
        self.match_token(Token::RightParenthesis)?;
        self.match_token(Token::LeftBrace)?;
        while self.cur.token == Token::Case || self.cur.token == Token::Default {
            let case_line = self.cur.line;
            if self.cur.token == Token::Case {
                self.match_token(Token::Case)?;
                self.comma_expression()?;
                self.match_token(Token::Colon)?;
            } else {
                self.match_token(Token::Default)?;
                if default_flag {
                    return Err(self.error("invalid default"));
                }
                self.push_null();
                self.match_token(Token::Colon)?;
                default_flag = true;
            }
            let body0 = self.stack.len();
            while has_flag(self.cur.token, BEGIN_STATEMENT) {
                self.statement(-1)?;
            }
            let case_count = self.stack.len() - body0;
            if case_count > 1 {
                self.push_node_list(case_count)?;
                self.push_node_struct(1, Token::Statements, case_line)?;
            } else if case_count == 0 {
                self.push_null();
            }
            self.push_node_struct(2, Token::Case, case_line)?;
            count += 1;
        }
        self.match_token(Token::RightBrace)?;
        self.push_node_list(count)?;
        self.push_node_struct(2, Token::Switch, line)
    }

    fn try_statement(&mut self) -> PResult<()> {
        let line = self.cur.line;
        let mut ok = false;
        self.match_token(Token::Try)?;
        self.block()?;
        if self.cur.token == Token::Catch {
            let catch_line = self.cur.line;
            self.match_token(Token::Catch)?;
            if self.cur.token == Token::LeftParenthesis {
                self.match_token(Token::LeftParenthesis)?;
                self.binding(Token::Let, 1)?;
                self.match_token(Token::RightParenthesis)?;
            } else {
                self.push_null();
            }
            self.match_token(Token::LeftBrace)?;
            self.statements()?;
            self.match_token(Token::RightBrace)?;
            self.push_node_struct(2, Token::Catch, catch_line)?;
            ok = true;
        } else {
            self.push_null();
        }
        if self.cur.token == Token::Finally {
            self.match_token(Token::Finally)?;
            self.block()?;
            ok = true;
        } else {
            self.push_null();
        }
        if !ok {
            return Err(self.error("missing catch or finally"));
        }
        self.push_node_struct(3, Token::Try, line)
    }

    fn while_statement(&mut self) -> PResult<()> {
        let line = self.cur.line;
        self.push_null();
        self.match_token(Token::While)?;
        self.match_token(Token::LeftParenthesis)?;
        self.comma_expression()?;
        self.match_token(Token::RightParenthesis)?;
        self.statement(0)?;
        self.push_node_struct(2, Token::While, line)?;
        self.push_node_struct(2, Token::Label, line)
    }

    fn with_statement(&mut self) -> PResult<()> {
        let line = self.cur.line;
        self.match_token(Token::With)?;
        self.match_token(Token::LeftParenthesis)?;
        self.comma_expression()?;
        self.match_token(Token::RightParenthesis)?;
        self.statement(0)?;
        self.push_node_struct(2, Token::With, line)
    }

    /// `fxVariableStatement` — `var`/`let`/`const` binding list. Leaves the
    /// single binding node, or a `Statements` wrapping several.
    ///
    /// `for_binding` says whether THIS call is parsing a `for` head's own
    /// binding list, which only the caller knows.
    ///
    /// Returns whether any binding was a destructuring pattern with NO
    /// initializer. Outside a `for` head that is rejected here; inside one it
    /// cannot be decided yet, because `for (var [a] of …)` is legal and
    /// `for (var [a]; …)` is not, so the answer is handed back to
    /// [`Self::for_statement`] to settle once the head's shape is known.
    ///
    /// The caller passes it rather than this function reading `flags::FOR`.
    /// That flag is ambient over the WHOLE head, nested function bodies
    /// included, and a declaration inside one of those is an ordinary
    /// `VariableStatement` however the head reached it. Reading it let
    /// `for (()=>{ var [a]; };;)` through: the arrow body's declaration saw the
    /// flag set and deferred its rejection to `for_statement`, which never
    /// received the answer, because that call is nested inside
    /// `comma_expression` rather than being one of the head's own. The flag did
    /// not even mean one thing — a function EXPRESSION body clears it and an
    /// arrow body does not, so `for ((function(){ var [a]; });;)` was rejected
    /// while the arrow form was not. An argument is positional and cannot leak.
    pub(crate) fn variable_statement(
        &mut self,
        token: Token,
        binding_flags: u32,
        for_binding: bool,
    ) -> PResult<HeadBindings> {
        let line = self.cur.line;
        let mut comma_flag = false;
        let mut count = 0usize;
        let mut bare_pattern = false;
        let mut identifier_target = false;
        self.match_token(token)?;
        while has_flag(self.cur.token, BEGIN_BINDING) {
            comma_flag = false;
            identifier_target = self.binding(token, 1 | binding_flags)?;
            // `VariableDeclaration : BindingPattern Initializer` and
            // `LexicalBinding : BindingPattern Initializer` both REQUIRE the
            // initializer, so `var [a];` and `let {x};` are spec early errors.
            // `binding` wraps a binding that has one in a `Binding` node, so a
            // bare `ArrayBinding`/`ObjectBinding` on the stack is one that has
            // none — and it reached `code_node_inner`'s unsupported-node panic
            // (coder.rs:1588), which a guest could raise with
            // `eval("var [a];")` (F063).
            //
            // Rejecting is a deliberate divergence from the pinned oracle's
            // parser, which does not check this either, in the direction of the
            // spec — the same move as the `for (let x, y in {})` rejection
            // below. The `ForBinding` grammars take NO initializer, so inside a
            // `for` head the decision waits for `for_statement`.
            if matches!(
                self.top_token(),
                Some(Token::ArrayBinding | Token::ObjectBinding)
            ) {
                if !for_binding {
                    return Err(self.error("missing binding initializer"));
                }
                bare_pattern = true;
            }
            count += 1;
            if self.cur.token == Token::Comma {
                // `[~In]` covers the whole list, so the flag stays set across
                // the comma too; clearing it here let `for (var x = 1, y = "a"
                // in {};;)` through (F063).
                self.get_next_token()?;
                comma_flag = true;
            } else {
                break;
            }
        }
        if count == 0 || comma_flag {
            self.push_null();
            self.push_null();
            self.push_node_struct(2, token, line)?;
            return Err(self.error("missing identifier"));
        }
        if count > 1 {
            self.push_node_list(count)?;
            self.push_node_struct(1, Token::Statements, line)?;
        }
        Ok(HeadBindings {
            bare_pattern,
            // Annex B B.3.5 admits an initializer on a `for-in` head binding
            // only for `var` + a single `BindingIdentifier`, in sloppy code.
            // `count == 1` rules out a list and `identifier_target` rules out a
            // pattern; `for_statement` checks the token, goal and strictness.
            annex_b_var_initializer: token == Token::Var
                && count == 1
                && identifier_target
                && self.top_token() == Some(Token::Binding),
        })
    }

    // ================= for =================

    fn for_statement(&mut self) -> PResult<()> {
        let line = self.cur.line;
        let mut await_flag = false;
        let mut expression_flag = false;
        // See `variable_statement`: a destructuring head binding with no
        // initializer is legal for `for-in`/`for-of` and an early error for the
        // three-part `for`, which is not known until the head is parsed.
        let mut head = HeadBindings {
            bare_pattern: false,
            annex_b_var_initializer: false,
        };
        self.push_null();
        self.match_token(Token::For)?;
        if self.cur.token == Token::Await {
            await_flag = true;
            self.match_token(Token::Await)?;
        }
        self.match_token(Token::LeftParenthesis)?;
        // Only contextual declaration heads need lookahead. Scanning ahead
        // of a leading slash would tokenize regexp contents as operators
        // before primary_expression can select the regexp lexical goal.
        if self.cur.token == Token::Await
            || (self.cur.token == Token::Identifier
                && matches!(
                    self.cur.symbol.as_ref().and_then(SymbolName::as_str),
                    Some("let" | "using")
                ))
        {
            self.look_ahead_once()?;
        }
        self.flags |= flags::FOR;
        if self.cur.token == Token::Semicolon {
            self.push_null();
        } else if self.cur.token == Token::Const {
            head = self.variable_statement(Token::Const, 0, true)?;
        } else if self.cur.token == Token::Let {
            head = self.variable_statement(Token::Let, 0, true)?;
        } else if self.is_keyword("let")? && has_flag(self.ahead_token(), BEGIN_BINDING) {
            self.cur.token = Token::Let;
            head = self.variable_statement(Token::Let, 0, true)?;
        } else if self.cur.token == Token::Identifier
            && self.cur.symbol.as_ref().and_then(SymbolName::as_str) == Some("using")
            && !self.cur.escaped
            && !self.ahead_crlf()
            && matches!(
                self.ahead_token(),
                Token::Identifier | Token::Await | Token::Yield
            )
        {
            self.look_ahead_twice()?;
            if self
                .ahead
                .as_ref()
                .and_then(|s| s.symbol.as_ref().and_then(SymbolName::as_str))
                == Some("of")
                && !self.ahead.as_ref().is_some_and(|s| s.escaped)
                && self.ahead2_token() != Token::Assign
            {
                self.comma_expression()?;
                expression_flag = true;
            } else {
                self.cur.token = Token::Using;
                head = self.variable_statement(Token::Using, 0, true)?;
            }
        } else if self.cur.token == Token::Await {
            let maybe_await_using = !self.ahead_crlf()
                && self.ahead_token() == Token::Identifier
                && self
                    .ahead
                    .as_ref()
                    .and_then(|s| s.symbol.as_ref().and_then(SymbolName::as_str))
                    == Some("using")
                && !self.ahead.as_ref().is_some_and(|s| s.escaped);
            if maybe_await_using {
                self.look_ahead_twice()?;
            }
            let is_await_using = maybe_await_using
                && !self.ahead2.as_ref().is_some_and(|s| s.crlf)
                && matches!(
                    self.ahead2_token(),
                    Token::Identifier | Token::Await | Token::Yield
                );
            if is_await_using {
                self.get_next_token()?;
                self.cur.token = Token::Using;
                head = self.variable_statement(Token::Using, flags::AWAITING, true)?;
                self.flags |= flags::AWAITING;
            } else {
                self.comma_expression()?;
                expression_flag = true;
            }
        } else if self.cur.token == Token::Var {
            head = self.variable_statement(Token::Var, 0, true)?;
        } else {
            self.comma_expression()?;
            expression_flag = true;
        }
        self.flags &= !flags::FOR;
        if await_flag && !self.is_keyword("of")? {
            return Err(self.error("invalid for await"));
        }
        if self.cur.token == Token::In || self.is_keyword("of")? {
            if expression_flag {
                if !self.check_reference(Token::Assign)? {
                    return Err(self.error("no reference"));
                }
            } else if self.top_token() == Some(Token::Binding)
                && !(self.cur.token == Token::In
                    && head.annex_b_var_initializer
                    && self.flags & flags::STRICT == 0)
            {
                // An initializer on the loop binding is an early error —
                // `for (const x = 1 in …)`, `for (let x = 1 of …)`,
                // `for (var [a] = [] in …)`.
                //
                // With ONE exception, which this arm used to refuse too:
                // Annex B.3.5 keeps `for ( var BindingIdentifier Initializer
                // in Expression )` legal in sloppy code, and the corpus relies
                // on it (`language/statements/for-in/head-var-...`). It is
                // `var` only, `in` only (never `of`), one binding only, an
                // identifier target only, and non-strict only — `head` carries
                // the first four, `flags::STRICT` the last. Module code is
                // strict, so the flag covers that too.
                return Err(self.error("invalid binding initializer"));
            } else if self.cur.token == Token::In && self.top_token() == Some(Token::Using) {
                return Err(self.error("invalid using in"));
            } else if self.top_token() == Some(Token::Statements) {
                // `for (let x, y in {})` — a for-in/of head declares exactly
                // ONE binding (`ForDeclaration : LetOrConst ForBinding`), and
                // `variable_statement` pushes a `Statements` list for more
                // than one. Upstream XS leaves this unchecked: the
                // corresponding `fxReportParserError(…, "no reference %s", …)`
                // in `fxForStatement` is commented out, and the multi-binding
                // head reaches the coder, where no node description supplies a
                // `codeAssign`. Here that was `code_assign`'s unreachable arm,
                // so five shapes (`let`/`const`/`var`, `in`/`of`) PANICKED the
                // compiler on a spec early error — F063's claim, in the
                // committed expectations the whole time as
                // `skip:compiler-unimplemented:parse`.
                //
                // Rejecting is a deliberate divergence from the pinned oracle's
                // parser, in the direction of the spec and of test262
                // (`language/block-scope/syntax/for-in/`
                // `disallow-multiple-lexical-bindings*.js`). "no reference" is
                // the message XS's own live sibling arm uses for the
                // expression form of the same mistake.
                return Err(self.error("no reference"));
            }
            let a_token = self.cur.token;
            self.get_next_token()?;
            if a_token == Token::In {
                self.comma_expression()?;
            } else {
                self.assignment_expression()?;
            }
            self.match_token(Token::RightParenthesis)?;
            self.statement(0)?;
            if await_flag {
                self.push_node_struct(3, Token::ForAwaitOf, line)?;
                // Mirror (moddable 8.3 `c41a35d165` "for await in module body",
                // xsSyntaxical.c): after pushing the ForAwaitOf node, set
                // `parser->flags |= mxAwaitingFlag` so a top-level `for await`
                // marks the enclosing module body as awaiting. Landed with the
                // oracle bump to 8.3.1 (`23b4d6b0a65f`); the pin (8.2.3) oracle
                // did NOT do this (see rust/engine/README.md § Upstream
                // moddable delta tracking, item 2).
                self.flags |= flags::AWAITING;
            } else if a_token == Token::In {
                self.push_node_struct(3, Token::ForIn, line)?;
            } else {
                self.push_node_struct(3, Token::ForOf, line)?;
            }
        } else {
            if expression_flag {
                self.push_node_struct(1, Token::Statement, line)?;
            }
            if head.bare_pattern {
                // `for (var [a];;)`. `ForBinding` never takes an initializer,
                // so the pattern was let through above; a three-part `for`
                // head is an ordinary `VariableStatement`/`LexicalDeclaration`,
                // where `BindingPattern` requires one.
                return Err(self.error("missing binding initializer"));
            }
            self.match_token(Token::Semicolon)?;
            if has_flag(self.cur.token, BEGIN_EXPRESSION) {
                self.comma_expression()?;
            } else {
                self.push_null();
            }
            self.match_token(Token::Semicolon)?;
            if has_flag(self.cur.token, BEGIN_EXPRESSION) {
                self.comma_expression()?;
            } else {
                self.push_null();
            }
            self.match_token(Token::RightParenthesis)?;
            self.statement(0)?;
            self.push_node_struct(4, Token::For, line)?;
        }
        self.push_node_struct(2, Token::Label, line)
    }

    // ================= bindings =================

    /// `fxBinding` — one binding target (identifier / object / array),
    /// optionally with an `= initializer`. `flags_arg & 1` enables the
    /// initializer. One [`STATEMENT_COST`] recursion point: a nested
    /// destructuring pattern (`[[[a]]]`, `{a: {b: {c}}}`) recurses here per
    /// level.
    /// Returns whether the binding TARGET was a plain `BindingIdentifier`
    /// rather than a destructuring pattern. Annex B B.3.5 admits an
    /// initializer in a `for-in` head only for the identifier form, so
    /// `for_statement` needs to tell them apart.
    #[inline(never)]
    pub(crate) fn binding(&mut self, token: Token, flags_arg: u32) -> PResult<bool> {
        charged!(self, STATEMENT_COST, self.binding_inner(token, flags_arg))
    }

    fn binding_inner(&mut self, token: Token, flags_arg: u32) -> PResult<bool> {
        let line = self.cur.line;
        let identifier_target = self.cur.token == Token::Identifier;
        if self.cur.token == Token::Identifier {
            let sym = self.cur.symbol.clone().unwrap_or_default();
            self.check_strict_symbol(&sym)?;
            if matches!(token, Token::Const | Token::Let | Token::Using) && sym == "let" {
                return Err(self.error("invalid identifier"));
            }
            self.push_symbol(sym);
            self.push_node_struct(1, token, line)?;
            if flags_arg & flags::AWAITING != 0 {
                self.set_top_flags(flags::AWAITING);
            }
            self.get_next_token()?;
        } else if self.cur.token == Token::LeftBrace {
            if token == Token::Using {
                return Err(self.error("invalid using"));
            }
            self.object_binding(token)?;
        } else if self.cur.token == Token::LeftBracket {
            if token == Token::Using {
                return Err(self.error("invalid using"));
            }
            self.array_binding(token)?;
        } else {
            return Err(self.error("missing identifier"));
        }
        if flags_arg & 1 != 0 && self.cur.token == Token::Assign {
            // `[~In]` covers the WHOLE `VariableDeclarationList`, initializers
            // included: `for ( var VariableDeclarationList[~In] ; … )`. Clearing
            // the flag here let `for (var x = "a" in {};;)` — a spec early
            // error — compile. Leaving it set makes the `in` end the head, and
            // `for_statement`'s existing `Binding` arm rejects it (F063).
            self.get_next_token()?;
            self.assignment_expression()?;
            self.push_node_struct(2, Token::Binding, line)?;
        }
        Ok(identifier_target)
    }

    /// `fxArrayBinding` — `[ a, , ...rest ]` destructuring target.
    fn array_binding(&mut self, token: Token) -> PResult<()> {
        let line = self.cur.line;
        let mut count = 0usize;
        let mut elision = true;
        self.match_token(Token::LeftBracket)?;
        while self.cur.token == Token::Comma || has_flag(self.cur.token, BEGIN_BINDING) {
            let item_line = self.cur.line;
            if self.cur.token == Token::Comma {
                self.get_next_token()?;
                if elision {
                    self.push_node_struct(0, Token::SkipBinding, item_line)?;
                    count += 1;
                } else {
                    elision = true;
                }
            } else {
                if !elision {
                    return Err(self.error("missing ,"));
                }
                if self.cur.token == Token::Spread {
                    self.rest_binding(token, 0)?;
                    count += 1;
                    break;
                }
                self.binding(token, 1)?;
                count += 1;
                elision = false;
            }
        }
        self.match_token(Token::RightBracket)?;
        self.push_node_list(count)?;
        self.push_node_struct(1, Token::ArrayBinding, line)
    }

    /// `fxObjectBinding` — `{ a, b: t, ...rest }` destructuring target.
    fn object_binding(&mut self, token: Token) -> PResult<()> {
        let line = self.cur.line;
        let mut count = 0usize;
        let mut obj_flags = 0u32;
        self.match_token(Token::LeftBrace)?;
        loop {
            let prop_line = self.cur.line;
            if self.cur.token == Token::RightBrace {
                break;
            }
            let mut a_symbol = false;
            let mut a_token = Token::PropertyBinding;
            if has_flag(self.cur.token, IDENTIFIER_NAME) {
                let sym = self.cur.symbol.clone().unwrap_or_default();
                self.push_symbol(sym);
                a_symbol = true;
            } else if self.cur.token == Token::Integer {
                match self.push_property_index_integer(self.cur.integer, prop_line) {
                    None => a_token = Token::PropertyBindingAt,
                    Some(_) => a_symbol = true,
                }
            } else if self.cur.token == Token::Number {
                match self.push_property_index_number(self.cur.number, prop_line) {
                    None => a_token = Token::PropertyBindingAt,
                    Some(_) => a_symbol = true,
                }
            } else if self.cur.token == Token::String {
                let s = self.string_property_name()?;
                self.push_symbol(s);
                a_symbol = true;
            } else if self.cur.token == Token::LeftBracket {
                self.get_next_token()?;
                self.comma_expression()?;
                if self.cur.token != Token::RightBracket {
                    return Err(self.error("missing ]"));
                }
                a_token = Token::PropertyBindingAt;
            } else if self.cur.token == Token::Spread {
                obj_flags |= flags::SPREAD;
                self.rest_binding(token, 1)?;
                count += 1;
                break;
            } else {
                return Err(self.error("missing identifier"));
            }
            self.look_ahead_once()?;
            if self.ahead_token() == Token::Colon {
                self.get_next_token()?;
                self.get_next_token()?;
                self.binding(token, 1)?;
            } else if a_symbol {
                self.binding(token, 1)?;
            } else {
                return Err(self.error("missing :"));
            }
            self.push_node_struct(2, a_token, prop_line)?;
            count += 1;
            if self.cur.token == Token::RightBrace {
                break;
            }
            if self.cur.token == Token::Comma {
                self.get_next_token()?;
            } else {
                break;
            }
        }
        self.match_token(Token::RightBrace)?;
        self.push_node_list(count)?;
        self.push_node_struct(1, Token::ObjectBinding, line)?;
        self.set_top_flags(obj_flags);
        Ok(())
    }

    /// `fxRestBinding` — `...target` in a destructuring position.
    fn rest_binding(&mut self, token: Token, flag: u32) -> PResult<()> {
        let line = self.cur.line;
        self.match_token(Token::Spread)?;
        self.binding(token, 0)?;
        if flag != 0
            && matches!(
                self.top_token(),
                Some(Token::ArrayBinding) | Some(Token::ObjectBinding)
            )
        {
            return Err(self.error("invalid rest"));
        }
        self.push_node_struct(1, Token::RestBinding, line)
    }

    /// `fxParametersBinding` — a function's `( … )` parameter list, as a
    /// `ParamsBinding` node.
    pub(crate) fn parameters_binding(&mut self) -> PResult<()> {
        let line = self.cur.line;
        let mut count = 0usize;
        // A FormalParameters list may not contain an `await` in an async
        // function, nor a `yield` in a generator — both are spec early
        // errors, and both are checked HERE rather than in the coder because
        // this is the one place every function form funnels through. The
        // arrow form was already rejected (`invalid await` in `parser.rs`);
        // the declaration and expression forms were not, so
        // `async function f(a = await 0){}` compiled into a function whose
        // body silently never ran. Under the module goal it instead reached
        // the coder with no return target and aborted the compiler, which is
        // how the F063 audit found it — but the panic was one goal's symptom
        // and this is the defect.
        let saved_await_yield = self.flags & (flags::AWAITING | flags::YIELDING);
        self.flags &= !(flags::AWAITING | flags::YIELDING);
        if self.cur.token == Token::LeftParenthesis {
            self.get_next_token()?;
            while has_flag(self.cur.token, BEGIN_BINDING) {
                if self.cur.token == Token::Spread {
                    self.flags |= flags::NOT_SIMPLE_PARAMETERS;
                    self.rest_binding(Token::Arg, 0)?;
                    count += 1;
                    break;
                }
                self.binding(Token::Arg, 1)?;
                if self.top_token() != Some(Token::Arg) {
                    self.flags |= flags::NOT_SIMPLE_PARAMETERS;
                }
                count += 1;
                if self.cur.token != Token::RightParenthesis {
                    self.match_token(Token::Comma)?;
                }
            }
            self.match_token(Token::RightParenthesis)?;
        } else {
            return Err(self.error("missing ("));
        }
        if self.flags & flags::AWAITING != 0 && self.flags & flags::ASYNC != 0 {
            return Err(self.error("invalid await"));
        }
        if self.flags & flags::YIELDING != 0 && self.flags & flags::GENERATOR != 0 {
            return Err(self.error("invalid yield"));
        }
        self.flags &= !(flags::AWAITING | flags::YIELDING);
        self.flags |= saved_await_yield;
        self.push_node_list(count)?;
        self.push_node_struct(1, Token::ParamsBinding, line)
    }

    // ============ cover-grammar binding conversions ============

    /// `fxBindingFromExpression` — reinterpret an already-parsed
    /// expression node as a binding target of `token`. Returns `None` when
    /// the expression is not a valid target (XS's `SyntaxError` path).
    fn binding_from_expression(&mut self, item: Item, token: Token) -> PResult<Option<Item>> {
        // Unwrap a single-reference `( … )` cover, iterating nested ones.
        let mut item = item;
        loop {
            let inner = match &item {
                Item::Node(n) if n.token == Token::Expressions => match n.children.first() {
                    Some(Item::List(list)) if list.len() == 1 => Some(list[0].clone()),
                    _ => None,
                },
                _ => None,
            };
            let Some(inner) = inner else { break };
            match item_token(&inner) {
                Some(Token::Access)
                | Some(Token::Member)
                | Some(Token::MemberAt)
                | Some(Token::PrivateMember)
                | Some(Token::Undefined) => {
                    item = inner;
                    break;
                }
                Some(Token::Expressions) => {
                    item = inner;
                    continue;
                }
                _ => return Ok(None),
            }
        }
        let tok = match item_token(&item) {
            Some(t) => t,
            None => return Ok(None),
        };
        match tok {
            Token::Binding => {
                let Item::Node(mut node) = item else {
                    unreachable!()
                };
                let target = std::mem::replace(&mut node.children[0], Item::Null);
                match self.binding_from_expression(target, token)? {
                    Some(b) => node.children[0] = b,
                    None => return Ok(None),
                }
                Ok(Some(Item::Node(node)))
            }
            Token::ArrayBinding | Token::ObjectBinding => {
                let Item::Node(mut node) = item else {
                    unreachable!()
                };
                if let Some(Item::List(list)) = node.children.get_mut(0) {
                    let items = std::mem::take(list);
                    let mut out = Vec::with_capacity(items.len());
                    for it in items {
                        match self.binding_from_expression(it, token)? {
                            Some(b) => out.push(b),
                            None => return Ok(None),
                        }
                    }
                    node.children[0] = Item::List(out);
                }
                Ok(Some(Item::Node(node)))
            }
            Token::PropertyBinding | Token::PropertyBindingAt | Token::RestBinding => {
                let Item::Node(mut node) = item else {
                    unreachable!()
                };
                let idx = node.children.len() - 1;
                let inner = std::mem::replace(&mut node.children[idx], Item::Null);
                match self.binding_from_expression(inner, token)? {
                    Some(b) => node.children[idx] = b,
                    None => return Ok(None),
                }
                Ok(Some(Item::Node(node)))
            }
            Token::SkipBinding => Ok(Some(item)),
            Token::Access => {
                if let Item::Node(node) = &item {
                    if let Some(Item::Symbol(s)) = node.children.first() {
                        self.check_strict_symbol(s)?;
                    }
                }
                if token == Token::Access {
                    return Ok(Some(item));
                }
                // Rebuild as a `token` (Arg/Let/…) node over the symbol,
                // stamping inherited flags like `fxPushNodeStruct`.
                let (sym, line) = match &item {
                    Item::Node(node) => {
                        let sym = match node.children.first() {
                            Some(Item::Symbol(s)) => s.clone(),
                            _ => Vec::new(),
                        };
                        (sym, node.line)
                    }
                    _ => (Vec::new(), 0),
                };
                Ok(Some(self.new_inherited_node(
                    token,
                    line,
                    vec![Item::Symbol(sym)],
                )))
            }
            Token::Member | Token::MemberAt | Token::PrivateMember | Token::Undefined => {
                // Assignment patterns may store through property references;
                // formal parameters must introduce bindings instead. Keep
                // this distinction recursive so defaults, rest and nested
                // patterns cannot hide a reference inside an arrow head.
                Ok((token == Token::Access).then_some(item))
            }
            Token::Assign => {
                let Item::Node(mut node) = item else {
                    unreachable!()
                };
                let reference = std::mem::replace(&mut node.children[0], Item::Null);
                let binding = match self.binding_from_expression(reference, token)? {
                    Some(b) => b,
                    None => return Ok(None),
                };
                let value = std::mem::replace(&mut node.children[1], Item::Null);
                node.token = Token::Binding;
                node.children = vec![binding, value];
                Ok(Some(Item::Node(node)))
            }
            Token::Array => self.array_binding_from_expression_node(item, token),
            Token::Object => self.object_binding_from_expression_node(item, token),
            _ => Ok(None),
        }
    }

    /// `fxCheckReference`'s array branch: convert the top-of-stack array
    /// literal into an `ArrayBinding` in place, returning whether it was a
    /// valid destructuring target.
    pub(crate) fn array_binding_from_expression(&mut self, token: Token) -> PResult<bool> {
        let top = self.pop();
        let fallback = top.clone();
        match self.array_binding_from_expression_node(top, token)? {
            Some(b) => {
                self.push(b);
                Ok(true)
            }
            None => {
                self.push(fallback);
                Ok(false)
            }
        }
    }

    /// `fxCheckReference`'s object branch (see
    /// [`Self::array_binding_from_expression`]).
    pub(crate) fn object_binding_from_expression(&mut self, token: Token) -> PResult<bool> {
        let top = self.pop();
        let fallback = top.clone();
        match self.object_binding_from_expression_node(top, token)? {
            Some(b) => {
                self.push(b);
                Ok(true)
            }
            None => {
                self.push(fallback);
                Ok(false)
            }
        }
    }

    /// `fxArrayBindingFromExpression` — the array-literal → `ArrayBinding`
    /// conversion for an owned array `Item`.
    fn array_binding_from_expression_node(
        &mut self,
        item: Item,
        token: Token,
    ) -> PResult<Option<Item>> {
        let Item::Node(node) = item else {
            return Ok(None);
        };
        let line = node.line;
        let elision = node.flags & flags::ELISION != 0;
        let Some(Item::List(items)) = std::mem::take(&mut { node }.children).into_iter().next()
        else {
            return Ok(None);
        };
        let n = items.len();
        let mut out = Vec::with_capacity(n);
        for (i, it) in items.into_iter().enumerate() {
            match item_token(&it) {
                None => return Ok(None),
                Some(Token::Spread) => {
                    if elision {
                        return Ok(None);
                    }
                    let has_next = i + 1 < n;
                    match self.rest_binding_from_expression(it, token, 0, has_next)? {
                        Some(b) => out.push(b),
                        None => return Ok(None),
                    }
                    break;
                }
                Some(Token::Elision) => {
                    if let Item::Node(mut e) = it {
                        e.token = Token::SkipBinding;
                        out.push(Item::Node(e));
                    }
                }
                _ => match self.binding_from_expression(it, token)? {
                    Some(b) => out.push(b),
                    None => return Ok(None),
                },
            }
        }
        Ok(Some(self.new_inherited_node(
            Token::ArrayBinding,
            line,
            vec![Item::List(out)],
        )))
    }

    /// `fxObjectBindingFromExpression`.
    fn object_binding_from_expression_node(
        &mut self,
        item: Item,
        token: Token,
    ) -> PResult<Option<Item>> {
        let Item::Node(node) = item else {
            return Ok(None);
        };
        let line = node.line;
        let Some(Item::List(props)) = std::mem::take(&mut { node }.children).into_iter().next()
        else {
            return Ok(None);
        };
        let n = props.len();
        let mut out = Vec::with_capacity(n);
        let mut obj_flags = 0u32;
        for (i, prop) in props.into_iter().enumerate() {
            match item_token(&prop) {
                None => return Ok(None),
                Some(Token::Property) => {
                    let Item::Node(mut p) = prop else {
                        unreachable!()
                    };
                    let value = std::mem::replace(&mut p.children[1], Item::Null);
                    let binding = match self.binding_from_expression(value, token)? {
                        Some(b) => b,
                        None => return Ok(None),
                    };
                    p.token = Token::PropertyBinding;
                    p.children[1] = binding;
                    out.push(Item::Node(p));
                }
                Some(Token::PropertyAt) => {
                    let Item::Node(mut p) = prop else {
                        unreachable!()
                    };
                    let value = std::mem::replace(&mut p.children[1], Item::Null);
                    let binding = match self.binding_from_expression(value, token)? {
                        Some(b) => b,
                        None => return Ok(None),
                    };
                    p.token = Token::PropertyBindingAt;
                    p.children[1] = binding;
                    out.push(Item::Node(p));
                }
                Some(Token::Spread) => {
                    let has_next = i + 1 < n;
                    match self.rest_binding_from_expression(prop, token, 1, has_next)? {
                        Some(b) => out.push(b),
                        None => return Ok(None),
                    }
                    obj_flags |= flags::SPREAD;
                    break;
                }
                _ => out.push(prop),
            }
        }
        let mut result = self.new_inherited_node(Token::ObjectBinding, line, vec![Item::List(out)]);
        if let Item::Node(n) = &mut result {
            n.flags |= obj_flags;
        }
        Ok(Some(result))
    }

    /// `fxParametersBindingFromExpressions` — reparse the top-of-stack
    /// `Expressions`/`Params` cover as a `ParamsBinding`. Returns `false`
    /// on an invalid parameter list.
    pub(crate) fn parameters_binding_from_expressions(&mut self) -> PResult<bool> {
        let top = self.pop();
        let Item::Node(mut node) = top else {
            self.push(Item::Null);
            return Ok(false);
        };
        let items = match node.children.get_mut(0) {
            Some(Item::List(list)) => std::mem::take(list),
            _ => Vec::new(),
        };
        let n = items.len();
        let mut out = Vec::with_capacity(n);
        for (i, it) in items.into_iter().enumerate() {
            if item_token(&it) == Some(Token::Spread) {
                let has_next = i + 1 < n;
                match self.rest_binding_from_expression(it, Token::Arg, 0, has_next)? {
                    Some(b) => out.push(b),
                    None => return Ok(false),
                }
                self.flags |= flags::NOT_SIMPLE_PARAMETERS;
                break;
            }
            match self.binding_from_expression(it, Token::Arg)? {
                Some(b) => {
                    if item_token(&b) != Some(Token::Arg) {
                        self.flags |= flags::NOT_SIMPLE_PARAMETERS;
                    }
                    out.push(b);
                }
                None => return Ok(false),
            }
        }
        node.token = Token::ParamsBinding;
        node.children[0] = Item::List(out);
        self.push(Item::Node(node));
        Ok(true)
    }

    /// `fxRestBindingFromExpression` — a spread element → `RestBinding`.
    fn rest_binding_from_expression(
        &mut self,
        item: Item,
        token: Token,
        flag: u32,
        has_next: bool,
    ) -> PResult<Option<Item>> {
        if has_next {
            return Ok(None);
        }
        let Item::Node(node) = item else {
            return Ok(None);
        };
        let line = node.line;
        let expr = match std::mem::take(&mut { node }.children).into_iter().next() {
            Some(e) => e,
            None => return Ok(None),
        };
        let binding = match self.binding_from_expression(expr, token)? {
            Some(b) => b,
            None => return Ok(None),
        };
        match item_token(&binding) {
            Some(Token::Binding) => return Err(self.error("invalid rest")),
            Some(Token::ArrayBinding) | Some(Token::ObjectBinding) if flag != 0 => {
                return Err(self.error("invalid rest"));
            }
            _ => {}
        }
        Ok(Some(self.new_inherited_node(
            Token::RestBinding,
            line,
            vec![binding],
        )))
    }

    // ============ strict-binding early errors ============

    /// `fxCheckStrictBinding` over the top-of-stack node.
    pub(crate) fn check_strict_binding_top(&mut self) {
        if let Some(item) = self.stack.last().cloned() {
            let _ = self.check_strict_binding(&item);
        }
    }

    fn check_strict_binding(&mut self, item: &Item) -> PResult<()> {
        let Item::Node(node) = item else {
            return Ok(());
        };
        match node.token {
            Token::Access | Token::Arg | Token::Const | Token::Let | Token::Using | Token::Var => {
                if let Some(Item::Symbol(s)) = node.children.first() {
                    self.check_strict_symbol(s)?;
                }
            }
            Token::Binding => {
                if let Some(child) = node.children.first() {
                    self.check_strict_binding(child)?;
                }
            }
            Token::ArrayBinding | Token::ObjectBinding | Token::ParamsBinding => {
                if let Some(Item::List(list)) = node.children.first() {
                    for child in list.clone() {
                        self.check_strict_binding(&child)?;
                    }
                }
            }
            Token::PropertyBinding | Token::PropertyBindingAt | Token::RestBinding => {
                if let Some(child) = node.children.last() {
                    self.check_strict_binding(child)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    // ================= functions =================

    /// `fxFunctionExpression`.
    pub(crate) fn function_expression(
        &mut self,
        line: u32,
        symbol_out: Option<&mut Option<SymbolName>>,
        flag: u32,
    ) -> PResult<()> {
        let saved = self.flags;
        self.flags = (saved & (flags::PARSER_FLAGS | flags::STRICT))
            | flags::FUNCTION
            | flags::TARGET
            | flag;
        let want_symbol = symbol_out.is_some();
        let name = self.function_name(saved, want_symbol, symbol_out)?;
        self.parameters_binding()?;
        self.match_token(Token::LeftBrace)?;
        self.body()?;
        self.push_node_struct(1, Token::Body, line)?;
        self.push_node_struct(3, Token::Function, line)?;
        let root_flags = self.flags
            & (flags::STRICT
                | flags::NOT_SIMPLE_PARAMETERS
                | flags::TARGET
                | flags::ARGUMENTS
                | flags::EVAL
                | flag);
        self.set_root_flags(root_flags);
        if saved & flags::STRICT == 0 && self.flags & flags::STRICT != 0 {
            self.check_strict_function()?;
        }
        self.flags = saved;
        self.match_token(Token::RightBrace)?;
        let _ = name;
        Ok(())
    }

    /// `fxGeneratorExpression`.
    pub(crate) fn generator_expression(
        &mut self,
        line: u32,
        symbol_out: Option<&mut Option<SymbolName>>,
        flag: u32,
    ) -> PResult<()> {
        let saved = self.flags;
        self.flags = (saved & (flags::PARSER_FLAGS | flags::STRICT))
            | flags::GENERATOR
            | flags::TARGET
            | flag;
        let want_symbol = symbol_out.is_some();
        // Generator name context differs slightly (no generator-yield
        // escape hatch), but the shared helper is faithful for the corpus.
        self.function_name_generator(saved, want_symbol, symbol_out)?;
        self.parameters_binding()?;
        self.match_token(Token::LeftBrace)?;
        self.flags |= flags::YIELD;
        self.body()?;
        self.flags &= !flags::YIELD;
        self.push_node_struct(1, Token::Body, line)?;
        self.push_node_struct(3, Token::Generator, line)?;
        let root_flags = self.flags
            & (flags::STRICT
                | flags::NOT_SIMPLE_PARAMETERS
                | flags::GENERATOR
                | flags::ARGUMENTS
                | flags::EVAL
                | flag);
        self.set_root_flags(root_flags);
        if saved & flags::STRICT == 0 && self.flags & flags::STRICT != 0 {
            self.check_strict_function()?;
        }
        self.flags = saved;
        self.match_token(Token::RightBrace)
    }

    /// The optional function name (`fxFunctionExpression` head). Pushes the
    /// name symbol or `NULL`.
    fn function_name(
        &mut self,
        saved: u32,
        want_symbol: bool,
        symbol_out: Option<&mut Option<SymbolName>>,
    ) -> PResult<()> {
        let is_name = self.cur.token == Token::Identifier
            || (saved & flags::GENERATOR != 0
                && saved & flags::STRICT == 0
                && self.cur.token == Token::Yield)
            || (!want_symbol && self.cur.token == Token::Await);
        if is_name {
            let sym = self.cur.symbol.clone().unwrap_or_default();
            self.push_symbol(sym.clone());
            if let Some(out) = symbol_out {
                *out = Some(sym.clone());
            }
            self.check_strict_symbol(&sym)?;
            self.get_next_token()?;
        } else {
            self.push_null();
        }
        Ok(())
    }

    /// The optional generator name (`fxGeneratorExpression` head).
    fn function_name_generator(
        &mut self,
        _saved: u32,
        want_symbol: bool,
        symbol_out: Option<&mut Option<SymbolName>>,
    ) -> PResult<()> {
        let is_name =
            self.cur.token == Token::Identifier || (!want_symbol && self.cur.token == Token::Await);
        if is_name {
            let sym = self.cur.symbol.clone().unwrap_or_default();
            self.push_symbol(sym.clone());
            if let Some(out) = symbol_out {
                *out = Some(sym.clone());
            } else if sym == "yield" {
                return Err(self.error("invalid yield"));
            } else if self.flags & flags::ASYNC != 0 && sym == "await" {
                return Err(self.error("invalid await"));
            }
            self.check_strict_symbol(&sym)?;
            self.get_next_token()?;
        } else {
            self.push_null();
        }
        Ok(())
    }

    /// `fxCheckStrictFunction` — validate name and parameters when strict
    /// mode was entered by a `"use strict"` prologue in the body.
    fn check_strict_function(&mut self) -> PResult<()> {
        // The Function node is on top: children = [name, params, body].
        let (name, params) = match self.stack.last() {
            Some(Item::Node(node)) if node.children.len() >= 2 => {
                (node.children[0].clone(), node.children[1].clone())
            }
            _ => return Ok(()),
        };
        if let Item::Symbol(s) = &name {
            self.check_strict_symbol(s)?;
        }
        self.check_strict_binding(&params)
    }

    /// `fxArrowExpression` — the arrow body, given a `ParamsBinding` node
    /// already on the stack.
    pub(crate) fn arrow_expression(&mut self, flag: u32) -> PResult<()> {
        let line = self.cur.line;
        let saved = self.flags;
        self.flags &= !(flags::ASYNC | flags::GENERATOR | flags::FOR);
        self.flags |= flags::ARROW | flag;
        self.match_token(Token::Arrow)?;
        self.push_null();
        self.swap_nodes();
        if self.cur.token == Token::LeftBrace {
            self.match_token(Token::LeftBrace)?;
            self.body()?;
            self.push_node_struct(1, Token::Body, line)?;
            self.match_token(Token::RightBrace)?;
        } else {
            self.assignment_expression()?;
            self.push_node_struct(1, Token::Return, line)?;
            self.push_node_struct(1, Token::Body, line)?;
        }
        self.push_node_struct(3, Token::Function, line)?;
        let root_flags = self.flags
            & (flags::STRICT
                | flags::FIELD
                | flags::NOT_SIMPLE_PARAMETERS
                | flags::ARROW
                | flags::SUPER
                | flag);
        self.set_root_flags(root_flags);
        if saved & flags::STRICT == 0 && self.flags & flags::STRICT != 0 {
            self.check_strict_function()?;
        }
        self.flags = saved | (self.flags & (flags::ARGUMENTS | flags::EVAL));
        Ok(())
    }

    // ================= classes =================

    /// `fxClassExpression` — class declaration / expression. Members are
    /// parsed faithfully (identical early errors); the field/static-block →
    /// init-function surgery is folded to the coder (module doc), so the
    /// `constructorInit` / `instanceInit` slots are left null and members
    /// stay in the `items` list in source order.
    pub(crate) fn class_expression(
        &mut self,
        line: u32,
        symbol_out: Option<&mut Option<SymbolName>>,
    ) -> PResult<()> {
        let saved = self.flags;
        let mut heritage_flag = false;
        let mut constructor: Option<Item> = None;
        let mut count = 0usize;
        let mut constructor_flags = flags::SUPER;
        self.flags |= flags::STRICT;
        self.match_token(Token::Class)?;
        if self.cur.token == Token::Identifier {
            let sym = self.cur.symbol.clone().unwrap_or_default();
            self.push_symbol(sym.clone());
            if let Some(out) = symbol_out {
                *out = Some(sym);
            }
            self.get_next_token()?;
        } else {
            self.push_null();
        }
        if self.cur.token == Token::Extends {
            self.match_token(Token::Extends)?;
            self.call_expression()?;
            // ClassHeritage is a LeftHandSideExpression. A bare arrow is not
            // one (`class extends () => {} {}`), while a parenthesized arrow
            // remains valid because the outer group wraps it in Expressions.
            self.check_arrow_function(1)?;
            constructor_flags |= flags::DERIVED;
            heritage_flag = true;
        } else {
            self.push_null();
            constructor_flags |= flags::BASE;
        }
        if self.cur.token == Token::LeftBrace {
            self.match_token(Token::LeftBrace)?;
            loop {
                let prop_line = self.cur.line;
                while self.cur.token == Token::Semicolon {
                    self.get_next_token()?;
                }
                if self.cur.token == Token::RightBrace {
                    break;
                }
                let mut static_flag = false;
                if self.cur.token == Token::Static && !self.cur.escaped {
                    self.get_next_token()?;
                    if self.cur.token == Token::Assign || self.cur.token == Token::Semicolon {
                        // `static` is the FIELD NAME here, not a modifier: the
                        // token after it is `=` or `;`, so no `ClassElementName`
                        // followed. The field is therefore an ordinary instance
                        // field, and `fxClassExpression` says so by reaching its
                        // `field:` label with `aStaticFlag` still 0
                        // (`xsSyntaxical.c:2666-2671`). Passing `true` here put
                        // `class C { static = 1 }`'s field on the CONSTRUCTOR,
                        // where Node and XS both put it on the instance.
                        self.push_symbol("static".to_string());
                        self.class_field(prop_line, Token::Property, false)?;
                        count += 1;
                        continue;
                    }
                    if self.cur.token == Token::LeftBrace {
                        // static initialization block
                        let block_saved = self.flags;
                        self.flags = (block_saved & (flags::PARSER_FLAGS | flags::STRICT))
                            | flags::SUPER
                            | flags::TARGET
                            | flags::FIELD
                            | flags::ASYNC;
                        self.get_next_token()?;
                        self.statements()?;
                        self.match_token(Token::RightBrace)?;
                        self.push_node_struct(1, Token::Body, prop_line)?;
                        // A static initialization block is a field context:
                        // `arguments` and top-level `await` are Syntax Errors.
                        if self.flags & flags::ARGUMENTS != 0 {
                            return Err(self.error("invalid arguments"));
                        }
                        if self.flags & flags::AWAITING != 0 {
                            return Err(self.error("invalid await"));
                        }
                        self.flags = block_saved;
                        self.set_top_flags(flags::STATIC);
                        count += 1;
                        continue;
                    }
                    static_flag = true;
                }
                let (a_symbol, _t0, a_token1, a_token2) = self.property_name()?;
                let async_flag = self.property_name_async_flag;
                if !static_flag
                    && a_symbol.as_ref().and_then(SymbolName::as_str) == Some("constructor")
                {
                    self.pop(); // the key symbol
                    if constructor.is_some()
                        || a_token2 == Token::Generator
                        || a_token2 == Token::Getter
                        || a_token2 == Token::Setter
                        || async_flag != 0
                    {
                        return Err(self.error("invalid constructor"));
                    }
                    self.function_expression(prop_line, None, constructor_flags)?;
                    constructor = Some(self.pop());
                } else if self.cur.token == Token::LeftParenthesis {
                    let mut method_flag = async_flag;
                    if a_token1 == Token::PrivateProperty
                        && a_symbol.as_ref().and_then(SymbolName::as_str) == Some("#constructor")
                    {
                        return Err(self.error("invalid method: #constructor"));
                    }
                    if static_flag
                        && a_symbol.as_ref().and_then(SymbolName::as_str) == Some("prototype")
                    {
                        return Err(self.error("invalid static method: prototype"));
                    }
                    if static_flag {
                        method_flag |= flags::STATIC;
                    }
                    if a_token2 == Token::Getter {
                        method_flag |= flags::GETTER;
                    } else if a_token2 == Token::Setter {
                        method_flag |= flags::SETTER;
                    } else {
                        method_flag |= flags::METHOD;
                    }
                    if a_token2 == Token::Generator {
                        self.generator_expression(prop_line, None, flags::SUPER | method_flag)?;
                    } else {
                        self.function_expression(prop_line, None, flags::SUPER | method_flag)?;
                    }
                    self.push_node_struct(2, a_token1, prop_line)?;
                    let keep = method_flag
                        & (flags::STATIC | flags::GETTER | flags::SETTER | flags::METHOD);
                    self.set_top_flags(keep);
                    count += 1;
                } else {
                    if a_token1 == Token::PrivateProperty
                        && a_symbol.as_ref().and_then(SymbolName::as_str) == Some("#constructor")
                    {
                        return Err(self.error("invalid field: #constructor"));
                    }
                    if a_symbol.as_ref().and_then(SymbolName::as_str) == Some("constructor") {
                        return Err(self.error("invalid field: constructor"));
                    }
                    // ONLY when static. `ClassElement : static FieldDefinition ;`
                    // is the production whose early error forbids `prototype`
                    // (ECMA-262 §15.7.1); a non-static `prototype` field is
                    // ordinary and `class C { prototype = 1; }` is valid source.
                    // `fxClassExpression` (`xsSyntaxical.c:2733`) tests the
                    // symbol without consulting its own `aStaticFlag`, and the
                    // port had carried that over, so both engines refused it.
                    // A deliberate divergence from the pinned oracle toward the
                    // spec, the same direction as `for (let x, y in {})` and the
                    // Annex B `for-in` head initializer on this branch.
                    if static_flag
                        && a_symbol.as_ref().and_then(SymbolName::as_str) == Some("prototype")
                    {
                        return Err(self.error("invalid field: prototype"));
                    }
                    self.class_field(prop_line, a_token1, static_flag)?;
                    count += 1;
                }
            }
        }
        self.match_token(Token::RightBrace)?;
        self.push_node_list(count)?;
        // constructorInit / instanceInit slots (surgery folded to coder).
        self.push_null();
        self.push_null();
        // constructor: parsed, or the synthesized default.
        if let Some(c) = constructor {
            self.push(c);
        } else {
            self.synthesize_default_constructor(heritage_flag, line);
        }
        self.push_node_struct(6, Token::Class, line)?;
        self.flags = saved | (self.flags & flags::ARGUMENTS);
        Ok(())
    }

    /// A class field body: `= initializer` (in a field context) or the
    /// implicit `undefined`, wrapped as a `token1` property node. The key
    /// is already on the stack.
    fn class_field(&mut self, prop_line: u32, token1: Token, static_flag: bool) -> PResult<()> {
        if self.cur.token == Token::Assign {
            let saved = self.flags;
            self.flags = (saved & (flags::PARSER_FLAGS | flags::STRICT))
                | flags::SUPER
                | flags::TARGET
                | flags::FIELD;
            self.get_next_token()?;
            self.assignment_expression()?;
            // `arguments` is a Syntax Error inside a field initializer
            // (ContainsArguments of Initializer): the flag survived the
            // `assignment_expression` (arrows propagate it out; regular
            // functions absorb it) because `FIELD` flags were reset above
            // without carrying `ARGUMENTS`.
            if self.flags & flags::ARGUMENTS != 0 {
                return Err(self.error("invalid arguments"));
            }
            self.flags = saved;
        } else {
            self.push_node_struct(0, Token::Undefined, prop_line)?;
        }
        self.push_node_struct(2, token1, prop_line)?;
        if static_flag {
            self.set_top_flags(flags::STATIC);
        }
        self.semicolon()
    }

    /// Push a synthesized default constructor `Function` node (the
    /// derived `constructor(...args){ super(...args) }` or the base
    /// `constructor(){}`), matching the shape `fxClassExpression` builds.
    fn synthesize_default_constructor(&mut self, heritage_flag: bool, line: u32) {
        let strict = self.flags & flags::INHERITED;
        let empty_params = || {
            Item::Node(Box::new(self.new_node(
                Token::ParamsBinding,
                line,
                strict,
                vec![Item::List(Vec::new())],
                Value::None,
            )))
        };
        // name
        let name = Item::Null;
        let (params, body, fflags);
        if heritage_flag {
            // params: (...args)
            let arg = Item::Node(Box::new(self.new_node(
                Token::Arg,
                line,
                strict,
                vec![Item::Symbol(str_to_units("args")), Item::Null],
                Value::None,
            )));
            let rest = Item::Node(Box::new(self.new_node(
                Token::RestBinding,
                line,
                strict,
                vec![arg],
                Value::None,
            )));
            params = Item::Node(Box::new(self.new_node(
                Token::ParamsBinding,
                line,
                strict,
                vec![Item::List(vec![rest])],
                Value::None,
            )));
            // body: super(...args)
            let access = Item::Node(Box::new(self.new_node(
                Token::Access,
                line,
                strict,
                vec![Item::Symbol(str_to_units("args"))],
                Value::None,
            )));
            let spread = Item::Node(Box::new(self.new_node(
                Token::Spread,
                line,
                strict,
                vec![access],
                Value::None,
            )));
            let mut sup_params = self.new_node(
                Token::Params,
                line,
                strict,
                vec![Item::List(vec![spread])],
                Value::None,
            );
            sup_params.flags |= flags::SPREAD;
            let sup = Item::Node(Box::new(self.new_node(
                Token::Super,
                line,
                strict,
                vec![Item::Node(Box::new(sup_params))],
                Value::None,
            )));
            let stmt = Item::Node(Box::new(self.new_node(
                Token::Statement,
                line,
                strict,
                vec![sup],
                Value::None,
            )));
            body = Item::Node(Box::new(self.new_node(
                Token::Body,
                line,
                strict,
                vec![stmt],
                Value::None,
            )));
            fflags = flags::STRICT | flags::DERIVED | flags::METHOD | flags::TARGET | flags::SUPER;
        } else {
            params = empty_params();
            let undef = Item::Node(Box::new(self.new_node(
                Token::Undefined,
                line,
                strict,
                Vec::new(),
                Value::None,
            )));
            let stmt = Item::Node(Box::new(self.new_node(
                Token::Statement,
                line,
                strict,
                vec![undef],
                Value::None,
            )));
            body = Item::Node(Box::new(self.new_node(
                Token::Body,
                line,
                strict,
                vec![stmt],
                Value::None,
            )));
            fflags = flags::STRICT | flags::BASE | flags::METHOD | flags::TARGET;
        }
        let func = Item::Node(Box::new(self.new_node(
            Token::Function,
            line,
            fflags,
            vec![name, params, body],
            Value::None,
        )));
        self.push(func);
    }

    // ================= modules =================

    /// `fxExportDeclaration`.
    fn export_declaration(&mut self) -> PResult<()> {
        let line = self.cur.line;
        self.match_token(Token::Export)?;
        match self.cur.token {
            Token::Multiply => {
                self.push_null();
                self.get_next_token()?;
                if self.is_keyword("as")? {
                    self.get_next_token()?;
                    if has_flag(self.cur.token, IDENTIFIER_NAME) {
                        let s = self.cur.symbol.clone().unwrap_or_default();
                        self.push_symbol(s);
                        self.get_next_token()?;
                    } else {
                        return Err(self.error("missing identifier"));
                    }
                } else {
                    self.push_null();
                }
                if self.is_keyword("from")? {
                    self.get_next_token()?;
                    if self.cur.token == Token::String {
                        self.push_node_struct(2, Token::Specifier, line)?;
                        self.push_node_list(1)?;
                        let s = self.cur.string.clone().unwrap_or_default();
                        let l = self.cur.line;
                        self.push_string(s, l, false);
                        self.get_next_token()?;
                        self.optional_with_attributes()?;
                        self.push_node_struct(3, Token::Export, line)?;
                        self.semicolon()?;
                    } else {
                        return Err(self.error("missing module"));
                    }
                } else {
                    return Err(self.error("missing from"));
                }
            }
            Token::Default => {
                self.export_default(line)?;
            }
            Token::Class => {
                let mut symbol = None;
                self.class_expression(line, Some(&mut symbol))?;
                if let Some(sym) = symbol {
                    self.push_symbol(sym.clone());
                    self.push_node_struct(1, Token::Let, line)?;
                    self.swap_nodes();
                    self.push_node_struct(2, Token::Binding, line)?;
                    self.export_local(sym, line)?;
                } else {
                    return Err(self.error("missing identifier"));
                }
            }
            Token::Function => self.export_function(line, 0)?,
            Token::Const | Token::Let | Token::Var => {
                let a_token = self.cur.token;
                let before = self.stack.len();
                self.variable_statement(a_token, 0, false)?;
                // Collect specifiers from the just-parsed declaration.
                let decl = self.stack[before..].to_vec();
                let mut specs = Vec::new();
                for item in &decl {
                    self.export_binding(item, line, &mut specs);
                }
                self.push_node_list_from(specs)?;
                self.push_null();
                self.push_null();
                self.push_node_struct(3, Token::Export, line)?;
                self.semicolon()?;
            }
            Token::LeftBrace => {
                let before = self.stack.len();
                self.specifiers()?;
                let n = self.stack.len() - before;
                self.push_node_list(n)?;
                if self.is_keyword("from")? {
                    self.get_next_token()?;
                    if self.cur.token == Token::String {
                        let s = self.cur.string.clone().unwrap_or_default();
                        let l = self.cur.line;
                        self.push_string(s, l, false);
                        self.get_next_token()?;
                    } else {
                        self.push_null();
                        return Err(self.error("missing module"));
                    }
                    self.optional_with_attributes()?;
                } else {
                    self.push_null();
                    self.push_null();
                }
                self.push_node_struct(3, Token::Export, line)?;
                self.semicolon()?;
            }
            _ => {
                if self.cur.token == Token::Identifier
                    && self.cur.symbol.as_ref().and_then(SymbolName::as_str) == Some("async")
                    && !self.cur.escaped
                {
                    self.look_ahead_once()?;
                    if !self.ahead_crlf() && self.ahead_token() == Token::Function {
                        self.get_next_token()?;
                        return self.export_function(line, flags::ASYNC);
                    }
                }
                return Err(self.error("invalid export"));
            }
        }
        Ok(())
    }

    /// `export default …`.
    fn export_default(&mut self, line: u32) -> PResult<()> {
        self.match_token(Token::Default)?;
        if self.flags & flags::DEFAULT != 0 {
            return Err(self.error("invalid default"));
        }
        self.flags |= flags::DEFAULT;
        let mut symbol: Option<SymbolName> = None;
        if self.cur.token == Token::Class {
            self.class_expression(line, Some(&mut symbol))?;
            let name = symbol.clone().unwrap_or_else(|| "default".into());
            self.push_symbol(name);
            self.push_node_struct(1, Token::Let, line)?;
            self.swap_nodes();
            self.push_node_struct(2, Token::Binding, line)?;
        } else if self.cur.token == Token::Function || self.is_async_function_ahead()? {
            let mut flag = 0;
            if self.cur.token != Token::Function {
                // `async function`
                self.get_next_token()?;
                flag = flags::ASYNC;
            }
            self.match_token(Token::Function)?;
            if self.cur.token == Token::Multiply {
                self.get_next_token()?;
                self.generator_expression(line, Some(&mut symbol), flag)?;
            } else {
                self.function_expression(line, Some(&mut symbol), flag)?;
            }
            let name = symbol.clone().unwrap_or_else(|| "default".into());
            self.push_define(name, line);
        } else {
            self.assignment_expression()?;
            self.semicolon()?;
            self.push_symbol("default".to_string());
            self.push_null();
            self.push_node_struct(2, Token::Const, line)?;
            self.swap_nodes();
            self.push_node_struct(2, Token::Assign, line)?;
            self.push_node_struct(1, Token::Statement, line)?;
        }
        // specifier for the default export
        if let Some(sym) = &symbol {
            self.push_symbol(sym.clone());
            self.push_symbol("default".to_string());
        } else {
            self.push_symbol("default".to_string());
            self.push_null();
        }
        self.push_node_struct(2, Token::Specifier, line)?;
        self.push_node_list(1)?;
        self.push_null();
        self.push_null();
        self.push_node_struct(3, Token::Export, line)
    }

    /// `export function …` (and `export async function …`), shared tail.
    fn export_function(&mut self, line: u32, flag: u32) -> PResult<()> {
        self.match_token(Token::Function)?;
        let mut symbol = None;
        if self.cur.token == Token::Multiply {
            self.get_next_token()?;
            self.generator_expression(line, Some(&mut symbol), flag)?;
        } else {
            self.function_expression(line, Some(&mut symbol), flag)?;
        }
        if let Some(sym) = symbol {
            self.push_define(sym.clone(), line);
            self.export_local(sym, line)
        } else {
            Err(self.error("missing identifier"))
        }
    }

    /// Emit the `Export` node wrapping a single local specifier (used by
    /// `export class`/`export function`).
    fn export_local(&mut self, sym: SymbolName, line: u32) -> PResult<()> {
        self.push_symbol(sym);
        self.push_null();
        self.push_node_struct(2, Token::Specifier, line)?;
        self.push_node_list(1)?;
        self.push_null();
        self.push_null();
        self.push_node_struct(3, Token::Export, line)
    }

    /// `fxExportBinding` — collect specifier nodes from a declaration
    /// subtree into `out`.
    fn export_binding(&mut self, item: &Item, line: u32, out: &mut Vec<Item>) {
        let Item::Node(node) = item else { return };
        match node.token {
            Token::Const | Token::Let | Token::Var => {
                if let Some(Item::Symbol(s)) = node.children.first() {
                    let spec = Item::Node(Box::new(self.new_node(
                        Token::Specifier,
                        node.line,
                        self.flags & flags::INHERITED,
                        vec![Item::Symbol(s.clone()), Item::Null],
                        Value::None,
                    )));
                    out.push(spec);
                }
            }
            Token::Binding => {
                if let Some(child) = node.children.first() {
                    self.export_binding(child, line, out);
                }
            }
            Token::ArrayBinding | Token::ObjectBinding | Token::Statements => {
                if let Some(Item::List(list)) = node.children.first() {
                    for child in list {
                        self.export_binding(child, line, out);
                    }
                }
            }
            Token::PropertyBinding | Token::PropertyBindingAt | Token::RestBinding => {
                if let Some(child) = node.children.last() {
                    self.export_binding(child, line, out);
                }
            }
            _ => {}
        }
    }

    /// `fxImportDeclaration`.
    fn import_declaration(&mut self) -> PResult<()> {
        let mut as_flag = true;
        let mut from_flag = false;
        let before = self.stack.len();
        self.match_token(Token::Import)?;
        if self.cur.token == Token::Identifier {
            self.push_symbol("default".to_string());
            let s = self.cur.symbol.clone().unwrap_or_default();
            let l = self.cur.line;
            self.push_symbol(s);
            self.push_node_struct(2, Token::Specifier, l)?;
            self.get_next_token()?;
            if self.cur.token == Token::Comma {
                self.get_next_token()?;
            } else {
                as_flag = false;
            }
            from_flag = true;
        }
        if as_flag {
            if self.cur.token == Token::Multiply {
                self.get_next_token()?;
                if self.is_keyword("as")? {
                    self.get_next_token()?;
                    if self.cur.token == Token::Identifier {
                        self.push_null();
                        let s = self.cur.symbol.clone().unwrap_or_default();
                        let l = self.cur.line;
                        self.push_symbol(s);
                        self.push_node_struct(2, Token::Specifier, l)?;
                        self.get_next_token()?;
                    } else {
                        return Err(self.error("missing identifier"));
                    }
                } else {
                    return Err(self.error("missing as"));
                }
                from_flag = true;
            } else if self.cur.token == Token::LeftBrace {
                self.specifiers()?;
                from_flag = true;
            }
        }
        let n = self.stack.len() - before;
        self.push_node_list(n)?;
        if from_flag {
            if self.is_keyword("from")? {
                self.get_next_token()?;
                if self.cur.token == Token::String {
                    let s = self.cur.string.clone().unwrap_or_default();
                    let l = self.cur.line;
                    self.push_string(s, l, false);
                    self.get_next_token()?;
                } else {
                    return Err(self.error("missing module"));
                }
            } else {
                return Err(self.error("missing from"));
            }
        } else if self.cur.token == Token::String {
            let s = self.cur.string.clone().unwrap_or_default();
            let l = self.cur.line;
            self.push_string(s, l, false);
            self.get_next_token()?;
        } else {
            return Err(self.error("missing module"));
        }
        self.optional_with_attributes()?;
        let l = self.cur.line;
        self.push_node_struct(3, Token::Import, l)?;
        self.semicolon()
    }

    /// The `with { … }` clause after a module specifier, when `with`
    /// follows on the same line (`!crlf`), else `NULL`: the attributes
    /// operand of the import and export-from parsers.
    fn optional_with_attributes(&mut self) -> PResult<()> {
        if !self.cur.crlf && self.cur.token == Token::With {
            self.get_next_token()?;
            self.with_attributes()
        } else {
            self.push_null();
            Ok(())
        }
    }

    /// `fxWithAttributes`. XS is stricter than the specification, which
    /// allows any key: the only key it accepts is `type` and the only
    /// value `"json"`. Result agreement with the oracle is the doctrine,
    /// so this mirrors XS. Keys compare decoded, so `'typ\u0065'` is a
    /// duplicate `type`. When an attribute was present the node is the
    /// `json` symbol, which selects `TRANSFER_JSON`; otherwise `NULL`.
    fn with_attributes(&mut self) -> PResult<()> {
        const TYPE: &[u16] = &[b't' as u16, b'y' as u16, b'p' as u16, b'e' as u16];
        const JSON: &[u16] = &[b'j' as u16, b's' as u16, b'o' as u16, b'n' as u16];
        let mut flag = false;
        self.match_token(Token::LeftBrace)?;
        while self.cur.token != Token::RightBrace {
            let key = if has_flag(self.cur.token, IDENTIFIER_NAME) {
                self.cur.symbol.as_ref().map(SymbolName::to_units)
            } else if self.cur.token == Token::String {
                self.cur.string.clone()
            } else {
                return Err(self.error("missing attribute key"));
            };
            if key.as_deref() != Some(TYPE) {
                return Err(self.error("invalid attribute key"));
            } else if flag {
                return Err(self.error("duplicate attribute"));
            }
            self.get_next_token()?;
            if self.cur.token != Token::Colon {
                return Err(self.error("missing :"));
            }
            self.get_next_token()?;
            if self.cur.token != Token::String {
                return Err(self.error("missing attribute value"));
            }
            if self.cur.string.as_deref() != Some(JSON) {
                return Err(self.error("invalid attribute value"));
            }
            flag = true;
            self.get_next_token()?;
            if self.cur.token != Token::Comma {
                break;
            }
            self.get_next_token()?;
        }
        self.match_token(Token::RightBrace)?;
        if flag {
            self.push_symbol("json");
        } else {
            self.push_null();
        }
        Ok(())
    }

    /// `fxSpecifiers` — a `{ a, b as c }` import/export list.
    fn specifiers(&mut self) -> PResult<()> {
        self.match_token(Token::LeftBrace)?;
        while has_flag(self.cur.token, IDENTIFIER_NAME) {
            let s = self.cur.symbol.clone().unwrap_or_default();
            self.push_symbol(s);
            self.get_next_token()?;
            if self.is_keyword("as")? {
                self.get_next_token()?;
                if has_flag(self.cur.token, IDENTIFIER_NAME) {
                    let s2 = self.cur.symbol.clone().unwrap_or_default();
                    self.push_symbol(s2);
                    self.get_next_token()?;
                } else {
                    return Err(self.error("missing identifier"));
                }
            } else {
                self.push_null();
            }
            let l = self.cur.line;
            self.push_node_struct(2, Token::Specifier, l)?;
            if self.cur.token != Token::Comma {
                break;
            }
            self.get_next_token()?;
        }
        self.match_token(Token::RightBrace)
    }

    /// `export default async function` lookahead.
    fn is_async_function_ahead(&mut self) -> PResult<bool> {
        if self.cur.token == Token::Identifier
            && self.cur.symbol.as_ref().and_then(SymbolName::as_str) == Some("async")
            && !self.cur.escaped
        {
            self.look_ahead_once()?;
            Ok(!self.ahead_crlf() && self.ahead_token() == Token::Function)
        } else {
            Ok(false)
        }
    }
}
