use super::{
    strict_binding_name, ClassName, ClassRole, ClassSyntax,
    CompileError::{ArrowSyntax, BindingSyntax, GeneratorSyntax, ObjectMethodSyntax},
    Expr, Form, FunctionFlavor, LiteralName, MethodKind, Op, Parsed, Parser, Syntax, Token,
    Unsupported,
};

pub(super) struct ClassDefinition {
    pub(super) binding: Option<String>,
    name: ClassName,
    constructor: u32,
    members: Vec<ClassMember>,
    heritage: Option<Box<Expr>>,
}

struct ClassMember {
    key: LiteralName,
    is_static: bool,
    function: u32,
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
        Token::Name(..) | Token::String(_) | Token::Number(_) | Token::Punct("[")
    )
}

fn class_error(error: super::CompileError) -> super::CompileError {
    match error {
        Syntax | ObjectMethodSyntax | ArrowSyntax | BindingSyntax | GeneratorSyntax => ClassSyntax,
        _ => error,
    }
}

impl Parser {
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
        let mut explicit_constructor = false;
        let mut members = Vec::new();
        let mut depth = heritage.as_ref().map_or(0, |expression| expression.depth);
        while !self.eat("}") {
            if self.eat(";") {
                continue;
            }
            let is_static = self.class_static()?;
            let (method, flavor, async_generator) = self.class_method_prefix();
            let key = self.class_name()?;
            if !self.eat("(") {
                if !async_generator
                    && method == MethodKind::Ordinary
                    && flavor == FunctionFlavor::Ordinary
                    && (self.is("=")
                        || self.is(";")
                        || self.is("}")
                        || self.tokens[self.offset].line_break
                            && (is_property_name(self.token()) || self.is("*")))
                {
                    return Err(Unsupported);
                }
                return Err(ClassSyntax);
            }
            let is_constructor = match &key {
                LiteralName::Static(name) => {
                    if is_static && name.iter().copied().eq("prototype".encode_utf16()) {
                        return Err(ClassSyntax);
                    }
                    !is_static && name.iter().copied().eq("constructor".encode_utf16())
                }
                LiteralName::Computed(key) => {
                    depth = depth.max(key.depth);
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
            if async_generator {
                return Err(Unsupported);
            }
            let function = self
                .nested(|parser| {
                    parser.method_definition(method, flavor, is_constructor.then_some(constructor))
                })
                .map_err(class_error)?;
            if !is_constructor {
                self.functions[(function - 1) as usize].class_role = Some(ClassRole::Member);
                members.push(ClassMember {
                    key,
                    is_static,
                    function,
                });
            }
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
        if matches!(next, Token::Punct("{")) {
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
            let next = &self.tokens[self.offset + 1];
            let prefix = match name.as_str() {
                "get" if is_property_name(&next.token) => {
                    Some((MethodKind::Getter, FunctionFlavor::Ordinary))
                }
                "set" if is_property_name(&next.token) => {
                    Some((MethodKind::Setter, FunctionFlavor::Ordinary))
                }
                "async"
                    if !next.line_break
                        && (is_property_name(&next.token)
                            || matches!(next.token, Token::Punct("*"))) =>
                {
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

    fn class_name(&mut self) -> Parsed<LiteralName> {
        Ok(match self.next() {
            Token::Name(name, _) => LiteralName::Static(name.encode_utf16().collect()),
            Token::String(name) => LiteralName::Static(name),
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
        })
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
        for ClassMember {
            key,
            is_static,
            function,
        } in class.members
        {
            let key = match key {
                LiteralName::Static(key) => Some(key),
                LiteralName::Computed(key) => {
                    self.lower(key);
                    self.ops.push(Op::ClassKey);
                    None
                }
            };
            self.ops.push(Op::ClassMethod {
                function,
                is_static,
                key,
            });
        }
        self.patch(begin);
        self.ops.push(Op::ClassEnd);
    }
}
