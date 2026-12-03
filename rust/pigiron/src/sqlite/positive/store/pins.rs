//! Fixed-width, redacted provenance for the pin-enabled scratch policy.

use std::{num::NonZeroU128, path::Path};

use pigiron_consumer_pin_codec::{decode_pin_key, ISSUED_KEY, LINEAGE_KEY};
use pigiron_promise_codec::ResolverGateId;
use pigiron_promise_jobs::PromiseId;
use rusqlite::{params, Connection, OptionalExtension};

use super::{
    check_phase, corrupt, execute, node, object_node, settled_count, statement, Binding, Candidate,
    Classification, Disposition, Meter, Phase, Position, Scratch, StepResult,
};
use crate::{
    heap::ObjectId,
    store::{problem, PointKey, Space, StoreError, StoreErrorKind},
};

pub(super) const APPLICATION: u32 = 0x5049_4751; // PIGQ
pub(super) const CATALOG: [(&str, &str, &str); 2] = [
    (
        "table",
        "pin_policy",
        "CREATE TABLE pin_policy (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    policy INTEGER NOT NULL CHECK (policy = 2),
    lineage BLOB NOT NULL CHECK (length(lineage) = 32)
) STRICT",
    ),
    (
        "table",
        "pin_provenance",
        "CREATE TABLE pin_provenance (
    serial BLOB PRIMARY KEY CHECK (length(serial) = 16 AND serial <> zeroblob(16)),
    resolver BLOB NOT NULL CHECK (length(resolver) = 8 AND resolver <> zeroblob(8)),
    promise BLOB NOT NULL CHECK (length(promise) = 8 AND promise <> zeroblob(8)),
    gate BLOB NOT NULL CHECK (length(gate) = 8 AND gate <> zeroblob(8)),
    origin BLOB NOT NULL CHECK (length(origin) = 8 AND origin <> zeroblob(8)),
    home BLOB NOT NULL CHECK (length(home) = 8 AND home <> zeroblob(8))
) WITHOUT ROWID, STRICT",
    ),
];

pub(in crate::sqlite::positive) const PIN_CANDIDATE: u8 = 5;

/// Identity of an independently enrolled pin-aware graph generation.
///
/// The binding preserves the host's opaque Head consumer bytes as private scratch
/// data. Pin redaction applies to evidence derived from the raw pin records.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PinBinding {
    pub projection: Binding,
    pub lineage: [u8; 32],
}

/// Selected identities only. This evidence contains no invocation authority.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PinWitness {
    pub resolver: ObjectId,
    pub promise: PromiseId,
    pub gate: ResolverGateId,
    pub origin: ObjectId,
    pub home: ObjectId,
}

impl PinWitness {
    fn fields(self) -> [[u8; 8]; 5] {
        [
            self.resolver.to_bytes(),
            self.promise.0.to_be_bytes(),
            self.gate.0.to_be_bytes(),
            self.origin.to_bytes(),
            self.home.to_bytes(),
        ]
    }

    fn validate(self) -> StepResult<Self> {
        if self.fields().contains(&[0; 8]) {
            return Err(corrupt("zero positive pin witness identity").into());
        }
        Ok(self)
    }
}

pub(super) fn disagreed_lineage() -> StoreError {
    problem(StoreErrorKind::Conflict, "positive pin enrollment differs")
}

pub(super) fn check_lineage(
    db: &Connection,
    lineage: [u8; 32],
    meter: &mut Meter,
) -> StepResult<()> {
    meter.debit(1, 73)?; // two enrollments, policy, and comparison result
    let matched: Option<Option<bool>> = statement(
        db,
        meter,
        "SELECT CASE WHEN policy=2 AND length(lineage)=32 THEN lineage=?1 END
         FROM pin_policy WHERE id=1",
        false,
        |stmt| stmt.query_row([&lineage[..]], |row| row.get(0)).optional(),
    )?;
    match matched.flatten() {
        Some(true) => Ok(()),
        Some(false) => Err(disagreed_lineage().into()),
        None => Err(corrupt("invalid positive pin enrollment record").into()),
    }
}

pub(super) fn check_stage(
    key: &PointKey,
    classification: Classification,
    meter: &mut Meter,
) -> StepResult<()> {
    // Count namespace, the fixed reserved prefix and at most one canonical pin key.
    meter.debit(1, 39)?;
    let candidate = matches!(classification, Classification::Candidate(PIN_CANDIDATE));
    if key.key.starts_with(b"consumer-invoke-1/") {
        if key.space == Space::Root {
            if candidate && decode_pin_key(&key.key).is_some() {
                return Ok(());
            }
            if matches!(classification, Classification::Blocked)
                && [LINEAGE_KEY, ISSUED_KEY].contains(&key.key.as_slice())
            {
                return Ok(());
            }
        }
    } else if !candidate {
        return Ok(());
    }
    Err(corrupt("invalid reserved consumer point for positive staging").into())
}

pub(super) fn install(
    db: &Connection,
    key: &PointKey,
    support: Option<PinWitness>,
    meter: &mut Meter,
) -> StepResult<u8> {
    meter.debit(1, 39)?;
    let serial = (key.space == Space::Root)
        .then(|| decode_pin_key(&key.key))
        .flatten()
        .ok_or_else(|| corrupt("invalid positive pin candidate key"))?;
    let Some(support) = support else {
        return Ok(0);
    };
    meter.debit(1, 40)?;
    support.validate()?;
    let resolver = node(object_node(support.resolver)?)?;
    let promise = node(object_node(ObjectId::from_bytes(
        support.promise.0.to_be_bytes(),
    ))?)?;
    meter.debit(1, 32)?;
    execute(
        db,
        meter,
        "INSERT INTO roots VALUES (?1) ON CONFLICT DO NOTHING",
        [&resolver.0[..]],
    )?;
    meter.debit(1, 64)?;
    execute(
        db,
        meter,
        "INSERT INTO edges VALUES (?1,?2) ON CONFLICT DO NOTHING",
        params![&resolver.0[..], &promise.0[..]],
    )?;
    let [resolver, promise, gate, origin, home] = support.fields();
    meter.debit(1, 56)?;
    execute(
        db,
        meter,
        "INSERT INTO pin_provenance VALUES (?1,?2,?3,?4,?5,?6)",
        params![
            serial.get().to_be_bytes(),
            resolver,
            promise,
            gate,
            origin,
            home
        ],
    )?;
    Ok(1)
}

impl Scratch {
    pub(in crate::sqlite::positive) fn initialize_pins(
        path: &Path,
        binding: &PinBinding,
        meter: &mut Meter,
    ) -> StepResult<Self> {
        Self::initialize_with(path, &binding.projection, Some(binding.lineage), meter)
    }

    pub(in crate::sqlite::positive) fn open_pins(
        path: &Path,
        binding: &PinBinding,
        meter: &mut Meter,
    ) -> StepResult<Self> {
        Self::open_with(path, &binding.projection, Some(binding.lineage), meter)
    }

    pub(in crate::sqlite::positive) fn pin_lineage(&self) -> Option<[u8; 32]> {
        self.pin_lineage
    }

    pub(in crate::sqlite::positive) fn verify_pin(
        &mut self,
        binding: &Binding,
        expected: &Position,
        candidate: &Candidate,
        support: Option<PinWitness>,
        meter: &mut Meter,
    ) -> StepResult<Position> {
        self.verify(
            binding,
            expected,
            candidate,
            Disposition::Pin(support),
            true,
            meter,
        )
    }

    pub(in crate::sqlite::positive) fn pin_witness(
        &self,
        binding: &Binding,
        serial: NonZeroU128,
        meter: &mut Meter,
    ) -> StepResult<Option<PinWitness>> {
        meter.debit(1, 1)?;
        if self.pin_lineage.is_none() {
            return Err(problem(
                StoreErrorKind::UnsupportedFormat,
                "positive projection has no pin evidence policy",
            )
            .into());
        }
        self.read(binding, meter, |db, meter| {
            check_phase(db, meter, Phase::Frozen)?;
            let serial = serial.get().to_be_bytes();
            settled_count(meter, 80, &[&serial])?;
            let fields: Option<[Option<[u8; 8]>; 5]> = statement(
                db,
                meter,
                "SELECT CASE WHEN length(resolver)=8 THEN resolver END,
                        CASE WHEN length(promise)=8 THEN promise END,
                        CASE WHEN length(gate)=8 THEN gate END,
                        CASE WHEN length(origin)=8 THEN origin END,
                        CASE WHEN length(home)=8 THEN home END
                 FROM pin_provenance WHERE serial=?1",
                false,
                |stmt| {
                    stmt.query_row([&serial[..]], |row| {
                        Ok([
                            row.get(0)?,
                            row.get(1)?,
                            row.get(2)?,
                            row.get(3)?,
                            row.get(4)?,
                        ])
                    })
                    .optional()
                },
            )?;
            match fields {
                None => Ok(None),
                Some([Some(resolver), Some(promise), Some(gate), Some(origin), Some(home)]) => {
                    PinWitness {
                        resolver: ObjectId::from_bytes(resolver),
                        promise: PromiseId(u64::from_be_bytes(promise)),
                        gate: ResolverGateId(u64::from_be_bytes(gate)),
                        origin: ObjectId::from_bytes(origin),
                        home: ObjectId::from_bytes(home),
                    }
                    .validate()
                    .map(Some)
                }
                Some(_) => Err(corrupt("malformed redacted positive pin witness").into()),
            }
        })
    }
}
