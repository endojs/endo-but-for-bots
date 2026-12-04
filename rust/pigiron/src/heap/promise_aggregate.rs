//! Profile-6 point records for native Promise callbacks and aggregates.

use pigiron_promise_jobs::{CompartmentId, ValueId};

use super::{corrupt, u64_record, Heap, ObjectId, ObjectKind};
use crate::store::{Change, PointKey, Space, StoreError, StoreGroup};

pub(crate) const MAX_AGGREGATE_ELEMENTS: u32 = 65_536;

#[derive(Clone, Copy)]
pub(crate) struct Aggregate {
    pub home: CompartmentId,
    pub resolve: ValueId,
    pub count: u32,
    pub remaining: u32,
    pub open: bool,
}

#[derive(Clone, Copy)]
pub(crate) enum PromiseCallback {
    Executor {
        home: CompartmentId,
        resolve: Option<ValueId>,
        reject: Option<ValueId>,
    },
    Element {
        home: CompartmentId,
        aggregate: u64,
        index: u32,
    },
}

impl PromiseCallback {
    pub(crate) fn home(self) -> CompartmentId {
        match self {
            Self::Executor { home, .. } | Self::Element { home, .. } => home,
        }
    }
}

fn point(prefix: &[u8], identity: u64, tail: &[u8]) -> PointKey {
    PointKey {
        space: Space::Execution,
        key: [prefix, &identity.to_be_bytes(), tail].concat(),
    }
}

pub(super) fn executor_key(id: ObjectId) -> PointKey {
    point(
        b"script-promise-executor/",
        u64::from_be_bytes(id.to_bytes()),
        &[],
    )
}

pub(super) fn element_key(id: ObjectId) -> PointKey {
    point(
        b"script-promise-all-element/",
        u64::from_be_bytes(id.to_bytes()),
        &[],
    )
}

pub(super) fn aggregate_key(id: u64) -> PointKey {
    point(b"script-promise-all/", id, &[])
}

pub(super) fn slot_key(id: u64, index: u32) -> PointKey {
    point(b"script-promise-all-value/", id, &index.to_be_bytes())
}

fn aggregate_change(id: u64, aggregate: Aggregate) -> Change {
    Change::Put(
        aggregate_key(id),
        [
            aggregate.home.0.to_be_bytes().as_slice(),
            &aggregate.resolve.0.to_be_bytes(),
            &aggregate.count.to_be_bytes(),
            &aggregate.remaining.to_be_bytes(),
            &[u8::from(aggregate.open)],
        ]
        .concat(),
    )
}

fn slot_change(id: u64, index: u32, callback: ObjectId, value: Option<ValueId>) -> Change {
    Change::Put(
        slot_key(id, index),
        [
            callback.to_bytes(),
            value.map_or(0, |id| id.0).to_be_bytes(),
        ]
        .concat(),
    )
}

fn word32(record: &[u8]) -> u32 {
    u32::from_be_bytes(record.try_into().expect("fixed Promise aggregate field"))
}

fn optional_value(record: &[u8]) -> Result<Option<ValueId>, StoreError> {
    Ok(match u64_record(record)? {
        0 => None,
        id => Some(ValueId(id)),
    })
}

pub(super) fn decode_callback(
    executor: Option<&[u8]>,
    element: Option<&[u8]>,
) -> Result<Option<PromiseCallback>, StoreError> {
    Ok(match (executor, element) {
        (None, None) => return Ok(None),
        (Some(record), None) if record.len() == 24 => Some(PromiseCallback::Executor {
            home: CompartmentId(u64_record(&record[..8])?),
            resolve: optional_value(&record[8..16])?,
            reject: optional_value(&record[16..])?,
        }),
        (None, Some(record)) if record.len() == 20 => {
            let aggregate = u64_record(&record[8..16])?;
            let index = word32(&record[16..]);
            if aggregate == 0 || index >= MAX_AGGREGATE_ELEMENTS {
                return Err(corrupt("invalid Promise resolve-element reference"));
            }
            Some(PromiseCallback::Element {
                home: CompartmentId(u64_record(&record[..8])?),
                aggregate,
                index,
            })
        }
        _ => return Err(corrupt("invalid Promise callback record")),
    })
}

pub(super) fn decode_aggregate(record: &[u8]) -> Result<Aggregate, StoreError> {
    if record.len() != 25 {
        return Err(corrupt("invalid Promise aggregate record"));
    }
    let aggregate = Aggregate {
        home: CompartmentId(u64_record(&record[..8])?),
        resolve: ValueId(u64_record(&record[8..16])?),
        count: word32(&record[16..20]),
        remaining: word32(&record[20..24]),
        open: match record[24] {
            0 => false,
            1 => true,
            _ => return Err(corrupt("invalid Promise aggregate flag")),
        },
    };
    let sentinel = u32::from(aggregate.open);
    if aggregate.resolve.0 == 0
        || aggregate.count > MAX_AGGREGATE_ELEMENTS
        || aggregate.remaining < sentinel
        || aggregate.remaining > aggregate.count + sentinel
    {
        return Err(corrupt("invalid Promise aggregate count or resolver"));
    }
    Ok(aggregate)
}

pub(super) fn decode_slot(record: &[u8]) -> Result<(ObjectId, Option<ValueId>), StoreError> {
    if record.len() != 16 {
        return Err(corrupt("invalid Promise aggregate slot record"));
    }
    Ok((ObjectId::read(&record[..8])?, optional_value(&record[8..])?))
}

impl<G: StoreGroup> Heap<'_, G> {
    pub(crate) fn promise_callback(
        &mut self,
        id: ObjectId,
    ) -> Result<Option<PromiseCallback>, StoreError> {
        if !self.is_iterators_format() {
            return Ok(None);
        }
        let executor = self.group.read_bounded(&executor_key(id), 24)?;
        let element = self.group.read_bounded(&element_key(id), 20)?;
        let Some(callback) = decode_callback(executor.as_deref(), element.as_deref())? else {
            return Ok(None);
        };
        if self.kind(id)? != ObjectKind::Function || self.resolver_slots(id)?.is_some() {
            return Err(corrupt("invalid Promise callback function kind"));
        }
        Ok(Some(callback))
    }

    pub(crate) fn write_promise_executor(
        &mut self,
        function: ObjectId,
        home: CompartmentId,
        resolve: Option<ValueId>,
        reject: Option<ValueId>,
    ) -> Result<(), StoreError> {
        self.stage(&[Change::Put(
            executor_key(function),
            [
                home.0.to_be_bytes(),
                resolve.map_or(0, |id| id.0).to_be_bytes(),
                reject.map_or(0, |id| id.0).to_be_bytes(),
            ]
            .concat(),
        )])
    }

    pub(crate) fn promise_aggregate(&mut self, id: u64) -> Result<Aggregate, StoreError> {
        let record = self
            .group
            .read_bounded(&aggregate_key(id), 25)?
            .filter(|record| record.len() == 25)
            .ok_or_else(|| corrupt("invalid Promise aggregate record"))?;
        decode_aggregate(&record)
    }

    pub(crate) fn write_promise_aggregate(
        &mut self,
        id: u64,
        aggregate: Aggregate,
    ) -> Result<(), StoreError> {
        self.stage(&[aggregate_change(id, aggregate)])
    }

    pub(crate) fn append_promise_aggregate_element(
        &mut self,
        id: u64,
        aggregate: Aggregate,
        index: u32,
        callback: ObjectId,
    ) -> Result<(), StoreError> {
        self.stage(&[
            aggregate_change(id, aggregate),
            slot_change(id, index, callback, None),
            Change::Put(
                element_key(callback),
                [
                    aggregate.home.0.to_be_bytes().as_slice(),
                    &id.to_be_bytes(),
                    &index.to_be_bytes(),
                ]
                .concat(),
            ),
        ])
    }

    pub(crate) fn promise_aggregate_slot(
        &mut self,
        id: u64,
        index: u32,
    ) -> Result<(ObjectId, Option<ValueId>), StoreError> {
        let record = self
            .group
            .read_bounded(&slot_key(id, index), 16)?
            .filter(|record| record.len() == 16)
            .ok_or_else(|| corrupt("invalid Promise aggregate slot record"))?;
        decode_slot(&record)
    }

    pub(crate) fn fill_promise_aggregate_slot(
        &mut self,
        id: u64,
        aggregate: Aggregate,
        index: u32,
        callback: ObjectId,
        value: ValueId,
    ) -> Result<(), StoreError> {
        self.stage(&[
            aggregate_change(id, aggregate),
            slot_change(id, index, callback, Some(value)),
        ])
    }
}
