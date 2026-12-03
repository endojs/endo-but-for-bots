//! Native RegExp construction and descriptor methods.

use std::borrow::Cow;

use crate::{
    heap::{
        regexp::{RegExpReservation, LAST_INDEX},
        ObjectId, Value,
    },
    regexp::{compile_pattern, CompileError},
    store::StoreGroup,
};

use super::{
    invalid_code, native::argument, realm::PropertyKey, values::truthy, Stop, Vm, VmResult,
    MAX_STRING_UNITS,
};

const FLAG_KEYS: [(&str, u8); 8] = [
    ("hasIndices", b'd'),
    ("global", b'g'),
    ("ignoreCase", b'i'),
    ("multiline", b'm'),
    ("dotAll", b's'),
    ("unicode", b'u'),
    ("unicodeSets", b'v'),
    ("sticky", b'y'),
];

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn regexp_brand(&mut self, value: &Value) -> VmResult<Option<ObjectId>> {
        if let Value::Object(id) = value {
            if self.heap.is_regexp(*id)? {
                return Ok(Some(*id));
            }
        }
        Ok(None)
    }

    pub(super) fn construct_regexp(
        &mut self,
        constructor: &Value,
        new_target: Option<&Value>,
        args: &[Value],
    ) -> VmResult<Value> {
        let pattern = argument(args, 0);
        let explicit_flags = argument(args, 1);
        let matcher = if is_object(pattern) {
            self.iterator_get(pattern, &self.well_known_key("match")?)?
        } else {
            Value::Undefined
        };
        let is_regexp = if matcher != Value::Undefined {
            truthy(&matcher)
        } else {
            self.regexp_brand(pattern)?.is_some()
        };
        if new_target.is_none()
            && is_regexp
            && *explicit_flags == Value::Undefined
            && self.iterator_get(pattern, &PropertyKey::from("constructor"))? == *constructor
        {
            return Ok(pattern.clone());
        }

        let (source, flags) = if let Some(id) = self.regexp_brand(pattern)? {
            let data = self
                .heap
                .regexp_data(id, |work| Self::debit(&mut self.fuel, work))?;
            let flags = if *explicit_flags == Value::Undefined {
                Cow::Owned(Value::String(
                    data.flags.into_iter().map(u16::from).collect(),
                ))
            } else {
                Cow::Borrowed(explicit_flags)
            };
            (Cow::Owned(Value::String(data.source)), flags)
        } else if is_regexp {
            let source = self.iterator_get(pattern, &PropertyKey::from("source"))?;
            let flags = if *explicit_flags == Value::Undefined {
                Cow::Owned(self.iterator_get(pattern, &PropertyKey::from("flags"))?)
            } else {
                Cow::Borrowed(explicit_flags)
            };
            (Cow::Owned(source), flags)
        } else {
            (Cow::Borrowed(pattern), Cow::Borrowed(explicit_flags))
        };

        let prototype = self
            .native_allocation_prototype(new_target.unwrap_or(constructor), "RegExp.prototype")?;
        // Tuple 43 reserves an identity before converting the arguments.
        // Tuple 44 reserves only after the selected leaf has built the pattern.
        let (reservation, prototype) = if self.profile == crate::compiler::ScriptProfile::RegExp43 {
            (Some(self.reserve_regexp(prototype)?), Value::Undefined)
        } else {
            (None, prototype)
        };
        let source = self.regexp_constructor_string(&source)?;
        let flags = self.regexp_constructor_string(&flags)?;
        let (compiled, spent) = compile_pattern(self.profile, &source, &flags, self.fuel.remaining);
        self.charge(spent)?;
        match compiled {
            Ok(_) => {
                let reservation = match reservation {
                    Some(reservation) => reservation,
                    None => self.reserve_regexp(prototype)?,
                };
                self.install_regexp(reservation, &source, &flags)
            }
            Err(CompileError::Syntax) => Err(Stop::SYNTAX_ERROR),
            Err(CompileError::Unsupported) => Err(Stop::UNSUPPORTED),
            Err(CompileError::Fuel) => Err(Stop::Fuel),
            Err(CompileError::Limit(resource)) => Err(Stop::Resource(resource)),
            Err(CompileError::Invariant) => Err(invalid_code("invalid RegExp compiler state")),
        }
    }

    fn regexp_constructor_string(&mut self, value: &Value) -> VmResult<Vec<u16>> {
        if *value == Value::Undefined {
            return Ok(Vec::new());
        }
        let string = self.regexp_to_string_value(value)?;
        if string.len() > MAX_STRING_UNITS {
            return Err(Stop::Resource("string-code-units"));
        }
        Ok(string)
    }

    pub(super) fn regexp_to_string_value(&mut self, value: &Value) -> VmResult<Vec<u16>> {
        let primitive = self.primitive(value, true)?;
        self.string(&primitive)
    }

    fn reserve_regexp(&mut self, prototype: Value) -> VmResult<RegExpReservation> {
        self.charge(1)?;
        Ok(self.heap.reserve_regexp(prototype)?)
    }

    fn install_regexp(
        &mut self,
        reservation: RegExpReservation,
        source: &[u16],
        flags: &[u16],
    ) -> VmResult<Value> {
        let mut bytes = [0; FLAG_KEYS.len()];
        let bytes = bytes
            .get_mut(..flags.len())
            .ok_or_else(|| invalid_code("too many verified RegExp flags"))?;
        for (byte, unit) in bytes.iter_mut().zip(flags) {
            *byte =
                u8::try_from(*unit).map_err(|_| invalid_code("non-ASCII verified RegExp flag"))?;
        }
        self.charge(1)?;
        self.charge_units(source.len() + flags.len())?;
        let instance = Value::Object(self.heap.install_regexp(reservation, source, bytes)?);
        self.regexp_set_last_index(&instance, &PropertyKey::String(LAST_INDEX.to_vec()), 0)?;
        Ok(instance)
    }

    pub(super) fn regexp_literal(&mut self, source: &[u16], flags: &[u16]) -> VmResult<Value> {
        let reservation = self.reserve_regexp(self.realm_intrinsic("RegExp.prototype"))?;
        self.install_regexp(reservation, source, flags)
    }

    pub(super) fn regexp_flag(&mut self, receiver: &Value, flag: u8) -> VmResult<Value> {
        if let Some(id) = self.regexp_brand(receiver)? {
            self.charge(1)?;
            return Ok(Value::Bool(self.heap.regexp_flags(id)?.contains(&flag)));
        }
        if *receiver == self.realm_intrinsic("RegExp.prototype") {
            return Ok(Value::Undefined);
        }
        Err(Stop::TYPE_ERROR)
    }

    pub(super) fn regexp_source(&mut self, receiver: &Value) -> VmResult<Value> {
        let Some(id) = self.regexp_brand(receiver)? else {
            if *receiver == self.realm_intrinsic("RegExp.prototype") {
                self.charge_units(4)?;
                return Ok(Value::from("(?:)"));
            }
            return Err(Stop::TYPE_ERROR);
        };
        let data = self
            .heap
            .regexp_data(id, |work| Self::debit(&mut self.fuel, work))?;
        if data.source.is_empty() {
            self.charge_units(4)?;
            return Ok(Value::from("(?:)"));
        }
        let mut width = 0;
        visit_escaped_source(
            &data.source,
            || self.charge(1),
            |piece| {
                width += piece.len();
                if width > MAX_STRING_UNITS {
                    return Err(Stop::Resource("string-code-units"));
                }
                Ok(())
            },
        )?;
        self.charge_units(width)?;
        let mut result = Vec::new();
        result
            .try_reserve_exact(width)
            .map_err(|_| Stop::Resource("regexp-allocation"))?;
        visit_escaped_source(
            &data.source,
            || Ok(()),
            |piece| {
                result.extend_from_slice(piece);
                Ok(())
            },
        )?;
        Ok(Value::String(result))
    }

    pub(super) fn regexp_flags(&mut self, receiver: &Value) -> VmResult<Value> {
        if !is_object(receiver) {
            return Err(Stop::TYPE_ERROR);
        }
        let mut flags = Vec::with_capacity(FLAG_KEYS.len());
        for (name, flag) in FLAG_KEYS {
            if truthy(&self.iterator_get(receiver, &PropertyKey::from(name))?) {
                flags.push(u16::from(flag));
            }
        }
        Ok(Value::String(flags))
    }

    pub(super) fn regexp_to_string(&mut self, receiver: &Value) -> VmResult<Value> {
        if !is_object(receiver) {
            return Err(Stop::TYPE_ERROR);
        }
        let source = self.iterator_get(receiver, &PropertyKey::from("source"))?;
        let source = self.regexp_to_string_value(&source)?;
        let flags = self.iterator_get(receiver, &PropertyKey::from("flags"))?;
        let flags = self.regexp_to_string_value(&flags)?;
        let width = source.len() + flags.len() + 2;
        if width > MAX_STRING_UNITS {
            return Err(Stop::Resource("string-code-units"));
        }
        self.charge_units(width)?;
        let mut result = Vec::new();
        result
            .try_reserve_exact(width)
            .map_err(|_| Stop::Resource("regexp-allocation"))?;
        result.push(0x2f);
        result.extend(source);
        result.push(0x2f);
        result.extend(flags);
        Ok(Value::String(result))
    }
}

fn is_object(value: &Value) -> bool {
    matches!(value, Value::Object(_) | Value::Native(_))
}

fn visit_escaped_source(
    mut source: &[u16],
    mut visit_unit: impl FnMut() -> VmResult<()>,
    mut emit: impl FnMut(&[u16]) -> VmResult<()>,
) -> VmResult<()> {
    let mut in_class = false;
    while let Some((&first, tail)) = source.split_first() {
        visit_unit()?;
        source = tail;
        if first == 0x5c {
            if let Some((&escaped, tail)) = source.split_first() {
                visit_unit()?;
                source = tail;
                emit(escaped_terminator(escaped).unwrap_or(&[first, escaped]))?;
                continue;
            }
        }
        if let Some(replacement) = escaped_terminator(first) {
            emit(replacement)?;
        } else if first == 0x2f && !in_class {
            emit(&[0x5c, first])?;
        } else {
            emit(&[first])?;
            match first {
                0x5b => in_class = true,
                0x5d => in_class = false,
                _ => {}
            }
        }
    }
    Ok(())
}

fn escaped_terminator(unit: u16) -> Option<&'static [u16]> {
    Some(match unit {
        0x000a => &[0x5c, 0x6e],
        0x000d => &[0x5c, 0x72],
        0x2028 => &[0x5c, 0x75, 0x32, 0x30, 0x32, 0x38],
        0x2029 => &[0x5c, 0x75, 0x32, 0x30, 0x32, 0x39],
        _ => return None,
    })
}
