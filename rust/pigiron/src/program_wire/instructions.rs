//! Operand codecs shared by the trusted compiler and untrusted artifact reader.
use super::{count, Reader, WireError, MAX_CONSTANTS, MAX_OPS};
use crate::compiler::{
    bigint_literal::{operand_width, MAX_BIGINT_LITERAL_WIDTH, MAX_BIGINT_PAYLOAD},
    Binary, Binding, BindingMode, ClassName, Op, PatternAssignmentReference, ScriptProfile,
    SpreadKind, TransferKind, Unary, UpdateMode, VerifiedRegExpLiteral,
    MAX_TAGGED_TEMPLATE_SEGMENTS, MAX_UNTAGGED_TEMPLATE_SEGMENTS,
};
use std::collections::{BTreeMap, BTreeSet};

const PATTERN_REFERENCE_SHIFT: u32 = 30;
const PATTERN_KEY_LIMIT: u32 = 1024;

fn pattern_reference_operand(
    keys: u32,
    reference: PatternAssignmentReference,
    profile: ScriptProfile,
) -> Result<u32, WireError> {
    if !profile.supports_async_iteration() {
        return Err(WireError::Incompatible);
    }
    if keys >= PATTERN_KEY_LIMIT {
        return Err(WireError::ControlFlow);
    }
    Ok(keys | (reference as u32) << PATTERN_REFERENCE_SHIFT)
}

fn read_pattern_reference_operand(
    operand: u32,
    profile: ScriptProfile,
) -> Result<(u32, Option<PatternAssignmentReference>), WireError> {
    use PatternAssignmentReference::{Private, Public, Super};
    if !profile.supports_async_iteration() {
        // Preserve the inherited count validation for earlier profiles.
        return Ok((operand, None));
    }
    let reference = match operand >> PATTERN_REFERENCE_SHIFT {
        0 => return Ok((operand, None)),
        1 => Private,
        2 => Public,
        3 => Super,
        _ => unreachable!(),
    };
    let keys = operand & ((1 << PATTERN_REFERENCE_SHIFT) - 1);
    if keys >= PATTERN_KEY_LIMIT {
        return Err(WireError::ControlFlow);
    }
    Ok((keys, Some(reference)))
}

const UNARY: &[Unary] = &[
    Unary::Not,
    Unary::Plus,
    Unary::Minus,
    Unary::Void,
    Unary::Typeof,
    Unary::BitNot,
];
const BINARY: &[Binary] = &[
    Binary::Add,
    Binary::Subtract,
    Binary::Multiply,
    Binary::Divide,
    Binary::Remainder,
    Binary::Less,
    Binary::LessEqual,
    Binary::Greater,
    Binary::GreaterEqual,
    Binary::StrictEqual,
    Binary::StrictNotEqual,
    Binary::Equal,
    Binary::NotEqual,
    Binary::Instanceof,
    Binary::In,
    Binary::Exponentiate,
    Binary::BitAnd,
    Binary::BitOr,
    Binary::BitXor,
    Binary::ShiftLeft,
    Binary::ShiftRight,
    Binary::UnsignedShiftRight,
];

const UPDATE_MODES: &[UpdateMode] = &[
    UpdateMode::PrefixIncrement,
    UpdateMode::PrefixDecrement,
    UpdateMode::PostfixIncrement,
    UpdateMode::PostfixDecrement,
];
const MAX_BINDINGS: usize = 1024;

fn number_key(n: f64) -> Vec<u8> {
    let bits = if n.is_nan() {
        0x7ff8000000000000
    } else {
        n.to_bits()
    };
    let mut key = vec![1];
    key.extend_from_slice(&bits.to_le_bytes());
    key
}
// req: BIGINT-GUEST-CODE-1, BIGINT-GUEST-BOUNDS-1
pub(super) fn validate_bigint_payload(payload: &[u8]) -> Result<(), WireError> {
    if payload.len() > MAX_BIGINT_PAYLOAD {
        return Err(WireError::Bounds);
    }
    match payload {
        [0] | [0, 1..=255, ..] => Ok(()),
        _ => Err(WireError::Format),
    }
}

fn bigint_key(payload: &[u8]) -> Vec<u8> {
    let mut key = vec![3];
    count(&mut key, payload.len());
    key.extend_from_slice(payload);
    key
}

#[derive(Default)]
pub(super) struct BigIntOperands<'a> {
    pub(super) width: u64,
    pending: Vec<(usize, &'a [u8])>,
}

impl<'a> BigIntOperands<'a> {
    pub(super) fn starting_at(width: u64) -> Self {
        Self {
            width,
            pending: Vec::new(),
        }
    }

    fn defer(&mut self, index: usize, payload: &'a [u8]) -> Result<(), WireError> {
        validate_bigint_payload(payload)?;
        self.width = self
            .width
            .checked_add(operand_width(payload.len()))
            .filter(|&width| width <= MAX_BIGINT_LITERAL_WIDTH)
            .ok_or(WireError::Bounds)?;
        self.pending.push((index, payload));
        Ok(())
    }

    pub(super) fn materialize(self, ops: &mut [Op]) {
        for (index, payload) in self.pending {
            ops[index] = Op::BigInt(payload.into());
        }
    }
}

pub(super) fn text_key(units: impl Iterator<Item = u16>) -> Vec<u8> {
    let mut key = vec![2, 0, 0, 0, 0];
    for unit in units {
        key.extend_from_slice(&unit.to_le_bytes());
    }
    let len = ((key.len() - 5) / 2) as u32;
    key[1..5].copy_from_slice(&len.to_le_bytes());
    key
}
pub(super) fn collect_constants(ops: &[Op]) -> Result<BTreeSet<Vec<u8>>, WireError> {
    use Op::*;
    let mut keys = BTreeSet::new();
    for op in ops {
        match op {
            Number(n) => {
                keys.insert(number_key(*n));
            }
            BigInt(payload) => {
                validate_bigint_payload(payload)?;
                keys.insert(bigint_key(payload));
            }
            Define(s) | ObjectLiteralDefine(s) | String(s) => {
                keys.insert(text_key(s.iter().copied()));
            }
            ClassBegin { binding, name, .. } | DerivedClassBegin { binding, name, .. } => {
                if let Some(binding) = binding {
                    keys.insert(text_key(binding.encode_utf16()));
                }
                if let ClassName::Inferred(name) = name {
                    keys.insert(text_key(name.iter().copied()));
                }
            }
            ClassMethod { key: Some(key), .. } | ClassField { key: Some(key), .. } => {
                keys.insert(text_key(key.iter().copied()));
            }
            ClassPrivateMethod { name, .. }
            | ClassPrivateField { name, .. }
            | PrivateGet(name)
            | PrivateSet { name, .. }
            | PrivateIn(name)
            | PrivateUpdate { name, .. } => {
                verify_private_name(
                    name,
                    matches!(op, ClassPrivateMethod { .. } | ClassPrivateField { .. }),
                )?;
                keys.insert(text_key(name.iter().copied()));
            }
            TemplateObject(segments) => {
                for (cooked, raw) in segments {
                    if let Some(cooked) = cooked {
                        keys.insert(text_key(cooked.iter().copied()));
                    }
                    keys.insert(text_key(raw.iter().copied()));
                }
            }
            Load(n)
            | ForOfHeadName(n)
            | ResolveTypeof(n)
            | Initialize(n)
            | Store(n)
            | DeclareGlobalFunction(n)
            | UpdateName(_, n)
            | GetNameReference(n)
            | PatternResolve(_, n) => {
                keys.insert(text_key(n.encode_utf16()));
            }
            InstantiateBody(bindings, functions, vars) => {
                keys.extend(bindings.iter().map(|b| text_key(b.name.encode_utf16())));
                keys.extend(
                    functions
                        .iter()
                        .map(|(name, _)| text_key(name.encode_utf16())),
                );
                keys.extend(vars.iter().map(|name| text_key(name.encode_utf16())));
            }
            EnterScope(names) => {
                for b in names {
                    keys.insert(text_key(b.name.encode_utf16()));
                }
            }
            _ => {}
        }
        if keys.len() > MAX_CONSTANTS {
            return Err(WireError::Bounds);
        }
    }
    Ok(keys)
}

pub(super) fn encode_code(
    ops: &[Op],
    table: &BTreeMap<Vec<u8>, u32>,
    profile: ScriptProfile,
) -> Result<(Vec<u8>, Vec<u32>), WireError> {
    use Op::*;
    let mut bytes = Vec::new();
    let mut offsets = Vec::new();
    let mut jumps = Vec::new();
    for op in ops {
        if matches!(op, GetNameReference(_) | SetNameReference(_))
            && !profile.supports_bigint_arithmetic()
        {
            return Err(WireError::Incompatible);
        }
        if matches!(op, LogicalMemberBranch { .. })
            && !profile.supports_optional_chains_and_logical_assignment()
        {
            return Err(WireError::Incompatible);
        }
        if matches!(op, TemplateToString | TemplateConcat(_) | TemplateObject(_))
            && !profile.supports_template_literals()
        {
            return Err(WireError::Incompatible);
        }
        if matches!(
            op,
            GetMemberReference | SetMemberReference | Binary(crate::compiler::Binary::Exponentiate)
        ) && !profile.has_exponentiation()
        {
            return Err(WireError::Incompatible);
        }
        if !profile.has_bitwise()
            && (matches!(op, Unary(crate::compiler::Unary::BitNot))
                || matches!(op, Binary(operator) if operator.is_bitwise()))
        {
            return Err(WireError::Incompatible);
        }
        if matches!(
            op,
            ClassBegin { .. } | ClassKey | ClassMethod { .. } | ClassEnd
        ) && !profile.supports_base_classes()
        {
            return Err(WireError::Incompatible);
        }
        if matches!(
            op,
            ClassField { .. }
                | ClassStaticBlock(_)
                | ClassFieldMakeNamed(_)
                | ClassBegin {
                    name: ClassName::FieldKey,
                    ..
                }
                | DerivedClassBegin {
                    name: ClassName::FieldKey,
                    ..
                }
        ) && !profile.supports_public_class_elements()
        {
            return Err(WireError::Incompatible);
        }
        if matches!(op, LoadNewTarget) && !profile.supports_new_target() {
            return Err(WireError::Incompatible);
        }
        if matches!(
            op,
            DerivedClassBegin { .. }
                | DerivedClassHeritage
                | SuperCallBegin { .. }
                | SuperCall(_)
                | SuperReceiverBegin { .. }
                | SpreadBegin(SpreadKind::SuperCall, _)
        ) && !profile.supports_derived_classes()
        {
            return Err(WireError::Incompatible);
        }
        offsets.push(bytes.len() as u32);
        let tag = match op {
            BigInt(_) if !profile.supports_bigint_primitive() => {
                return Err(WireError::Incompatible);
            }
            Number(_) | BigInt(_) | String(_) => 1,
            Undefined => 0x10,
            Null => 0x11,
            Bool(false) => 0x12,
            Bool(true) => 0x13,
            This => 0x14,
            LeaveScope => 0x15,
            EnterScope(_) => 0x16,
            Load(_) => 0x17,
            ResolveTypeof(_) => 0x18,
            Initialize(_) => 0x19,
            Store(_) => 0x1a,
            Object => 0x1b,
            Array(_) => 0x1c,
            Key => 0x1d,
            Get => 0x1e,
            Set => 0x1f,
            Define(_) => 0x20,
            Dup => 0x21,
            Dup2 => 0x22,
            Pop => 0x23,
            Unary(_) => 0x24,
            Binary(_) => 0x25,
            Jump(_) => 0x26,
            JumpIfFalse(_) => 0x27,
            JumpIfTrue(_) => 0x28,
            Call(_) => 0x29,
            Construct(_) => 0x2a,
            PushCompletion => 0x2b,
            MergeCompletion => 0x2c,
            ResetCompletion => 0x2d,
            SetCompletion => 0x2e,
            ReturnScript => 0x2f,
            MakeFunction(_) => 0x30,
            ReturnFunction => 0x31,
            DeclareGlobalFunction(_) => 0x32,
            Throw => 0x33,
            Delete => 0x34,
            Await => 0x35,
            GeneratorStart | Yield | YieldDelegate if !profile.supports_generators() => {
                return Err(WireError::Incompatible);
            }
            GeneratorStart => 0x6b,
            Yield => 0x6c,
            YieldDelegate => 0x6d,
            EnterTry(_) => 0x36,
            CatchEntry(_) => 0x37,
            FinallyEntry(_) => 0x38,
            EndPhase(_) => 0x39,
            Break(_) => 0x3a,
            Continue(_) => 0x3b,
            ReceiveTransfer(_, _) => 0x3c,
            Nop => 0x3d,
            InstantiateBody(..) => 0x3e,
            UpdateName(..) => 0x3f,
            UpdateMember(_) => 0x40,
            ForOfAcquire(_) => 0x41,
            ForOfStep => 0x42,
            ForOfRepeat => 0x43,
            ForOfHeadName(_) => 0x44,
            ForOfSetMember => 0x45,
            ForInAcquire(_) => 0x53,
            ForInStep => 0x54,
            ForInRepeat => 0x55,
            SpreadBegin(..) => 0x56,
            SpreadAppend => 0x57,
            SpreadIterate => 0x58,
            SpreadHoles(_) => 0x59,
            SpreadEnd => 0x5a,
            ClassBegin { .. } => 0x71,
            ClassKey => 0x72,
            ClassMethod { .. } => 0x73,
            ClassEnd => 0x74,
            ClassField { .. } => 0x7b,
            ClassStaticBlock(_) => 0x7c,
            ClassFieldMakeNamed(_) => 0x7d,
            ClassPrivateMethod { .. } => 0x7e,
            ClassPrivateField { .. } => 0x7f,
            PrivateGet(_) => 0x80,
            PrivateSet { .. } => 0x81,
            PrivateIn(_) => 0x82,
            PrivateUpdate { .. } => 0x83,
            LogicalMemberBranch { .. } => 0x84,
            ForAwaitAcquire(_) => 0x85,
            ForAwaitStep => 0x86,
            ForAwaitRepeat => 0x87,
            AsyncGeneratorStart
            | AsyncGeneratorYield
            | AsyncGeneratorDelegate
            | AsyncGeneratorReturn
                if !profile.supports_async_generators() =>
            {
                return Err(WireError::Incompatible);
            }
            AsyncGeneratorStart => 0x88,
            AsyncGeneratorYield => 0x89,
            AsyncGeneratorDelegate => 0x8a,
            AsyncGeneratorReturn => 0x8b,
            RegExpLiteral(_) if profile.has_regexp() => 0x8c,
            RegExpLiteral(_) => return Err(WireError::Incompatible),
            LoadNewTarget => 0x75,
            DerivedClassBegin { .. } => 0x76,
            DerivedClassHeritage => 0x77,
            SuperCallBegin { .. } => 0x78,
            SuperCall(_) => 0x79,
            SuperReceiverBegin { .. } => 0x7a,
            ObjectLiteralBegin(_) => 0x5b,
            ObjectLiteralDefine(_) => 0x5c,
            ObjectLiteralSpread => 0x5d,
            ObjectLiteralSetPrototype => 0x5e,
            ObjectLiteralEnd => 0x5f,
            ObjectLiteralKey => 0x60,
            ObjectLiteralDefineComputed => 0x61,
            ObjectLiteralMakeNamed(_) => 0x62,
            ObjectLiteralMethod(_) => 0x63,
            SuperReference(_) => 0x64,
            SuperGet(_) => 0x65,
            SuperFinish(_) => 0x66,
            SuperHeadBegin => 0x67,
            JumpIfNotNullish(_) => 0x68,
            GetNameReference(_) => 0x8d,
            SetNameReference(_) => 0x8e,
            GetMemberReference => 0x69,
            SetMemberReference => 0x6a,
            TemplateToString => 0x6e,
            TemplateConcat(_) => 0x6f,
            TemplateObject(_) => 0x70,
            PatternAcquire(_) => 0x46,
            PatternNext(_) => 0x47,
            PatternArrayRest => 0x48,
            PatternEnd => 0x49,
            PatternObject => 0x4a,
            PatternKey => 0x4b,
            PatternGet(..) | PatternGetWithReference(..) => 0x4c,
            PatternObjectRest(_) | PatternObjectRestWithReference(..) => 0x4d,
            PatternResolve(..) => 0x4e,
            PatternBind => 0x4f,
            FormalValue => 0x50,
            FormalRest => 0x51,
            FinishFormals => 0x52,
        };
        if tag >= 0x7e && !profile.supports_private_class_elements()
            || tag >= 0x85 && !profile.supports_async_iteration()
        {
            return Err(WireError::Incompatible);
        }
        bytes.push(tag);
        match op {
            Number(x) => bytes.extend_from_slice(&table[&number_key(*x)].to_le_bytes()),
            BigInt(payload) => bytes.extend_from_slice(&table[&bigint_key(payload)].to_le_bytes()),
            RegExpLiteral(literal) => {
                count(&mut bytes, literal.body().len());
                bytes.push(literal.flags().len() as u8);
                for unit in literal.body().iter().chain(literal.flags()) {
                    bytes.extend_from_slice(&unit.to_le_bytes());
                }
            }
            String(s) | Define(s) | ObjectLiteralDefine(s) => {
                bytes.extend_from_slice(&table[&text_key(s.iter().copied())].to_le_bytes())
            }
            Load(n)
            | Initialize(n)
            | ResolveTypeof(n)
            | Store(n)
            | DeclareGlobalFunction(n)
            | GetNameReference(n)
            | ForOfHeadName(n) => {
                bytes.extend_from_slice(&table[&text_key(n.encode_utf16())].to_le_bytes())
            }
            EnterScope(bindings) | InstantiateBody(bindings, _, _) => {
                count(&mut bytes, bindings.len());
                for b in bindings {
                    bytes.extend_from_slice(&table[&text_key(b.name.encode_utf16())].to_le_bytes());
                    bytes.push(u8::from(b.mutable));
                }
            }
            UpdateName(mode, name) => {
                bytes.push(UPDATE_MODES.iter().position(|item| item == mode).unwrap() as u8);
                bytes.extend_from_slice(&table[&text_key(name.encode_utf16())].to_le_bytes());
            }
            UpdateMember(mode) => {
                bytes.push(UPDATE_MODES.iter().position(|item| item == mode).unwrap() as u8);
            }
            ObjectLiteralMakeNamed(index)
            | ObjectLiteralMethod(index)
            | ClassStaticBlock(index)
            | ClassFieldMakeNamed(index) => {
                bytes.extend_from_slice(&index.to_le_bytes());
            }
            SuperReference(mode) | SuperGet(mode) | SuperFinish(mode) => {
                let max = match op {
                    SuperReference(_) => 1,
                    SuperGet(_) => 2,
                    SuperFinish(_) if profile.supports_bigint_arithmetic() => 8,
                    SuperFinish(_) => 4,
                    _ => unreachable!(),
                };
                if *mode > max {
                    return Err(WireError::Format);
                }
                bytes.push(*mode);
            }
            Array(n) | Call(n) | Construct(n) | MakeFunction(n) | EnterTry(n) | CatchEntry(n)
            | FinallyEntry(n) | EndPhase(n) | Break(n) | Continue(n) | SpreadHoles(n) => {
                bytes.extend_from_slice(&n.to_le_bytes())
            }
            TemplateConcat(n) => {
                template_concat_parts(*n)?;
                bytes.extend_from_slice(&n.to_le_bytes());
            }
            TemplateObject(segments) => {
                check_template_count(segments.len(), 1, MAX_TAGGED_TEMPLATE_SEGMENTS)?;
                count(&mut bytes, segments.len());
                for (cooked, raw) in segments {
                    let cooked = cooked
                        .as_ref()
                        .map_or(u32::MAX, |units| table[&text_key(units.iter().copied())]);
                    bytes.extend_from_slice(&cooked.to_le_bytes());
                    bytes.extend_from_slice(&table[&text_key(raw.iter().copied())].to_le_bytes());
                }
            }
            SpreadBegin(kind, target) => {
                bytes.push(match kind {
                    SpreadKind::Call => 0,
                    SpreadKind::Construct => 1,
                    SpreadKind::Array => 2,
                    SpreadKind::SuperCall => 3,
                });
                jumps.push((bytes.len(), *target as usize));
                count(&mut bytes, 0);
            }
            ReceiveTransfer(index, kind) => {
                bytes.extend_from_slice(&index.to_le_bytes());
                bytes.push(match kind {
                    TransferKind::Break => 0,
                    TransferKind::Continue => 1,
                });
            }
            Unary(k) => bytes.push(UNARY.iter().position(|x| x == k).unwrap() as u8),
            Binary(k) => bytes.push(BINARY.iter().position(|x| x == k).unwrap() as u8),
            PatternNext(elision) => bytes.push(u8::from(*elision)),
            PatternGet(keys, retain) => {
                bytes.extend_from_slice(&keys.to_le_bytes());
                bytes.push(u8::from(*retain));
            }
            PatternObjectRest(keys) => bytes.extend_from_slice(&keys.to_le_bytes()),
            PatternGetWithReference(keys, retain, reference) => {
                let operand = pattern_reference_operand(*keys, *reference, profile)?;
                bytes.extend_from_slice(&operand.to_le_bytes());
                bytes.push(u8::from(*retain));
            }
            PatternObjectRestWithReference(keys, reference) => {
                let operand = pattern_reference_operand(*keys, *reference, profile)?;
                bytes.extend_from_slice(&operand.to_le_bytes());
            }
            PatternResolve(mode, name) => {
                bytes.push(u8::from(*mode == BindingMode::Assign));
                bytes.extend_from_slice(&table[&text_key(name.encode_utf16())].to_le_bytes());
            }
            LogicalMemberBranch { mode, target } => {
                if *mode > 8 {
                    return Err(WireError::Format);
                }
                bytes.push(*mode);
                jumps.push((bytes.len(), *target as usize));
                count(&mut bytes, 0);
            }
            SetNameReference(target)
            | Jump(target)
            | JumpIfTrue(target)
            | JumpIfFalse(target)
            | JumpIfNotNullish(target)
            | ForInAcquire(target)
            | ForOfAcquire(target)
            | ForAwaitAcquire(target)
            | PatternAcquire(target)
            | ObjectLiteralBegin(target)
            | SuperCallBegin { end: target }
            | SuperReceiverBegin { end: target } => {
                jumps.push((bytes.len(), *target as usize));
                count(&mut bytes, 0);
            }
            ClassBegin {
                end,
                constructor,
                binding,
                name,
            }
            | DerivedClassBegin {
                end,
                constructor,
                binding,
                name,
                ..
            } => {
                jumps.push((bytes.len(), *end as usize));
                count(&mut bytes, 0);
                bytes.extend_from_slice(&constructor.to_le_bytes());
                let binding = binding
                    .as_ref()
                    .map_or(0, |binding| table[&text_key(binding.encode_utf16())] + 1);
                bytes.extend_from_slice(&binding.to_le_bytes());
                let (mode, inferred) = match name {
                    ClassName::Binding => (0, 0),
                    ClassName::Inferred(name) => (1, table[&text_key(name.iter().copied())] + 1),
                    ClassName::Computed => (2, 0),
                    ClassName::FieldKey => (3, 0),
                };
                if mode != 0 && binding != 0 {
                    return Err(WireError::Format);
                }
                bytes.push(mode);
                bytes.extend_from_slice(&inferred.to_le_bytes());
                if let DerivedClassBegin { heritage, .. } = op {
                    jumps.push((bytes.len(), *heritage as usize));
                    count(&mut bytes, 0);
                }
            }
            SuperCall(n) => bytes.extend_from_slice(&n.to_le_bytes()),
            ClassMethod { is_static, key, .. } | ClassField { is_static, key, .. } => {
                let entry = match op {
                    ClassMethod { function, .. } => *function,
                    ClassField { initializer, .. } => initializer.unwrap_or(0),
                    _ => unreachable!(),
                };
                bytes.extend_from_slice(&entry.to_le_bytes());
                bytes.push(u8::from(*is_static) | (u8::from(key.is_none()) << 1));
                let key = key
                    .as_ref()
                    .map_or(0, |key| table[&text_key(key.iter().copied())] + 1);
                bytes.extend_from_slice(&key.to_le_bytes());
            }
            ClassPrivateMethod {
                is_static, name, ..
            }
            | ClassPrivateField {
                is_static, name, ..
            } => {
                let entry = match op {
                    ClassPrivateMethod { function, .. } if *function != 0 => *function,
                    ClassPrivateField { initializer, .. } if *initializer != Some(0) => {
                        initializer.unwrap_or(0)
                    }
                    _ => return Err(WireError::Format),
                };
                bytes.extend_from_slice(&entry.to_le_bytes());
                bytes.push(u8::from(*is_static));
                bytes
                    .extend_from_slice(&(table[&text_key(name.iter().copied())] + 1).to_le_bytes());
            }
            PrivateGet(name)
            | PrivateIn(name)
            | PrivateSet { name, .. }
            | PrivateUpdate { name, .. } => {
                bytes
                    .extend_from_slice(&(table[&text_key(name.iter().copied())] + 1).to_le_bytes());
                match op {
                    PrivateSet { mode, .. } if *mode <= 1 => bytes.push(*mode),
                    PrivateUpdate { mode, .. } if *mode <= 3 => bytes.push(*mode),
                    PrivateSet { .. } | PrivateUpdate { .. } => return Err(WireError::Format),
                    _ => {}
                }
            }
            _ => {}
        }
        if let InstantiateBody(_, functions, vars) = op {
            count(&mut bytes, functions.len());
            for (name, index) in functions {
                bytes.extend_from_slice(&table[&text_key(name.encode_utf16())].to_le_bytes());
                bytes.extend_from_slice(&index.to_le_bytes());
            }
            count(&mut bytes, vars.len());
            for name in vars {
                bytes.extend_from_slice(&table[&text_key(name.encode_utf16())].to_le_bytes());
            }
        }
    }
    for (index, target) in jumps {
        let offset = offsets.get(target).ok_or(WireError::ControlFlow)?;
        bytes[index..index + 4].copy_from_slice(&offset.to_le_bytes());
    }
    Ok((bytes, offsets))
}

pub(super) fn read_string(key: &[u8], remaining: &mut usize) -> Result<Vec<u16>, WireError> {
    if key.first() != Some(&2) {
        return Err(WireError::Format);
    }
    let units = &key[5..];
    *remaining = remaining
        .checked_sub(units.len() / 2)
        .ok_or(WireError::Bounds)?;
    Ok(units
        .chunks_exact(2)
        .map(|p| u16::from_le_bytes([p[0], p[1]]))
        .collect())
}

pub(super) fn read_name(key: &[u8], remaining: &mut usize) -> Result<String, WireError> {
    use crate::syntax::{identifier_part, identifier_start};
    let name = String::from_utf16(&read_string(key, remaining)?).map_err(|_| WireError::Format)?;
    let mut chars = name.chars();
    if !chars.next().is_some_and(identifier_start) || !chars.all(identifier_part) {
        return Err(WireError::Format);
    }
    Ok(name)
}

fn verify_private_name(units: &[u16], declaration: bool) -> Result<(), WireError> {
    use crate::syntax::{identifier_part, identifier_start};
    let text = String::from_utf16(units).map_err(|_| WireError::Format)?;
    let mut chars = text.chars();
    if chars.next() != Some('#')
        || !chars.next().is_some_and(identifier_start)
        || !chars.all(identifier_part)
        || declaration && text == "#constructor"
    {
        return Err(WireError::Format);
    }
    Ok(())
}

fn read_private_name(
    r: &mut Reader<'_>,
    table: &[&[u8]],
    remaining: &mut usize,
    declaration: bool,
) -> Result<Vec<u16>, WireError> {
    let index = r.u32()?.checked_sub(1).ok_or(WireError::Format)?;
    let name = read_string(
        table.get(index as usize).ok_or(WireError::Format)?,
        remaining,
    )?;
    verify_private_name(&name, declaration)?;
    Ok(name)
}

fn read_flag(r: &mut Reader<'_>) -> Result<bool, WireError> {
    match r.byte()? {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(WireError::Format),
    }
}

fn read_mode(r: &mut Reader<'_>, maximum: u8) -> Result<u8, WireError> {
    let mode = r.byte()?;
    if mode > maximum {
        return Err(WireError::Format);
    }
    Ok(mode)
}

fn check_template_count(n: usize, min: usize, max: usize) -> Result<(), WireError> {
    if n < min {
        return Err(WireError::Format);
    }
    if n > max {
        return Err(WireError::Bounds);
    }
    Ok(())
}

pub(super) fn template_concat_parts(n: u32) -> Result<usize, WireError> {
    check_template_count(n as usize, 2, MAX_UNTAGGED_TEMPLATE_SEGMENTS)?;
    Ok(2 * n as usize - 1)
}

fn read_regexp_literal(
    profile: ScriptProfile,
    r: &mut Reader<'_>,
    fuel: &mut u64,
) -> Result<VerifiedRegExpLiteral, WireError> {
    let body = usize::try_from(r.u32()?).map_err(|_| WireError::Bounds)?;
    let flags = usize::from(r.byte()?);
    if body == 0 {
        return Err(WireError::Format);
    }
    if body > crate::heap::MAX_STRING_UNITS || flags > 8 {
        return Err(WireError::Bounds);
    }
    let bytes = body
        .checked_add(flags)
        .and_then(|len| len.checked_mul(2))
        .ok_or(WireError::Bounds)?;
    let units: Vec<_> = r
        .take(bytes)?
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect();
    let (body, flags) = units.split_at(body);
    VerifiedRegExpLiteral::verify(profile, body, flags, fuel)
}

#[cfg(test)]
pub(super) fn decode_code(
    code: &[u8],
    table: &[&[u8]],
    remaining: &mut usize,
    profile: ScriptProfile,
) -> Result<(Vec<Op>, Vec<u32>), WireError> {
    let mut fuel = crate::regexp::TRUSTED_EVENT_LIMIT;
    decode_code_metered(code, table, remaining, profile, &mut fuel)
}

#[cfg(test)]
fn decode_code_metered(
    code: &[u8],
    table: &[&[u8]],
    remaining: &mut usize,
    profile: ScriptProfile,
    fuel: &mut u64,
) -> Result<(Vec<Op>, Vec<u32>), WireError> {
    let mut bigints = BigIntOperands::default();
    let (mut ops, offsets) =
        decode_code_deferred(code, table, remaining, profile, fuel, &mut bigints)?;
    bigints.materialize(&mut ops);
    Ok((ops, offsets))
}

pub(super) fn decode_code_deferred<'a>(
    code: &[u8],
    table: &[&'a [u8]],
    remaining: &mut usize,
    profile: ScriptProfile,
    regexp_fuel: &mut u64,
    bigints: &mut BigIntOperands<'a>,
) -> Result<(Vec<Op>, Vec<u32>), WireError> {
    let mut ops = Vec::new();
    let mut offsets = Vec::new();
    let mut r = Reader(code);
    let constant = |r: &mut Reader| -> Result<&'a [u8], WireError> {
        table
            .get(r.u32()? as usize)
            .copied()
            .ok_or(WireError::Format)
    };
    while !r.0.is_empty() {
        if ops.len() == MAX_OPS {
            return Err(WireError::Bounds);
        }
        offsets.push((code.len() - r.0.len()) as u32);
        let tag = r.byte()?;
        let op = match tag {
            1 => {
                let key = constant(&mut r)?;
                match key[0] {
                    1 => Op::Number(f64::from_le_bytes(key[1..].try_into().unwrap())),
                    2 => Op::String(read_string(key, remaining)?),
                    3 if profile.supports_bigint_primitive() => {
                        let mut framed = Reader(&key[1..]);
                        let payload = framed.section()?.0;
                        framed.end()?;
                        bigints.defer(ops.len(), payload)?;
                        // The complete artifact is checked before copying any BigInt operand.
                        Op::Undefined
                    }
                    _ => return Err(WireError::Format),
                }
            }
            0x10 => Op::Undefined,
            0x11 => Op::Null,
            0x12 => Op::Bool(false),
            0x13 => Op::Bool(true),
            0x14 => Op::This,
            0x15 => Op::LeaveScope,
            0x16 | 0x3e if tag == 0x16 || profile.has_bindings() => {
                let n = r.u32()? as usize;
                if n > MAX_BINDINGS {
                    return Err(WireError::Bounds);
                }
                let mut bindings = Vec::new();
                let mut names = BTreeSet::new();
                for _ in 0..n {
                    let name = read_name(constant(&mut r)?, remaining)?;
                    if !names.insert(name.clone()) {
                        return Err(WireError::Format);
                    }
                    let mutable = match r.byte()? {
                        0 => false,
                        1 => true,
                        _ => return Err(WireError::Format),
                    };
                    bindings.push(Binding { name, mutable });
                }
                if tag == 0x16 {
                    Op::EnterScope(bindings)
                } else {
                    let function_count = r.u32()? as usize;
                    if function_count > MAX_BINDINGS - n {
                        return Err(WireError::Bounds);
                    }
                    let mut functions = Vec::with_capacity(function_count);
                    for _ in 0..function_count {
                        let name = read_name(constant(&mut r)?, remaining)?;
                        if !names.insert(name.clone()) {
                            return Err(WireError::Format);
                        }
                        functions.push((name, r.u32()?));
                    }
                    let var_count = r.u32()? as usize;
                    if var_count > MAX_BINDINGS - n - function_count {
                        return Err(WireError::Bounds);
                    }
                    let mut vars = Vec::with_capacity(var_count);
                    for _ in 0..var_count {
                        let name = read_name(constant(&mut r)?, remaining)?;
                        if !names.insert(name.clone()) {
                            return Err(WireError::Format);
                        }
                        vars.push(name);
                    }
                    Op::InstantiateBody(bindings, functions, vars)
                }
            }
            0x17 => Op::Load(read_name(constant(&mut r)?, remaining)?),
            0x18 => Op::ResolveTypeof(read_name(constant(&mut r)?, remaining)?),
            0x19 => Op::Initialize(read_name(constant(&mut r)?, remaining)?),
            0x1a => Op::Store(read_name(constant(&mut r)?, remaining)?),
            0x1b => Op::Object,
            0x1c => Op::Array(r.u32()?),
            0x1d => Op::Key,
            0x1e => Op::Get,
            0x1f => Op::Set,
            0x20 => Op::Define(read_string(constant(&mut r)?, remaining)?),
            0x21 => Op::Dup,
            0x22 => Op::Dup2,
            0x23 => Op::Pop,
            0x24 => {
                let op = *UNARY.get(r.byte()? as usize).ok_or(WireError::Format)?;
                if op == Unary::BitNot && !profile.has_bitwise() {
                    return Err(WireError::Incompatible);
                }
                Op::Unary(op)
            }
            0x25 => {
                let index = r.byte()? as usize;
                let op = *BINARY.get(index).ok_or(WireError::Format)?;
                if op.is_bitwise() && !profile.has_bitwise() {
                    return Err(WireError::Incompatible);
                }
                if matches!(op, Binary::Instanceof | Binary::In) && !profile.has_bindings() {
                    return Err(WireError::Incompatible);
                }
                if op == Binary::Exponentiate && !profile.has_exponentiation() {
                    return Err(WireError::Incompatible);
                }
                Op::Binary(op)
            }
            0x26 => Op::Jump(r.u32()?),
            0x27 => Op::JumpIfFalse(r.u32()?),
            0x28 => Op::JumpIfTrue(r.u32()?),
            0x29 => Op::Call(r.u32()?),
            0x2a => Op::Construct(r.u32()?),
            0x2b => Op::PushCompletion,
            0x2c => Op::MergeCompletion,
            0x2d => Op::ResetCompletion,
            0x2e => Op::SetCompletion,
            0x2f => Op::ReturnScript,
            0x30 => Op::MakeFunction(r.u32()?),
            0x31 => Op::ReturnFunction,
            0x32 if !profile.has_bindings() => {
                Op::DeclareGlobalFunction(read_name(constant(&mut r)?, remaining)?)
            }
            0x33 if profile.has_promises() => Op::Throw,
            0x34 if profile.has_promises() => Op::Delete,
            0x35 if profile.has_async() => Op::Await,
            tag @ 0x36..=0x3d if profile.has_protected() => match tag {
                0x36 => Op::EnterTry(r.u32()?),
                0x37 => Op::CatchEntry(r.u32()?),
                0x38 => Op::FinallyEntry(r.u32()?),
                0x39 => Op::EndPhase(r.u32()?),
                0x3a => Op::Break(r.u32()?),
                0x3b => Op::Continue(r.u32()?),
                0x3c => Op::ReceiveTransfer(
                    r.u32()?,
                    match r.byte()? {
                        0 => TransferKind::Break,
                        1 => TransferKind::Continue,
                        _ => return Err(WireError::Format),
                    },
                ),
                _ => Op::Nop,
            },
            0x3f | 0x40 if profile.has_bindings() => {
                let mode = *UPDATE_MODES
                    .get(r.byte()? as usize)
                    .ok_or(WireError::Format)?;
                if tag == 0x3f {
                    Op::UpdateName(mode, read_name(constant(&mut r)?, remaining)?)
                } else {
                    Op::UpdateMember(mode)
                }
            }
            0x41 if profile.has_iterators() => Op::ForOfAcquire(r.u32()?),
            0x42 if profile.has_iterators() => Op::ForOfStep,
            0x43 if profile.has_iterators() => Op::ForOfRepeat,
            0x44 if profile.has_iterators() => {
                Op::ForOfHeadName(read_name(constant(&mut r)?, remaining)?)
            }
            0x45 if profile.has_iterators() => Op::ForOfSetMember,
            tag @ 0x46..=0x52 if profile.has_patterns() => match tag {
                0x46 => Op::PatternAcquire(r.u32()?),
                0x47 => Op::PatternNext(read_flag(&mut r)?),
                0x48 => Op::PatternArrayRest,
                0x49 => Op::PatternEnd,
                0x4a => Op::PatternObject,
                0x4b => Op::PatternKey,
                0x4c => {
                    let (keys, reference) = read_pattern_reference_operand(r.u32()?, profile)?;
                    let retain = read_flag(&mut r)?;
                    if let Some(reference) = reference {
                        Op::PatternGetWithReference(keys, retain, reference)
                    } else {
                        Op::PatternGet(keys, retain)
                    }
                }
                0x4d => {
                    let (keys, reference) = read_pattern_reference_operand(r.u32()?, profile)?;
                    if let Some(reference) = reference {
                        Op::PatternObjectRestWithReference(keys, reference)
                    } else {
                        Op::PatternObjectRest(keys)
                    }
                }
                0x4e => Op::PatternResolve(
                    if read_flag(&mut r)? {
                        BindingMode::Assign
                    } else {
                        BindingMode::Initialize
                    },
                    read_name(constant(&mut r)?, remaining)?,
                ),
                0x4f => Op::PatternBind,
                0x50 => Op::FormalValue,
                0x51 => Op::FormalRest,
                _ => Op::FinishFormals,
            },
            0x53 if profile.has_for_in() => Op::ForInAcquire(r.u32()?),
            0x54 if profile.has_for_in() => Op::ForInStep,
            0x55 if profile.has_for_in() => Op::ForInRepeat,
            0x56 if profile.has_spread() => Op::SpreadBegin(
                match r.byte()? {
                    0 => SpreadKind::Call,
                    1 => SpreadKind::Construct,
                    2 => SpreadKind::Array,
                    3 if profile.supports_derived_classes() => SpreadKind::SuperCall,
                    _ => return Err(WireError::Format),
                },
                r.u32()?,
            ),
            0x57 if profile.has_spread() => Op::SpreadAppend,
            0x58 if profile.has_spread() => Op::SpreadIterate,
            0x59 if profile.has_spread() => {
                let holes = r.u32()?;
                if holes == 0 {
                    return Err(WireError::Format);
                }
                Op::SpreadHoles(holes)
            }
            0x5a if profile.has_spread() => Op::SpreadEnd,
            0x5b if profile.has_object_rest_spread() => Op::ObjectLiteralBegin(r.u32()?),
            0x5c if profile.has_object_rest_spread() => {
                Op::ObjectLiteralDefine(read_string(constant(&mut r)?, remaining)?)
            }
            0x5d if profile.has_object_rest_spread() => Op::ObjectLiteralSpread,
            0x5e if profile.has_object_rest_spread() => Op::ObjectLiteralSetPrototype,
            0x5f if profile.has_object_rest_spread() => Op::ObjectLiteralEnd,
            0x60 if profile.has_object_methods() => Op::ObjectLiteralKey,
            0x61 if profile.has_object_methods() => Op::ObjectLiteralDefineComputed,
            0x62 if profile.has_object_methods() => Op::ObjectLiteralMakeNamed(r.u32()?),
            0x63 if profile.has_object_methods() => Op::ObjectLiteralMethod(r.u32()?),
            0x64 if profile.has_object_methods() => Op::SuperReference(read_mode(&mut r, 1)?),
            0x65 if profile.has_object_methods() => Op::SuperGet(read_mode(&mut r, 2)?),
            0x66 if profile.has_object_methods() => {
                let max = if profile.supports_bigint_arithmetic() {
                    8
                } else {
                    4
                };
                Op::SuperFinish(read_mode(&mut r, max)?)
            }
            0x67 if profile.has_object_methods() => Op::SuperHeadBegin,
            0x68 if profile.has_coalescing() => Op::JumpIfNotNullish(r.u32()?),
            0x69 if profile.has_exponentiation() => Op::GetMemberReference,
            0x6a if profile.has_exponentiation() => Op::SetMemberReference,
            0x6b if profile.supports_generators() => Op::GeneratorStart,
            0x6c if profile.supports_generators() => Op::Yield,
            0x6d if profile.supports_generators() => Op::YieldDelegate,
            0x6e if profile.supports_template_literals() => Op::TemplateToString,
            0x6f if profile.supports_template_literals() => {
                let n = r.u32()?;
                template_concat_parts(n)?;
                Op::TemplateConcat(n)
            }
            0x70 if profile.supports_template_literals() => {
                let n = r.u32()? as usize;
                check_template_count(n, 1, MAX_TAGGED_TEMPLATE_SEGMENTS)?;
                let mut segments = Vec::with_capacity(n);
                for _ in 0..n {
                    let cooked = match r.u32()? {
                        u32::MAX => None,
                        index => Some(read_string(
                            table.get(index as usize).ok_or(WireError::Format)?,
                            remaining,
                        )?),
                    };
                    let raw = read_string(constant(&mut r)?, remaining)?;
                    segments.push((cooked, raw));
                }
                Op::TemplateObject(segments)
            }
            0x71 | 0x76
                if tag == 0x71 && profile.supports_base_classes()
                    || tag == 0x76 && profile.supports_derived_classes() =>
            {
                let end = r.u32()?;
                let constructor = r.u32()?;
                let binding = match r.u32()? {
                    0 => None,
                    index => Some(read_name(
                        table.get((index - 1) as usize).ok_or(WireError::Format)?,
                        remaining,
                    )?),
                };
                let mode = r.byte()?;
                let inferred = r.u32()?;
                let name = match (mode, inferred, binding.is_some()) {
                    (0, 0, _) => ClassName::Binding,
                    (1, 1.., false) => ClassName::Inferred(read_string(
                        table
                            .get((inferred - 1) as usize)
                            .ok_or(WireError::Format)?,
                        remaining,
                    )?),
                    (2, 0, false) => ClassName::Computed,
                    (3, 0, false) if profile.supports_public_class_elements() => {
                        ClassName::FieldKey
                    }
                    _ => return Err(WireError::Format),
                };
                if tag == 0x76 {
                    Op::DerivedClassBegin {
                        end,
                        constructor,
                        binding,
                        name,
                        heritage: r.u32()?,
                    }
                } else {
                    Op::ClassBegin {
                        end,
                        constructor,
                        binding,
                        name,
                    }
                }
            }
            0x72 if profile.supports_base_classes() => Op::ClassKey,
            tag @ (0x73 | 0x7b)
                if (tag == 0x73 && profile.supports_base_classes())
                    || (tag == 0x7b && profile.supports_public_class_elements()) =>
            {
                let function = r.u32()?;
                let flags = r.byte()?;
                let index = r.u32()?;
                let key = match (flags, index) {
                    (0 | 1, 1..) => Some(read_string(
                        table.get((index - 1) as usize).ok_or(WireError::Format)?,
                        remaining,
                    )?),
                    (2 | 3, 0) => None,
                    _ => return Err(WireError::Format),
                };
                let is_static = flags & 1 != 0;
                if tag == 0x73 {
                    Op::ClassMethod {
                        function,
                        is_static,
                        key,
                    }
                } else {
                    Op::ClassField {
                        initializer: (function != 0).then_some(function),
                        is_static,
                        key,
                    }
                }
            }
            0x74 if profile.supports_base_classes() => Op::ClassEnd,
            0x75 if profile.supports_new_target() => Op::LoadNewTarget,
            0x77 if profile.supports_derived_classes() => Op::DerivedClassHeritage,
            0x78 if profile.supports_derived_classes() => Op::SuperCallBegin { end: r.u32()? },
            0x79 if profile.supports_derived_classes() => Op::SuperCall(r.u32()?),
            0x7a if profile.supports_derived_classes() => Op::SuperReceiverBegin { end: r.u32()? },
            0x7c if profile.supports_public_class_elements() => Op::ClassStaticBlock(r.u32()?),
            0x7d if profile.supports_public_class_elements() => Op::ClassFieldMakeNamed(r.u32()?),
            0x7e | 0x7f if profile.supports_private_class_elements() => {
                let function = r.u32()?;
                let is_static = read_flag(&mut r)?;
                let name = read_private_name(&mut r, table, remaining, true)?;
                if tag == 0x7e && function != 0 {
                    Op::ClassPrivateMethod {
                        function,
                        is_static,
                        name,
                    }
                } else if tag == 0x7f {
                    Op::ClassPrivateField {
                        initializer: (function != 0).then_some(function),
                        is_static,
                        name,
                    }
                } else {
                    return Err(WireError::Format);
                }
            }
            0x80..=0x83 if profile.supports_private_class_elements() => {
                let name = read_private_name(&mut r, table, remaining, false)?;
                match tag {
                    0x80 => Op::PrivateGet(name),
                    0x81 => Op::PrivateSet {
                        name,
                        mode: read_mode(&mut r, 1)?,
                    },
                    0x82 => Op::PrivateIn(name),
                    _ => Op::PrivateUpdate {
                        name,
                        mode: read_mode(&mut r, 3)?,
                    },
                }
            }
            0x84 if profile.supports_optional_chains_and_logical_assignment() => {
                Op::LogicalMemberBranch {
                    mode: read_mode(&mut r, 8)?,
                    target: r.u32()?,
                }
            }
            0x85 if profile.supports_async_iteration() => Op::ForAwaitAcquire(r.u32()?),
            0x86 if profile.supports_async_iteration() => Op::ForAwaitStep,
            0x87 if profile.supports_async_iteration() => Op::ForAwaitRepeat,
            0x88 if profile.supports_async_generators() => Op::AsyncGeneratorStart,
            0x89 if profile.supports_async_generators() => Op::AsyncGeneratorYield,
            0x8a if profile.supports_async_generators() => Op::AsyncGeneratorDelegate,
            0x8b if profile.supports_async_generators() => Op::AsyncGeneratorReturn,
            0x8c if profile.has_regexp() => {
                Op::RegExpLiteral(read_regexp_literal(profile, &mut r, regexp_fuel)?)
            }
            0x8d if profile.supports_bigint_arithmetic() => {
                Op::GetNameReference(read_name(constant(&mut r)?, remaining)?)
            }
            0x8e if profile.supports_bigint_arithmetic() => Op::SetNameReference(r.u32()?),
            0x8c..=0x8e => return Err(WireError::Incompatible),
            0x32..=0x84 => return Err(WireError::Incompatible),
            _ => return Err(WireError::Format),
        };
        ops.push(op);
    }
    let resolve = |target: &mut u32| -> Result<(), WireError> {
        *target = offsets
            .binary_search(target)
            .map_err(|_| WireError::ControlFlow)? as u32;
        Ok(())
    };
    for op in &mut ops {
        match op {
            Op::DerivedClassBegin { end, heritage, .. } => {
                resolve(end)?;
                resolve(heritage)?;
            }
            Op::SetNameReference(target)
            | Op::Jump(target)
            | Op::JumpIfFalse(target)
            | Op::JumpIfTrue(target)
            | Op::JumpIfNotNullish(target)
            | Op::LogicalMemberBranch { target, .. }
            | Op::ForInAcquire(target)
            | Op::ForOfAcquire(target)
            | Op::ForAwaitAcquire(target)
            | Op::PatternAcquire(target)
            | Op::SpreadBegin(_, target)
            | Op::ObjectLiteralBegin(target)
            | Op::ClassBegin { end: target, .. }
            | Op::SuperCallBegin { end: target }
            | Op::SuperReceiverBegin { end: target } => resolve(target)?,
            _ => {}
        }
    }
    Ok((ops, offsets))
}

#[cfg(test)]
mod tests {
    use super::*;

    const REGEXP_IG: [u8; 12] = [0x8c, 1, 0, 0, 0, 2, b'a', 0, b'i', 0, b'g', 0];

    #[test]
    fn regexp_immediate_bytes_are_never_branch_targets() {
        let mut code = vec![0x26, 5, 0, 0, 0];
        code.extend_from_slice(&REGEXP_IG);
        code.push(0x2f);
        let profile = ScriptProfile::RegExp43;
        assert!(decode_code(&code, &[], &mut 0, profile).is_ok());
        for immediate in 6..17 {
            code[1] = immediate;
            assert_eq!(
                decode_code(&code, &[], &mut 0, profile).unwrap_err(),
                WireError::ControlFlow,
            );
        }
        for end in 1..REGEXP_IG.len() {
            assert_eq!(
                decode_code(&REGEXP_IG[..end], &[], &mut 0, profile).unwrap_err(),
                WireError::Format,
            );
        }
    }

    #[test]
    fn regexp_verification_debits_a_shared_frontend_and_matcher_budget() {
        // Five Lex events, two Flag events, Decode, Consume, Emit,
        // Project, ValidateTerm, and BuildTerm.
        let profile = ScriptProfile::RegExp43;
        let mut fuel = 25;
        assert!(decode_code_metered(&REGEXP_IG, &[], &mut 0, profile, &mut fuel).is_ok());
        assert_eq!(fuel, 12);
        assert_eq!(
            decode_code_metered(&REGEXP_IG, &[], &mut 0, profile, &mut fuel).unwrap_err(),
            WireError::Bounds,
        );
        assert_eq!(fuel, 0);
    }

    #[test]
    fn regexp_lookahead_verifies_the_exact_literal_and_its_spent_prefix() {
        let immediate = [
            0x8c, 9, 0, 0, 0, 3, b'(', 0, b'?', 0, b'=', 0, b'(', 0, b'a', 0, b')', 0, b')', 0,
            b'\\', 0, b'1', 0, b'd', 0, b'g', 0, b'u', 0,
        ];
        let profile = ScriptProfile::RegExpLookahead44;
        let compile = crate::compiler::compile_script_for_profile;
        assert_eq!(
            compile(r"if (false) { /(?=(a))\1/dgu; }", ScriptProfile::RegExp43).unwrap_err(),
            crate::compiler::CompileError::RegExpUnsupported
        );
        assert!(compile(r"if (false) { /(?=(a))\1/dgu; }", profile).is_ok());
        assert_eq!(
            decode_code(&immediate, &[], &mut 0, ScriptProfile::RegExp43).unwrap_err(),
            WireError::Incompatible
        );
        for budget in 0..=59 {
            let mut fuel = budget;
            let decoded = decode_code_metered(&immediate, &[], &mut 0, profile, &mut fuel);
            if budget < 58 {
                assert_eq!(decoded.unwrap_err(), WireError::Bounds, "{budget}");
                assert_eq!(fuel, 0);
            } else {
                assert!(decoded.is_ok(), "{decoded:?}");
                assert_eq!(fuel, budget - 58);
            }
        }
        for (index, replacement) in [(22, b'2'), (26, b'd')] {
            let mut invalid = immediate;
            invalid[index] = replacement;
            assert_eq!(
                decode_code(&invalid, &[], &mut 0, profile).unwrap_err(),
                WireError::Format
            );
        }
        for source in [
            r"if (false) { /(?=a)*/u; }",
            r"function dormant() { return /(?=(a))\2/; }",
        ] {
            for profile in [ScriptProfile::RegExp43, profile] {
                assert_eq!(
                    compile(source, profile).unwrap_err(),
                    crate::compiler::CompileError::RegExpSyntax
                );
            }
        }
    }

    #[test]
    fn object_method_opcodes_keep_portable_indices_and_modes() {
        let ops = [
            Op::ObjectLiteralKey,
            Op::ObjectLiteralMakeNamed(258),
            Op::ObjectLiteralDefineComputed,
            Op::ObjectLiteralMethod(260),
            Op::SuperReference(1),
            Op::SuperGet(2),
            Op::SuperFinish(4),
            Op::SuperHeadBegin,
        ];
        let (bytes, offsets) =
            encode_code(&ops, &BTreeMap::new(), ScriptProfile::ObjectMethods).unwrap();
        assert_eq!(
            bytes,
            [0x60, 0x62, 2, 1, 0, 0, 0x61, 0x63, 4, 1, 0, 0, 0x64, 1, 0x65, 2, 0x66, 4, 0x67]
        );
        let decode = |bytes: &[u8], profile| decode_code(bytes, &[], &mut 0, profile);
        assert_eq!(
            decode(&bytes, ScriptProfile::ObjectMethods),
            Ok((ops.to_vec(), offsets))
        );
        assert_eq!(
            decode(&bytes, ScriptProfile::ObjectRestSpread),
            Err(WireError::Incompatible)
        );
        for index in [13, 15, 17] {
            let mut invalid = bytes.clone();
            invalid[index] = 5;
            assert_eq!(
                decode(&invalid, ScriptProfile::ObjectMethods),
                Err(WireError::Format)
            );
        }
    }

    #[test]
    fn object_literal_layout_and_immediates() {
        let name = "x".encode_utf16().collect::<Vec<_>>();
        let ops = [
            Op::ObjectLiteralBegin(7),
            Op::Undefined,
            Op::ObjectLiteralDefine(name.clone()),
            Op::Null,
            Op::ObjectLiteralSpread,
            Op::Null,
            Op::ObjectLiteralSetPrototype,
            Op::ObjectLiteralEnd,
        ];
        let key = text_key(name.iter().copied());
        let table = BTreeMap::from([(key.clone(), 0)]);
        let (bytes, offsets) = encode_code(&ops, &table, ScriptProfile::ObjectRestSpread).unwrap();
        assert_eq!(
            bytes,
            [0x5b, 15, 0, 0, 0, 0x10, 0x5c, 0, 0, 0, 0, 0x11, 0x5d, 0x11, 0x5e, 0x5f]
        );
        let profile = ScriptProfile::ObjectRestSpread;
        let decode = |bytes: &[u8]| decode_code(bytes, &[&key], &mut 32, profile);
        assert_eq!(decode(&bytes), Ok((ops.to_vec(), offsets)));
        assert_eq!(
            decode_code(&bytes, &[&key], &mut 32, ScriptProfile::IterableSpread),
            Err(WireError::Incompatible)
        );
        for (at, byte, error) in [(1, 7, WireError::ControlFlow), (7, 1, WireError::Format)] {
            let mut changed = bytes.clone();
            changed[at] = byte;
            assert_eq!(decode(&changed), Err(error));
        }
    }

    #[test]
    fn spread_instruction_layout_and_immediates() {
        let ops = [
            Op::SpreadBegin(SpreadKind::Array, 5),
            Op::Undefined,
            Op::SpreadAppend,
            Op::SpreadIterate,
            Op::SpreadHoles(2),
            Op::SpreadEnd,
        ];
        let (bytes, offsets) =
            encode_code(&ops, &BTreeMap::new(), ScriptProfile::IterableSpread).unwrap();
        // The matching end is at byte 14 in the wire image and instruction 5 in IR.
        assert_eq!(
            bytes,
            [0x56, 2, 14, 0, 0, 0, 0x10, 0x57, 0x58, 0x59, 2, 0, 0, 0, 0x5a]
        );
        let profile = ScriptProfile::IterableSpread;
        let decode = |bytes: &[u8]| decode_code(bytes, &[], &mut 0, profile);
        assert_eq!(decode(&bytes), Ok((ops.to_vec(), offsets)));
        assert_eq!(
            decode_code(&bytes, &[], &mut 0, ScriptProfile::BoundFunctions),
            Err(WireError::Incompatible)
        );
        for (at, byte, error) in [
            (1, 3, WireError::Format),
            (2, 13, WireError::ControlFlow),
            (10, 0, WireError::Format),
        ] {
            let mut changed = bytes.clone();
            changed[at] = byte;
            assert_eq!(decode(&changed), Err(error));
        }
    }
}
