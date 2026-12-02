use std::{borrow::Cow, cmp::Ordering};

use crate::{
    compiler::{Binary, ScriptProfile, Unary},
    heap::{ObjectKind, Value},
    store::StoreGroup,
};

use super::{key_units, Stop, Vm, VmResult, MAX_STRING_UNITS};

pub(super) fn truthy(value: &Value) -> bool {
    match value {
        Value::Undefined | Value::Null => false,
        Value::Bool(value) => *value,
        Value::Number(value) => *value != 0.0 && !value.is_nan(),
        Value::String(value) => !value.is_empty(),
        Value::Object(_) | Value::Native(_) | Value::Symbol(_) => true,
    }
}

fn primitive_type(value: &Value, profile: ScriptProfile) -> Value {
    Value::String(key_units(match value {
        Value::Undefined => "undefined",
        Value::Null | Value::Object(_) => "object",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Symbol(_) => "symbol",
        Value::Native(native) if native.is_callable(profile) => "function",
        Value::Native(_) => "object",
    }))
}

pub(super) fn number_string(value: f64) -> String {
    if value.is_nan() {
        "NaN".into()
    } else if value == f64::INFINITY {
        "Infinity".into()
    } else if value == f64::NEG_INFINITY {
        "-Infinity".into()
    } else if value == 0.0 {
        "0".into()
    } else if value.abs() >= 1e21 || value.abs() < 1e-6 {
        let exponent = format!("{value:e}");
        if let Some((number, power)) = exponent.split_once('e') {
            if !power.starts_with('-') {
                return format!("{number}e+{power}");
            }
        }
        exponent
    } else {
        value.to_string()
    }
}

fn js_space(ch: char) -> bool {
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
        (Value::String(a), Value::String(b)) => a == b,
        (Value::Object(a), Value::Object(b)) => a == b,
        (Value::Native(a), Value::Native(b)) => a == b,
        (Value::Symbol(a), Value::Symbol(b)) => a == b,
        _ => false,
    }
}

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn type_of(&mut self, value: &Value) -> VmResult<Value> {
        if let Value::Object(id) = value {
            if self.checked_kind(*id)? == ObjectKind::Function {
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
        if !matches!(value, Value::Object(_) | Value::Native(_)) {
            return Ok(Cow::Borrowed(value));
        }

        if self.profile.has_bindings() {
            let key = self.well_known_key("toPrimitive")?;
            let method = self.get_binding_property(value, &key, false)?;
            if !matches!(method, Value::Undefined | Value::Null) {
                let hint = Value::from(if string_hint { "string" } else { "number" });
                let result = self.call(value, &method, &[hint])?;
                if matches!(result, Value::Object(_) | Value::Native(_)) {
                    return Err(Stop::TYPE_ERROR);
                }
                return Ok(Cow::Owned(result));
            }
        }

        let methods = if string_hint {
            ["toString", "valueOf"]
        } else {
            ["valueOf", "toString"]
        };
        for method in methods {
            let method = self.get_property(value, &key_units(method))?;
            let callable = match method {
                Value::Native(native) => native.is_callable(self.profile),
                Value::Object(id) => self.heap.kind(id)? == ObjectKind::Function,
                _ => false,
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
            Value::Number(number) => key_units(&number_string(*number)),
            Value::String(units) => {
                self.charge_units(units.len())?;
                units.clone()
            }
            Value::Object(_) | Value::Native(_) => return Err(Stop::UNSUPPORTED),
            Value::Symbol(_) => return Err(Stop::TYPE_ERROR),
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
            Value::String(units) => {
                self.charge_units(units.len())?;
                number_from_string(units)
            }
            Value::Object(_) | Value::Native(_) => return Err(Stop::UNSUPPORTED),
            Value::Symbol(_) => return Err(Stop::TYPE_ERROR),
        })
    }

    pub(super) fn unary(&mut self, operator: Unary, value: &Value) -> VmResult<Value> {
        Ok(match operator {
            Unary::Not => Value::Bool(!truthy(value)),
            Unary::Plus => Value::Number(self.number(value)?),
            Unary::Minus => Value::Number(-self.number(value)?),
            Unary::Void => Value::Undefined,
            Unary::Typeof => self.type_of(value)?,
        })
    }

    fn abstract_equal(&mut self, left: &Value, right: &Value) -> VmResult<bool> {
        if std::mem::discriminant(left) == std::mem::discriminant(right) {
            if let (Value::String(a), Value::String(b)) = (left, right) {
                self.charge_units(a.len().min(b.len()))?;
            }
            return Ok(strict_equal(left, right));
        }
        match (left, right) {
            (Value::Null, Value::Undefined) | (Value::Undefined, Value::Null) => Ok(true),
            (Value::Number(_), Value::String(_)) | (Value::String(_), Value::Number(_)) => {
                Ok(self.number(left)? == self.number(right)?)
            }
            (Value::Bool(value), _) => {
                self.abstract_equal(&Value::Number(f64::from(u8::from(*value))), right)
            }
            (_, Value::Bool(value)) => {
                self.abstract_equal(left, &Value::Number(f64::from(u8::from(*value))))
            }
            (Value::Number(_) | Value::String(_), Value::Object(_) | Value::Native(_)) => {
                let right = self.primitive(right, false)?;
                self.abstract_equal(left, &right)
            }
            (Value::Object(_) | Value::Native(_), Value::Number(_) | Value::String(_)) => {
                let left = self.primitive(left, false)?;
                self.abstract_equal(&left, right)
            }
            _ => Ok(false),
        }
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
        Ok(match operator {
            Binary::Instanceof => Value::Bool(self.instance_of(left, right)?),
            Binary::In => Value::Bool(self.binding_in(left, right)?),
            Binary::StrictEqual => Value::Bool(strict_equal(left, right)),
            Binary::StrictNotEqual => Value::Bool(!strict_equal(left, right)),
            Binary::Equal => Value::Bool(self.abstract_equal(left, right)?),
            Binary::NotEqual => Value::Bool(!self.abstract_equal(left, right)?),
            Binary::Add => {
                let left = self.primitive(left, false)?;
                let right = self.primitive(right, false)?;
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
                    Value::Number(self.number(&left)? + self.number(&right)?)
                }
            }
            Binary::Subtract => Value::Number(self.number(left)? - self.number(right)?),
            Binary::Multiply => Value::Number(self.number(left)? * self.number(right)?),
            Binary::Divide => Value::Number(self.number(left)? / self.number(right)?),
            Binary::Remainder => Value::Number(self.number(left)? % self.number(right)?),
            Binary::Less | Binary::LessEqual | Binary::Greater | Binary::GreaterEqual => {
                let left = self.primitive(left, false)?;
                let right = self.primitive(right, false)?;
                let order = match (left.as_ref(), right.as_ref()) {
                    (Value::String(a), Value::String(b)) => {
                        self.charge_units(a.len().min(b.len()))?;
                        Some(a.cmp(b))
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
