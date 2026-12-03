//! Dedicated positive projection workspace. Point and position changes share one CAS transaction.
//!
//! Legacy scratch operations use at most 20 logical record operations. The pin-aware policy
//! allows 28, including enrollment checks, fixed redacted writes and the larger catalog.
//! A sufficient byte grant is 8 KiB plus the scratch path width, twice the sum of the binding
//! field widths, twice each old and new bookmark width, and four times the larger selected
//! or bound key.
//! The caller separately meters source work.

use std::path::{Path, PathBuf};

use rusqlite::{
    params, Connection, OptionalExtension, Params, Row, Statement, TransactionBehavior,
};

use super::{object_node, Meter, StepError, StepResult};
use crate::{
    heap::bigint_wrapper::WRAPPER_PREFIX,
    sqlite::{
        database_error,
        mark::{has_application, initialize_workspace, writer, NodeId},
        InventorySourceId, PACKED_SET_LAYOUT,
    },
    store::{
        problem, Head, PointKey, Space, StoreError, StoreErrorKind,
        BIGINT_COMPARISONS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
    },
};

mod pins;
pub(super) use pins::PIN_CANDIDATE;
pub use pins::{PinBinding, PinWitness};

const APPLICATION: u32 = 0x5049_4750; // PIGP
const VERSION: u32 = 1;
const POLICY: i64 = 1;
const STATE: &str = "CREATE TABLE projection_state (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    generation BLOB NOT NULL CHECK (length(generation) = 32),
    source BLOB NOT NULL CHECK (length(source) = 32),
    path BLOB NOT NULL,
    format BLOB NOT NULL,
    revision BLOB NOT NULL,
    frontier BLOB NOT NULL,
    consumer BLOB NOT NULL,
    layout INTEGER NOT NULL CHECK (layout = 3),
    policy INTEGER NOT NULL CHECK (policy = 1),
    version BLOB NOT NULL CHECK (length(version) = 8),
    phase INTEGER NOT NULL CHECK (phase BETWEEN 0 AND 2),
    cursor BLOB CHECK (cursor IS NULL OR (phase = 0 AND length(cursor) > 0)),
    blockers INTEGER NOT NULL CHECK (blockers >= 0)
) STRICT";
const POINTS: &str = "CREATE TABLE points (
    space INTEGER NOT NULL CHECK (space BETWEEN 0 AND 4),
    key BLOB NOT NULL,
    pending INTEGER CHECK (pending BETWEEN 0 AND 255),
    blocked INTEGER NOT NULL CHECK (blocked IN (0, 1)),
    verified INTEGER CHECK (verified BETWEEN 0 AND 3),
    CHECK ((pending IS NOT NULL) + (verified IS NOT NULL) + (blocked = 1 AND verified IS NULL) = 1),
    PRIMARY KEY (space, key)
) WITHOUT ROWID, STRICT";
const CANDIDATES: &str = "CREATE INDEX candidates ON points (space, key) WHERE pending IS NOT NULL";
const ISSUES: &str = "CREATE INDEX issues ON points (space, key) WHERE blocked = 1";
const ISSUE_AFTER_WIDTH: &str =
    "SELECT length(key) FROM points INDEXED BY issues WHERE blocked=1 AND (space,key)>(?1,?2)
     ORDER BY space,key LIMIT 1";
const ISSUE_AFTER_POINT: &str =
    "SELECT space,key FROM points INDEXED BY issues WHERE blocked=1 AND (space,key)>(?1,?2)
     ORDER BY space,key LIMIT 1";
const EDGE_AFTER: &str =
    "SELECT target FROM edges WHERE source=?1 AND target>?2 ORDER BY target LIMIT 1";
const ROOTS: &str = "CREATE TABLE roots (
    node BLOB PRIMARY KEY CHECK (length(node) = 32)
) WITHOUT ROWID, STRICT";
const EDGES: &str = "CREATE TABLE edges (
    source BLOB NOT NULL CHECK (length(source) = 32),
    target BLOB NOT NULL CHECK (length(target) = 32),
    PRIMARY KEY (source, target)
) WITHOUT ROWID, STRICT";
const WRAPPERS: &str = "CREATE TABLE wrappers (
    space INTEGER NOT NULL CHECK (space = 3),
    key BLOB NOT NULL,
    owner BLOB NOT NULL CHECK (length(owner) = 32),
    PRIMARY KEY (space, key)
) WITHOUT ROWID, STRICT";

const CATALOG: [(&str, &str, &str); 7] = [
    ("table", "projection_state", STATE),
    ("table", "points", POINTS),
    ("index", "candidates", CANDIDATES),
    ("index", "issues", ISSUES),
    ("table", "roots", ROOTS),
    ("table", "edges", EDGES),
    ("table", "wrappers", WRAPPERS),
];

#[derive(Clone, Debug)]
pub struct Binding {
    pub generation: [u8; 32],
    pub path: PathBuf,
    pub source: InventorySourceId,
    pub head: Head,
}

impl PartialEq for Binding {
    fn eq(&self, other: &Self) -> bool {
        self.fields() == other.fields()
    }
}

impl Eq for Binding {}

impl Binding {
    fn fields(&self) -> [&[u8]; 7] {
        [
            &self.generation,
            &self.source.0,
            self.path.as_os_str().as_encoded_bytes(),
            self.head.format_version.as_bytes(),
            self.head.revision.as_bytes(),
            self.head.frontier.as_bytes(),
            &self.head.consumer,
        ]
    }

    fn validate(&self) -> StepResult<()> {
        if !self.path.is_absolute()
            || self.head.format_version != BIGINT_COMPARISONS_CONSUMER_MESSAGE_DELIVERY_FORMAT
            || self.head.revision.is_empty()
        {
            return Err(problem(
                StoreErrorKind::UnsupportedFormat,
                "invalid positive projection binding",
            )
            .into());
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i64)]
pub enum Phase {
    Inventory,
    Verify,
    Frozen,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Position {
    pub version: u64,
    pub phase: Phase,
    pub cursor: Option<Vec<u8>>,
    pub blockers: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Candidate {
    pub key: PointKey,
    pub kind: u8,
}

#[derive(Clone, Copy)]
pub(super) enum Classification {
    Blocked,
    Candidate(u8),
}

#[derive(Clone, Copy)]
pub(super) enum Disposition {
    Clear,
    Root(NodeId),
    Edge { source: NodeId, target: NodeId },
    Wrapper { owner: NodeId },
    Pin(Option<PinWitness>),
}

pub(super) struct Scratch {
    connection: Connection,
    uncertain: bool,
    pin_lineage: Option<[u8; 32]>,
}

fn corrupt(diagnostic: &str) -> StoreError {
    problem(StoreErrorKind::Corrupt, diagnostic)
}

fn stale(diagnostic: &str) -> StoreError {
    problem(StoreErrorKind::Stale, diagnostic)
}

fn settled_count(meter: &mut Meter, fixed: u64, fields: &[&[u8]]) -> StepResult<()> {
    let width = fields
        .iter()
        .try_fold(fixed, |total, bytes| total.checked_add(bytes.len() as u64))
        .ok_or_else(|| corrupt("positive projection logical width overflow"))?;
    meter.debit(1, width)
}

fn statement<T>(
    db: &Connection,
    meter: &mut Meter,
    sql: &str,
    schema: bool,
    run: impl FnOnce(&mut Statement<'_>) -> rusqlite::Result<T>,
) -> StepResult<T> {
    let mut prepared = db.prepare_cached(sql).map_err(database_error)?;
    let result = run(&mut prepared);
    meter.observe_scratch(&prepared, schema)?;
    Ok(result.map_err(database_error)?)
}

fn query<T>(
    db: &Connection,
    meter: &mut Meter,
    sql: &str,
    args: impl Params,
    decode: impl FnOnce(&Row<'_>) -> rusqlite::Result<T>,
) -> StepResult<T> {
    statement(db, meter, sql, false, |stmt| stmt.query_row(args, decode))
}

fn execute(db: &Connection, meter: &mut Meter, sql: &str, args: impl Params) -> StepResult<usize> {
    statement(db, meter, sql, false, |stmt| stmt.execute(args))
}

fn catalog(with_pins: bool) -> impl Iterator<Item = (&'static str, &'static str, &'static str)> {
    CATALOG
        .into_iter()
        .chain(with_pins.then_some(pins::CATALOG).into_iter().flatten())
}

fn check_catalog(db: &Connection, meter: &mut Meter, application: u32) -> StepResult<()> {
    let with_pins = application == pins::APPLICATION;
    for (sql, expected) in [
        ("PRAGMA application_id", i64::from(application)),
        ("PRAGMA user_version", i64::from(VERSION)),
    ] {
        meter.debit(1, 8)?;
        let actual: i64 = statement(db, meter, sql, true, |stmt| {
            stmt.query_row([], |r| r.get(0))
        })?;
        if actual != expected {
            return Err(corrupt("unrecognized positive projection scratch header").into());
        }
    }
    meter.debit(1, 1)?;
    let delete: bool = statement(
        db,
        meter,
        "SELECT EXISTS(SELECT 1 FROM pragma_journal_mode WHERE journal_mode='delete')",
        true,
        |stmt| stmt.query_row([], |r| r.get(0)),
    )?;
    if !delete {
        return Err(corrupt("unrecognized positive projection scratch journal").into());
    }

    // Count only a bounded prefix, and compare each SQL declaration in SQLite.
    // An injected declaration is never materialized in Rust.
    meter.debit(1, 8)?;
    let count: usize = statement(
        db,
        meter,
        if with_pins {
            "SELECT count(*) FROM (SELECT 1 FROM sqlite_schema LIMIT 10)"
        } else {
            "SELECT count(*) FROM (SELECT 1 FROM sqlite_schema LIMIT 8)"
        },
        true,
        |stmt| stmt.query_row([], |r| r.get(0)),
    )?;
    if count != catalog(with_pins).count() {
        return Err(corrupt("unrecognized positive projection scratch catalog").into());
    }
    for (kind, name, sql) in catalog(with_pins) {
        settled_count(
            meter,
            1,
            &[kind.as_bytes(), name.as_bytes(), sql.as_bytes()],
        )?;
        let matching: bool = statement(
            db,
            meter,
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type=?1 AND name=?2 AND sql=?3)",
            true,
            |stmt| stmt.query_row(params![kind, name, sql], |r| r.get(0)),
        )?;
        if !matching {
            return Err(corrupt("unrecognized positive projection scratch declaration").into());
        }
    }
    Ok(())
}

fn check_binding(db: &Connection, binding: &Binding, meter: &mut Meter) -> StepResult<()> {
    let fields = binding.fields();
    // Each value may be bound and compared against its persisted counterpart.
    // Check persisted widths before comparing any variable byte sequence.
    settled_count(meter, 17, &fields)?;
    settled_count(meter, 17, &fields)?;
    let [generation, source, path, format, revision, frontier, consumer] = fields;
    let matching: bool = query(
        db,
        meter,
        "SELECT CASE WHEN length(path)=length(?3) AND length(format)=length(?4)
             AND length(revision)=length(?5) AND length(frontier)=length(?6)
             AND length(consumer)=length(?7)
         THEN generation=?1 AND source=?2 AND path=?3 AND format=?4 AND revision=?5
             AND frontier=?6 AND consumer=?7 AND layout=?8 AND policy=?9 ELSE 0 END
         FROM projection_state WHERE id=1",
        params![
            generation,
            source,
            path,
            format,
            revision,
            frontier,
            consumer,
            PACKED_SET_LAYOUT,
            POLICY
        ],
        |row| row.get(0),
    )?;
    if !matching {
        return Err(stale("positive projection binding changed").into());
    }
    Ok(())
}

fn check_policy_binding(
    db: &Connection,
    binding: &Binding,
    pin_lineage: Option<[u8; 32]>,
    meter: &mut Meter,
) -> StepResult<()> {
    check_binding(db, binding, meter)?;
    if let Some(lineage) = pin_lineage {
        pins::check_lineage(db, lineage, meter)?;
    }
    Ok(())
}

fn position(db: &Connection, meter: &mut Meter) -> StepResult<Position> {
    meter.debit(1, 32)?;
    let (version, phase, blockers, length): ([u8; 8], i64, i64, Option<u64>) = query(
        db,
        meter,
        "SELECT version, phase, blockers, length(cursor) FROM projection_state WHERE id=1",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    )?;
    let phase = match phase {
        0 => Phase::Inventory,
        1 => Phase::Verify,
        2 => Phase::Frozen,
        _ => return Err(corrupt("invalid projection phase").into()),
    };
    let cursor = match length {
        None => None,
        Some(length) if phase == Phase::Inventory && length > 0 => {
            meter.debit(1, length)?;
            Some(query(
                db,
                meter,
                "SELECT cursor FROM projection_state WHERE id=1",
                [],
                |row| row.get(0),
            )?)
        }
        Some(_) => return Err(corrupt("invalid projection position").into()),
    };
    let blockers =
        u64::try_from(blockers).map_err(|_| corrupt("invalid projection blocker count"))?;
    Ok(Position {
        version: u64::from_be_bytes(version),
        phase,
        cursor,
        blockers,
    })
}

fn node(id: NodeId) -> StepResult<NodeId> {
    if id.0[0] != 1 || id.0[1..24] != [0; 23] || id.0[24..] == [0; 8] {
        return Err(corrupt("invalid positive projection object node").into());
    }
    Ok(id)
}

fn check_wrapper(key: &PointKey, owner: NodeId) -> StepResult<()> {
    if key.space != Space::Execution || key.key.strip_prefix(WRAPPER_PREFIX) != Some(&owner.0[24..])
    {
        return Err(corrupt("invalid positive projection wrapper association").into());
    }
    Ok(())
}

fn space(id: i64) -> StepResult<Space> {
    match id {
        0 => Ok(Space::Root),
        1 => Ok(Space::Heap),
        2 => Ok(Space::Code),
        3 => Ok(Space::Execution),
        4 => Ok(Space::Allocation),
        _ => Err(corrupt("invalid positive projection point space").into()),
    }
}

impl Scratch {
    pub(super) fn initialize(
        path: &Path,
        binding: &Binding,
        meter: &mut Meter,
    ) -> StepResult<Self> {
        Self::initialize_with(path, binding, None, meter)
    }

    fn initialize_with(
        path: &Path,
        binding: &Binding,
        pin_lineage: Option<[u8; 32]>,
        meter: &mut Meter,
    ) -> StepResult<Self> {
        let with_pins = pin_lineage.is_some();
        let application = if with_pins {
            pins::APPLICATION
        } else {
            APPLICATION
        };
        meter.debit(9, 32)?; // exclusive staging, connection, header, transaction and publication
        meter.debit(0, path.as_os_str().as_encoded_bytes().len() as u64)?;
        binding.validate()?;
        let fields = binding.fields();
        settled_count(meter, 40, &fields)?;
        if with_pins {
            meter.debit(3, 48)?; // two declarations and the enrollment row
        }
        for (_, _, sql) in catalog(with_pins) {
            settled_count(meter, 0, &[sql.as_bytes()])?;
        }
        let install = initialize_workspace(path, application, VERSION, |tx| {
            for (_, _, sql) in catalog(with_pins) {
                let mut stmt = tx.prepare(sql).map_err(database_error)?;
                let result = stmt.execute([]);
                meter.observe_scratch(&stmt, true)?;
                result.map_err(database_error)?;
            }
            let mut stmt = tx.prepare(
                "INSERT INTO projection_state VALUES (1,?1,?2,?3,?4,?5,?6,?7,?8,?9,zeroblob(8),0,NULL,0)",
            ).map_err(database_error)?;
            let [generation, source, path, format, revision, frontier, consumer] = fields;
            let result = stmt.execute(params![
                generation,
                source,
                path,
                format,
                revision,
                frontier,
                consumer,
                PACKED_SET_LAYOUT,
                POLICY
            ]);
            meter.observe_scratch(&stmt, false)?;
            result.map_err(database_error)?;
            if let Some(lineage) = pin_lineage {
                let mut stmt = tx
                    .prepare("INSERT INTO pin_policy VALUES (1,2,?1)")
                    .map_err(database_error)?;
                let result = stmt.execute([&lineage[..]]);
                meter.observe_scratch(&stmt, false)?;
                result.map_err(database_error)?;
            }
            Ok(())
        });
        if let Err(error) = install {
            // The no-clobber helper can fail while syncing after the final hard link.
            return Err(if error.kind == StoreErrorKind::Storage {
                StepError::Uncertain(error)
            } else {
                StepError::Store(error)
            });
        }
        let connection = writer(path).map_err(StepError::Uncertain)?;
        Ok(Self {
            connection,
            uncertain: false,
            pin_lineage,
        })
    }

    pub(super) fn open(path: &Path, binding: &Binding, meter: &mut Meter) -> StepResult<Self> {
        Self::open_with(path, binding, None, meter)
    }

    fn open_with(
        path: &Path,
        binding: &Binding,
        pin_lineage: Option<[u8; 32]>,
        meter: &mut Meter,
    ) -> StepResult<Self> {
        let application = if pin_lineage.is_some() {
            pins::APPLICATION
        } else {
            APPLICATION
        };
        meter.debit(4, 20)?;
        meter.debit(0, path.as_os_str().as_encoded_bytes().len() as u64)?;
        binding.validate()?;
        if !has_application(path, application)? {
            return Err(corrupt("unrecognized positive projection scratch file").into());
        }
        let connection = writer(path)?;
        let tx = connection.unchecked_transaction().map_err(database_error)?;
        check_catalog(&tx, meter, application)?;
        check_policy_binding(&tx, binding, pin_lineage, meter)?;
        position(&tx, meter)?;
        tx.commit().map_err(database_error)?;
        Ok(Self {
            connection,
            uncertain: false,
            pin_lineage,
        })
    }

    fn ready(&self) -> StepResult<()> {
        if self.uncertain {
            return Err(StepError::Uncertain(problem(
                StoreErrorKind::Storage,
                "reopen positive projection scratch to settle its prior transition",
            )));
        }
        Ok(())
    }

    fn read<T>(
        &self,
        binding: &Binding,
        meter: &mut Meter,
        read: impl FnOnce(&Connection, &mut Meter) -> StepResult<T>,
    ) -> StepResult<T> {
        meter.debit(2, 1)?;
        self.ready()?;
        let tx = self
            .connection
            .unchecked_transaction()
            .map_err(database_error)?;
        check_policy_binding(&tx, binding, self.pin_lineage, meter)?;
        let result = read(&tx, meter)?;
        tx.commit().map_err(database_error)?;
        Ok(result)
    }

    pub(super) fn position(&self, binding: &Binding, meter: &mut Meter) -> StepResult<Position> {
        self.read(binding, meter, position)
    }

    fn cas(
        &mut self,
        binding: &Binding,
        expected: &Position,
        phase: Phase,
        cursor: Option<&[u8]>,
        meter: &mut Meter,
        edit: impl FnOnce(&Connection, &mut Meter) -> StepResult<u64>,
    ) -> StepResult<Position> {
        meter.debit(2, 1)?;
        self.ready()?;
        let version = expected
            .version
            .checked_add(1)
            .ok_or_else(|| corrupt("positive projection position overflow"))?;
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(database_error)?;
        let result = (|| {
            check_policy_binding(&tx, binding, self.pin_lineage, meter)?;
            let prior = position(&tx, meter)?;
            settled_count(meter, 25, &[expected.cursor.as_deref().unwrap_or_default()])?;
            if prior != *expected || prior.phase == Phase::Frozen {
                return Err(stale("positive projection position changed").into());
            }
            let blockers = expected
                .blockers
                .checked_add(edit(&tx, meter)?)
                .and_then(|count| i64::try_from(count).ok())
                .ok_or_else(|| corrupt("positive projection blocker count overflow"))?;
            let cursor_bytes = cursor.unwrap_or_default();
            settled_count(meter, 32, &[cursor_bytes])?; // update and input bind
            settled_count(meter, 25, &[cursor_bytes])?; // returned position
            let updated = execute(
                &tx,
                meter,
                "UPDATE projection_state SET version=?1,phase=?2,cursor=?3,blockers=?4
                 WHERE id=1 AND version=?5",
                params![
                    &version.to_be_bytes()[..],
                    phase as i64,
                    cursor,
                    blockers,
                    &expected.version.to_be_bytes()[..]
                ],
            )?;
            if updated != 1 {
                return Err(stale("positive projection CAS lost its prior position").into());
            }
            Ok(Position {
                version,
                phase,
                cursor: cursor.map(<[u8]>::to_vec),
                blockers: blockers as u64,
            })
        })();
        match result {
            Ok(after) => match tx.commit() {
                Ok(()) => Ok(after),
                Err(error) => {
                    self.uncertain = true;
                    Err(StepError::Uncertain(database_error(error)))
                }
            },
            Err(error) => {
                if let Err(rollback) = tx.rollback() {
                    self.uncertain = true;
                    return Err(StepError::Uncertain(database_error(rollback)));
                }
                Err(error)
            }
        }
    }

    pub(super) fn stage(
        &mut self,
        binding: &Binding,
        expected: &Position,
        next_bookmark: Option<&[u8]>,
        point: Option<(&PointKey, Classification)>,
        meter: &mut Meter,
    ) -> StepResult<Position> {
        if expected.phase != Phase::Inventory
            || (point.is_some() && next_bookmark.is_none())
            || next_bookmark == Some(&[])
        {
            return Err(corrupt("invalid positive projection inventory transition").into());
        }
        if let Some((key, classification)) = point {
            if self.pin_lineage.is_some() {
                pins::check_stage(key, classification, meter)?;
            }
        }
        let phase = if next_bookmark.is_some() {
            Phase::Inventory
        } else {
            Phase::Verify
        };
        self.cas(
            binding,
            expected,
            phase,
            next_bookmark,
            meter,
            |tx, meter| {
                let Some((key, classification)) = point else {
                    return Ok(0);
                };
                let (blocked, pending) = match classification {
                    Classification::Blocked => (true, None),
                    Classification::Candidate(kind) => (false, Some(kind)),
                };
                settled_count(meter, 3, &[&key.key])?;
                let inserted = execute(
                    tx,
                    meter,
                    "INSERT INTO points VALUES (?1,?2,?3,?4,NULL) ON CONFLICT(space,key) DO NOTHING",
                    params![key.space as u8, &key.key, pending, blocked],
                )?;
                if inserted != 1 {
                    return Err(corrupt("duplicate logical point in positive projection").into());
                }
                Ok(u64::from(blocked))
            },
        )
    }

    pub(super) fn next_candidate(
        &self,
        binding: &Binding,
        meter: &mut Meter,
    ) -> StepResult<Option<Candidate>> {
        self.read(binding, meter, |tx, meter| {
            check_phase(tx, meter, Phase::Verify)?;
            next_candidate(tx, meter)
        })
    }

    pub(super) fn verify(
        &mut self,
        binding: &Binding,
        expected: &Position,
        candidate: &Candidate,
        disposition: Disposition,
        blocked: bool,
        meter: &mut Meter,
    ) -> StepResult<Position> {
        if expected.phase != Phase::Verify {
            return Err(corrupt("invalid positive projection verification transition").into());
        }
        let pin = matches!(disposition, Disposition::Pin(_));
        let enabled = self.pin_lineage.is_some();
        if pin != (enabled && candidate.kind == PIN_CANDIDATE) || (pin && !blocked) {
            return Err(
                corrupt("positive verification candidate belongs to another policy").into(),
            );
        }
        self.cas(
            binding,
            expected,
            Phase::Verify,
            None,
            meter,
            |tx, meter| {
                let first = next_candidate(tx, meter)?;
                settled_count(meter, 2, &[&candidate.key.key])?;
                if first.as_ref() != Some(candidate) {
                    return Err(stale("positive projection candidate changed").into());
                }
                let verified = match disposition {
                    Disposition::Clear => 0,
                    Disposition::Root(target) => {
                        meter.debit(1, 32)?;
                        execute(
                            tx,
                            meter,
                            "INSERT INTO roots VALUES (?1) ON CONFLICT DO NOTHING",
                            [&node(target)?.0[..]],
                        )?;
                        1
                    }
                    Disposition::Edge { source, target } => {
                        meter.debit(1, 64)?;
                        execute(
                            tx,
                            meter,
                            "INSERT INTO edges VALUES (?1,?2) ON CONFLICT DO NOTHING",
                            params![&node(source)?.0[..], &node(target)?.0[..]],
                        )?;
                        2
                    }
                    Disposition::Wrapper { owner } => {
                        let key = &candidate.key;
                        settled_count(meter, 33, &[&key.key])?;
                        let owner = node(owner)?;
                        check_wrapper(key, owner)?;
                        execute(
                            tx,
                            meter,
                            "INSERT INTO wrappers VALUES (?1,?2,?3)",
                            params![key.space as u8, &key.key, &owner.0[..]],
                        )?;
                        3
                    }
                    Disposition::Pin(support) => pins::install(tx, &candidate.key, support, meter)?,
                };
                let key = &candidate.key;
                settled_count(meter, 4, &[&key.key])?;
                let updated = execute(
                    tx,
                    meter,
                    "UPDATE points SET pending=NULL,blocked=?1,verified=?2
                 WHERE space=?3 AND key=?4 AND pending=?5 AND blocked=0 AND verified IS NULL",
                    params![blocked, verified, key.space as u8, &key.key, candidate.kind],
                )?;
                if updated != 1 {
                    return Err(corrupt("invalid positive projection candidate state").into());
                }
                Ok(u64::from(blocked))
            },
        )
    }

    pub(super) fn freeze(
        &mut self,
        binding: &Binding,
        expected: &Position,
        meter: &mut Meter,
    ) -> StepResult<Position> {
        if expected.phase != Phase::Verify {
            return Err(corrupt("invalid positive projection freeze transition").into());
        }
        self.cas(binding, expected, Phase::Frozen, None, meter, |tx, meter| {
            meter.debit(1, 1)?;
            let pending: bool = query(
                tx, meter,
                "SELECT EXISTS(SELECT 1 FROM points INDEXED BY candidates WHERE pending IS NOT NULL)",
                [], |row| row.get(0),
            )?;
            if pending {
                return Err(stale("positive projection has pending verification").into());
            }
            Ok(0)
        })
    }
}

fn check_phase(db: &Connection, meter: &mut Meter, phase: Phase) -> StepResult<()> {
    meter.debit(1, 8)?;
    let actual: i64 = query(
        db,
        meter,
        "SELECT phase FROM projection_state WHERE id=1",
        [],
        |row| row.get(0),
    )?;
    if actual != phase as i64 {
        return Err(stale("positive projection phase changed").into());
    }
    Ok(())
}

fn next_candidate(db: &Connection, meter: &mut Meter) -> StepResult<Option<Candidate>> {
    meter.debit(1, 16)?;
    let width: Option<u64> = statement(
        db,
        meter,
        "SELECT length(key) FROM points INDEXED BY candidates WHERE pending IS NOT NULL
         ORDER BY space,key LIMIT 1",
        false,
        |stmt| stmt.query_row([], |row| row.get(0)).optional(),
    )?;
    let Some(width) = width else {
        return Ok(None);
    };
    meter.debit(1, 2 + width)?;
    let (point_space, key, kind) = query(
        db,
        meter,
        "SELECT space,key,pending FROM points INDEXED BY candidates WHERE pending IS NOT NULL
         ORDER BY space,key LIMIT 1",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    Ok(Some(Candidate {
        key: PointKey {
            space: space(point_space)?,
            key,
        },
        kind,
    }))
}

impl Scratch {
    pub(super) fn next_root(
        &self,
        binding: &Binding,
        after: Option<NodeId>,
        meter: &mut Meter,
    ) -> StepResult<Option<NodeId>> {
        self.read(binding, meter, |tx, meter| {
            check_phase(tx, meter, Phase::Frozen)?;
            match after {
                Some(after) => {
                    meter.debit(1, 64)?;
                    query_node(
                        tx,
                        meter,
                        "SELECT node FROM roots WHERE node>?1 ORDER BY node LIMIT 1",
                        [&node(after)?.0[..]],
                    )
                }
                None => {
                    meter.debit(1, 32)?;
                    query_node(
                        tx,
                        meter,
                        "SELECT node FROM roots ORDER BY node LIMIT 1",
                        [],
                    )
                }
            }
        })
    }

    pub(super) fn next_edge(
        &self,
        binding: &Binding,
        source: NodeId,
        after: Option<NodeId>,
        meter: &mut Meter,
    ) -> StepResult<Option<NodeId>> {
        self.read(binding, meter, |tx, meter| {
            check_phase(tx, meter, Phase::Frozen)?;
            let source = node(source)?;
            match after {
                Some(after) => {
                    meter.debit(1, 96)?;
                    query_node(
                        tx,
                        meter,
                        EDGE_AFTER,
                        params![&source.0[..], &node(after)?.0[..]],
                    )
                }
                None => {
                    meter.debit(1, 64)?;
                    query_node(
                        tx,
                        meter,
                        "SELECT target FROM edges WHERE source=?1 ORDER BY target LIMIT 1",
                        [&source.0[..]],
                    )
                }
            }
        })
    }

    pub(super) fn next_issue(
        &self,
        binding: &Binding,
        after: Option<&PointKey>,
        meter: &mut Meter,
    ) -> StepResult<Option<PointKey>> {
        self.read(binding, meter, |tx, meter| {
            match after {
                Some(after) => seek_issue(
                    tx, meter, Some(after),
                    ISSUE_AFTER_WIDTH,
                    ISSUE_AFTER_POINT,
                    (after.space as u8, &after.key),
                ),
                None => seek_issue(
                    tx, meter, None,
                    "SELECT length(key) FROM points INDEXED BY issues WHERE blocked=1 ORDER BY space,key LIMIT 1",
                    "SELECT space,key FROM points INDEXED BY issues WHERE blocked=1 ORDER BY space,key LIMIT 1",
                    [],
                ),
            }
        })
    }

    pub(super) fn wrapper_owner(
        &self,
        binding: &Binding,
        companion: &PointKey,
        meter: &mut Meter,
    ) -> StepResult<Option<NodeId>> {
        self.read(binding, meter, |tx, meter| {
            check_phase(tx, meter, Phase::Frozen)?;
            settled_count(meter, 33, &[&companion.key])?;
            let owner = query_node(
                tx,
                meter,
                "SELECT owner FROM wrappers WHERE space=?1 AND key=?2",
                params![companion.space as u8, &companion.key],
            )?;
            if let Some(owner) = owner {
                settled_count(meter, 33, &[&companion.key])?;
                check_wrapper(companion, owner)?;
            }
            Ok(owner)
        })
    }
}

fn query_node(
    db: &Connection,
    meter: &mut Meter,
    sql: &str,
    args: impl Params,
) -> StepResult<Option<NodeId>> {
    let id: Option<[u8; 32]> = statement(db, meter, sql, false, |stmt| {
        stmt.query_row(args, |row| row.get(0)).optional()
    })?;
    id.map(|id| node(NodeId(id))).transpose()
}

fn seek_issue(
    db: &Connection,
    meter: &mut Meter,
    after: Option<&PointKey>,
    width_sql: &str,
    point_sql: &str,
    args: impl Params + Copy,
) -> StepResult<Option<PointKey>> {
    let bound = after.map_or(&[][..], |point| point.key.as_slice());
    settled_count(meter, 9, &[bound])?;
    let width: Option<u64> = statement(db, meter, width_sql, false, |stmt| {
        stmt.query_row(args, |row| row.get(0)).optional()
    })?;
    let Some(width) = width else {
        return Ok(None);
    };
    settled_count(meter, 2 + width, &[bound])?;
    let (point_space, key) = query(db, meter, point_sql, args, |row| {
        Ok((row.get(0)?, row.get(1)?))
    })?;
    Ok(Some(PointKey {
        space: space(point_space)?,
        key,
    }))
}

#[cfg(test)]
mod tests;
