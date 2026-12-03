use std::collections::{BTreeMap, BTreeSet};

use super::{
    strict_binding_name, ClassName, ClassRole, ClassSyntax,
    CompileError::{ArrowSyntax, BindingSyntax, GeneratorSyntax, ObjectMethodSyntax},
    Expr, Form, FunctionFlavor, LiteralName, MethodKind, Op, Parsed, Parser, Probe, Scope, Syntax,
    Token, Unsupported,
};

pub(super) struct ClassDefinition {
    pub(super) binding: Option<String>,
    name: ClassName,
    constructor: u32,
    members: Vec<ClassElement>,
    heritage: Option<Box<Expr>>,
}

enum ClassKey {
    Public(LiteralName),
    Private(String),
}

#[derive(Default)]
pub(super) struct PrivateNames {
    declarations: BTreeMap<String, (bool, u8)>,
    uses: BTreeSet<String>,
}

impl PrivateNames {
    fn declare(&mut self, name: &str, is_static: bool, kind: MethodKind) -> Parsed<()> {
        if name == "#constructor" {
            return Err(ClassSyntax);
        }
        let mask = match kind {
            MethodKind::Getter => 1,
            MethodKind::Setter => 2,
            MethodKind::Ordinary => 3,
        };
        let (previous_static, previous) = self
            .declarations
            .entry(name.to_owned())
            .or_insert((is_static, 0));
        if *previous_static != is_static || *previous & mask != 0 {
            return Err(ClassSyntax);
        }
        *previous |= mask;
        Ok(())
    }
}

enum ClassElement {
    Method {
        key: ClassKey,
        is_static: bool,
        function: u32,
    },
    Field {
        key: ClassKey,
        is_static: bool,
        initializer: Option<u32>,
    },
    StaticBlock(u32),
}

impl ClassDefinition {
    pub(super) fn infer_name(&mut self, name: ClassName) {
        if self.binding.is_none() {
            self.name = name;
        }
    }
}

fn is_property_name(token: &Token) -> bool {
    matches!(
        token,
        Token::Name(..)
            | Token::PrivateName(_)
            | Token::String(_)
            | Token::BigInt(_)
            | Token::Number(_)
            | Token::Punct("[")
    )
}

fn class_error(error: super::CompileError) -> super::CompileError {
    match error {
        Syntax | ObjectMethodSyntax | ArrowSyntax | BindingSyntax | GeneratorSyntax => ClassSyntax,
        _ => error,
    }
}

impl Parser<'_> {
    pub(super) fn class_binding(&mut self) -> Parsed<String> {
        match self.next() {
            Token::Name(name, _)
                if strict_binding_name(
                    &name,
                    self.await_allowed || self.formal_await_forbidden,
                ) =>
            {
                Ok(name)
            }
            _ => Err(ClassSyntax),
        }
    }

    pub(super) fn class_definition(&mut self, binding: Option<String>) -> Parsed<Expr> {
        let derived = self.eat("extends");
        if derived && !self.profile.supports_derived_classes() {
            return Err(Unsupported);
        }
        // Reserve the constructor before heritage and member expressions.
        let role = if derived {
            ClassRole::DefaultDerivedConstructor
        } else {
            ClassRole::DefaultConstructor
        };
        let constructor = self.reserve_function(Some(role));
        let heritage = if derived {
            let expression = self.nested(Self::prefix).map_err(class_error)?;
            if !expression.grouped
                && matches!(
                    expression.form,
                    Form::Unary(..)
                        | Form::Update(..)
                        | Form::Await(..)
                        | Form::Delete(..)
                        | Form::DeleteValue(..)
                        | Form::SuperDelete(..)
                        | Form::DeleteChain(..)
                )
            {
                return Err(ClassSyntax);
            }
            Some(Box::new(
                self.suffix(expression, true).map_err(class_error)?,
            ))
        } else {
            None
        };
        self.expect("{").map_err(class_error)?;

        self.functions[(constructor - 1) as usize].ops = vec![
            Op::InstantiateBody(Vec::new(), Vec::new(), Vec::new()),
            Op::Undefined,
            Op::ReturnFunction,
        ];
        self.private_names.push(PrivateNames::default());
        let mut explicit_constructor = false;
        let mut members = Vec::new();
        let mut depth = heritage.as_ref().map_or(0, |expression| expression.depth);
        while !self.eat("}") {
            if self.eat(";") {
                continue;
            }
            let is_static = self.class_static()?;
            if is_static && self.eat("{") {
                let body = self
                    .nested(|parser| parser.class_element_body(ClassRole::StaticBlock))
                    .map_err(class_error)?;
                members.push(ClassElement::StaticBlock(body));
                continue;
            }
            let (method, flavor, async_generator) = self.class_method_prefix();
            let key = self.class_name()?;
            if !self.eat("(") {
                // Lazy lexical errors at the class element boundary retain
                // their classification, including unsupported source syntax.
                if let Token::LexicalError(error) = self.token() {
                    return Err(error.clone());
                }
                if !async_generator
                    && method == MethodKind::Ordinary
                    && flavor == FunctionFlavor::Ordinary
                    && (self.is("=")
                        || self.is(";")
                        || self.is("}")
                        || self.tokens[self.offset].line_break
                            && (is_property_name(self.token()) || self.is("*")))
                {
                    if !self.profile.supports_public_class_elements() {
                        return Err(Unsupported);
                    }
                    match &key {
                        ClassKey::Public(LiteralName::Static(name)) => {
                            if name.iter().copied().eq("constructor".encode_utf16())
                                || is_static && name.iter().copied().eq("prototype".encode_utf16())
                            {
                                return Err(ClassSyntax);
                            }
                        }
                        ClassKey::Public(LiteralName::Computed(key)) => {
                            depth = depth.max(key.depth)
                        }
                        ClassKey::Private(name) => {
                            self.declare_private_name(name, is_static, MethodKind::Ordinary)?;
                        }
                    }
                    let initializer = if self.eat("=") {
                        Some(
                            self.nested(|parser| {
                                parser.class_element_body(ClassRole::FieldInitializer)
                            })
                            .map_err(class_error)?,
                        )
                    } else {
                        None
                    };
                    self.semicolon().map_err(class_error)?;
                    members.push(ClassElement::Field {
                        key,
                        is_static,
                        initializer,
                    });
                    continue;
                }
                return Err(ClassSyntax);
            }
            let is_constructor = match &key {
                ClassKey::Public(LiteralName::Static(name)) => {
                    if is_static && name.iter().copied().eq("prototype".encode_utf16()) {
                        return Err(ClassSyntax);
                    }
                    !is_static && name.iter().copied().eq("constructor".encode_utf16())
                }
                ClassKey::Public(LiteralName::Computed(key)) => {
                    depth = depth.max(key.depth);
                    false
                }
                ClassKey::Private(name) => {
                    self.declare_private_name(name, is_static, method)?;
                    false
                }
            };
            if is_constructor {
                if explicit_constructor
                    || method != MethodKind::Ordinary
                    || flavor != FunctionFlavor::Ordinary
                {
                    return Err(ClassSyntax);
                }
                explicit_constructor = true;
            }
            let flavor = if async_generator {
                if !self.profile.supports_async_generators() {
                    if !matches!(key, ClassKey::Private(_)) {
                        return Err(Unsupported);
                    }
                    self.unsupported_pattern = true;
                }
                FunctionFlavor::AsyncGenerator
            } else {
                flavor
            };
            let function = self
                .nested(|parser| {
                    parser.method_definition(method, flavor, is_constructor.then_some(constructor))
                })
                .map_err(class_error)?;
            if !is_constructor {
                self.functions[(function - 1) as usize].class_role = Some(ClassRole::Member);
                members.push(ClassElement::Method {
                    key,
                    is_static,
                    function,
                });
            }
        }
        let private_names = self.private_names.pop().expect("class body scope");
        let unresolved = private_names
            .uses
            .into_iter()
            .filter(|name| !private_names.declarations.contains_key(name));
        if let Some(enclosing) = self.private_names.last_mut() {
            enclosing.uses.extend(unresolved);
        } else if unresolved.into_iter().next().is_some() {
            return Err(ClassSyntax);
        }
        Expr::new(
            Form::Class(ClassDefinition {
                binding,
                name: ClassName::Binding,
                constructor,
                members,
                heritage,
            }),
            depth,
        )
    }

    fn declare_private_name(
        &mut self,
        name: &str,
        is_static: bool,
        kind: MethodKind,
    ) -> Parsed<()> {
        self.private_names
            .last_mut()
            .expect("class body scope")
            .declare(name, is_static, kind)
    }

    pub(super) fn private_name_use(&mut self, name: String) -> Parsed<Vec<u16>> {
        let scope = self.private_names.last_mut().ok_or(ClassSyntax)?;
        let units = name.encode_utf16().collect();
        scope.uses.insert(name);
        Ok(units)
    }

    fn class_static(&mut self) -> Parsed<bool> {
        // Escapes are legal in property names, but do not introduce a modifier.
        // Leave such a token for the ordinary name and field boundary check.
        let Token::Name(name, false) = self.token() else {
            return Ok(false);
        };
        if name != "static" {
            return Ok(false);
        }
        let next = &self.tokens[self.offset + 1].token;
        if !is_property_name(next) && !matches!(next, Token::Punct("*" | "{")) {
            return Ok(false);
        }
        if matches!(next, Token::Punct("{")) && !self.profile.supports_public_class_elements() {
            return Err(Unsupported);
        }
        self.next();
        Ok(true)
    }

    fn class_method_prefix(&mut self) -> (MethodKind, FunctionFlavor, bool) {
        if self.eat("*") {
            return (MethodKind::Ordinary, FunctionFlavor::Generator, false);
        }
        if let Token::Name(name, false) = self.token() {
            // Finish inspecting the fixed lookahead before the computed-name
            // production extends the token buffer.
            let next = &self.tokens[self.offset + 1];
            let next_same_line = !next.line_break;
            let async_name =
                is_property_name(&next.token) || matches!(next.token, Token::Punct("*"));
            let accessor_name = is_property_name(&next.token);
            let name = name.clone();
            let accessor = accessor_name
                && (!self.profile.supports_public_class_elements()
                    || next_same_line
                    || self.class_method_after_name(self.offset + 1));
            let prefix = match name.as_str() {
                "get" if accessor => Some((MethodKind::Getter, FunctionFlavor::Ordinary)),
                "set" if accessor => Some((MethodKind::Setter, FunctionFlavor::Ordinary)),
                "async" if next_same_line && async_name => {
                    Some((MethodKind::Ordinary, FunctionFlavor::Async))
                }
                _ => None,
            };
            if let Some((method, flavor)) = prefix {
                self.next();
                let async_generator = flavor == FunctionFlavor::Async && self.eat("*");
                return (method, flavor, async_generator);
            }
        }
        (MethodKind::Ordinary, FunctionFlavor::Ordinary, false)
    }

    // A line break only ends a field if it cannot continue as an accessor.
    fn class_method_after_name(&mut self, start: usize) -> bool {
        if self.regexp_source.is_some() && matches!(self.tokens[start].token, Token::Punct("[")) {
            return self
                .delimiter_lookahead(start, Probe::ComputedName)
                .is_some_and(|end| end.punct == Some("("));
        }
        if !matches!(self.tokens[start].token, Token::Punct("[")) {
            return matches!(self.tokens[start + 1].token, Token::Punct("("));
        }
        let mut depth = 0;
        for (offset, lexeme) in self.tokens.iter().enumerate().skip(start) {
            match lexeme.token {
                Token::Punct("[") => depth += 1,
                Token::Punct("]") => {
                    depth -= 1;
                    if depth == 0 {
                        return matches!(self.tokens[offset + 1].token, Token::Punct("("));
                    }
                }
                _ => {}
            }
        }
        false
    }

    fn class_element_body(&mut self, role: ClassRole) -> Parsed<u32> {
        use std::mem;

        let entry = self.reserve_function(Some(role));
        let is_block = role == ClassRole::StaticBlock;
        let enclosing_in = mem::replace(&mut self.in_allowed, true);
        let enclosing_for_target = mem::take(&mut self.for_target);
        let enclosing_formal_yield = mem::take(&mut self.formal_yield_forbidden);
        let enclosing_formal_await = mem::take(&mut self.formal_await_forbidden);
        let enclosing_static_await = mem::replace(&mut self.static_await_forbidden, is_block);
        let enclosing_arguments = mem::replace(&mut self.class_arguments_forbidden, true);
        let enclosing_target = mem::replace(&mut self.new_target_allowed, true);
        let enclosing_super = mem::replace(&mut self.super_allowed, true);
        let enclosing_derived = mem::take(&mut self.derived_receiver);
        let enclosing_home = mem::replace(&mut self.synthetic_home, true);
        let enclosing_ops = mem::take(&mut self.ops);
        let enclosing_protected = mem::take(&mut self.protected);

        if is_block {
            let enclosing_vars = mem::take(&mut self.vars);
            let enclosing_loop = mem::take(&mut self.loop_depth);
            let enclosing_block = mem::take(&mut self.block_depth);
            let enclosing_break = self.break_depth.take();
            let enclosing_function_depth = mem::take(&mut self.function_depth);
            let enclosing_yield = mem::take(&mut self.yield_allowed);
            let enclosing_await = mem::replace(&mut self.await_allowed, true);

            let parsed = self.statement_list(Scope::StaticBlock);
            let suspends = self.ops.iter().any(class_element_suspends);

            self.vars = enclosing_vars;
            self.loop_depth = enclosing_loop;
            self.block_depth = enclosing_block;
            self.break_depth = enclosing_break;
            self.function_depth = enclosing_function_depth;
            self.yield_allowed = enclosing_yield;
            self.await_allowed = enclosing_await;
            parsed?;
            if suspends {
                return Err(ClassSyntax);
            }
            self.ops.push(Op::Undefined);
        } else {
            let body = self.enter_scope(Vec::new());
            let Op::EnterScope(bindings) = &mut self.ops[body] else {
                unreachable!()
            };
            self.ops[body] = Op::InstantiateBody(mem::take(bindings), Vec::new(), Vec::new());
            // Class field initializers have their own [-Yield, -Await] grammar.
            let enclosing_yield = self.yield_allowed;
            let enclosing_await = self.await_allowed;
            let enclosing_async_generator = self.in_async_generator();
            if enclosing_async_generator {
                self.yield_allowed = false;
                self.await_allowed = false;
            }
            let expression = self.expression_with_in(2);
            let mut expression = if enclosing_async_generator {
                expression.map_err(class_error)?
            } else {
                expression?
            };
            match &mut expression.form {
                Form::Literal(Op::MakeFunction(function))
                    if !self.functions[(*function - 1) as usize].has_self_binding =>
                {
                    expression.form = Form::Literal(Op::ClassFieldMakeNamed(*function));
                }
                Form::Class(class) => class.infer_name(ClassName::FieldKey),
                _ => {}
            }
            self.lower(expression);
            self.yield_allowed = enclosing_yield;
            self.await_allowed = enclosing_await;
            self.leave_scope(false);
            self.unsupported_field_suspension |= self.ops.iter().any(class_element_suspends);
        }
        self.ops.push(Op::ReturnFunction);
        self.finish_protected(entry as usize);
        self.functions[(entry - 1) as usize].ops = mem::replace(&mut self.ops, enclosing_ops);
        self.protected = enclosing_protected;
        self.synthetic_home = enclosing_home;
        self.derived_receiver = enclosing_derived;
        self.super_allowed = enclosing_super;
        self.new_target_allowed = enclosing_target;
        self.class_arguments_forbidden = enclosing_arguments;
        self.static_await_forbidden = enclosing_static_await;
        self.formal_await_forbidden = enclosing_formal_await;
        self.formal_yield_forbidden = enclosing_formal_yield;
        self.for_target = enclosing_for_target;
        self.in_allowed = enclosing_in;
        Ok(entry)
    }

    fn class_name(&mut self) -> Parsed<ClassKey> {
        Ok(ClassKey::Public(match self.next() {
            Token::PrivateName(name) => return Ok(ClassKey::Private(name)),
            Token::LexicalError(error) => return Err(error),
            Token::Name(name, _) => LiteralName::Static(name.encode_utf16().collect()),
            Token::String(name) => LiteralName::Static(name),
            Token::BigInt(literal) => LiteralName::Static(self.bigint_name(&literal)?),
            Token::Number(number) => LiteralName::Static(
                crate::number::decimal(number, self.profile)
                    .encode_utf16()
                    .collect(),
            ),
            Token::Punct("[") => {
                let expression = self.expression_with_in(2).map_err(class_error)?;
                self.expect("]").map_err(class_error)?;
                LiteralName::Computed(expression)
            }
            _ => return Err(ClassSyntax),
        }))
    }

    pub(super) fn lower_class(&mut self, class: ClassDefinition) {
        let begin = if let Some(heritage) = class.heritage {
            let begin = self.jump(Op::DerivedClassBegin {
                end: 0,
                constructor: class.constructor,
                binding: class.binding,
                name: class.name,
                heritage: 0,
            });
            self.lower(*heritage);
            self.keep_private_finish_sequential(begin);
            let commit = self.ops.len() as u32;
            let Op::DerivedClassBegin { heritage, .. } = &mut self.ops[begin] else {
                unreachable!()
            };
            *heritage = commit;
            self.ops.push(Op::DerivedClassHeritage);
            begin
        } else {
            self.jump(Op::ClassBegin {
                end: 0,
                constructor: class.constructor,
                binding: class.binding,
                name: class.name,
            })
        };
        for member in class.members {
            let op = match member {
                ClassElement::Method {
                    key,
                    is_static,
                    function,
                } => match key {
                    ClassKey::Public(key) => Op::ClassMethod {
                        function,
                        is_static,
                        key: self.lower_class_key(key),
                    },
                    ClassKey::Private(name) => Op::ClassPrivateMethod {
                        function,
                        is_static,
                        name: name.encode_utf16().collect(),
                    },
                },
                ClassElement::Field {
                    key,
                    is_static,
                    initializer,
                } => match key {
                    ClassKey::Public(key) => Op::ClassField {
                        initializer,
                        is_static,
                        key: self.lower_class_key(key),
                    },
                    ClassKey::Private(name) => Op::ClassPrivateField {
                        initializer,
                        is_static,
                        name: name.encode_utf16().collect(),
                    },
                },
                ClassElement::StaticBlock(body) => Op::ClassStaticBlock(body),
            };
            self.ops.push(op);
        }
        self.patch(begin);
        self.ops.push(Op::ClassEnd);
    }

    fn lower_class_key(&mut self, key: LiteralName) -> Option<Vec<u16>> {
        match key {
            LiteralName::Static(key) => Some(key),
            LiteralName::Computed(key) => {
                self.lower(key);
                self.ops.push(Op::ClassKey);
                None
            }
        }
    }
}

fn class_element_suspends(op: &Op) -> bool {
    matches!(op, Op::Await | Op::Yield | Op::YieldDelegate)
}

#[cfg(test)]
mod tests {
    use crate::compiler::{lexer::Lexer, CompileError, Function, Protection, ScriptProfile};

    use super::*;

    fn parse(source: &str) -> Parsed<(Vec<Op>, Vec<Function>, Vec<Protection>)> {
        Parser::new(
            Lexer::new(source).tokenize(true)?,
            ScriptProfile::PublicClassElements,
        )
        .script()
    }

    #[test]
    fn field_and_block_roles_have_separate_bodies() {
        let (ops, functions, _) = parse("(class { x = this; static {} });").unwrap();
        assert_eq!(functions.len(), 3);
        assert_eq!(functions[1].class_role, Some(ClassRole::FieldInitializer));
        assert_eq!(functions[2].class_role, Some(ClassRole::StaticBlock));
        assert_eq!(
            functions[1].ops,
            [
                Op::InstantiateBody(Vec::new(), Vec::new(), Vec::new()),
                Op::This,
                Op::ReturnFunction,
            ]
        );
        assert_eq!(
            functions[2].ops,
            [
                Op::InstantiateBody(Vec::new(), Vec::new(), Vec::new()),
                Op::Undefined,
                Op::ReturnFunction,
            ]
        );
        assert!(matches!(
            &ops[2..5],
            [
                Op::ClassField { initializer: Some(2), is_static: false, key: Some(key) },
                Op::ClassStaticBlock(3),
                Op::ClassEnd,
            ] if key == &[u16::from(b'x')]
        ));

        let (_, functions, _) =
            parse("class C { static { later(); var x; function later() {} let y = 2; } }").unwrap();
        assert!(matches!(
            &functions[1].ops[0],
            Op::InstantiateBody(bindings, functions, vars)
                if bindings[0].name == "y" && functions == &[("later".to_owned(), 3)]
                    && vars == &["x"]
        ));
    }

    #[test]
    fn class_element_names_and_asi() {
        for source in [
            "class C { static; static = 1; static() {} static {} }",
            "class C { get\n x = 1\n set\n ['f'] = 2\n async\n f() {} }",
            "class C { get\n ['f']() {} set\n f(value) {} }",
            "class C { prototype; static constructor() {} static ['prototype']; ['constructor']; }",
            "class C { static arguments; x = ({arguments: 2}).arguments; }",
            "class C { static { ({await: 1}).await; function f() { let await; } const g = () => { let await; }; } }",
            r"class C { st\u0061tic; g\u0065t; s\u0065t; as\u0079nc; }",
        ] {
            assert!(parse(source).is_ok(), "{source}");
        }
        for source in [
            "class C { x y }",
            "class C { constructor; }",
            "class C { static constructor; }",
            "class C { static 'prototype' = 3; }",
            r"class C { constr\u0075ctor; }",
            "class C { static { let x; let x; } }",
            "class C { static { const x = 1; if (false) var x; } }",
            "class C { static { throw 0; let x; function x() {} } }",
        ] {
            assert!(matches!(parse(source), Err(ClassSyntax)), "{source}");
        }
    }

    #[test]
    fn synthetic_body_lexical_contexts() {
        assert!(matches!(
            parse("outer: while (0) { class C { static { break outer; } } }"),
            Err(CompileError::ForInSyntax { .. })
        ));
        for source in [
            "function f() { return class { [arguments[0]] = function(x = arguments[0]) { return arguments; }; }; }",
            "class C { x = class { constructor() { arguments; } [3](x = arguments[0]) {} }; }",
            "class C { x = { ['m']() { arguments; } }; }",
            "class C { x = async function() { await 1; }; y = function*() { yield 1; }; }",
            "class C { static { const f = async () => await 1; loop: while(0) { break loop; } } }",
        ] {
            assert!(parse(source).is_ok(), "{source}");
        }
        for source in [
            "class C { x = arguments; }",
            "class C { x = () => ({arguments}); }",
            "class C { x = (y = arguments) => y; }",
            "class C { x = class { [arguments[0]]() {} }; }",
            "class C { x = class extends (arguments[0]) {}; }",
            "class C { static { if (false) arguments; } }",
            "function f() { class C { static { if (false) return; } } }",
            "while (0) { class C { static { continue; } } }",
            "class B {} class C extends B { constructor() { class D { x = () => super(); } super(); } }",
            "class D { static { class E { [super()]() {} } } }",
            "class C { static { let await; } }",
            "class C { static { await 1; } }",
            "class C { static { if (false) for await (const x of xs) {} } }",
        ] {
            assert!(matches!(parse(source), Err(ClassSyntax)), "{source}");
        }
    }

    #[test]
    fn inherited_key_grammar_and_field_suspension_classification() {
        for source in [
            "let await = 17; class C { x = await; }",
            "async function f() { return class { [await 1] = () => await; }; }",
            "function* f() { return class { [yield 1] = function* () { yield 2; }; }; }",
        ] {
            assert!(parse(source).is_ok(), "{source}");
        }
        for source in [
            "async function f() { class C { x = await 1; } }",
            "async function f() { class C { x = false && await 1; } }",
            "async function f() { class C { x = class extends (await B) {}; } }",
            "async function f() { class C { x = class { [await 1]; }; } }",
            "function* f() { class C { x = yield 1; } }",
        ] {
            assert!(matches!(parse(source), Err(Unsupported)), "{source}");
        }
        for source in [
            "async function f() { class C { x = await; } }",
            "async function f() { class C { x = await 1 y; } }",
            "async function f() { class C { x = await 1; static { let x; let x; } } }",
        ] {
            assert!(matches!(parse(source), Err(ClassSyntax)), "{source}");
        }
        for source in ["class C { #x; }", "class C { async * f() {} }"] {
            assert!(
                matches!(parse(source), Err(CompileError::Unsupported)),
                "{source}"
            );
        }
    }

    #[test]
    fn field_named_evaluation_and_synthetic_home_metadata() {
        let (_, functions, _) = parse(
            "class C { a = ((() => () => super.x)); b = (() => new.target);
                       c = (function named() {}); d = (class {}); e = (class Named {});
                       f = (0, () => 1); }",
        )
        .unwrap();
        let field_bodies = functions
            .iter()
            .filter(|function| function.class_role == Some(ClassRole::FieldInitializer))
            .collect::<Vec<_>>();
        let Op::ClassFieldMakeNamed(outer) = field_bodies[0].ops[1] else {
            panic!("expected field naming");
        };
        let outer = &functions[(outer - 1) as usize];
        assert!(outer.inherits_home);
        let Op::MakeFunction(inner) = outer.ops[1] else {
            panic!("expected nested arrow");
        };
        assert!(functions[(inner - 1) as usize].inherits_home);
        let Op::ClassFieldMakeNamed(target) = field_bodies[1].ops[1] else {
            panic!("expected field naming");
        };
        let target = &functions[(target - 1) as usize];
        assert!(target.captures_new_target);
        assert!(!target.inherits_home);
        assert!(matches!(field_bodies[2].ops[1], Op::MakeFunction(_)));
        assert!(matches!(
            field_bodies[3].ops[1],
            Op::ClassBegin {
                name: ClassName::FieldKey,
                ..
            }
        ));
        assert!(matches!(
            field_bodies[4].ops[1],
            Op::ClassBegin {
                name: ClassName::Binding,
                ..
            }
        ));
        assert!(!field_bodies[5]
            .ops
            .iter()
            .any(|op| matches!(op, Op::ClassFieldMakeNamed(_))));
    }
}
