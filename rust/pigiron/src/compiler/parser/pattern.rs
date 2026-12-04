use super::{
    strict_binding_name, Expr, FunctionFlavor, FunctionKind, Lexeme, Parsed, Parser, Probe, Token,
};
use super::{
    ArrowSyntax, Binary, BindingMode, BindingSyntax, BitwiseSyntax, CoalescingSyntax,
    ExponentiationSyntax, Form, FormalLayout, GeneratorSyntax, MethodKind, ObjectMethodSyntax, Op,
    SourceLimit, Syntax, TemplateSyntax,
};
use crate::compiler::PatternAssignmentReference;
use std::collections::BTreeSet;

const MAX_FORMALS: usize = 1024;

pub(super) enum Pattern {
    Name(String),
    AssignmentTarget(Box<Expr>),
    GroupedAssignmentName(String),
    Object(Vec<Property>, Option<Box<Pattern>>),
    Array(Vec<Option<Element>>, Option<Box<Pattern>>),
}

pub(super) struct Element {
    pub(super) pattern: Pattern,
    pub(super) initializer: Option<Expr>,
}

pub(super) enum PropertyName {
    String(Vec<u16>),
    Number(f64),
    Computed(Expr),
}

pub(super) struct Property {
    pub(super) key: PropertyName,
    pub(super) element: Element,
}

pub(super) struct Formals {
    pub(super) fixed: Vec<Element>,
    pub(super) rest: Option<Pattern>,
    pub(super) bound_names: Vec<String>,
    pub(super) contains_expression: bool,
    pub(super) expected_argument_count: usize,
    pub(super) simple: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PatternLoop {
    Of,
    In,
    AwaitOf,
}

#[derive(Clone, Copy)]
enum BindingOrigin {
    Ordinary,
    Arrow,
    Method,
}

impl Pattern {
    pub(super) fn depth(&self) -> usize {
        match self {
            Self::Name(_) | Self::GroupedAssignmentName(_) => 0,
            Self::AssignmentTarget(target) => target.depth,
            Self::Object(properties, rest) => properties
                .iter()
                .map(|property| {
                    let key = match &property.key {
                        PropertyName::Computed(key) => key.depth,
                        _ => 0,
                    };
                    key.max(property.element.depth())
                })
                .chain(rest.iter().map(|rest| rest.depth()))
                .max()
                .unwrap_or(0),
            Self::Array(elements, rest) => elements
                .iter()
                .flatten()
                .map(Element::depth)
                .chain(rest.iter().map(|rest| rest.depth()))
                .max()
                .unwrap_or(0),
        }
    }

    pub(super) fn bound_names(&self) -> Vec<String> {
        let mut names = Vec::new();
        self.append_names(&mut names);
        names
    }

    fn append_names(&self, names: &mut Vec<String>) {
        match self {
            Self::Name(name) => names.push(name.clone()),
            Self::AssignmentTarget(_) | Self::GroupedAssignmentName(_) => {}
            Self::Object(properties, rest) => {
                for property in properties {
                    property.element.pattern.append_names(names);
                }
                if let Some(rest) = rest {
                    rest.append_names(names);
                }
            }
            Self::Array(elements, rest) => {
                for element in elements.iter().flatten() {
                    element.pattern.append_names(names);
                }
                if let Some(rest) = rest {
                    rest.append_names(names);
                }
            }
        }
    }

    fn contains_expression(&self) -> bool {
        match self {
            Self::Name(_) => false,
            Self::AssignmentTarget(_) | Self::GroupedAssignmentName(_) => true,
            Self::Object(properties, rest) => {
                properties.iter().any(|property| {
                    matches!(property.key, PropertyName::Computed(_))
                        || property.element.contains_expression()
                }) || rest.as_deref().is_some_and(Self::contains_expression)
            }
            Self::Array(elements, rest) => {
                elements.iter().flatten().any(Element::contains_expression)
                    || rest.as_deref().is_some_and(Self::contains_expression)
            }
        }
    }
}

impl Element {
    fn depth(&self) -> usize {
        self.pattern
            .depth()
            .max(self.initializer.as_ref().map_or(0, |expr| expr.depth))
    }

    fn contains_expression(&self) -> bool {
        self.initializer.is_some() || self.pattern.contains_expression()
    }
}

impl Parser<'_> {
    pub(super) fn starts_binding_pattern(&self) -> bool {
        self.profile.has_patterns() && matches!(self.token(), Token::Punct("[" | "{"))
    }

    pub(super) fn pattern_loop(&mut self) -> Option<PatternLoop> {
        if !self.profile.has_patterns() {
            return None;
        }
        self.pattern_delimiter_for(self.offset + 1, Probe::Binding)
    }

    pub(super) fn pattern_delimiter(&mut self, start: usize) -> Option<PatternLoop> {
        self.pattern_delimiter_for(start, Probe::Assignment)
    }

    fn pattern_delimiter_for(&mut self, start: usize, kind: Probe) -> Option<PatternLoop> {
        if self.regexp_source.is_some() {
            if !matches!(self.tokens.get(start)?.token, Token::Punct("[" | "{")) {
                return None;
            }
            return self.delimiter_lookahead(start, kind)?.loop_delimiter;
        }
        match &self.tokens.get(self.cover_pattern_end(start)? + 1)?.token {
            Token::Name(name, false) if name == "of" => Some(PatternLoop::Of),
            Token::Name(name, false) if name == "in" => Some(PatternLoop::In),
            _ => None,
        }
    }

    pub(super) fn starts_assignment_pattern(&mut self) -> bool {
        if self.regexp_source.is_some() {
            return matches!(self.token(), Token::Punct("[" | "{"))
                && self
                    .delimiter_lookahead(self.offset, Probe::Assignment)
                    .is_some_and(|end| end.punct == Some("="));
        }
        self.cover_pattern_end(self.offset)
            .and_then(|end| self.tokens.get(end + 1))
            .is_some_and(|token| matches!(token.token, Token::Punct("=")))
    }

    fn cover_pattern_end(&self, start: usize) -> Option<usize> {
        let Lexeme {
            token: Token::Punct("[" | "{"),
            ..
        } = self.tokens.get(start)?
        else {
            return None;
        };
        // Select a cover grammar path. The selected parser still validates the
        // full pattern, including matched delimiters and nested expressions.
        let mut depth = 0;
        for (offset, lexeme) in self.tokens[start..].iter().enumerate() {
            match lexeme.token {
                Token::Punct("[" | "{" | "(") => depth += 1,
                Token::Punct("]" | "}" | ")") => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(start + offset);
                    }
                }
                _ => (),
            }
        }
        None
    }

    // Refine the unparenthesized object or array cover form. Earlier profiles
    // use this only to distinguish a valid but unsupported assignment pattern.
    pub(super) fn assignment_pattern(
        &mut self,
        invalid_target: &mut Option<(usize, usize)>,
    ) -> Parsed<Pattern> {
        self.nested(|parser| {
            if parser.eat("{") {
                parser.object_assignment(invalid_target)
            } else {
                parser.expect("[")?;
                parser.array_assignment(invalid_target)
            }
        })
    }

    fn object_assignment(
        &mut self,
        invalid_target: &mut Option<(usize, usize)>,
    ) -> Parsed<Pattern> {
        let mut properties = Vec::new();
        let mut rest = None;
        while !self.eat("}") {
            if self.eat("...") {
                if self.profile.supports_assignment_patterns()
                    && self.starts_nested_assignment_pattern()
                {
                    return Err(self.assignment_pattern_syntax());
                }
                rest = Some(Box::new(self.assignment_reference(invalid_target)?));
                self.expect_assignment_boundary("}")?;
                break;
            }
            let start = self.offset;
            let (key, shorthand) = self.pattern_property_name()?;
            let pattern = if self.eat(":") {
                self.assignment_element_target(invalid_target)?
            } else if let Some(name) = shorthand {
                if !self.assignment_identifier(&name) {
                    invalid_target.get_or_insert((start, self.offset));
                }
                Pattern::Name(name)
            } else {
                return Err(self.assignment_pattern_syntax());
            };
            let element = self.binding_element(pattern)?;
            properties.push(Property { key, element });
            if !self.eat(",") {
                self.expect_assignment_boundary("}")?;
                break;
            }
        }
        Ok(Pattern::Object(properties, rest))
    }

    fn array_assignment(&mut self, invalid_target: &mut Option<(usize, usize)>) -> Parsed<Pattern> {
        let mut elements = Vec::new();
        let mut rest = None;
        while !self.eat("]") {
            if self.eat(",") {
                elements.push(None);
                continue;
            }
            if self.eat("...") {
                rest = Some(Box::new(self.assignment_element_target(invalid_target)?));
                self.expect_assignment_boundary("]")?;
                break;
            }
            let pattern = self.assignment_element_target(invalid_target)?;
            elements.push(Some(self.binding_element(pattern)?));
            if !self.eat(",") {
                self.expect_assignment_boundary("]")?;
                break;
            }
        }
        Ok(Pattern::Array(elements, rest))
    }

    fn assignment_element_target(
        &mut self,
        invalid_target: &mut Option<(usize, usize)>,
    ) -> Parsed<Pattern> {
        if self.starts_nested_assignment_pattern() {
            self.assignment_pattern(invalid_target)
        } else {
            self.assignment_reference(invalid_target)
        }
    }

    fn starts_nested_assignment_pattern(&mut self) -> bool {
        if self.regexp_source.is_some() {
            return matches!(self.token(), Token::Punct("[" | "{"))
                && !self
                    .delimiter_lookahead(self.offset, Probe::Assignment)
                    .is_some_and(|end| matches!(end.punct, Some("." | "?." | "[" | "(" | "`")));
        }
        matches!(self.token(), Token::Punct("[" | "{"))
            && !self
                .cover_pattern_end(self.offset)
                .and_then(|end| self.tokens.get(end + 1))
                .is_some_and(|next| {
                    matches!(
                        next.token,
                        Token::Punct("." | "?." | "[" | "(") | Token::TemplateStart(_)
                    )
                })
    }

    fn assignment_identifier(&self, name: &str) -> bool {
        strict_binding_name(name, self.await_allowed)
            && !(self.profile.supports_assignment_patterns()
                && name == "await"
                && (self.static_await_forbidden || self.formal_await_forbidden))
    }

    pub(super) fn assignment_pattern_syntax(&self) -> super::CompileError {
        if self.profile.supports_assignment_patterns() {
            super::CompileError::AssignmentPatternSyntax
        } else {
            Syntax
        }
    }

    fn expect_assignment_boundary(&mut self, boundary: &str) -> Parsed<()> {
        self.expect(boundary)
            .map_err(|_| self.assignment_pattern_syntax())
    }

    fn assignment_reference(
        &mut self,
        invalid_target: &mut Option<(usize, usize)>,
    ) -> Parsed<Pattern> {
        let start = self.offset;
        if self.profile.supports_assignment_patterns()
            && self.await_allowed
            && matches!(self.token(), Token::Name(name, true) if name == "await")
        {
            return Err(self.assignment_pattern_syntax());
        }
        let prefix = self.nested(Self::prefix)?;
        let target = self.suffix(prefix, true)?;
        if self.profile.has_coalescing() && self.is("??") {
            return Err(CoalescingSyntax);
        }
        match target.form {
            Form::Name(name) if self.assignment_identifier(&name) => {
                return Ok(
                    if target.grouped && self.profile.supports_assignment_patterns() {
                        Pattern::GroupedAssignmentName(name)
                    } else {
                        Pattern::Name(name)
                    },
                );
            }
            Form::Member(..) | Form::PrivateMember(..) | Form::SuperMember(_) => {}
            Form::OptionalChain(..) => return Err(super::OptionalChainSyntax),
            Form::Template(..) => return Err(TemplateSyntax),
            Form::Binary(Binary::Exponentiate, ..) => return Err(ExponentiationSyntax),
            Form::Coalesce(..) => return Err(CoalescingSyntax),
            _ if target.is_bitwise_result() => return Err(BitwiseSyntax),
            _ => {
                invalid_target.get_or_insert((start, self.offset));
            }
        }
        Ok(Pattern::AssignmentTarget(Box::new(target)))
    }

    pub(super) fn binding_pattern(&mut self) -> Parsed<Pattern> {
        self.binding_pattern_with_origin(BindingOrigin::Ordinary)
    }

    fn binding_pattern_with_origin(&mut self, origin: BindingOrigin) -> Parsed<Pattern> {
        self.nested(|parser| {
            if parser.eat("{") {
                parser.object_binding(origin)
            } else if parser.eat("[") {
                parser.array_binding(origin)
            } else {
                parser.pattern_identifier(origin).map(Pattern::Name)
            }
        })
    }

    fn pattern_identifier(&mut self, origin: BindingOrigin) -> Parsed<String> {
        let Token::Name(name, _) = self.next() else {
            return Err(Syntax);
        };
        self.check_pattern_identifier(name, origin)
    }

    fn check_pattern_identifier(&self, name: String, origin: BindingOrigin) -> Parsed<String> {
        if strict_binding_name(&name, self.await_allowed) {
            Ok(name)
        } else {
            Err(match origin {
                BindingOrigin::Ordinary
                    if self.reserved_yield_identifier(&name)
                        || self.in_async_generator()
                            && (name == "await" || self.formal_await_forbidden) =>
                {
                    GeneratorSyntax
                }
                BindingOrigin::Ordinary if self.reserved_await_identifier(&name) => BindingSyntax,
                BindingOrigin::Ordinary => self.strict_binding_error(),
                BindingOrigin::Arrow => ArrowSyntax,
                BindingOrigin::Method => ObjectMethodSyntax,
            })
        }
    }

    fn binding_element(&mut self, pattern: Pattern) -> Parsed<Element> {
        let initializer = if self.eat("=") {
            Some(self.expression_with_in(2)?)
        } else {
            None
        };
        Ok(Element {
            pattern,
            initializer,
        })
    }

    fn pattern_property_name(&mut self) -> Parsed<(PropertyName, Option<String>)> {
        Ok(match self.next() {
            Token::Name(name, _) => (
                PropertyName::String(name.encode_utf16().collect()),
                Some(name),
            ),
            Token::String(units) => (PropertyName::String(units), None),
            Token::Number(value) => (PropertyName::Number(value), None),
            Token::BigInt(literal) => (PropertyName::String(self.bigint_name(&literal)?), None),
            Token::Punct("[") => {
                let expression = self.expression_with_in(2)?;
                self.expect("]")?;
                (PropertyName::Computed(expression), None)
            }
            _ => return Err(Syntax),
        })
    }

    fn object_binding(&mut self, origin: BindingOrigin) -> Parsed<Pattern> {
        let mut properties = Vec::new();
        let mut rest = None;
        while !self.eat("}") {
            if self.eat("...") {
                let name = match self.pattern_identifier(origin) {
                    Err(Syntax) if self.profile.has_object_rest_spread() => {
                        return Err(BindingSyntax);
                    }
                    result => result?,
                };
                rest = Some(Box::new(Pattern::Name(name)));
                if self.profile.has_object_rest_spread()
                    && matches!(self.token(), Token::Punct("=" | "," | "." | "[" | "?."))
                {
                    return Err(BindingSyntax);
                }
                self.expect("}")?;
                break;
            }
            let (key, shorthand) = self.pattern_property_name()?;
            let pattern = if self.eat(":") {
                self.binding_pattern_with_origin(origin)?
            } else if let Some(name) = shorthand {
                Pattern::Name(self.check_pattern_identifier(name, origin)?)
            } else {
                return Err(Syntax);
            };
            let element = self.binding_element(pattern)?;
            properties.push(Property { key, element });
            if !self.eat(",") {
                self.expect("}")?;
                break;
            }
        }
        Ok(Pattern::Object(properties, rest))
    }

    fn array_binding(&mut self, origin: BindingOrigin) -> Parsed<Pattern> {
        let mut elements = Vec::new();
        let mut rest = None;
        while !self.eat("]") {
            if self.eat(",") {
                elements.push(None);
                continue;
            }
            if self.eat("...") {
                rest = Some(Box::new(self.binding_pattern_with_origin(origin)?));
                if self.is(",") {
                    return Err(BindingSyntax);
                }
                if self.is("=") {
                    if self.formal_yield_forbidden {
                        return Err(GeneratorSyntax);
                    }
                    return Err(self.strict_declaration_error());
                }
                self.expect("]")?;
                break;
            }
            let pattern = self.binding_pattern_with_origin(origin)?;
            elements.push(Some(self.binding_element(pattern)?));
            if !self.eat(",") {
                self.expect("]")?;
                break;
            }
        }
        Ok(Pattern::Array(elements, rest))
    }

    pub(super) fn formal_parameters(
        &mut self,
        arrow: bool,
        method: Option<MethodKind>,
    ) -> Parsed<Formals> {
        let origin = if method.is_some() {
            BindingOrigin::Method
        } else if arrow {
            BindingOrigin::Arrow
        } else {
            BindingOrigin::Ordinary
        };
        let mut fixed = Vec::new();
        let mut rest = None;
        if method == Some(MethodKind::Getter) {
            if !self.eat(")") {
                return Err(ObjectMethodSyntax);
            }
        } else if method == Some(MethodKind::Setter) {
            if self.is(")") || self.is("...") {
                return Err(ObjectMethodSyntax);
            }
            let pattern = self.binding_pattern_with_origin(origin)?;
            fixed.push(self.binding_element(pattern)?);
            if self.is(",") {
                return Err(ObjectMethodSyntax);
            }
            self.expect(")")?;
        } else {
            while !self.eat(")") {
                if fixed.len() == MAX_FORMALS {
                    return Err(SourceLimit);
                }
                if self.eat("...") {
                    rest = Some(self.binding_pattern_with_origin(origin)?);
                    if matches!(self.token(), Token::Punct("," | "=")) {
                        if self.formal_yield_forbidden {
                            return Err(GeneratorSyntax);
                        }
                        if self.profile.supports_named_async_functions()
                            && self.formal_await_forbidden
                            && matches!(origin, BindingOrigin::Ordinary)
                        {
                            return Err(BindingSyntax);
                        }
                        if self.is("=") {
                            return Err(self.strict_declaration_error());
                        }
                    }
                    self.expect(")")?;
                    break;
                }
                let pattern = self.binding_pattern_with_origin(origin)?;
                fixed.push(self.binding_element(pattern)?);
                if !self.eat(",") {
                    self.expect(")")?;
                    break;
                }
            }
        }
        let mut bound_names = Vec::new();
        for element in &fixed {
            element.pattern.append_names(&mut bound_names);
        }
        if let Some(pattern) = &rest {
            pattern.append_names(&mut bound_names);
        }
        if bound_names.len() > MAX_FORMALS {
            return Err(SourceLimit);
        }
        let simple = rest.is_none()
            && fixed.iter().all(|element| {
                matches!(element.pattern, Pattern::Name(_)) && element.initializer.is_none()
            });
        let contains_expression = fixed.iter().any(Element::contains_expression)
            || rest.as_ref().is_some_and(Pattern::contains_expression);
        let expected_argument_count = fixed
            .iter()
            .take_while(|element| element.initializer.is_none())
            .count();
        Ok(Formals {
            fixed,
            rest,
            bound_names,
            contains_expression,
            expected_argument_count,
            simple,
        })
    }

    pub(super) fn pattern_declarator(
        &mut self,
        pattern: Pattern,
        mode: BindingMode,
        classic_for: bool,
    ) -> Parsed<()> {
        if !self.eat("=") {
            return Err(self.missing_initializer(classic_for));
        }
        // Only the declarator's outer initializer inherits a classic-for ~In.
        let initializer = self.expression(2)?;
        self.lower(initializer);
        self.lower_pattern(pattern, mode);
        Ok(())
    }

    pub(super) fn patterned_function(
        &mut self,
        formals: Formals,
        flavor: FunctionFlavor,
        is_arrow: bool,
        concise: bool,
        method: Option<MethodKind>,
        constructor: Option<u32>,
    ) -> Parsed<u32> {
        let mut names = BTreeSet::new();
        if formals
            .bound_names
            .iter()
            .any(|name| !names.insert(name.clone()))
        {
            return Err(if is_arrow {
                ArrowSyntax
            } else if method.is_some() {
                ObjectMethodSyntax
            } else if flavor.is_generator() {
                GeneratorSyntax
            } else if flavor.is_async() && self.profile.supports_named_async_functions() {
                BindingSyntax
            } else {
                Syntax
            });
        }
        let kind = match (constructor, is_arrow, formals.simple, method) {
            (Some(entry), _, simple, _) => FunctionKind::ClassConstructor { entry, simple },
            (None, _, true, Some(kind)) => FunctionKind::Method(kind),
            (None, _, false, Some(kind)) => FunctionKind::NonSimpleMethod(kind),
            (None, true, true, None) => FunctionKind::Arrow,
            (None, true, false, None) => FunctionKind::NonSimpleArrow,
            (None, false, true, None) => FunctionKind::Ordinary,
            (None, false, false, None) => FunctionKind::NonSimpleOrdinary,
        };
        let parameters = formals.bound_names.clone();
        let formals = (!formals.simple).then_some(formals);
        self.function_body(parameters, names, flavor, kind, concise, formals)
    }

    pub(super) fn lower_formals(&mut self, formals: Formals) -> FormalLayout {
        let layout = FormalLayout {
            arity: formals.expected_argument_count,
            fixed: formals.fixed.len(),
            has_rest: formals.rest.is_some(),
            contains_expression: formals.contains_expression,
        };
        for element in formals.fixed {
            self.lower_element(element, BindingMode::Initialize, Some(Op::FormalValue));
        }
        if let Some(pattern) = formals.rest {
            self.lower_element(
                Element {
                    pattern,
                    initializer: None,
                },
                BindingMode::Initialize,
                Some(Op::FormalRest),
            );
        }
        self.ops.push(Op::FinishFormals);
        layout
    }

    pub(super) fn lower_pattern(&mut self, pattern: Pattern, mode: BindingMode) {
        self.lower_element(
            Element {
                pattern,
                initializer: None,
            },
            mode,
            None,
        );
    }

    fn prepare_pattern_assignment(&mut self, target: Expr) -> (PatternAssignmentReference, Op) {
        use PatternAssignmentReference::{Private, Public, Super};
        match target.form {
            Form::Member(receiver, key) => {
                self.property(*receiver, *key);
                (Public, Op::Set)
            }
            Form::PrivateMember(receiver, name) => {
                self.lower(*receiver);
                (Private, Op::PrivateSet { name, mode: 0 })
            }
            Form::SuperMember(key) => {
                self.prepare_super(*key, 0);
                (Super, Op::SuperFinish(0))
            }
            _ => unreachable!("invalid assignment-pattern target"),
        }
    }

    fn lower_pattern_initializer(&mut self, initializer: Option<Expr>, name: Option<&str>) {
        if let Some(mut initializer) = initializer {
            if let Some(name) = name {
                self.infer_definition_name(&mut initializer, name.encode_utf16());
            }
            self.ops
                .extend([Op::Dup, Op::Undefined, Op::Binary(Binary::StrictEqual)]);
            let provided = self.jump(Op::JumpIfFalse(0));
            self.ops.push(Op::Pop);
            self.lower(initializer);
            self.patch(provided);
        }
    }

    fn lower_element(&mut self, element: Element, mode: BindingMode, extract: Option<Op>) {
        let Element {
            pattern,
            initializer,
        } = element;
        match pattern {
            Pattern::Name(ref name) | Pattern::GroupedAssignmentName(ref name) => {
                self.ops.push(Op::PatternResolve(mode, name.clone()));
            }
            Pattern::AssignmentTarget(target) => {
                let (reference, write) = self.prepare_pattern_assignment(*target);
                self.ops.extend(extract.map(|op| match op {
                    Op::PatternGet(keys, retain) => {
                        Op::PatternGetWithReference(keys, retain, reference)
                    }
                    Op::PatternObjectRest(keys) => {
                        Op::PatternObjectRestWithReference(keys, reference)
                    }
                    op => op,
                }));
                self.lower_pattern_initializer(initializer, None);
                self.ops.extend([write, Op::Pop]);
                return;
            }
            _ => {}
        }
        self.ops.extend(extract);
        let name = match &pattern {
            Pattern::Name(name) => Some(name.as_str()),
            _ => None,
        };
        self.lower_pattern_initializer(initializer, name);
        match pattern {
            Pattern::Name(_) | Pattern::GroupedAssignmentName(_) => self.ops.push(Op::PatternBind),
            Pattern::AssignmentTarget(_) => unreachable!("member target handled before extraction"),
            Pattern::Object(properties, rest) => {
                self.ops.push(Op::PatternObject);
                let retain = rest.is_some();
                let count = properties.len() as u32;
                for (index, Property { key, element }) in properties.into_iter().enumerate() {
                    match key {
                        PropertyName::String(units) => self.ops.push(Op::String(units)),
                        PropertyName::Number(number) => self.ops.push(Op::Number(number)),
                        PropertyName::Computed(expression) => self.lower(expression),
                    }
                    self.ops.push(Op::PatternKey);
                    let retained = if retain { index as u32 } else { 0 };
                    self.lower_element(element, mode, Some(Op::PatternGet(retained, retain)));
                }
                if let Some(pattern) = rest {
                    self.lower_element(
                        Element {
                            pattern: *pattern,
                            initializer: None,
                        },
                        mode,
                        Some(Op::PatternObjectRest(count)),
                    );
                } else {
                    self.ops.push(Op::Pop);
                }
            }
            Pattern::Array(elements, rest) => {
                let acquire = self.jump(Op::PatternAcquire(0));
                for element in elements {
                    if let Some(element) = element {
                        self.lower_element(element, mode, Some(Op::PatternNext(false)));
                    } else {
                        self.ops.push(Op::PatternNext(true));
                    }
                }
                if let Some(pattern) = rest {
                    self.lower_element(
                        Element {
                            pattern: *pattern,
                            initializer: None,
                        },
                        mode,
                        Some(Op::PatternArrayRest),
                    );
                }
                self.patch(acquire);
                self.ops.push(Op::PatternEnd);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compiler::{compile_script_for_profile, lexer::Lexer, CompileError, ScriptProfile};

    fn parse(
        source: &str,
    ) -> Parsed<(
        Vec<Op>,
        Vec<crate::compiler::Function>,
        Vec<crate::compiler::Protection>,
    )> {
        Parser::new(
            Lexer::new(source).tokenize(false)?,
            ScriptProfile::BindingPatterns,
        )
        .script()
    }

    #[test]
    fn binding_shapes_and_source_order() {
        let (ops, _, tables) = parse(
            r#"let {foo, "s": [x,,], 42: y, [key]: {z}, ...tail} = value;
               var [n,n, ...[q]] = input;
               for (const [v] of values) {}
               try {} catch ({error: e}) {}
               let [,] = values; let [last,] = values;"#,
        )
        .unwrap();
        let names: Vec<_> = ops
            .iter()
            .filter_map(|op| match op {
                Op::PatternResolve(mode, name) => Some((*mode, name.as_str())),
                _ => None,
            })
            .collect();
        use BindingMode::{Assign, Initialize};
        assert_eq!(
            names,
            [
                (Initialize, "foo"),
                (Initialize, "x"),
                (Initialize, "y"),
                (Initialize, "z"),
                (Initialize, "tail"),
                (Assign, "n"),
                (Assign, "n"),
                (Assign, "q"),
                (Initialize, "v"),
                (Initialize, "e"),
                (Initialize, "last"),
            ]
        );
        assert_eq!(
            ops.iter()
                .filter(|op| matches!(op, Op::PatternNext(true)))
                .count(),
            2
        );
        assert!(matches!(
            ops[tables[0].regions[0].catch_entry.unwrap() + 1],
            Op::EnterScope(_)
        ));
        assert!(tables[0].regions[0].patterned_catch);
        for op in &ops {
            if let Op::PatternAcquire(end) = op {
                assert!(matches!(ops[*end as usize], Op::PatternEnd));
            }
        }
    }

    #[test]
    fn formal_attributes_and_nested_function_boundaries() {
        let (_, functions, _) = parse(
            r#"
            function a([x = 4], {y}, z = 3, ...[tail]) {}
            const b = ({ ['k' in key]: name }, [a], ...{length}) => name;
            const c = ([], ...[item]) => item;
            function d(...[{x = 1}]) {}
            async function e([f = async () => await work()]) {}
            async function g([x = function ([await]) {}]) {}
            function h(evalProperty, {eval: alias},) {}
            "#,
        )
        .unwrap();
        let expected: &[(&[&str], usize, usize, bool, bool)] = &[
            (&["x", "y", "z", "tail"], 3, 2, true, true),
            (&["name", "a", "length"], 2, 2, true, true),
            (&["item"], 1, 1, false, true),
            (&["x"], 0, 0, true, true),
            (&["f"], 1, 1, true, false),
            (&["await"], 1, 1, false, false),
            (&["x"], 1, 1, true, false),
            (&["evalProperty", "alias"], 2, 2, false, false),
        ];
        let patterned: Vec<_> = functions
            .iter()
            .filter_map(|f| f.formals.map(|layout| (f, layout)))
            .collect();
        assert_eq!(patterned.len(), expected.len());
        for ((function, layout), &(names, fixed, arity, contains_expression, has_rest)) in
            patterned.into_iter().zip(expected)
        {
            assert_eq!(function.parameters, names);
            assert_eq!(
                layout,
                FormalLayout {
                    fixed,
                    arity,
                    contains_expression,
                    has_rest
                }
            );
            assert!(function
                .ops
                .windows(2)
                .any(|ops| matches!(ops, [Op::FinishFormals, Op::InstantiateBody(..)])));
        }
    }

    #[test]
    fn empty_for_of_pattern_does_not_open_a_rhs_scope() {
        let (ops, _, _) = parse("for (const [] of values) {}").unwrap();
        let acquire = ops
            .iter()
            .position(|op| matches!(op, Op::ForOfAcquire(_)))
            .unwrap();
        assert!(matches!(&ops[acquire - 1], Op::Load(name) if name == "values"));
    }

    #[test]
    fn leaves_resolve_before_extraction_and_default_after_undefined_test() {
        let (ops, functions, _) = parse("var {[key()]: x = () => 7, ...rest} = source;").unwrap();
        let key = ops
            .iter()
            .position(|op| matches!(op, Op::PatternKey))
            .unwrap();
        assert!(matches!(&ops[key + 1..key + 8], [
            Op::PatternResolve(BindingMode::Assign, name),
            Op::PatternGet(0, true),
            Op::Dup,
            Op::Undefined,
            Op::Binary(Binary::StrictEqual),
            Op::JumpIfFalse(_),
            Op::Pop,
        ] if name == "x"));
        let Op::JumpIfFalse(provided) = ops[key + 6] else {
            unreachable!()
        };
        assert!(matches!(&ops[provided as usize..provided as usize + 4], [
            Op::PatternBind,
            Op::PatternResolve(BindingMode::Assign, rest),
            Op::PatternObjectRest(1),
            Op::PatternBind,
        ] if rest == "rest"));
        assert_eq!(functions[0].name, [u16::from(b'x')]);
    }

    #[test]
    fn array_end_offsets_survive_hoist_insertion_and_switch_relocation() {
        let (ops, _, _) =
            parse("switch (value) { case 1: { let [[x = 2]] = value; function f() {} } break; }")
                .unwrap();
        let starts: Vec<_> = ops
            .iter()
            .enumerate()
            .filter_map(|(pc, op)| match op {
                Op::PatternAcquire(end) => Some((pc, *end as usize)),
                _ => None,
            })
            .collect();
        let [(outer, outer_end), (inner, inner_end)] = starts.as_slice() else {
            panic!("expected one nested pattern");
        };
        assert!(outer < inner && inner < inner_end && inner_end < outer_end);
        assert!(matches!(ops[*outer_end], Op::PatternEnd));
        assert!(matches!(ops[*inner_end], Op::PatternEnd));
        let Some(Op::JumpIfFalse(target)) = ops[*inner..*inner_end]
            .iter()
            .find(|op| matches!(op, Op::JumpIfFalse(_)))
        else {
            panic!("expected a default branch");
        };
        assert!(matches!(ops[*target as usize], Op::PatternBind));
    }

    #[test]
    fn strict_errors_including_unreachable_patterns() {
        for invalid in [
            "function f(){return; let [x,x]=[];}",
            "function f(){return; var {};}",
            "let [{...{x}}] = [];",
            "var [x.y] = [];",
            "let [(x)] = [];",
            "let {x(){}} = {};",
            "let {0 = x} = {};",
            "let {['x']: ...x} = {};",
            r"const {x: \u0065val} = value;",
            "let {} = a, [x];",
            "let x; var [{x}] = [];",
            "function f({x:a}, [a]) {}",
            "function f([{x}]) { let x; }",
            "({x}) => { 'use strict'; };",
            "async function f({[await key]: x}) {}",
            "async ({x = await work()}) => x;",
            "async function f(){ const a = ([x = await work()]) => x; }",
            "function f([x = yield 1]) {}",
            "function f(...[x],) {}",
            "function f(...[x] = []) {}",
            "([x], ...y, z) => x;",
            "try {} catch ([x,x]) {}",
            "try {} catch ({x}) {let x;}",
            "try {} catch ({x}) {if (false) var x;}",
            "for (let [x] of []) {var x;}",
            "for (let [x] = [];;) {var x;}",
            "for (let [x] = [] of []) {}",
            "for (let [x], [y] of []) {}",
            "for (let [x] in {}) {} let [x,x] = [];",
        ] {
            assert!(
                matches!(parse(invalid), Err(Syntax | ArrowSyntax)),
                "{invalid}"
            );
        }
    }

    #[test]
    fn binding_syntax_certifies_array_rest_and_local_strict_directives() {
        for invalid in [
            "let [...x,] = [];",
            "var [,[...rest, later]] = value;",
            "for (let [...x, y] of values) {}",
            "try {} catch ([...x, y]) {}",
            "const f = ([...x, y]) => x;",
            "async function f([x]) { 'use strict'; }",
            "function f({x}) { 'prefix'; 'use strict'; }",
        ] {
            assert!(matches!(parse(invalid), Err(BindingSyntax)), "{invalid}");
        }

        for valid in [
            "let [...x] = [];",
            "async function f(x) { 'use strict'; }",
            r"async function f([x]) { 'use\x20strict'; }",
            "async function f([x]) { ('use strict'); }",
            "async function f([x]) { 0; 'use strict'; }",
            "async function f([x]) { 'use strict' + x; }",
        ] {
            assert!(parse(valid).is_ok(), "{valid}");
        }

        for unsupported in [
            "for (let [...x] in object) {}",
            "async function f() { for await (let [...x] of values) {} }",
            "function* f([x]) { yield x; }",
        ] {
            assert!(
                matches!(parse(unsupported), Err(CompileError::Unsupported)),
                "{unsupported}"
            );
        }

        // A comma after spread in an expression is not a binding-rest violation.
        for expression in ["([...x, y]);", "f([...x, y]);"] {
            assert!(
                !matches!(parse(expression), Err(BindingSyntax)),
                "{expression}"
            );
        }
        assert!(matches!(parse("let [...x;] = [];"), Err(Syntax)));
    }

    #[test]
    fn formal_limits_count_top_level_slots_and_names_separately() {
        let empty_patterns = vec!["[]"; MAX_FORMALS].join(",");
        assert!(parse(&format!("function f({empty_patterns}) {{}}")).is_ok());
        assert!(matches!(
            parse(&format!("function f({empty_patterns},...tail) {{}}")),
            Err(SourceLimit)
        ));
        let names = (0..=MAX_FORMALS)
            .map(|index| format!("x{index}"))
            .collect::<Vec<_>>()
            .join(",");
        assert!(matches!(
            parse(&format!("function f([{names}]) {{}}")),
            Err(SourceLimit)
        ));
    }

    #[test]
    fn grammar_in_parameters_and_profile_gate() {
        for valid in [
            "for (let {[a in b]: [x = a in b]} = source;;) {}",
            "for (var [x = a in b] = (a in b);;) {}",
            "for (var [x,x] of values) {var x;}",
            "for (const {} of values) {}",
            "async function f(){ let [{[await key]: x = await value}] = input; }",
            "try {} catch (x) {var x;}",
            "function f({x}) { 'use\\x20strict'; }",
            "function f({x}) { ('use strict'); }",
            "function f({x}) { function x(){} }",
        ] {
            assert!(parse(valid).is_ok(), "{valid}");
        }
        for unsupported in [
            "for (var [x] in values) {}",
            "async function f(){ for await (const [x] of values) {} }",
        ] {
            assert!(matches!(parse(unsupported), Err(CompileError::Unsupported)));
        }
        for source in [
            "let [x] = [];",
            "var {x} = {};",
            "for (let [x] of []) {}",
            "try {} catch ({x}) {}",
            "function f({x}) {}",
            "({x}) => x;",
        ] {
            assert!(matches!(
                compile_script_for_profile(source, ScriptProfile::MapIteration),
                Err(CompileError::Unsupported)
            ));
        }
    }
}
