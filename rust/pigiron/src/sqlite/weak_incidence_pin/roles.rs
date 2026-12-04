//! Direct role checks for one weak source candidate in an authenticated view.

use rusqlite::{params, Connection, OptionalExtension};

use super::{
    new_meter, next_weak_point, zero, Binding, Budget, InventoryWork, Meter, PinError, PointKey,
    SourcePin, WeakPointProgress, WeakPrefix, Work,
};
use crate::{
    compiler::ScriptProfile,
    heap::{
        check_admitted_object_header, compartment_key, object_key,
        promise::endowment_home_key,
        symbol::{self, SymbolKind, SymbolMeta, REGISTRY, SYMBOL_META_BYTES},
        u64_record, weak, DynamicSymbolId, Native, ObjectId, Value, OBJECT_ALLOCATION_KEY,
    },
    store::{Space, StoreError},
};

const PROFILE: ScriptProfile = ScriptProfile::WeakCollections67;
const MAX_OBJECT_HEADER: usize = 265;
const EXACT_POINT: &str = "SELECT octet_length(value),
    CASE WHEN octet_length(value) BETWEEN ?3 AND ?4
         AND octet_length(value) <= ?5 THEN value END
    FROM pigiron_record WHERE space = ?1 AND key = ?2";

impl SourcePin<'_> {
    /// Seek one candidate and authenticate its bounded direct reference roles
    /// against the exact live read view. Retain the previous cursor on
    /// deferral or error. Typed NodeId mapping belongs to the embedding.
    ///
    /// Sixteen operations suffice: two candidate/pair probes, two owner
    /// probes, and up to six probes for each of the key and Value roles.
    /// 530,000 logical bytes suffice, including the candidate and maximum
    /// Value, both role lookups, and up to one maximum registered spelling
    /// charged for retrieval, construction of its full registry key, and
    /// the indexed registry probe.
    pub fn next_verified_weak_point(
        &self,
        expected: Binding,
        prefix: WeakPrefix,
        after: Option<&[u8]>,
        budget: Budget,
    ) -> (Result<WeakPointProgress, PinError>, Work) {
        let (result, measured) =
            self.next_verified_weak_point_measured(expected, prefix, after, budget);
        (
            result,
            Work {
                record_operations: measured.record_operations,
                logical_bytes: measured.logical_bytes,
            },
        )
    }

    /// The same candidate and role checks with SQLite statement counters.
    pub fn next_verified_weak_point_measured(
        &self,
        expected: Binding,
        prefix: WeakPrefix,
        after: Option<&[u8]>,
        budget: Budget,
    ) -> (Result<WeakPointProgress, PinError>, InventoryWork) {
        let mut meter = new_meter(budget);
        let result = if zero(budget) {
            Ok(WeakPointProgress::Deferred)
        } else {
            self.live_connection(expected)
                .and_then(|connection| next_weak_point(connection, prefix, after, &mut meter, true))
        };
        (result, meter.work)
    }
}

enum RoleError {
    Deferred,
    Pin(PinError),
}

impl From<StoreError> for RoleError {
    fn from(error: StoreError) -> Self {
        Self::Pin(error.into())
    }
}

fn progress(result: Result<(), RoleError>) -> Result<bool, PinError> {
    match result {
        Ok(()) => Ok(true),
        Err(RoleError::Deferred) => Ok(false),
        Err(RoleError::Pin(error)) => Err(error),
    }
}

const CORRUPT: RoleError = RoleError::Pin(PinError::Corrupt);

pub(super) fn check_key(
    connection: &Connection,
    prefix: WeakPrefix,
    owner: ObjectId,
    identity: Value,
    meter: &mut Meter,
) -> Result<bool, PinError> {
    let brand = match prefix {
        WeakPrefix::MapMembership | WeakPrefix::MapValue => weak::MAP_TAG,
        WeakPrefix::SetMembership => weak::SET_TAG,
    };
    let mut roles = Roles { connection, meter };
    progress(
        roles
            .object(owner, Some(brand))
            .and_then(|()| roles.reference(identity, true)),
    )
}

pub(super) fn check_payload(
    connection: &Connection,
    value: Value,
    meter: &mut Meter,
) -> Result<bool, PinError> {
    progress(Roles { connection, meter }.reference(value, false))
}

struct Roles<'a> {
    connection: &'a Connection,
    meter: &'a mut Meter,
}

impl Roles<'_> {
    fn reference(&mut self, value: Value, key: bool) -> Result<(), RoleError> {
        match value {
            Value::Object(id) => self.object(id, None),
            Value::Native(Native::ByteOut { identity, tag }) => {
                self.object(identity, Some(0x04))?;
                let home = u64_record(&self.exact(&endowment_home_key(identity, tag), 8)?)?;
                let global = ObjectId::read(&self.exact(&compartment_key(home), 8)?)?;
                self.object(global, Some(0x01))
            }
            Value::DynamicSymbol(id) => self.dynamic_symbol(id, key),
            // The canonical key/Value decoder checks manifest identities.
            _ => Ok(()),
        }
    }

    fn object(&mut self, id: ObjectId, brand: Option<u8>) -> Result<(), RoleError> {
        let id_number = id.nonzero().ok_or(CORRUPT)?.get();
        self.issued(
            &PointKey {
                space: Space::Allocation,
                key: OBJECT_ALLOCATION_KEY.to_vec(),
            },
            id_number,
        )?;
        let key = object_key(id, 0x01);
        if let Some(brand) = brand {
            if self.exact(&key, 1)? != [brand] {
                return Err(CORRUPT);
            }
        } else {
            let header = self.required(&key, 1, MAX_OBJECT_HEADER)?;
            check_admitted_object_header(&header, PROFILE)?;
        }
        Ok(())
    }

    fn dynamic_symbol(&mut self, id: DynamicSymbolId, key: bool) -> Result<(), RoleError> {
        self.issued(&symbol::counter_key(), id.get())?;
        let meta =
            SymbolMeta::decode(&self.exact(&symbol::symbol_metadata_key(id), SYMBOL_META_BYTES)?)?;
        let text_key = symbol::symbol_text_key(id);
        match meta.kind {
            SymbolKind::FreshAbsent if self.length(&text_key)?.is_none() => Ok(()),
            SymbolKind::FreshPresent if self.length(&text_key)? == Some(meta.width()) => Ok(()),
            SymbolKind::Registered if !key => {
                let text = self.exact(&text_key, meta.width())?;
                if !self
                    .meter
                    .reserve_probes(0, (REGISTRY.len() + text.len()) as u64)
                {
                    return Err(RoleError::Deferred);
                }
                let registry = symbol::symbol_registry_key(&text);
                if self.exact(&registry, 8)? != id.to_bytes() {
                    return Err(CORRUPT);
                }
                Ok(())
            }
            _ => Err(CORRUPT),
        }
    }

    fn issued(&mut self, counter: &PointKey, id: u64) -> Result<(), RoleError> {
        let last = u64_record(&self.exact(counter, 8)?)?;
        if id > last {
            return Err(CORRUPT);
        }
        Ok(())
    }

    fn length(&mut self, point: &PointKey) -> Result<Option<usize>, RoleError> {
        self.reserve(point)?;
        // All direct role points live in the ordinary layout-4 table.
        Ok(self.meter.query(
            self.connection,
            "SELECT octet_length(value)
            FROM pigiron_record WHERE space = ?1 AND key = ?2",
            |statement| {
                statement
                    .query_row(params![point.space as u8, point.key], |row| row.get(0))
                    .optional()
            },
        )?)
    }

    fn exact(&mut self, point: &PointKey, width: usize) -> Result<Vec<u8>, RoleError> {
        self.required(point, width, width)
    }

    fn required(&mut self, point: &PointKey, min: usize, max: usize) -> Result<Vec<u8>, RoleError> {
        self.reserve(point)?;
        let remaining = i64::try_from(self.meter.remaining_bytes()).unwrap_or(i64::MAX);
        let selected: Option<(usize, Option<Vec<u8>>)> =
            self.meter
                .query(self.connection, EXACT_POINT, |statement| {
                    statement
                        .query_row(
                            params![point.space as u8, point.key, min, max, remaining],
                            |row| Ok((row.get(0)?, row.get(1)?)),
                        )
                        .optional()
                })?;
        let Some((width, body)) = selected else {
            return Err(CORRUPT);
        };
        if !(min..=max).contains(&width) {
            return Err(CORRUPT);
        }
        let body = body.ok_or(RoleError::Deferred)?;
        self.meter.work.logical_bytes += width as u64;
        Ok(body)
    }

    fn reserve(&mut self, point: &PointKey) -> Result<(), RoleError> {
        if self.meter.reserve_probe(9 + point.key.len() as u64) {
            Ok(())
        } else {
            Err(RoleError::Deferred)
        }
    }
}
