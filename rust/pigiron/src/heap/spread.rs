//! Durable private spread builders. Values remain in individually bounded points.

use crate::{
    compiler::{ScriptProfile, SpreadKind},
    store::{Change, PointKey, Space, StoreError, StoreGroup},
};

use super::{
    corrupt, decode_value_for_profile, encode_value, promise::MAX_VALUE_BYTES, u32_record,
    u64_record, value::is_manifest_native_reference, Heap, Native, Value,
};

pub(crate) const SPREAD_COUNTER_KEY: &[u8] = b"script-spread";
pub(crate) const SPREAD_BUILDER_PREFIX: &[u8] = b"script-spread-builder/";
pub(crate) const SPREAD_CALLEE_PREFIX: &[u8] = b"script-spread-callee/";
pub(crate) const SPREAD_RECEIVER_PREFIX: &[u8] = b"script-spread-receiver/";
pub(crate) const SPREAD_ENTRY_PREFIX: &[u8] = b"script-spread-entry/";
pub(crate) const MAX_SPREAD_ENTRIES: u32 = 65_536;
pub(crate) const MAX_SPREAD_BYTES: u32 = 8_388_608;
pub(crate) const MAX_SPREAD_TOTAL_ENTRIES: u32 = 131_072;
pub(crate) const MAX_SPREAD_TOTAL_BYTES: u32 = 16_777_216;
pub(crate) const SPREAD_HEADER_BYTES: usize = 30;
pub(crate) const MAX_SPREAD_VALUE_BYTES: usize = MAX_VALUE_BYTES;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SpreadOwner {
    Active,
    Suspended { frame: u64, slot: u32 },
    Generator { frame: u64, slot: u32 },
    AsyncGenerator { frame: u64, slot: u32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SpreadHeader {
    pub(crate) begin: u32,
    pub(crate) kind: SpreadKind,
    pub(crate) owner: SpreadOwner,
    pub(crate) next: u32,
    pub(crate) entries: u32,
    pub(crate) bytes: u32,
}

impl SpreadHeader {
    fn encode(self) -> Vec<u8> {
        let mut record = Vec::with_capacity(SPREAD_HEADER_BYTES);
        record.extend(self.begin.to_be_bytes());
        record.push(match self.kind {
            SpreadKind::Call => 0,
            SpreadKind::Construct => 1,
            SpreadKind::Array => 2,
            SpreadKind::SuperCall => 3,
        });
        let (tag, frame, slot) = match self.owner {
            SpreadOwner::Active => (0, 0, 0),
            SpreadOwner::Suspended { frame, slot } => (1, frame, slot),
            SpreadOwner::Generator { frame, slot } => (2, frame, slot),
            SpreadOwner::AsyncGenerator { frame, slot } => (3, frame, slot),
        };
        record.push(tag);
        record.extend(frame.to_be_bytes());
        record.extend(slot.to_be_bytes());
        record.extend(self.next.to_be_bytes());
        record.extend(self.entries.to_be_bytes());
        record.extend(self.bytes.to_be_bytes());
        record
    }

    pub(crate) fn decode(record: &[u8]) -> Result<Self, StoreError> {
        if record.len() != SPREAD_HEADER_BYTES {
            return Err(corrupt("invalid spread header length"));
        }
        let begin = u32_record(&record[..4])?;
        let (kind, fixed_values) = match record[4] {
            0 => (SpreadKind::Call, 2),
            1 => (SpreadKind::Construct, 1),
            2 => (SpreadKind::Array, 0),
            3 => (SpreadKind::SuperCall, 0),
            _ => return Err(corrupt("invalid spread kind")),
        };
        let frame = u64_record(&record[6..14])?;
        let slot = u32_record(&record[14..18])?;
        let owner = match record[5] {
            0 if frame == 0 && slot == 0 => SpreadOwner::Active,
            1 if frame != 0 && slot < 256 => SpreadOwner::Suspended { frame, slot },
            2 if frame != 0 && slot < 256 => SpreadOwner::Generator { frame, slot },
            3 if frame != 0 && slot < 256 => SpreadOwner::AsyncGenerator { frame, slot },
            _ => return Err(corrupt("invalid spread owner")),
        };
        let next = u32_record(&record[18..22])?;
        let entries = u32_record(&record[22..26])?;
        let bytes = u32_record(&record[26..30])?;
        if entries > MAX_SPREAD_ENTRIES
            || entries > next
            || kind != SpreadKind::Array && next != entries
            || bytes > MAX_SPREAD_BYTES
            || bytes < entries + fixed_values
            || u64::from(bytes) > u64::from(entries + fixed_values) * MAX_VALUE_BYTES as u64
        {
            return Err(corrupt("invalid spread header bounds"));
        }
        Ok(Self {
            begin,
            kind,
            owner,
            next,
            entries,
            bytes,
        })
    }
}

pub(crate) fn spread_key(prefix: &[u8], id: u64, entry: Option<u32>) -> PointKey {
    let mut key = Vec::with_capacity(prefix.len() + 8 + usize::from(entry.is_some()) * 4);
    key.extend_from_slice(prefix);
    key.extend(id.to_be_bytes());
    if let Some(entry) = entry {
        key.extend(entry.to_be_bytes());
    }
    PointKey {
        space: Space::Execution,
        key,
    }
}

pub(super) fn counter_key() -> PointKey {
    PointKey {
        space: Space::Allocation,
        key: SPREAD_COUNTER_KEY.to_vec(),
    }
}

pub(crate) fn spread_header_change(id: u64, header: SpreadHeader) -> Change {
    Change::Put(spread_key(SPREAD_BUILDER_PREFIX, id, None), header.encode())
}

pub(crate) fn decode_spread_value(
    record: &[u8],
    profile: ScriptProfile,
) -> Result<Value, StoreError> {
    let value = decode_value_for_profile(record, profile)?;
    if is_manifest_native_reference(record)
        && matches!(value, Value::Native(native) if native.manifest_id().is_none())
    {
        return Err(corrupt("noncanonical spread intrinsic encoding"));
    }
    Ok(value)
}

fn encode_spread_value(value: &Value) -> Vec<u8> {
    match value {
        Value::Native(native) => encode_value(&Value::Native(
            native
                .manifest_id()
                .map_or(*native, Native::from_manifest_id),
        )),
        _ => encode_value(value),
    }
}

pub(crate) fn spread_value_width(value: &Value) -> usize {
    match value {
        Value::String(units) => 1 + 2 * units.len(),
        _ => encode_spread_value(value).len(),
    }
}

impl<G: StoreGroup> Heap<'_, G> {
    pub(crate) fn next_spread_id(&mut self) -> Result<Option<u64>, StoreError> {
        let record = self.group.read_bounded(&counter_key(), 8)?;
        let last = match record {
            Some(record) => {
                let id = u64_record(&record)?;
                if id == 0 {
                    return Err(corrupt("zero spread allocation counter"));
                }
                id
            }
            None => 0,
        };
        Ok(last.checked_add(1))
    }

    pub(crate) fn install_spread(
        &mut self,
        id: u64,
        header: SpreadHeader,
        callee: Option<&Value>,
        receiver: Option<&Value>,
    ) -> Result<(), StoreError> {
        let mut changes = vec![
            Change::Put(counter_key(), id.to_be_bytes().to_vec()),
            spread_header_change(id, header),
        ];
        if let Some(value) = callee {
            changes.push(Change::Put(
                spread_key(SPREAD_CALLEE_PREFIX, id, None),
                encode_spread_value(value),
            ));
        }
        if let Some(value) = receiver {
            changes.push(Change::Put(
                spread_key(SPREAD_RECEIVER_PREFIX, id, None),
                encode_spread_value(value),
            ));
        }
        self.stage(&changes)
    }

    pub(crate) fn append_spread(
        &mut self,
        id: u64,
        header: SpreadHeader,
        index: u32,
        value: &Value,
    ) -> Result<(), StoreError> {
        let mut record = Vec::with_capacity(4 + spread_value_width(value));
        record.extend(index.to_be_bytes());
        record.extend(encode_spread_value(value));
        self.stage(&[
            Change::Put(
                spread_key(SPREAD_ENTRY_PREFIX, id, Some(header.entries - 1)),
                record,
            ),
            spread_header_change(id, header),
        ])
    }

    pub(crate) fn spread_header(&mut self, id: u64) -> Result<SpreadHeader, StoreError> {
        let record = self
            .group
            .read_bounded(
                &spread_key(SPREAD_BUILDER_PREFIX, id, None),
                SPREAD_HEADER_BYTES,
            )?
            .ok_or_else(|| corrupt("missing spread header"))?;
        let header = SpreadHeader::decode(&record)?;
        if matches!(header.owner, SpreadOwner::Generator { .. })
            && !self.script_profile().supports_generators()
        {
            return Err(corrupt("generator spread owner requires profile 28"));
        }
        if header.kind == SpreadKind::SuperCall && !self.script_profile().supports_derived_classes()
        {
            return Err(corrupt("super call spread requires profile 34"));
        }
        Ok(header)
    }

    pub(crate) fn read_spread_point(
        &mut self,
        id: u64,
        prefix: &[u8],
        entry: Option<u32>,
    ) -> Result<Vec<u8>, StoreError> {
        let limit = MAX_VALUE_BYTES + if entry.is_some() { 4 } else { 0 };
        self.group
            .read_bounded(&spread_key(prefix, id, entry), limit)?
            .ok_or_else(|| corrupt("missing spread Value"))
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        heap::test_trace::Traced,
        program_wire::{compile_artifact_for_profile, install_for_profile},
        store::{MemoryStore, NextHead, Publication, Store, StoreErrorKind, SPREAD_FORMAT},
        vm::{create_spread_compartment, run_delivery, DeliveryProgress},
    };

    use super::*;

    #[test]
    fn canonical_widths_cover_compact_intrinsics_and_exact_strings() {
        let alias = Value::Native(Native::Intrinsic(
            pigiron_intrinsic_manifest::v2::intrinsic("Map").unwrap(),
        ));
        let string = Value::String(vec![0xd800]);
        assert!(decode_spread_value(&encode_value(&alias), ScriptProfile::IterableSpread).is_err());
        for (value, canonical) in [
            (alias, Value::Native(Native::Map)),
            (string.clone(), string),
            (Value::Undefined, Value::Undefined),
        ] {
            let record = encode_spread_value(&value);
            assert_eq!(spread_value_width(&value), record.len());
            assert_eq!(
                decode_spread_value(&record, ScriptProfile::IterableSpread).unwrap(),
                canonical
            );
        }
    }

    #[test]
    fn terminal_assembly_stops_at_the_first_value_exceeding_the_claim() {
        const SETUP: &str = "
            let release;
            let gate = new Promise(resolve => { release = resolve; });
            function target() {}
            async function collect() {
                return target(...['abcdefgh', 'abcdefgh', 'abcdefgh'], await gate);
            }
            collect();
        ";
        const RESUME: &str = "release();";
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        create_spread_compartment(&mut group, 1, &[]).unwrap();
        for source in [SETUP, RESUME] {
            let artifact =
                compile_artifact_for_profile(source, ScriptProfile::IterableSpread).unwrap();
            install_for_profile(&mut group, 1, &artifact, ScriptProfile::IterableSpread).unwrap();
        }
        let mut group = Traced::new(group);
        let progress = run_delivery(&mut group, 1, SETUP, 20_000).unwrap();
        assert!(matches!(progress, DeliveryProgress::Quiescent { .. }));
        let (id, mut header) = group
            .writes
            .iter()
            .flatten()
            .rev()
            .find_map(|change| match change {
                Change::Put(key, record) if key.key.starts_with(SPREAD_BUILDER_PREFIX) => {
                    let id = u64_record(&key.key[SPREAD_BUILDER_PREFIX.len()..]).unwrap();
                    Some((id, SpreadHeader::decode(record).unwrap()))
                }
                _ => None,
            })
            .expect("suspended spread builder");
        assert!(matches!(header.owner, SpreadOwner::Suspended { .. }));
        assert_eq!(header.entries, 3);
        assert_eq!(header.bytes, 9 + 1 + 3 * 17);
        assert!(matches!(
            group.commit(
                NextHead {
                    revision: "pending".into(),
                    format_version: SPREAD_FORMAT.into(),
                    consumer: Vec::new(),
                },
                &[],
            ),
            Publication::Committed(_)
        ));

        // The claimed bytes accommodate the call inputs and the first entry.
        // The one-byte awaited argument is appended before terminal assembly.
        header.bytes = 9 + 1 + 17;
        let mut group = Traced::new(store.begin(Some("pending")).unwrap());
        group
            .stage_group(&[spread_header_change(id, header)])
            .unwrap();
        let error = run_delivery(&mut group, 1, RESUME, 20_000).unwrap_err();
        assert_eq!(error.kind, StoreErrorKind::Corrupt);
        assert!(error.diagnostic.contains("exceeds declared byte total"));
        let value_reads: Vec<_> = group
            .reads
            .into_iter()
            .filter(|(key, _)| {
                [
                    SPREAD_CALLEE_PREFIX,
                    SPREAD_RECEIVER_PREFIX,
                    SPREAD_ENTRY_PREFIX,
                ]
                .iter()
                .any(|prefix| key.key.starts_with(prefix))
            })
            .collect();
        assert_eq!(
            value_reads,
            [
                (spread_key(SPREAD_CALLEE_PREFIX, id, None), MAX_VALUE_BYTES),
                (
                    spread_key(SPREAD_RECEIVER_PREFIX, id, None),
                    MAX_VALUE_BYTES
                ),
                (
                    spread_key(SPREAD_ENTRY_PREFIX, id, Some(0)),
                    MAX_VALUE_BYTES + 4
                ),
                (
                    spread_key(SPREAD_ENTRY_PREFIX, id, Some(1)),
                    MAX_VALUE_BYTES + 4
                ),
            ]
        );
    }
}
