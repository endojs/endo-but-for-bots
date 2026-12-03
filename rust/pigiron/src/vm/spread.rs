//! Evaluate spread lists with private, point-addressed accumulators.

use crate::{
    compiler::SpreadKind,
    heap::spread::{
        decode_spread_value, spread_header_change, spread_key, spread_value_width, SpreadHeader,
        SpreadOwner, MAX_SPREAD_BYTES, MAX_SPREAD_ENTRIES, MAX_SPREAD_TOTAL_BYTES,
        MAX_SPREAD_TOTAL_ENTRIES, MAX_SPREAD_VALUE_BYTES, SPREAD_BUILDER_PREFIX,
        SPREAD_CALLEE_PREFIX, SPREAD_ENTRY_PREFIX, SPREAD_RECEIVER_PREFIX,
    },
};

use super::{invalid_code, key_units, Change, Stop, StoreGroup, Value, Vm, VmResult};

struct LoadedSpread<'a> {
    entries: &'a [(u32, Value)],
    receiver: &'a Value,
    callee: &'a Value,
}

pub(super) struct ActiveSpread {
    pub(super) id: u64,
    pub(super) header: SpreadHeader,
    pub(super) begin: usize,
    pub(super) end: usize,
    pub(super) base: usize,
    // Enclosing builders cannot change while this builder is on top.
    pub(super) enclosing_entries: u32,
    pub(super) enclosing_bytes: u32,
}

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn spread_begin(
        &mut self,
        kind: SpreadKind,
        begin: usize,
        byte_offset: u32,
        end: usize,
    ) -> VmResult<()> {
        if self.private_region_count() >= 256 {
            return Err(Stop::Resource("private-regions"));
        }
        let callee = if matches!(kind, SpreadKind::Call | SpreadKind::Construct) {
            Some(self.pop()?)
        } else {
            None
        };
        let receiver = if kind == SpreadKind::Call {
            Some(self.pop()?)
        } else {
            None
        };
        let values = callee.iter().chain(receiver.iter());
        let mut bytes = 0;
        for value in values.clone() {
            bytes += checked_spread_width(value)?;
        }
        let (enclosing_entries, enclosing_bytes) = self.check_spread_quota(0, bytes)?;
        self.charge(1)?;
        let id = self
            .heap
            .next_spread_id()?
            .ok_or(Stop::Resource("spread-identities"))?;
        self.charge(1)?;
        for value in values {
            self.charge(1)?;
            self.charge_spread_string(value)?;
        }
        for (value, prefix) in [
            (callee.as_ref(), SPREAD_CALLEE_PREFIX),
            (receiver.as_ref(), SPREAD_RECEIVER_PREFIX),
        ] {
            if let Some(value @ Value::BigInt(_)) = value {
                self.meter_bigint_point_write(&spread_key(prefix, id, None), value, 0)?;
            }
        }
        let header = SpreadHeader {
            begin: byte_offset,
            kind,
            owner: SpreadOwner::Active,
            next: 0,
            entries: 0,
            bytes,
        };
        self.heap
            .install_spread(id, header, callee.as_ref(), receiver.as_ref())?;
        self.frame.spreads.push(ActiveSpread {
            id,
            header,
            begin,
            end,
            base: self.frame.operands.len(),
            enclosing_entries,
            enclosing_bytes,
        });
        Ok(())
    }

    fn check_spread_quota(&self, extra_entries: u32, extra_bytes: u32) -> VmResult<(u32, u32)> {
        let (entries, bytes) = self.frame.spreads.last().map_or((0, 0), |top| {
            (
                top.enclosing_entries + top.header.entries,
                top.enclosing_bytes + top.header.bytes,
            )
        });
        if extra_entries > MAX_SPREAD_TOTAL_ENTRIES - entries {
            return Err(Stop::Resource("spread-activation-entries"));
        }
        if extra_bytes > MAX_SPREAD_TOTAL_BYTES - bytes {
            return Err(Stop::Resource("spread-activation-bytes"));
        }
        Ok((entries, bytes))
    }

    fn charge_spread_string(&mut self, value: &Value) -> VmResult<()> {
        if let Value::String(units) = value {
            self.charge_units(units.len())?;
        }
        Ok(())
    }

    fn spread_state(&self, extra_operands: usize) -> VmResult<&ActiveSpread> {
        let spread = self
            .frame
            .spreads
            .last()
            .ok_or_else(|| invalid_code("missing active spread builder"))?;
        if spread.header.owner != SpreadOwner::Active
            || spread.base + extra_operands != self.frame.operands.len()
        {
            return Err(invalid_code("invalid active spread builder layout"));
        }
        Ok(spread)
    }

    pub(super) fn spread_append(&mut self) -> VmResult<()> {
        self.spread_state(1)?;
        let value = self.pop()?;
        self.spread_push_value(&value)
    }

    pub(super) fn spread_iterate(&mut self) -> VmResult<()> {
        self.spread_state(1)?;
        let iterable = self.pop()?;
        let mut iterator = self.get_iterator(&iterable)?;
        while let Some(value) = self.iterator_step_value(&mut iterator)? {
            self.spread_push_value(&value)?;
        }
        Ok(())
    }

    fn spread_push_value(&mut self, value: &Value) -> VmResult<()> {
        let spread = self.spread_state(0)?;
        let (id, mut header) = (spread.id, spread.header);
        let bytes = checked_spread_width(value)?;
        if header.entries == MAX_SPREAD_ENTRIES {
            return Err(Stop::Resource("spread-entries"));
        }
        if header.bytes + bytes > MAX_SPREAD_BYTES {
            return Err(Stop::Resource("spread-bytes"));
        }
        let index = header.next;
        header.next = index.checked_add(1).ok_or(Stop::Resource("array-length"))?;
        header.entries += 1;
        header.bytes += bytes;
        self.check_spread_quota(1, bytes)?;
        self.charge(1)?;
        self.charge_spread_string(value)?;
        self.charge(1)?;
        if matches!(value, Value::BigInt(_)) {
            let key = spread_key(SPREAD_ENTRY_PREFIX, id, Some(header.entries - 1));
            self.meter_bigint_point_write(&key, value, 4)?;
        }
        self.heap.append_spread(id, header, index, value)?;
        self.frame
            .spreads
            .last_mut()
            .expect("checked active spread")
            .header = header;
        Ok(())
    }

    pub(super) fn spread_holes(&mut self, count: u32) -> VmResult<()> {
        let spread = self.spread_state(0)?;
        let (id, mut header) = (spread.id, spread.header);
        if header.kind != SpreadKind::Array || count == 0 {
            return Err(invalid_code("invalid spread holes"));
        }
        header.next = header
            .next
            .checked_add(count)
            .ok_or(Stop::Resource("array-length"))?;
        self.charge(1)?;
        self.heap
            .group()
            .stage(&[spread_header_change(id, header)], &[])?;
        self.frame
            .spreads
            .last_mut()
            .expect("checked active spread")
            .header = header;
        Ok(())
    }

    fn read_spread_value(
        &mut self,
        id: u64,
        prefix: &[u8],
        entry: Option<u32>,
        remaining: &mut usize,
    ) -> VmResult<(Option<u32>, Value)> {
        self.charge(1)?;
        let record = if self.profile.supports_bigint_primitive() {
            let offset = 4 * usize::from(entry.is_some());
            self.read_bigint_value_point(
                &spread_key(prefix, id, entry),
                offset + MAX_SPREAD_VALUE_BYTES,
                offset,
            )?
            .ok_or_else(|| invalid_code("missing spread Value"))?
        } else {
            self.heap.read_spread_point(id, prefix, entry)?
        };
        let (index, record) = if entry.is_some() {
            let Some((index, value)) = record.split_at_checked(4) else {
                return Err(invalid_code("short spread entry"));
            };
            (
                Some(u32::from_be_bytes(
                    index.try_into().expect("four-byte index"),
                )),
                value,
            )
        } else {
            (None, record.as_slice())
        };
        *remaining = remaining
            .checked_sub(record.len())
            .ok_or_else(|| invalid_code("spread Value exceeds declared byte total"))?;
        if let [5, units @ ..] = record {
            if units.len() % 2 != 0 {
                return Err(invalid_code("invalid spread String record"));
            }
            self.charge_units(units.len() / 2)?;
        }
        let value = decode_spread_value(record, self.profile)?;
        self.check_value_reference(&value)?;
        Ok((index, value))
    }

    pub(super) fn spread_end(&mut self, end: usize) -> VmResult<Value> {
        if self.spread_state(0)?.end != end {
            return Err(invalid_code("incorrect spread end"));
        }
        let ActiveSpread { id, header, .. } =
            self.frame.spreads.pop().expect("checked active spread");
        let mut remaining = header.bytes as usize;
        let callee = if matches!(header.kind, SpreadKind::Call | SpreadKind::Construct) {
            self.read_spread_value(id, SPREAD_CALLEE_PREFIX, None, &mut remaining)?
                .1
        } else {
            Value::Undefined
        };
        let receiver = if header.kind == SpreadKind::Call {
            self.read_spread_value(id, SPREAD_RECEIVER_PREFIX, None, &mut remaining)?
                .1
        } else {
            Value::Undefined
        };
        let mut entries = Vec::with_capacity(header.entries as usize);
        let mut previous = None;
        for dense in 0..header.entries {
            let (index, value) =
                self.read_spread_value(id, SPREAD_ENTRY_PREFIX, Some(dense), &mut remaining)?;
            let index = index.expect("entry has an index");
            if index >= header.next
                || previous.is_some_and(|previous| index <= previous)
                || header.kind != SpreadKind::Array && index != dense
            {
                return Err(invalid_code("invalid spread entry index"));
            }
            entries.push((index, value));
            previous = Some(index);
        }
        if remaining != 0 {
            return Err(invalid_code("spread Value byte total mismatch"));
        }
        let loaded = Some(LoadedSpread {
            entries: &entries,
            receiver: &receiver,
            callee: &callee,
        });
        if header.kind == SpreadKind::Array {
            self.charge(1)?;
            let array = self.heap.allocate_array(header.next)?;
            for (index, value) in &entries {
                self.charge(1)?;
                let key = key_units(&index.to_string());
                if let Value::BigInt(payload) = value {
                    self.charge((9 + 2 * key.len() + 2 * (1 + payload.len())) as u64)?;
                }
                if !self
                    .heap
                    .define_data_property(array, &key, value, true, true, true)?
                {
                    return Err(invalid_code("fresh spread Array rejected an entry"));
                }
            }
            self.retire_spread(id, header, loaded)?;
            return Ok(Value::Object(array));
        }
        self.charge(u64::from(header.entries))?;
        self.retire_spread(id, header, loaded)?;
        let args: Vec<_> = entries.into_iter().map(|(_, value)| value).collect();
        match header.kind {
            SpreadKind::Call => self.call(&receiver, &callee, &args),
            SpreadKind::Construct => self.construct(&callee, &args),
            SpreadKind::SuperCall => {
                let superclass = self.pop()?;
                self.super_call(superclass, &args)
            }
            SpreadKind::Array => unreachable!("array already materialized"),
        }
    }

    pub(super) fn retire_spreads_to(&mut self, destination: Option<usize>) -> VmResult<()> {
        while self.frame.spreads.last().is_some_and(|spread| {
            destination.is_none_or(|target| !(spread.begin < target && target <= spread.end))
        }) {
            let spread = self.frame.spreads.pop().expect("active spread");
            self.retire_spread(spread.id, spread.header, None)?;
        }
        Ok(())
    }

    fn discard_spread_point(
        &mut self,
        point: crate::store::PointKey,
        offset: usize,
        loaded: Option<&Value>,
    ) -> VmResult<Change> {
        use crate::store::PrecopyRead;

        self.charge(1)?;
        if self.profile.supports_bigint_primitive() {
            let bigint = if let Some(value) = loaded {
                matches!(value, Value::BigInt(_))
            } else {
                // Abrupt unwinding only needs the tag of this owned record.
                // Decline the copy regardless of the tag. Ordinary completion
                // decodes each Value before retiring it.
                let mut bigint = false;
                let mut visited = false;
                let outcome = self.heap.group().read_bounded_with_probe(
                    &point,
                    offset + MAX_SPREAD_VALUE_BYTES,
                    &mut |bytes| {
                        let tag = bytes.byte(offset)?;
                        visited = tag.is_some();
                        bigint = tag == Some(crate::heap::BIGINT_TAG);
                        Ok(false)
                    },
                )?;
                if !matches!(outcome, PrecopyRead::Refused) || !visited {
                    return Err(invalid_code("missing or truncated retiring spread Value"));
                }
                bigint
            };
            if bigint {
                self.charge(point.key.len() as u64)?;
            }
        }
        Ok(Change::Delete(point))
    }

    fn retire_spread(
        &mut self,
        id: u64,
        header: SpreadHeader,
        loaded: Option<LoadedSpread<'_>>,
    ) -> VmResult<()> {
        let mut changes = Vec::with_capacity(header.entries as usize + 3);
        for entry in 0..header.entries {
            let point = spread_key(SPREAD_ENTRY_PREFIX, id, Some(entry));
            let value = loaded
                .as_ref()
                .map(|values| &values.entries[entry as usize].1);
            changes.push(self.discard_spread_point(point, 4, value)?);
        }
        if header.kind == SpreadKind::Call {
            let point = spread_key(SPREAD_RECEIVER_PREFIX, id, None);
            changes.push(self.discard_spread_point(
                point,
                0,
                loaded.as_ref().map(|values| values.receiver),
            )?);
        }
        if matches!(header.kind, SpreadKind::Call | SpreadKind::Construct) {
            let point = spread_key(SPREAD_CALLEE_PREFIX, id, None);
            changes.push(self.discard_spread_point(
                point,
                0,
                loaded.as_ref().map(|values| values.callee),
            )?);
        }
        self.charge(1)?;
        changes.push(Change::Delete(spread_key(SPREAD_BUILDER_PREFIX, id, None)));
        self.heap.group().stage(&changes, &[])?;
        Ok(())
    }
}

fn checked_spread_width(value: &Value) -> VmResult<u32> {
    let bytes = spread_value_width(value);
    if bytes > MAX_SPREAD_VALUE_BYTES {
        return Err(Stop::Resource("spread-value-bytes"));
    }
    Ok(bytes as u32)
}
