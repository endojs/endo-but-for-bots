//! Edition 16 JSON.stringify over the active guest VM.

use super::*;
use crate::vm::{
    native::{argument, integer_or_infinity},
    MAX_STRING_UNITS,
};

const MAX_KEYS: usize = 65_537;
const MAX_KEY_UNITS: usize = 1_048_576;
const WORK_ENTRY: usize = 32;
const QUOTE_SCRATCH: usize = 390;
const NUMBER_TEXT_SCRATCH: usize = 128;

#[derive(Default)]
struct Chain {
    head: Option<usize>,
    tail: Option<usize>,
}

struct Segment {
    units: Vec<u16>,
    next: Option<usize>,
}

#[derive(Default)]
struct Output {
    segments: Vec<Segment>,
    units: usize,
}

impl Output {
    fn append<G: StoreGroup>(
        &mut self,
        vm: &mut Vm<'_, G>,
        chain: &mut Chain,
        units: &[u16],
    ) -> VmResult<()> {
        self.append_generated(vm, chain, units.len(), || units.to_vec())
    }

    fn append_generated<G: StoreGroup>(
        &mut self,
        vm: &mut Vm<'_, G>,
        chain: &mut Chain,
        length: usize,
        write: impl FnOnce() -> Vec<u16>,
    ) -> VmResult<()> {
        if length == 0 {
            return Ok(());
        }
        if length > MAX_STRING_UNITS - self.units {
            return Err(Stop::Resource("string-code-units"));
        }
        vm.json_usage.reserve_bytes(WORK_ENTRY + 2 * length)?;
        vm.charge(1)?;
        vm.charge_units(length)?;
        let units = write();
        debug_assert_eq!(units.len(), length);
        let index = self.segments.len();
        self.segments.push(Segment { units, next: None });
        self.units += length;
        self.join(
            chain,
            Chain {
                head: Some(index),
                tail: Some(index),
            },
        );
        Ok(())
    }

    fn join(&mut self, into: &mut Chain, from: Chain) {
        if let Some(head) = from.head {
            if let Some(tail) = into.tail {
                self.segments[tail].next = Some(head);
            } else {
                into.head = Some(head);
            }
            into.tail = from.tail;
        }
    }

    // req: JSON-STRINGIFY-TRAVERSAL-1, JSON-WORK-1
    fn quote<G: StoreGroup>(
        &mut self,
        vm: &mut Vm<'_, G>,
        chain: &mut Chain,
        input: &[u16],
    ) -> VmResult<()> {
        vm.json_usage.reserve_bytes(2 * QUOTE_SCRATCH)?;
        self.append(vm, chain, &[0x22])?;
        let mut scratch = [0; QUOTE_SCRATCH];
        let mut high = None;
        let mut scanned = 0;
        for group in input.chunks(64) {
            vm.charge_units(group.len())?;
            let mut used = 0;
            for &unit in group {
                if let Some(previous) = high.take() {
                    if (0xdc00..=0xdfff).contains(&unit) {
                        scratch[used..used + 2].copy_from_slice(&[previous, unit]);
                        used += 2;
                        continue;
                    }
                    write_escape(previous, &mut scratch, &mut used);
                }
                if (0xd800..=0xdbff).contains(&unit) {
                    high = Some(unit);
                } else {
                    write_escape(unit, &mut scratch, &mut used);
                }
            }
            scanned += group.len();
            if scanned == input.len() {
                if let Some(previous) = high.take() {
                    write_escape(previous, &mut scratch, &mut used);
                }
            }
            self.append(vm, chain, &scratch[..used])?;
        }
        self.append(vm, chain, &[0x22])?;
        vm.json_usage.release_bytes(2 * QUOTE_SCRATCH);
        Ok(())
    }

    fn indentation<G: StoreGroup>(
        &mut self,
        vm: &mut Vm<'_, G>,
        chain: &mut Chain,
        gap: &[u16],
        depth: usize,
    ) -> VmResult<()> {
        if gap.is_empty() {
            return Ok(());
        }
        self.append(vm, chain, &[0x0a])?;
        let width = gap.len() * depth;
        let mut offset = 0;
        while offset < width {
            let length = (width - offset).min(64);
            self.append_generated(vm, chain, length, || {
                (offset..offset + length)
                    .map(|index| gap[index % gap.len()])
                    .collect()
            })?;
            offset += length;
        }
        Ok(())
    }

    fn finish<G: StoreGroup>(self, vm: &mut Vm<'_, G>, chain: Chain) -> VmResult<Value> {
        vm.json_usage.reserve_bytes(1 + 2 * self.units)?;
        vm.charge(1)?;
        vm.charge_units(self.units)?;
        let mut result = Vec::with_capacity(self.units);
        let mut next = chain.head;
        while let Some(index) = next {
            let segment = &self.segments[index];
            result.extend_from_slice(&segment.units);
            next = segment.next;
        }
        vm.json_usage
            .release_bytes(self.segments.len() * WORK_ENTRY + 2 * self.units);
        vm.json_usage.release_bytes(1 + 2 * self.units);
        Ok(Value::String(result))
    }
}

fn write_escape(unit: u16, out: &mut [u16], used: &mut usize) {
    let short = match unit {
        0x08 => b'b',
        0x09 => b't',
        0x0a => b'n',
        0x0c => b'f',
        0x0d => b'r',
        0x22 => b'"',
        0x5c => b'\\',
        _ => 0,
    };
    if short != 0 {
        out[*used..*used + 2].copy_from_slice(&[0x5c, u16::from(short)]);
        *used += 2;
    } else if unit < 0x20 || (0xd800..=0xdfff).contains(&unit) {
        const HEX: &[u8] = b"0123456789abcdef";
        out[*used..*used + 2].copy_from_slice(&[0x5c, 0x75]);
        *used += 2;
        for shift in [12, 8, 4, 0] {
            out[*used] = u16::from(HEX[usize::from((unit >> shift) & 0xf)]);
            *used += 1;
        }
    } else {
        out[*used] = unit;
        *used += 1;
    }
}

enum Cursor {
    Array { index: u64, length: u64 },
    Selected(std::vec::IntoIter<PropertyKey>),
    List(usize),
}

enum VisitKey {
    Owned(PropertyKey, bool),
    List(usize),
}

impl VisitKey {
    fn borrow<'a>(&'a self, list: Option<&'a Vec<PropertyKey>>) -> &'a PropertyKey {
        match self {
            Self::Owned(key, _) => key,
            Self::List(index) => &list.expect("shared property list")[*index],
        }
    }

    fn release<G: StoreGroup>(self, vm: &mut Vm<'_, G>) {
        if let Self::Owned(key, selected) = self {
            let units = name(&key).len();
            if selected {
                vm.json_usage.release_key(1, units);
            } else {
                vm.json_usage.release_bytes(2 * units);
            }
        }
    }
}

fn name(key: &PropertyKey) -> &[u16] {
    let PropertyKey::String(units) = key else {
        unreachable!("JSON keys are Strings");
    };
    units
}

struct Container {
    holder: Value,
    cursor: Cursor,
    pending: Option<VisitKey>,
    output: Chain,
    nonempty: bool,
}

impl Container {
    fn array(&self) -> bool {
        matches!(self.cursor, Cursor::Array { .. })
    }

    fn next<G: StoreGroup>(
        &mut self,
        vm: &mut Vm<'_, G>,
        list: Option<&Vec<PropertyKey>>,
    ) -> VmResult<Option<VisitKey>> {
        Ok(match &mut self.cursor {
            Cursor::Array { index, length } if *index < *length => {
                vm.charge(1)?;
                let key = vm.json_index_key(*index)?;
                *index += 1;
                Some(VisitKey::Owned(key, false))
            }
            Cursor::Array { .. } => None,
            Cursor::Selected(keys) => {
                if keys.len() == 0 {
                    return Ok(None);
                }
                vm.charge(1)?;
                keys.next().map(|key| VisitKey::Owned(key, true))
            }
            Cursor::List(index) if *index < list.expect("shared property list").len() => {
                vm.charge(1)?;
                let key = VisitKey::List(*index);
                *index += 1;
                Some(key)
            }
            Cursor::List(_) => None,
        })
    }
}

enum Visit {
    Container(Value),
    Present(Chain),
    Omitted,
}

#[derive(Clone, Copy)]
enum Slot {
    String,
    Number,
    Boolean,
    BigInt,
    None,
}

struct Gap {
    units: [u16; 10],
    len: usize,
}

impl Gap {
    fn slice(&self) -> &[u16] {
        &self.units[..self.len]
    }
}

impl<G: StoreGroup> Vm<'_, G> {
    // req: JSON-STRINGIFY-SETUP-1, JSON-STRINGIFY-TRAVERSAL-1, JSON-WORK-1
    pub(super) fn json_stringify(&mut self, args: &[Value]) -> VmResult<Value> {
        let replacement = argument(args, 1);
        let replacer = self.json_callable(replacement)?.then_some(replacement);
        let list = if replacer.is_none() && self.is_array(replacement)? {
            Some(self.json_property_list(replacement)?)
        } else {
            None
        };
        let gap = self.json_gap(argument(args, 2))?;
        self.charge(1)?;
        let holder = Value::Object(self.heap.allocate(ObjectKind::Ordinary)?);
        let root = PropertyKey::String(Vec::new());
        self.charge(1)?;
        self.json_define_root(&holder, &root, argument(args, 0))?;
        self.charge(1)?;
        let mut output = Output::default();
        let mut frames = Vec::<Container>::new();
        let mut visit = self.json_visit(&holder, &root, replacer, &mut output)?;
        loop {
            match visit {
                Visit::Container(value) => {
                    for parent in frames.iter().rev() {
                        self.charge(1)?;
                        if json_same_object(&parent.holder, &value) {
                            return Err(Stop::TYPE_ERROR);
                        }
                    }
                    self.json_usage.reserve_frame()?;
                    self.charge(1)?;
                    let cursor = if self.is_array(&value)? {
                        Cursor::Array {
                            index: 0,
                            length: self.json_length(&value)?,
                        }
                    } else if list.is_some() {
                        Cursor::List(0)
                    } else {
                        Cursor::Selected(self.json_snapshot(&value)?.into_iter())
                    };
                    let open = if matches!(cursor, Cursor::Array { .. }) {
                        b'['
                    } else {
                        b'{'
                    };
                    let mut chain = Chain::default();
                    output.append(self, &mut chain, &[u16::from(open)])?;
                    frames.push(Container {
                        holder: value,
                        cursor,
                        pending: None,
                        output: chain,
                        nonempty: false,
                    });
                }
                completed => {
                    if frames.is_empty() {
                        return match completed {
                            Visit::Present(chain) => output.finish(self, chain),
                            _ => Ok(Value::Undefined),
                        };
                    }
                    let depth = frames.len();
                    let parent = frames.last_mut().expect("open parent");
                    let key = parent.pending.take().expect("completed child has a key");
                    let array = parent.array();
                    if array || matches!(completed, Visit::Present(_)) {
                        if parent.nonempty {
                            output.append(self, &mut parent.output, &[0x2c])?;
                        }
                        output.indentation(self, &mut parent.output, gap.slice(), depth)?;
                        if !array {
                            output.quote(
                                self,
                                &mut parent.output,
                                name(key.borrow(list.as_ref())),
                            )?;
                            output.append(self, &mut parent.output, &[0x3a])?;
                            if gap.len != 0 {
                                output.append(self, &mut parent.output, &[0x20])?;
                            }
                        }
                        if let Visit::Present(child) = completed {
                            self.charge(1)?;
                            output.join(&mut parent.output, child);
                        } else {
                            output.append(self, &mut parent.output, &[0x6e, 0x75, 0x6c, 0x6c])?;
                        }
                        parent.nonempty = true;
                    }
                    key.release(self);
                }
            }
            let depth = frames.len();
            let parent = frames.last_mut().expect("open container");
            if let Some(key) = parent.next(self, list.as_ref())? {
                visit = self.json_visit(
                    &parent.holder,
                    key.borrow(list.as_ref()),
                    replacer,
                    &mut output,
                )?;
                parent.pending = Some(key);
            } else {
                let mut completed = frames.pop().expect("open container");
                if completed.nonempty {
                    output.indentation(self, &mut completed.output, gap.slice(), depth - 1)?;
                }
                let close = if completed.array() { 0x5d } else { 0x7d };
                output.append(self, &mut completed.output, &[close])?;
                self.charge(1)?;
                self.json_usage.release_frame();
                self.json_release_value(&completed.holder);
                visit = Visit::Present(completed.output);
            }
        }
    }

    // req: JSON-STRINGIFY-VALUE-1, JSON-AUTHORITY-1, JSON-WORK-1
    fn json_visit(
        &mut self,
        holder: &Value,
        key: &PropertyKey,
        replacer: Option<&Value>,
        output: &mut Output,
    ) -> VmResult<Visit> {
        let mut value = self.json_get(holder, key)?;
        if is_object(&value) || matches!(value, Value::BigInt(_)) {
            let method = self.json_get(&value, &PropertyKey::from("toJSON"))?;
            if self.json_callable(&method)? {
                let arg = self.json_key_argument(key)?;
                let result = self.json_call(&value, &method, std::slice::from_ref(&arg))?;
                self.json_release_value(&arg);
                self.json_release_value(&value);
                value = result;
            }
            self.json_release_value(&method);
        }
        if let Some(replacer) = replacer {
            let arg = self.json_key_argument(key)?;
            let args = [arg, value];
            value = self.json_call(holder, replacer, &args)?;
            for arg in &args {
                self.json_release_value(arg);
            }
        }

        let replacement = match self.json_slot(&value)? {
            Slot::String => Some(Value::String(self.json_to_string(&value)?)),
            Slot::Number => {
                let number = Value::Number(self.json_to_number(&value)?);
                self.json_retain_value(&number)?;
                Some(number)
            }
            Slot::Boolean => {
                let value = Value::Bool(self.this_boolean_value(&value)?);
                self.json_retain_value(&value)?;
                Some(value)
            }
            Slot::BigInt => return Err(Stop::Abrupt(crate::vm::GuestError::TypeError)),
            Slot::None => None,
        };
        if let Some(replacement) = replacement {
            self.json_release_value(&value);
            value = replacement;
        }
        let mut chain = Chain::default();
        match &value {
            Value::String(units) => output.quote(self, &mut chain, units)?,
            Value::Number(number) if number.is_finite() => {
                self.charge(1)?;
                let text = crate::number::decimal(*number, self.profile);
                let mut units = [0; 32];
                for (dst, src) in units.iter_mut().zip(text.bytes()) {
                    *dst = u16::from(src);
                }
                output.append(self, &mut chain, &units[..text.len()])?;
            }
            Value::Null | Value::Number(_) => {
                output.append(self, &mut chain, &[0x6e, 0x75, 0x6c, 0x6c])?
            }
            Value::Bool(true) => output.append(self, &mut chain, &[0x74, 0x72, 0x75, 0x65])?,
            Value::Bool(false) => {
                output.append(self, &mut chain, &[0x66, 0x61, 0x6c, 0x73, 0x65])?
            }
            Value::BigInt(_) => return Err(Stop::Abrupt(crate::vm::GuestError::TypeError)),
            object if is_object(object) && !self.json_callable(object)? => {
                return Ok(Visit::Container(value))
            }
            _ => {
                self.json_release_value(&value);
                return Ok(Visit::Omitted);
            }
        }
        self.json_release_value(&value);
        Ok(Visit::Present(chain))
    }

    fn json_slot(&mut self, value: &Value) -> VmResult<Slot> {
        if !is_object(value) {
            return Ok(Slot::None);
        }
        self.charge(1)?;
        Ok(match *value {
            Value::Object(id) => match self.checked_kind(id)? {
                ObjectKind::String => Slot::String,
                ObjectKind::BooleanWrapper => Slot::Boolean,
                ObjectKind::NumberWrapper => Slot::Number,
                ObjectKind::BigIntWrapper => Slot::BigInt,
                _ => Slot::None,
            },
            Value::Native(_) if *value == self.realm_intrinsic("String.prototype") => Slot::String,
            Value::Native(_) => match self.intrinsic_scalar_data(value) {
                Some(crate::heap::BoxedScalarData::Number(_)) => Slot::Number,
                Some(crate::heap::BoxedScalarData::Boolean(_)) => Slot::Boolean,
                None => Slot::None,
            },
            _ => unreachable!(),
        })
    }

    fn json_gap(&mut self, value: &Value) -> VmResult<Gap> {
        let mut gap = Gap {
            units: [0; 10],
            len: 0,
        };
        let converted = match self.json_slot(value)? {
            Slot::Number => Some(Value::Number(self.json_to_number(value)?)),
            Slot::String => Some(Value::String(self.json_to_string(value)?)),
            _ => None,
        };
        match converted.as_ref().unwrap_or(value) {
            Value::String(units) => {
                gap.len = units.len().min(gap.units.len());
                self.charge_units(gap.len)?;
                gap.units[..gap.len].copy_from_slice(&units[..gap.len]);
            }
            Value::Number(number) => {
                self.charge(1)?;
                gap.len = integer_or_infinity(*number).clamp(0.0, 10.0) as usize;
                gap.units[..gap.len].fill(0x20);
            }
            _ => {}
        }
        if let Some(value @ Value::String(_)) = converted {
            self.json_release_value(&value);
        }
        Ok(gap)
    }

    pub(super) fn json_index_key(&mut self, index: u64) -> VmResult<PropertyKey> {
        let width = index.checked_ilog10().unwrap_or(0) as usize + 1;
        self.json_usage.reserve_bytes(2 * width)?;
        self.charge_units(width)?;
        Ok(PropertyKey::String(key_units(&index.to_string())))
    }

    pub(super) fn json_length(&mut self, value: &Value) -> VmResult<u64> {
        let length = self.json_get(value, &PropertyKey::from("length"))?;
        let number = self.json_to_number(&length)?;
        self.json_release_value(&length);
        Ok(integer_or_infinity(number).clamp(0.0, 9_007_199_254_740_991.0) as u64)
    }

    pub(super) fn json_callable(&mut self, value: &Value) -> VmResult<bool> {
        self.charge(1)?;
        self.is_callable(value)
    }

    pub(super) fn json_retain_value(&mut self, value: &Value) -> VmResult<()> {
        self.json_usage.reserve_bytes(encoded_value_width(value))
    }

    pub(super) fn json_release_value(&mut self, value: &Value) {
        self.json_usage.release_bytes(encoded_value_width(value));
    }
}

fn json_same_object(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Native(left), Value::Native(right)) => {
            if let (Some(left), Some(right)) =
                (left.intrinsic_identity(), right.intrinsic_identity())
            {
                left == right
            } else {
                left == right
            }
        }
        _ => left == right,
    }
}

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn json_define_root(
        &mut self,
        holder: &Value,
        key: &PropertyKey,
        value: &Value,
    ) -> VmResult<()> {
        let bytes = 2 + encoded_value_width(value);
        self.json_usage.reserve_bytes(bytes)?;
        self.charge((bytes as u64).div_ceil(128))?;
        self.define_own_data_property(holder, key, value)?;
        self.json_usage.release_bytes(bytes);
        Ok(())
    }

    pub(super) fn json_snapshot(&mut self, value: &Value) -> VmResult<Vec<PropertyKey>> {
        if self.is_guest_proxy(value)? {
            return self.with_guest_own_keys(value, |vm, keys| {
                let mut selected = Vec::new();
                let mut units = 0;
                for key in keys {
                    let PropertyKey::String(name) = &key else {
                        continue;
                    };
                    vm.charge(1)?;
                    if vm
                        .proxy_observed_own_property(value, &key, true)?
                        .is_some_and(|property| property.enumerable())
                    {
                        if selected.len() == MAX_KEYS {
                            return Err(Stop::Resource("json-key-count"));
                        }
                        if name.len() > MAX_KEY_UNITS - units {
                            return Err(Stop::Resource("json-key-code-units"));
                        }
                        vm.json_usage.reserve_key(1, name.len())?;
                        vm.charge_units(name.len())?;
                        units += name.len();
                        selected.push(key);
                    }
                }
                Ok(selected)
            });
        }
        let (keys, units) = self.bounded_enumerable_string_key_snapshot(
            value,
            MAX_KEYS.min(self.json_usage.remaining_keys()),
            MAX_KEY_UNITS.min(self.json_usage.remaining_key_units()),
            self.json_usage.remaining_bytes(),
        )?;
        self.json_usage.reserve_key(keys.len(), units)?;
        Ok(keys)
    }

    pub(super) fn json_key_argument(&mut self, key: &PropertyKey) -> VmResult<Value> {
        let units = name(key);
        self.json_usage.reserve_bytes(1 + 2 * units.len())?;
        self.charge_units(units.len())?;
        Ok(Value::String(units.to_vec()))
    }

    pub(super) fn json_call(
        &mut self,
        receiver: &Value,
        method: &Value,
        args: &[Value],
    ) -> VmResult<Value> {
        self.charge(1)?;
        for value in std::iter::once(receiver).chain(args) {
            match value {
                Value::String(units) => self.charge_units(units.len())?,
                Value::BigInt(bytes) => self.charge((bytes.len() as u64).div_ceil(128))?,
                _ => {}
            }
        }
        let value = self.call(receiver, method, args)?;
        self.json_retain_value(&value)?;
        self.charge(1)?;
        Ok(value)
    }

    // req: JSON-AUTHORITY-1, JSON-WORK-1
    pub(in crate::vm) fn json_get(
        &mut self,
        receiver: &Value,
        key: &PropertyKey,
    ) -> VmResult<Value> {
        self.validate_dynamic_key(key)?;
        self.get_from_property_chain(receiver, receiver, key, true, GetRead::Json)
    }

    pub(super) fn charge_json_get_target(&mut self, key: &PropertyKey) -> VmResult<()> {
        if let PropertyKey::String(units) = key {
            self.charge_units(units.len())?;
        }
        self.charge(1)
    }

    pub(super) fn json_own_value(
        &mut self,
        target: &Value,
        key: &PropertyKey,
    ) -> VmResult<Option<OwnProperty>> {
        self.charge_json_get_target(key)?;
        let Value::Object(id) = *target else {
            if let Value::Native(native) = *target {
                let Some(own) = self.native_own_property(native, key)? else {
                    return Ok(None);
                };
                if let manifest::Property::Data { value, .. } = &own.property {
                    let width = match value {
                        manifest::Value::String(text) => {
                            let units = text.encode_utf16().count();
                            self.json_usage.reserve_bytes(1 + 2 * units)?;
                            self.charge_units(units)?;
                            return Ok(Some(Self::manifest_own_descriptor(own)));
                        }
                        manifest::Value::Undefined => 1,
                        manifest::Value::NumberBits(_) => 9,
                        manifest::Value::Symbol(symbol) => {
                            encoded_value_width(&Value::Symbol(*symbol))
                        }
                        manifest::Value::Object(id) => encoded_value_width(&manifest_object(*id)),
                    };
                    self.json_usage.reserve_bytes(width)?;
                }
                return Ok(Some(Self::manifest_own_descriptor(own)));
            }
            return Ok(None);
        };
        if let PropertyKey::String(units) = key {
            if let Some(index) = index_key_for_profile(units, self.profile) {
                if self.checked_kind(id)? == ObjectKind::Uint8Array {
                    let Some(index) = index else { return Ok(None) };
                    let view = self.heap.uint8_view(id)?;
                    if index >= view.length {
                        return Ok(None);
                    }
                    self.json_usage.reserve_bytes(9)?;
                    let byte = self.heap.uint8_view_byte(view, index)?;
                    return Ok(Some(descriptor(
                        Value::Number(f64::from(byte)),
                        true,
                        true,
                        true,
                    )));
                }
            }
        }
        let point_width = match key {
            PropertyKey::String(units) => 9 + 2 * units.len(),
            // Symbol point keys have a fixed bounded representation.
            _ => 0,
        };
        self.json_usage.reserve_bytes(point_width)?;
        self.charge((point_width as u64).div_ceil(128))?;
        let mut packed = 0;
        let usage = &mut self.json_usage;
        let fuel = &mut self.fuel;
        let mut meter = |work| match work {
            PropertyReadWork::RetainedBytes(width, _) => usage.reserve_bytes(width),
            PropertyReadWork::PackedBytes(width) => {
                usage.reserve_bytes(width)?;
                packed = width;
                Self::debit(fuel, (width as u64).div_ceil(128))
            }
            PropertyReadWork::StringUnits(units) => Self::debit(fuel, (units as u64).div_ceil(64)),
            PropertyReadWork::BigIntBytes(bytes) => Self::debit(fuel, bytes as u64),
        };
        let own = match key {
            PropertyKey::String(units) => {
                self.heap
                    .own_descriptor_value(id, units, DescriptorValueRead::JsonGet, &mut meter)
            }
            _ => self.heap.own_symbol_descriptor_value(
                id,
                key.symbol_key().expect("Symbol identifier"),
                DescriptorValueRead::JsonGet,
                &mut meter,
            ),
        }?;
        self.json_usage.release_bytes(packed + point_width);
        Ok(own)
    }

    pub(super) fn json_invoke_getter(
        &mut self,
        receiver: &Value,
        getter: &Value,
    ) -> VmResult<Value> {
        if !self.json_callable(getter)? {
            return Err(invalid_code("accessor getter is not callable"));
        }
        self.json_call(receiver, getter, &[])
    }

    fn json_primitive(&mut self, value: &Value, hint: &str) -> VmResult<Option<Value>> {
        if !is_object(value) {
            return Ok(None);
        }
        let method = self.json_get(value, &self.well_known_key("toPrimitive")?)?;
        if !matches!(method, Value::Null | Value::Undefined) {
            if !self.json_callable(&method)? {
                return Err(Stop::TYPE_ERROR);
            }
            let arguments = [Value::String(self.json_ascii_string(hint)?)];
            let result = self.json_call(value, &method, &arguments);
            self.json_release_value(&arguments[0]);
            self.json_release_value(&method);
            let result = result?;
            if is_object(&result) {
                return Err(Stop::TYPE_ERROR);
            }
            return Ok(Some(result));
        }
        self.json_release_value(&method);
        let methods = if hint == "string" {
            ["toString", "valueOf"]
        } else {
            ["valueOf", "toString"]
        };
        for method in methods {
            let method = self.json_get(value, &PropertyKey::from(method))?;
            let result = if self.json_callable(&method)? {
                Some(self.json_call(value, &method, &[])?)
            } else {
                None
            };
            self.json_release_value(&method);
            if let Some(result) = result {
                if !is_object(&result) {
                    return Ok(Some(result));
                }
                self.json_release_value(&result);
            }
        }
        Err(Stop::TYPE_ERROR)
    }

    pub(in crate::vm) fn json_to_number(&mut self, value: &Value) -> VmResult<f64> {
        self.charge(1)?;
        let primitive = self.json_primitive(value, "number")?;
        let value = primitive.as_ref().unwrap_or(value);
        let scratch = if let Value::String(units) = value {
            self.json_usage.reserve_bytes(3 * units.len())?;
            self.charge_units(units.len())?;
            3 * units.len()
        } else {
            0
        };
        let result = self.number(value)?;
        self.json_usage.release_bytes(scratch);
        if let Some(primitive) = primitive {
            self.json_release_value(&primitive);
        }
        Ok(result)
    }

    pub(in crate::vm) fn json_to_string(&mut self, value: &Value) -> VmResult<Vec<u16>> {
        self.charge(1)?;
        let primitive = self.json_primitive(value, "string")?;
        let value = primitive.as_ref().unwrap_or(value);
        if let Value::String(units) = value {
            let width = 1 + 2 * units.len();
            self.json_usage.reserve_bytes(width)?;
            let result = self.string(value)?;
            if let Some(primitive) = primitive {
                self.json_release_value(&primitive);
            }
            return Ok(result);
        }
        let result = match value {
            Value::BigInt(bytes) => self.json_bigint_decimal(bytes)?,
            Value::Number(number) => {
                // The conversion-entry debit prepays binary64 formatting, and
                // the temporary ASCII text stays live through the UTF-16 copy.
                self.json_usage.reserve_bytes(NUMBER_TEXT_SCRATCH)?;
                let text = crate::number::decimal(*number, self.profile);
                let result = self.json_ascii_string(&text)?;
                drop(text);
                self.json_usage.release_bytes(NUMBER_TEXT_SCRATCH);
                result
            }
            Value::Undefined => self.json_ascii_string("undefined")?,
            Value::Null => self.json_ascii_string("null")?,
            Value::Bool(true) => self.json_ascii_string("true")?,
            Value::Bool(false) => self.json_ascii_string("false")?,
            Value::Symbol(_) | Value::DynamicSymbol(_) => return Err(Stop::TYPE_ERROR),
            _ => return Err(invalid_code("invalid JSON ToPrimitive result")),
        };
        if let Some(primitive) = primitive {
            self.json_release_value(&primitive);
        }
        Ok(result)
    }

    fn json_ascii_string(&mut self, text: &str) -> VmResult<Vec<u16>> {
        debug_assert!(text.is_ascii());
        self.json_usage.reserve_bytes(1 + 2 * text.len())?;
        self.charge_units(text.len())?;
        Ok(text.bytes().map(u16::from).collect())
    }
}

type Buckets = Vec<Option<(u64, usize)>>;

impl<G: StoreGroup> Vm<'_, G> {
    fn json_property_list(&mut self, array: &Value) -> VmResult<Vec<PropertyKey>> {
        let length = self.json_length(array)?;
        let mut keys = Vec::new();
        let mut units = 0;
        let mut buckets = Buckets::new();
        let mut hashes = Vec::new();
        for index in 0..length {
            self.charge(1)?;
            let key = self.json_index_key(index)?;
            let item = self.json_get(array, &key)?;
            self.json_usage.release_bytes(2 * name(&key).len());
            let candidate = match item {
                Value::String(units) => units,
                _ if matches!(item, Value::Number(_))
                    || matches!(self.json_slot(&item)?, Slot::String | Slot::Number) =>
                {
                    let units = self.json_to_string(&item)?;
                    self.json_release_value(&item);
                    units
                }
                _ => {
                    self.json_release_value(&item);
                    continue;
                }
            };
            self.charge(1)?;
            self.charge_units(candidate.len())?;
            let hash = json_name_hash(&candidate);
            let mut vacancy = 0;
            if !buckets.is_empty() {
                let (index, present) = self.json_find_bucket(&buckets, hash, &keys, &candidate)?;
                if present {
                    self.json_usage.release_bytes(1 + 2 * candidate.len());
                    continue;
                }
                vacancy = index;
            }
            if keys.len() >= MAX_KEYS || self.json_usage.remaining_keys() == 0 {
                return Err(Stop::Resource("json-key-count"));
            }
            if candidate.len() > (MAX_KEY_UNITS - units).min(self.json_usage.remaining_key_units())
            {
                return Err(Stop::Resource("json-key-code-units"));
            }
            if buckets.is_empty() || keys.len() == buckets.len() / 2 {
                let size = 8.max(2 * buckets.len());
                self.json_usage.reserve_bytes(WORK_ENTRY * size)?;
                self.charge(size as u64)?;
                let mut bigger = vec![None; size];
                for (index, &hash) in hashes.iter().enumerate() {
                    let slot = self.json_vacancy(&bigger, hash)?;
                    bigger[slot] = Some((hash, index));
                }
                self.json_usage.release_bytes(WORK_ENTRY * buckets.len());
                buckets = bigger;
                vacancy = self.json_vacancy(&buckets, hash)?;
            }
            let width = candidate.len();
            self.json_usage.release_bytes(1 + 2 * width);
            self.json_usage.reserve_key(1, width)?;
            self.json_usage.reserve_bytes(8)?;
            self.charge(1)?;
            buckets[vacancy] = Some((hash, keys.len()));
            keys.push(PropertyKey::String(candidate));
            hashes.push(hash);
            units += width;
        }
        self.json_usage
            .release_bytes(WORK_ENTRY * buckets.len() + 8 * hashes.len());
        Ok(keys)
    }

    fn json_find_bucket(
        &mut self,
        buckets: &Buckets,
        hash: u64,
        keys: &[PropertyKey],
        candidate: &[u16],
    ) -> VmResult<(usize, bool)> {
        let mask = buckets.len() - 1;
        let mut index = hash as usize & mask;
        loop {
            self.charge(1)?;
            let Some((entry_hash, key)) = buckets[index] else {
                return Ok((index, false));
            };
            let key = name(&keys[key]);
            if entry_hash == hash && key.len() == candidate.len() {
                self.charge_units(key.len())?;
                if key == candidate {
                    return Ok((index, true));
                }
            }
            index = (index + 1) & mask;
        }
    }

    fn json_vacancy(&mut self, buckets: &Buckets, hash: u64) -> VmResult<usize> {
        let mask = buckets.len() - 1;
        let mut index = hash as usize & mask;
        loop {
            self.charge(1)?;
            if buckets[index].is_none() {
                return Ok(index);
            }
            index = (index + 1) & mask;
        }
    }
}

fn json_name_hash(name: &[u16]) -> u64 {
    let mut hash = 14_695_981_039_346_656_037;
    for unit in name {
        for byte in unit.to_be_bytes() {
            hash = (hash ^ u64::from(byte)).wrapping_mul(1_099_511_628_211);
        }
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        heap::Heap,
        program_wire::{compile_artifact_for_profile, install_for_profile},
        store::{MemoryStore, Store},
        vm::{
            compartment_global, evaluate_delivery, promises::ActiveScript, provision_compartment,
            Frame, FuelAccounting,
        },
    };

    fn scratch(budget: u64, probe: impl FnOnce(&mut Vm<'_, <MemoryStore as Store>::Group<'_>>)) {
        scratch_with_source("", budget, probe);
    }

    fn scratch_with_source(
        source: &str,
        budget: u64,
        probe: impl FnOnce(&mut Vm<'_, <MemoryStore as Store>::Group<'_>>),
    ) {
        const PROFILE: ScriptProfile = ScriptProfile::Json61;
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        provision_compartment(&mut group, 1, &[], PROFILE).unwrap();
        if !source.is_empty() {
            let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
            install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
            assert!(matches!(
                evaluate_delivery(&mut group, 1, source, 30_000).unwrap().1,
                Some(Ok(_))
            ));
        }
        let global = compartment_global(&mut group, 1).unwrap().unwrap();
        group.begin_delivery().unwrap();
        probe(&mut Vm {
            heap: Heap::new(&mut group),
            frame: Frame::new(1, global, Value::Undefined, None, Vec::new()),
            call_depth: 0,
            private_live_owners: Default::default(),
            active_array_iterators: Vec::new(),
            executing_generators: Vec::new(),
            aggregate_error_list: Default::default(),
            reflect_list: Default::default(),
            descriptor_keys: Default::default(),
            json_usage: Default::default(),
            code_cache: Default::default(),
            meter_artifact_loads: false,
            fuel: FuelAccounting {
                schedule: PROFILE.schedule(),
                initial: budget,
                consumed: 0,
                remaining: budget,
            },
            profile: PROFILE,
            script_association: ActiveScript::Bound(None),
            output_records: 0,
            output_bytes: 0,
        });
    }

    #[test]
    fn primitive_spelling_admits_storage_before_debiting_its_copy() {
        for (value, spelling, scratch_bytes) in [
            (Value::Bool(false), "false", 0),
            (Value::Number(42.0), "42", NUMBER_TEXT_SCRATCH),
        ] {
            let width = scratch_bytes + 1 + 2 * spelling.len();
            scratch(1, |vm| {
                vm.json_usage
                    .reserve_bytes(vm.json_usage.remaining_bytes() - width + 1)
                    .unwrap();
                assert!(matches!(
                    vm.json_to_string(&value),
                    Err(Stop::Resource("json-live-bytes"))
                ));
                assert_eq!(vm.fuel.consumed, 1);
            });
            scratch(1, |vm| {
                vm.json_usage
                    .reserve_bytes(vm.json_usage.remaining_bytes() - width)
                    .unwrap();
                assert!(matches!(vm.json_to_string(&value), Err(Stop::Fuel)));
            });
            scratch(2, |vm| {
                vm.json_usage
                    .reserve_bytes(vm.json_usage.remaining_bytes() - width)
                    .unwrap();
                assert_eq!(vm.json_to_string(&value).unwrap(), key_units(spelling));
                assert_eq!(vm.fuel.remaining, 0);
            });
        }
    }

    #[test]
    fn coercion_hint_stays_reserved_across_reentrant_stringify() {
        const SOURCE: &str = r#"
            globalThis.conversion = {
                [Symbol.toPrimitive](hint) { return JSON.stringify(hint); },
            };
        "#;
        // The method and hint remain live while nested quoting holds one
        // activation, the input value, the quote scratch, and all three segments.
        let available = 9 + 13 + 128 + 13 + (2 * QUOTE_SCRATCH) + 3 * WORK_ENTRY + 16;
        for short in [false, true] {
            scratch_with_source(SOURCE, 30_000, |vm| {
                let global = Value::Object(vm.frame.global);
                let object = vm.get_property(&global, &key_units("conversion")).unwrap();
                let result = vm.with_json_activation(|vm| {
                    vm.json_usage.reserve_bytes(
                        vm.json_usage.remaining_bytes() - available + usize::from(short),
                    )?;
                    vm.json_to_string(&object)
                });
                if short {
                    assert!(
                        matches!(result, Err(Stop::Resource("json-live-bytes"))),
                        "{result:?}"
                    );
                } else {
                    assert_eq!(result.unwrap(), key_units("\"string\""));
                }
                assert_eq!(vm.json_usage, Default::default());
            });
        }
    }

    #[test]
    fn replacer_dedup_rejects_exhausted_live_keys_before_growth() {
        for (limit_count, expected) in [(true, "json-key-count"), (false, "json-key-code-units")] {
            let run = |budget, check: &mut dyn FnMut(u64)| {
                scratch(budget, |vm| {
                    let array = vm.heap.allocate_array(5).unwrap();
                    for index in 0..5 {
                        let units = key_units(&index.to_string());
                        vm.heap
                            .set_property(array, &units, &Value::String(units.clone()))
                            .unwrap();
                    }
                    let result = vm.with_json_activation(|vm| {
                        if limit_count {
                            vm.json_usage
                                .reserve_key(vm.json_usage.remaining_keys() - 4, 0)?;
                        } else {
                            vm.json_usage
                                .reserve_key(0, vm.json_usage.remaining_key_units() - 4)?;
                        }
                        // The first four entries fit, but replacing eight buckets
                        // with sixteen would exceed the remaining live bytes.
                        vm.json_usage
                            .reserve_bytes(vm.json_usage.remaining_bytes() - 500)?;
                        vm.json_property_list(&Value::Object(array))
                    });
                    assert!(matches!(result, Err(Stop::Resource(reason)) if reason == expected));
                    check(vm.fuel.consumed);
                });
            };
            let mut exact = 0;
            run(30_000, &mut |consumed| exact = consumed);
            run(exact, &mut |consumed| assert_eq!(consumed, exact));
        }
    }

    #[test]
    fn aliases_and_property_list_reuse_key_order_and_output() {
        scratch(30_000, |vm| {
            let child = vm.heap.allocate(ObjectKind::Ordinary).unwrap();
            let root = vm.heap.allocate(ObjectKind::Ordinary).unwrap();
            let list = vm.heap.allocate_array(4).unwrap();
            vm.heap
                .set_property(child, &key_units("name"), &Value::from("alias"))
                .unwrap();
            for key in ["first", "last"] {
                vm.heap
                    .set_property(root, &key_units(key), &Value::Object(child))
                    .unwrap();
            }
            for (index, key) in ["last", "name", "last", "first"].into_iter().enumerate() {
                vm.heap
                    .set_property(list, &key_units(&index.to_string()), &Value::from(key))
                    .unwrap();
            }
            let actual = vm
                .with_json_activation(|vm| {
                    vm.json_stringify(&[
                        Value::Object(root),
                        Value::Object(list),
                        Value::Number(1.0),
                    ])
                })
                .unwrap();
            assert_eq!(actual, Value::from("{\n \"last\": {\n  \"name\": \"alias\"\n },\n \"first\": {\n  \"name\": \"alias\"\n }\n}"));
            assert_eq!(vm.json_usage, Default::default());
            vm.heap
                .set_property(child, &key_units("cycle"), &Value::Object(root))
                .unwrap();
            assert!(matches!(
                vm.with_json_activation(|vm| vm.json_stringify(&[Value::Object(root)])),
                Err(Stop::Abrupt(crate::vm::GuestError::TypeError)),
            ));
            assert_eq!(vm.json_usage, Default::default());
        });
    }

    #[test]
    fn quoting_spans_fuel_chunks_and_uses_raw_utf16() {
        let mut units = vec![0x61; 63];
        units.extend([0xd800, 0xdc00, 0xd801]);
        let original = Value::String(units);
        let mut expected = vec![0x22];
        expected.extend([0x61; 63]);
        expected.extend([0xd800, 0xdc00]);
        expected.extend(key_units("\\ud801\""));
        let mut cost = 0;
        scratch(30_000, |vm| {
            let result =
                vm.with_json_activation(|vm| vm.json_stringify(std::slice::from_ref(&original)));
            assert_eq!(result.unwrap(), Value::String(expected));
            cost = vm.fuel.consumed;
        });
        scratch(cost - 1, |vm| {
            assert!(matches!(
                vm.with_json_activation(|vm| vm.json_stringify(std::slice::from_ref(&original))),
                Err(Stop::Fuel),
            ));
            assert_eq!(vm.json_usage, Default::default());
        });
    }

    #[test]
    fn omitting_a_maximum_width_name_requires_no_output_space_for_it() {
        scratch(100_000, |vm| {
            let root = vm.heap.allocate(ObjectKind::Ordinary).unwrap();
            let key = vec![0xd800; MAX_STRING_UNITS];
            vm.heap.set_property(root, &key, &Value::Undefined).unwrap();
            assert_eq!(
                vm.with_json_activation(|vm| vm.json_stringify(&[Value::Object(root)]))
                    .unwrap(),
                Value::from("{}"),
            );
        });
    }

    #[test]
    fn quoting_refuses_insufficient_scratch_before_output() {
        scratch(30_000, |vm| {
            vm.json_usage
                .reserve_bytes(vm.json_usage.remaining_bytes() - (2 * QUOTE_SCRATCH - 1))
                .unwrap();
            let mut output = Output::default();
            assert!(matches!(
                output.quote(vm, &mut Chain::default(), &[0xd800]),
                Err(Stop::Resource("json-live-bytes")),
            ));
            assert_eq!(vm.fuel.consumed, 0);
            assert!(output.segments.is_empty());
        });
    }
}
