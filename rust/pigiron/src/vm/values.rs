use std::{borrow::Cow, cmp::Ordering};

use crate::{
    compiler::{Binary, ScriptProfile, Unary},
    heap::{BigInt, DynamicSymbolId, ObjectKind, Value},
    store::StoreGroup,
};

use super::{
    bigint::{BigIntOperand, Numeric},
    key_units,
    math::to_uint32,
    Stop, Vm, VmResult, MAX_STRING_UNITS,
};

pub(super) fn truthy(value: &Value) -> bool {
    match value {
        Value::Undefined | Value::Null => false,
        Value::Bool(value) => *value,
        Value::Number(value) => *value != 0.0 && !value.is_nan(),
        Value::BigInt(payload) => payload.len() != 1,
        Value::String(value) => !value.is_empty(),
        Value::Object(_) | Value::Native(_) | Value::Symbol(_) | Value::DynamicSymbol(_) => true,
    }
}

fn primitive_type(value: &Value, profile: ScriptProfile) -> Value {
    Value::String(key_units(match value {
        Value::Undefined => "undefined",
        Value::Null | Value::Object(_) => "object",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::BigInt(_) => "bigint",
        Value::String(_) => "string",
        Value::Symbol(_) | Value::DynamicSymbol(_) => "symbol",
        Value::Native(native) if native.is_callable(profile) => "function",
        Value::Native(_) => "object",
    }))
}

pub(super) fn js_space(ch: char) -> bool {
    matches!(ch, '\u{0009}'..='\u{000d}' | '\u{0020}' | '\u{00a0}' | '\u{1680}' |
        '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' |
        '\u{3000}' | '\u{feff}')
}

fn number_from_string(units: &[u16]) -> f64 {
    let Ok(text) = String::from_utf16(units) else {
        return f64::NAN;
    };
    let text = text.trim_matches(js_space);
    match text {
        "" => return 0.0,
        "Infinity" | "+Infinity" => return f64::INFINITY,
        "-Infinity" => return f64::NEG_INFINITY,
        _ => {}
    }
    if let Some(digits) = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        return radix_number(digits, 16);
    }
    if let Some(digits) = text.strip_prefix("0o").or_else(|| text.strip_prefix("0O")) {
        return radix_number(digits, 8);
    }
    if let Some(digits) = text.strip_prefix("0b").or_else(|| text.strip_prefix("0B")) {
        return radix_number(digits, 2);
    }
    if !text
        .bytes()
        .all(|b| matches!(b, b'0'..=b'9' | b'+' | b'-' | b'.' | b'e' | b'E'))
    {
        return f64::NAN;
    }
    text.parse().unwrap_or(f64::NAN)
}

fn radix_number(text: &str, radix: u32) -> f64 {
    if text.is_empty() {
        return f64::NAN;
    }
    // Keep the first 53 significand digits, plus a guard bit and a
    // sticky bit for IEEE-754 ties-to-even rounding.
    let mut significand = 0u64;
    let mut bits = 0u32;
    let mut sticky = false;
    for digit in text.chars() {
        let Some(digit) = digit.to_digit(radix) else {
            return f64::NAN;
        };
        for shift in (0..radix.trailing_zeros()).rev() {
            let bit = (digit >> shift) & 1;
            if bits == 0 && bit == 0 {
                continue;
            }
            bits += 1;
            if bits <= 54 {
                significand = (significand << 1) | u64::from(bit);
            } else {
                sticky |= bit != 0;
            }
        }
    }
    if bits <= 53 {
        return significand as f64;
    }
    if bits > 1_024 {
        return f64::INFINITY;
    }
    let guard = significand & 1;
    significand >>= 1;
    if guard != 0 && (sticky || significand & 1 != 0) {
        significand += 1;
    }
    (significand as f64) * 2f64.powi((bits - 53) as i32)
}

fn strict_equal(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Undefined, Value::Undefined) | (Value::Null, Value::Null) => true,
        (Value::Bool(a), Value::Bool(b)) => a == b,
        (Value::Number(a), Value::Number(b)) => a == b,
        (Value::BigInt(a), Value::BigInt(b)) => a == b,
        (Value::String(a), Value::String(b)) => a == b,
        (Value::Object(a), Value::Object(b)) => a == b,
        (Value::Native(a), Value::Native(b)) => a == b,
        (Value::Symbol(a), Value::Symbol(b)) => a == b,
        (Value::DynamicSymbol(a), Value::DynamicSymbol(b)) => a == b,
        _ => false,
    }
}

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn type_of(&mut self, value: &Value) -> VmResult<Value> {
        if let Value::Object(id) = value {
            let callable = if self.profile.has_proxy() {
                self.is_callable(value)?
            } else {
                self.checked_kind(*id)? == ObjectKind::Function
            };
            if callable {
                return Ok(Value::from("function"));
            }
        }
        if let Value::Native(native) = value {
            self.check_native(*native)?;
        }
        Ok(primitive_type(value, self.profile))
    }

    pub(super) fn property_key(&mut self, value: &Value) -> VmResult<Vec<u16>> {
        let primitive = self.primitive(value, true)?;
        self.string(&primitive)
    }

    pub(super) fn primitive<'v>(
        &mut self,
        value: &'v Value,
        string_hint: bool,
    ) -> VmResult<Cow<'v, Value>> {
        self.primitive_with_hint(value, if string_hint { "string" } else { "number" })
    }

    fn primitive_default<'v>(&mut self, value: &'v Value) -> VmResult<Cow<'v, Value>> {
        let hint = if self.profile.has_guest_symbols() {
            "default"
        } else {
            "number"
        };
        self.primitive_with_hint(value, hint)
    }

    fn primitive_with_hint<'v>(
        &mut self,
        value: &'v Value,
        hint: &str,
    ) -> VmResult<Cow<'v, Value>> {
        if !matches!(value, Value::Object(_) | Value::Native(_)) {
            return Ok(Cow::Borrowed(value));
        }

        if self.profile.has_bindings() {
            let key = self.well_known_key("toPrimitive")?;
            let method = self.get_binding_property(value, &key, false)?;
            if !matches!(method, Value::Undefined | Value::Null) {
                if self.profile.has_exact_math() && !self.is_callable(&method)? {
                    return Err(Stop::TYPE_ERROR);
                }
                let hint = Value::from(hint);
                let result = self.call(value, &method, &[hint])?;
                if matches!(result, Value::Object(_) | Value::Native(_)) {
                    return Err(Stop::TYPE_ERROR);
                }
                return Ok(Cow::Owned(result));
            }
        }

        let methods = if hint == "string" {
            ["toString", "valueOf"]
        } else {
            ["valueOf", "toString"]
        };
        for method in methods {
            let method = self.get_property(value, &key_units(method))?;
            let callable = if self.profile.has_proxy() {
                self.is_callable(&method)?
            } else {
                match method {
                    Value::Native(native) => native.is_callable(self.profile),
                    Value::Object(id) => self.heap.kind(id)? == ObjectKind::Function,
                    _ => false,
                }
            };
            if callable {
                let result = self.call(value, &method, &[])?;
                if !matches!(result, Value::Object(_) | Value::Native(_)) {
                    return Ok(Cow::Owned(result));
                }
            }
        }
        Err(Stop::TYPE_ERROR)
    }

    pub(super) fn string(&mut self, value: &Value) -> VmResult<Vec<u16>> {
        Ok(match value {
            Value::Undefined => key_units("undefined"),
            Value::Null => key_units("null"),
            Value::Bool(false) => key_units("false"),
            Value::Bool(true) => key_units("true"),
            Value::Number(number) => key_units(&crate::number::decimal(*number, self.profile)),
            Value::BigInt(payload) => self.bigint_decimal(payload)?,
            Value::String(units) => {
                self.charge_units(units.len())?;
                units.clone()
            }
            Value::Object(_) | Value::Native(_) => return Err(Stop::UNSUPPORTED),
            Value::Symbol(_) | Value::DynamicSymbol(_) => return Err(Stop::TYPE_ERROR),
        })
    }

    pub(super) fn number(&mut self, value: &Value) -> VmResult<f64> {
        if matches!(value, Value::Object(_) | Value::Native(_)) {
            let primitive = self.primitive(value, false)?;
            return self.number(&primitive);
        }
        Ok(match value {
            Value::Undefined => f64::NAN,
            Value::Null | Value::Bool(false) => 0.0,
            Value::Bool(true) => 1.0,
            Value::Number(number) => *number,
            Value::BigInt(_) => return Err(Stop::TYPE_ERROR),
            Value::String(units) => {
                self.charge_units(units.len())?;
                number_from_string(units)
            }
            Value::Object(_) | Value::Native(_) => return Err(Stop::UNSUPPORTED),
            Value::Symbol(_) | Value::DynamicSymbol(_) => return Err(Stop::TYPE_ERROR),
        })
    }

    pub(super) fn metered_number(&mut self, input: &Value) -> VmResult<f64> {
        self.charge(1)?;
        self.number(input)
    }

    pub(super) fn unary(&mut self, operator: Unary, value: &Value) -> VmResult<Value> {
        Ok(match operator {
            Unary::BitNot => {
                let number = if self.profile.has_bigint_operators() {
                    match self.operator_numeric(value)? {
                        Numeric::Number(number) => number,
                        Numeric::BigInt(integer) => return self.bigint_bitwise(&integer, None),
                    }
                } else {
                    self.numeric_number(value, true)?
                };
                self.charge(1)?;
                Value::Number(f64::from(!to_uint32(number) as i32))
            }
            Unary::Not => Value::Bool(!truthy(value)),
            Unary::Plus => Value::Number(self.number(value)?),
            Unary::Minus => {
                let primitive = self.primitive(value, false)?;
                match primitive.as_ref() {
                    Value::BigInt(payload) if self.profile.supports_bigint_arithmetic() => {
                        self.bigint_arithmetic(payload, BigIntOperand::Negate)?
                    }
                    Value::BigInt(payload) => {
                        self.charge_bigint_width(payload)?;
                        Value::BigInt(payload.negated())
                    }
                    number => Value::Number(-self.number(number)?),
                }
            }
            Unary::Void => Value::Undefined,
            Unary::Typeof => self.type_of(value)?,
        })
    }

    pub(super) fn validate_equality_symbols(
        &mut self,
        left: &Value,
        right: &Value,
        seen: &mut [Option<DynamicSymbolId>; 2],
    ) -> VmResult<()> {
        for value in [left, right] {
            if let Value::DynamicSymbol(id) = value {
                if !seen.contains(&Some(*id)) {
                    self.validate_dynamic_symbol(*id)?;
                    let slot = seen
                        .iter_mut()
                        .find(|slot| slot.is_none())
                        .ok_or_else(|| super::invalid_code("too many Symbol equality operands"))?;
                    *slot = Some(*id);
                }
            }
        }
        Ok(())
    }

    fn abstract_equal(
        &mut self,
        left: &Value,
        right: &Value,
        seen: &mut [Option<DynamicSymbolId>; 2],
    ) -> VmResult<bool> {
        self.validate_equality_symbols(left, right, seen)?;
        if std::mem::discriminant(left) == std::mem::discriminant(right) {
            if let (Value::String(a), Value::String(b)) = (left, right) {
                self.charge_units(a.len().min(b.len()))?;
            }
            self.charge_bigint_equality(left, right)?;
            return Ok(strict_equal(left, right));
        }
        match (left, right) {
            (Value::Null, Value::Undefined) | (Value::Undefined, Value::Null) => Ok(true),
            (Value::BigInt(integer), other @ (Value::Number(_) | Value::String(_)))
            | (other @ (Value::Number(_) | Value::String(_)), Value::BigInt(integer)) => {
                if !self.profile.has_bigint_comparisons() {
                    return Err(Stop::UNSUPPORTED);
                }
                Ok(self.compare_bigint_primitive(integer, other)? == Some(Ordering::Equal))
            }
            (Value::Number(_), Value::String(_)) | (Value::String(_), Value::Number(_)) => {
                Ok(self.number(left)? == self.number(right)?)
            }
            (Value::Bool(value), _) => {
                self.abstract_equal(&Value::Number(f64::from(u8::from(*value))), right, seen)
            }
            (_, Value::Bool(value)) => {
                self.abstract_equal(left, &Value::Number(f64::from(u8::from(*value))), seen)
            }
            (primitive, Value::Object(_) | Value::Native(_))
                if self.equality_object_coercion(primitive) =>
            {
                let right = self.primitive_default(right)?;
                self.abstract_equal(left, &right, seen)
            }
            (Value::Object(_) | Value::Native(_), primitive)
                if self.equality_object_coercion(primitive) =>
            {
                let left = self.primitive_default(left)?;
                self.abstract_equal(&left, right, seen)
            }
            _ => Ok(false),
        }
    }

    // req: BIGINT-COMPARE-NUMBER-1, BIGINT-COMPARE-INTEGER-1, BIGINT-COMPARE-STRING-1
    fn compare_bigint_primitive(
        &mut self,
        integer: &BigInt,
        primitive: &Value,
    ) -> VmResult<Option<Ordering>> {
        match primitive {
            Value::BigInt(right) => self.compare_bigints(integer, right).map(Some),
            Value::String(text) => self.compare_bigint_string(integer, text),
            other => {
                let number = self.number(other)?;
                self.compare_bigint_number(integer, number)
            }
        }
    }

    fn equality_object_coercion(&self, value: &Value) -> bool {
        matches!(
            value,
            Value::Number(_) | Value::String(_) | Value::BigInt(_)
        ) || (self.profile.has_guest_symbols()
            && matches!(value, Value::Symbol(_) | Value::DynamicSymbol(_)))
    }

    // req: BIGINT-OPS-BINARY-1
    fn arithmetic_binary(
        &mut self,
        operator: Binary,
        left: &Value,
        right: &Value,
    ) -> VmResult<Value> {
        let (left, right) = if self.profile.supports_bigint_arithmetic() {
            let left = self.numeric_value(left)?;
            let right = self.numeric_value(right)?;
            match (left, right) {
                (Numeric::Number(left), Numeric::Number(right)) => (left, right),
                (Numeric::BigInt(left), Numeric::BigInt(right)) => {
                    return self.bigint_arithmetic(&left, BigIntOperand::Guest(operator, &right));
                }
                _ => return Err(Stop::TYPE_ERROR),
            }
        } else {
            self.numeric_pair(left, right, false, false)?
        };
        Ok(Value::Number(match operator {
            Binary::Add => left + right,
            Binary::Subtract => left - right,
            Binary::Multiply => left * right,
            Binary::Divide => left / right,
            Binary::Remainder => left % right,
            _ => unreachable!("arithmetic operator"),
        }))
    }

    fn operator_numeric(&mut self, value: &Value) -> VmResult<Numeric> {
        self.charge(1)?;
        self.numeric_value(value)
    }

    pub(super) fn binary(
        &mut self,
        operator: Binary,
        left: &Value,
        right: &Value,
    ) -> VmResult<Value> {
        if let (Value::String(a), Value::String(b)) = (left, right) {
            if matches!(operator, Binary::StrictEqual | Binary::StrictNotEqual) {
                self.charge_units(a.len().min(b.len()))?;
            }
        }
        let mut seen = [None; 2];
        if matches!(operator, Binary::StrictEqual | Binary::StrictNotEqual) {
            self.validate_equality_symbols(left, right, &mut seen)?;
            self.charge_bigint_equality(left, right)?;
        }
        Ok(match operator {
            Binary::Instanceof => Value::Bool(self.instance_of(left, right)?),
            Binary::In => Value::Bool(self.binding_in(left, right)?),
            Binary::StrictEqual => Value::Bool(strict_equal(left, right)),
            Binary::StrictNotEqual => Value::Bool(!strict_equal(left, right)),
            Binary::Equal => Value::Bool(self.abstract_equal(left, right, &mut seen)?),
            Binary::NotEqual => Value::Bool(!self.abstract_equal(left, right, &mut seen)?),
            Binary::Add => {
                let left = self.primitive_default(left)?;
                let right = self.primitive_default(right)?;
                if matches!(left.as_ref(), Value::String(_))
                    || matches!(right.as_ref(), Value::String(_))
                {
                    let mut left = self.string(&left)?;
                    let right = self.string(&right)?;
                    let length = left.len() + right.len();
                    if length > MAX_STRING_UNITS {
                        return Err(Stop::Resource("string-code-units"));
                    }
                    self.charge_units(length)?;
                    left.extend(right);
                    Value::String(left)
                } else {
                    self.arithmetic_binary(operator, &left, &right)?
                }
            }
            Binary::Subtract | Binary::Multiply | Binary::Divide | Binary::Remainder => {
                self.arithmetic_binary(operator, left, right)?
            }
            Binary::Exponentiate
            | Binary::BitAnd
            | Binary::BitOr
            | Binary::BitXor
            | Binary::ShiftLeft
            | Binary::ShiftRight
            | Binary::UnsignedShiftRight => {
                let (left, right) = if self.profile.has_bigint_operators() {
                    let left = self.operator_numeric(left)?;
                    let right = self.operator_numeric(right)?;
                    match (left, right) {
                        (Numeric::Number(left), Numeric::Number(right)) => (left, right),
                        (Numeric::BigInt(left), Numeric::BigInt(right)) => {
                            return match operator {
                                Binary::Exponentiate => self.bigint_power(&left, &right),
                                Binary::ShiftLeft | Binary::ShiftRight => {
                                    self.bigint_shift(&left, &right, operator == Binary::ShiftLeft)
                                }
                                Binary::UnsignedShiftRight => Err(Stop::TYPE_ERROR),
                                _ => self.bigint_bitwise(&left, Some((operator, &right))),
                            };
                        }
                        _ => return Err(Stop::TYPE_ERROR),
                    }
                } else {
                    self.numeric_pair(left, right, true, operator == Binary::UnsignedShiftRight)?
                };
                if operator == Binary::Exponentiate {
                    return self.number_power_result(left, right);
                }
                self.charge(1)?;
                let left = to_uint32(left);
                let right = to_uint32(right);
                let shift = right & 31;
                let result = match operator {
                    Binary::BitAnd => (left & right) as i32,
                    Binary::BitOr => (left | right) as i32,
                    Binary::BitXor => (left ^ right) as i32,
                    Binary::ShiftLeft => (left << shift) as i32,
                    Binary::ShiftRight => (left as i32) >> shift,
                    Binary::UnsignedShiftRight => {
                        return Ok(Value::Number(f64::from(left >> shift)));
                    }
                    _ => unreachable!("bitwise operator"),
                };
                Value::Number(f64::from(result))
            }
            Binary::Less | Binary::LessEqual | Binary::Greater | Binary::GreaterEqual => {
                let left = self.primitive(left, false)?;
                let right = self.primitive(right, false)?;
                let order = match (left.as_ref(), right.as_ref()) {
                    (Value::String(a), Value::String(b)) => {
                        self.charge_units(a.len().min(b.len()))?;
                        Some(a.cmp(b))
                    }
                    (Value::BigInt(integer), other) if self.profile.has_bigint_comparisons() => {
                        self.compare_bigint_primitive(integer, other)?
                    }
                    (other, Value::BigInt(integer)) if self.profile.has_bigint_comparisons() => {
                        self.compare_bigint_primitive(integer, other)?
                            .map(Ordering::reverse)
                    }
                    (Value::BigInt(_), Value::String(_)) | (Value::String(_), Value::BigInt(_)) => {
                        return Err(Stop::UNSUPPORTED);
                    }
                    (Value::BigInt(_), _) | (_, Value::BigInt(_)) => {
                        // Other primitives still run their required ToNumeric, including
                        // Symbol's TypeError, before reaching BigInt comparison.
                        self.numeric(left.as_ref(), false)?;
                        self.numeric(right.as_ref(), false)?;
                        return Err(Stop::UNSUPPORTED);
                    }
                    _ => self.number(&left)?.partial_cmp(&self.number(&right)?),
                };
                Value::Bool(matches!(
                    (operator, order),
                    (Binary::Less | Binary::LessEqual, Some(Ordering::Less))
                        | (
                            Binary::Greater | Binary::GreaterEqual,
                            Some(Ordering::Greater)
                        )
                        | (
                            Binary::LessEqual | Binary::GreaterEqual,
                            Some(Ordering::Equal)
                        )
                ))
            }
        })
    }
}
