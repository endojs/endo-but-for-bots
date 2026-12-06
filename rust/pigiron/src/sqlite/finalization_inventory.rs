//! Logical point successors on the selected registration writer transaction.

use std::rc::Rc;

use rusqlite::{params, OptionalExtension, Row};

use crate::store::finalization_inventory::{
    Budget, InventoryDirectory, InventoryProgress, InventoryReader, InventoryStep, Work,
};

use super::{
    application, check_format, check_schema, incompatible_format,
    inventory::{read_plain_point, InventoryPointProgress, Meter},
    mask_pack::{self, Key, Pack, Probe},
    problem, Connection, Layout, PointKey, PointTable, Space, SqliteGroup, StoreError,
    StoreErrorKind, APPLICATION, FINALIZATION_CELLS_FORMAT, META,
};

/// A read-only borrow of the exact quiescent format-68 writer view.
pub struct SqliteFinalizationInventory<'a> {
    connection: &'a Connection,
    layout: Layout,
    identity: Rc<()>,
}

impl SqliteGroup<'_> {
    /// Inspect the merged logical inventory without reopening the writer view.
    pub fn finalization_inventory(&self) -> Result<SqliteFinalizationInventory<'_>, StoreError> {
        if self.format != FINALIZATION_CELLS_FORMAT {
            return Err(incompatible_format());
        }
        self.registration_inventory()
    }

    pub(crate) fn registration_inventory(
        &self,
    ) -> Result<SqliteFinalizationInventory<'_>, StoreError> {
        if !matches!(
            self.store.layout,
            Layout::FinalizationCells | Layout::FinalizationCleanup
        ) {
            return Err(incompatible_format());
        }
        self.store.layout.check_profile(self.format)?;
        let connection = self
            .connection
            .as_ref()
            .filter(|connection| self.delivery.is_none() && !connection.is_autocommit())
            .ok_or_else(stale)?;
        if application(connection)? != APPLICATION {
            return Err(corrupt("missing PigIron SQLite application ID"));
        }
        check_format(
            connection,
            matches!(self.store.layout, Layout::FinalizationCleanup),
        )?;
        check_schema(connection, "pigiron_meta", META)?;
        let layout = Layout::check(connection, false)?;
        layout.check_profile(self.format)?;
        Ok(SqliteFinalizationInventory {
            connection,
            layout,
            identity: Rc::new(()),
        })
    }
}

impl SqliteFinalizationInventory<'_> {
    /// Start a private format-68 projection on this exact immutable writer
    /// view. A path report cannot authorize clearing or reclamation.
    pub fn projection(
        &self,
    ) -> Result<crate::store::finalization_inventory::Projection<'_>, StoreError> {
        crate::store::finalization_inventory::Projection::new(self)
    }

    /// Create a fresh lookup directory bound to this exact writer view.
    /// The caller advances it explicitly, one logical address at a time.
    pub fn directory(&self) -> Result<InventoryDirectory<'_>, StoreError> {
        self.open_directory()
    }
}

impl InventoryReader for SqliteFinalizationInventory<'_> {
    fn registration_profile(&self) -> crate::heap::finalization_reachability::RegistrationProfile {
        use crate::heap::finalization_reachability::RegistrationProfile;
        match self.layout {
            Layout::FinalizationCells => RegistrationProfile::Active,
            Layout::FinalizationCleanup => RegistrationProfile::Cleanup,
            _ => unreachable!("checked registration layout"),
        }
    }

    fn identity(&self) -> &Rc<()> {
        &self.identity
    }

    fn check_current(&self) -> Result<(), StoreError> {
        if self.connection.is_autocommit() {
            return Err(stale());
        }
        Ok(())
    }

    fn open_directory(&self) -> Result<InventoryDirectory<'_>, StoreError> {
        self.check_current()?;
        InventoryDirectory::sqlite(self)
    }

    fn read_after_with(
        &self,
        after: Option<&PointKey>,
        budget: Budget,
        before_copy: &mut dyn FnMut(&PointKey, u64) -> Result<(), StoreError>,
    ) -> InventoryStep {
        let mut meter = Meter {
            budget: super::InventoryBudget {
                record_operations: budget.record_operations,
                logical_bytes: budget.logical_bytes,
            },
            work: Default::default(),
        };
        let outcome = if budget.record_operations == 0 || budget.logical_bytes == 0 {
            Ok(InventoryProgress::Deferred)
        } else if self.connection.is_autocommit() {
            Err(stale())
        } else {
            next(self.connection, self.layout, after, &mut meter, before_copy)
        };
        InventoryStep {
            outcome,
            work: Work {
                record_operations: meter.work.record_operations,
                logical_bytes: meter.work.logical_bytes,
            },
        }
    }
}

const TABLES: [PointTable; 6] = [
    PointTable::Record,
    PointTable::Collection,
    PointTable::WeakMembership,
    PointTable::WeakValue,
    PointTable::FinalizationCell,
    PointTable::FinalizationHeld,
];

const PROBE_SQL: &str = "SELECT space, octet_length(value),
     CASE WHEN octet_length(key) <= ?1 THEN key END
     FROM pigiron_set_mask_pack WHERE (space, key) > (?2, ?3)
     ORDER BY space, key LIMIT 1";
const PACK_GAP_SQL: &str = "SELECT key = ?3, octet_length(value)
    FROM pigiron_set_mask_pack WHERE space = ?1 AND key > ?2 AND key <= ?3
    ORDER BY key LIMIT 1";
const MASK_KEY_BYTES: usize = std::mem::size_of::<Key>();

enum Seek<T> {
    Deferred,
    End,
    Hit(T),
}

struct PlainPoint {
    key: PointKey,
    width: u64,
    table: PointTable,
}

struct PackedPoint {
    key: PointKey,
    representative: Key,
    inline: Option<(Pack, usize)>,
}

fn stale() -> StoreError {
    problem(
        StoreErrorKind::Stale,
        "finalization inventory writer view is closed",
    )
}

fn corrupt(message: &str) -> StoreError {
    problem(StoreErrorKind::Corrupt, message)
}

fn namespace(value: i64) -> Result<Space, StoreError> {
    match value {
        0 => Ok(Space::Root),
        1 => Ok(Space::Heap),
        2 => Ok(Space::Code),
        3 => Ok(Space::Execution),
        4 => Ok(Space::Allocation),
        _ => Err(corrupt("invalid finalization inventory namespace")),
    }
}

fn seek(
    connection: &Connection,
    sql: &str,
    after: Option<&PointKey>,
    meter: &mut Meter,
    key_cap: u64,
) -> Result<Seek<(PointKey, u64)>, StoreError> {
    let (space, key) = after.map_or((i64::MIN, &[][..]), |point| {
        (point.space as i64, point.key.as_slice())
    });
    if !meter.reserve_probe(17 + key.len() as u64) {
        return Ok(Seek::Deferred);
    }
    let bytes = meter.remaining_bytes().min(key_cap);
    let row = meter.query(connection, sql, |statement| {
        statement
            .query_row(
                params![i64::try_from(bytes).unwrap_or(i64::MAX), space, key],
                |row: &Row<'_>| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, u64>(1)?,
                        row.get::<_, Option<Vec<u8>>>(2)?,
                    ))
                },
            )
            .optional()
    })?;
    let Some((space, width, key)) = row else {
        return Ok(Seek::End);
    };
    meter.work.logical_bytes += key.as_ref().map_or(0, |key| key.len() as u64);
    let space = namespace(space)?;
    let Some(key) = key else {
        return if bytes == key_cap && key_cap != u64::MAX {
            Err(corrupt(
                "finalization inventory key exceeds its physical bound",
            ))
        } else {
            Ok(Seek::Deferred)
        };
    };
    Ok(Seek::Hit((PointKey { space, key }, width)))
}

fn plain_successor_sql(table: PointTable) -> &'static str {
    point_sql!(
        table,
        "SELECT space, octet_length(value),
         CASE WHEN octet_length(key) <= ?1 THEN key END FROM ",
        " WHERE (space, key) > (?2, ?3) ORDER BY space, key LIMIT 1"
    )
}

fn plain_successor(
    connection: &Connection,
    layout: Layout,
    after: Option<&PointKey>,
    meter: &mut Meter,
) -> Result<Seek<PlainPoint>, StoreError> {
    let mut first: Option<PlainPoint> = None;
    for table in TABLES {
        let cap = match table {
            PointTable::FinalizationCell => {
                crate::heap::finalization_cells::MAX_TOKEN_INDEX_KEY_BYTES as u64
            }
            PointTable::FinalizationHeld => 17,
            _ => u64::MAX,
        };
        let (key, width) = match seek(connection, plain_successor_sql(table), after, meter, cap)? {
            Seek::Deferred => return Ok(Seek::Deferred),
            Seek::End => continue,
            Seek::Hit(point) => point,
        };
        if std::mem::discriminant(&layout.table(&key)) != std::mem::discriminant(&table) {
            return Err(corrupt(
                "finalization inventory point is in the wrong table",
            ));
        }
        if key.space == Space::Heap
            && key.key.first() == Some(&0x1a)
            && !mask_pack::is_packed_address(&key)
        {
            return Err(corrupt("invalid packed Set mask spill address"));
        }
        if first.as_ref().is_none_or(|first| key < first.key) {
            first = Some(PlainPoint { key, width, table });
        }
    }
    Ok(first.map_or(Seek::End, Seek::Hit))
}

fn pack_point(key: Key, pack: Pack, after: Option<&PointKey>, best: &mut Option<PackedPoint>) {
    for slot in 0..16 {
        if pack.occupied() & (1 << slot) == 0 {
            continue;
        }
        let logical = mask_pack::logical_key(key, slot);
        if after.is_none_or(|after| logical > *after)
            && best.as_ref().is_none_or(|best| logical < best.key)
        {
            *best = Some(PackedPoint {
                key: logical,
                representative: key,
                inline: (!pack.is_escaped(slot)).then_some((pack, slot)),
            });
        }
    }
}

fn representative(point: &PointKey, width: u64) -> Result<Key, StoreError> {
    let key = Key::try_from(point.key.as_slice())
        .map_err(|_| corrupt("invalid packed Set mask key width"))?;
    if point.space != Space::Heap
        || width != mask_pack::WIDTH as u64
        || !mask_pack::is_canonical(key)
    {
        return Err(corrupt("invalid packed Set mask row framing"));
    }
    Ok(key)
}

fn packed_successor(
    connection: &Connection,
    after: Option<&PointKey>,
    meter: &mut Meter,
) -> Result<Seek<PackedPoint>, StoreError> {
    let mut best = None;
    if let Some((point, (containing, _))) =
        after.and_then(|point| mask_pack::address(point).map(|address| (point, address)))
    {
        // The zero-prefix pack moves through depths while the containing
        // nonzero pack keeps its depth and varies the low nibble.
        let mut zero = containing;
        zero[17..].fill(0);
        // A deeper zero-prefix logical key can also represent the adjacent
        // nonzero pack physically, with occupied slots strictly above it.
        let aligned = if containing == zero {
            let mut aligned = zero;
            aligned[17] = point.key[17];
            aligned
        } else {
            containing
        };
        for key in [Some(zero), (aligned != zero).then_some(aligned)]
            .into_iter()
            .flatten()
        {
            match mask_pack::probe(connection, key, meter)? {
                Probe::Deferred => return Ok(Seek::Deferred),
                Probe::Missing => (),
                Probe::Present(pack) => pack_point(key, pack, after, &mut best),
            }
        }
    }

    let (point, width) = match seek(connection, PROBE_SQL, after, meter, MASK_KEY_BYTES as u64)? {
        Seek::Deferred => return Ok(Seek::Deferred),
        Seek::End => return Ok(best.map_or(Seek::End, Seek::Hit)),
        Seek::Hit(point) => point,
    };
    let key = representative(&point, width)?;
    match mask_pack::probe(connection, key, meter)? {
        Probe::Deferred => return Ok(Seek::Deferred),
        Probe::Missing => return Err(corrupt("packed Set mask successor disappeared")),
        Probe::Present(pack) => pack_point(key, pack, after, &mut best),
    }
    if key[17] == 0 {
        // A depth-zero representative sorts before other packs with the same
        // owner and hash. Its first occupied slot can sort after those packs.
        match seek(
            connection,
            PROBE_SQL,
            Some(&point),
            meter,
            MASK_KEY_BYTES as u64,
        )? {
            Seek::Deferred => return Ok(Seek::Deferred),
            Seek::End => (),
            Seek::Hit((point, width)) => {
                let following = representative(&point, width)?;
                if following[..17] == key[..17] {
                    match mask_pack::probe(connection, following, meter)? {
                        Probe::Deferred => return Ok(Seek::Deferred),
                        Probe::Missing => {
                            return Err(corrupt("packed Set mask successor disappeared"))
                        }
                        Probe::Present(pack) => pack_point(following, pack, after, &mut best),
                    }
                }
            }
        }
    }
    Ok(best.map_or(Seek::End, Seek::Hit))
}

fn check_pack_gap(
    connection: &Connection,
    point: &PackedPoint,
    after: Option<&PointKey>,
    meter: &mut Meter,
) -> Result<bool, StoreError> {
    let lower = after
        .filter(|after| {
            after.space == Space::Heap && after.key.as_slice() > point.representative.as_slice()
        })
        .map_or(point.representative.as_slice(), |after| {
            after.key.as_slice()
        });
    if lower == point.key.key {
        return Ok(true);
    }
    if !meter.reserve_probe(10 + lower.len() as u64 + point.key.key.len() as u64) {
        return Ok(false);
    }
    let row = meter.query(connection, PACK_GAP_SQL, |statement| {
        statement
            .query_row(params![Space::Heap as u8, lower, point.key.key], |row| {
                Ok((row.get::<_, bool>(0)?, row.get::<_, u64>(1)?))
            })
            .optional()
    })?;
    let Some((at_selected_key, width)) = row else {
        return Ok(true);
    };
    // Distinct nonzero packs occupy disjoint intervals. A representative
    // strictly within a winning slot's gap would already have won the merge
    // if it were canonical. A deeper zero slot may share its upper key
    // with the physical representative of the next nonzero pack.
    if !at_selected_key || point.representative[17] != 0 {
        return Err(corrupt(
            "unexpected packed Set mask representative before logical slot",
        ));
    }
    let key = representative(&point.key, width)?;
    match mask_pack::probe(connection, key, meter)? {
        Probe::Deferred => Ok(false),
        Probe::Missing => Err(corrupt("packed Set mask successor disappeared")),
        Probe::Present(_) => Ok(true),
    }
}

fn next(
    connection: &Connection,
    layout: Layout,
    after: Option<&PointKey>,
    meter: &mut Meter,
    before_copy: &mut dyn FnMut(&PointKey, u64) -> Result<(), StoreError>,
) -> Result<InventoryProgress, StoreError> {
    let plain = match plain_successor(connection, layout, after, meter)? {
        Seek::Deferred => return Ok(InventoryProgress::Deferred),
        Seek::End => None,
        Seek::Hit(point) => Some(point),
    };
    let packed = match packed_successor(connection, after, meter)? {
        Seek::Deferred => return Ok(InventoryProgress::Deferred),
        Seek::End => None,
        Seek::Hit(point) => Some(point),
    };
    match (plain, packed) {
        (Some(plain), Some(packed)) if plain.key == packed.key => {
            if packed.inline.is_some() || plain.width == 2 {
                return Err(corrupt("invalid packed Set mask spill"));
            }
            if !check_pack_gap(connection, &packed, after, meter)? {
                return Ok(InventoryProgress::Deferred);
            }
            read_body(connection, plain, meter, before_copy)
        }
        (Some(plain), packed) if packed.as_ref().is_none_or(|packed| plain.key < packed.key) => {
            if mask_pack::is_packed_address(&plain.key) {
                return Err(corrupt("orphan packed Set mask spill"));
            }
            read_body(connection, plain, meter, before_copy)
        }
        (_, Some(packed)) => {
            let (pack, slot) = packed
                .inline
                .ok_or_else(|| corrupt("missing packed Set mask spill"))?;
            if !check_pack_gap(connection, &packed, after, meter)? {
                return Ok(InventoryProgress::Deferred);
            }
            const INLINE_BYTES: u64 = 2;
            let charge = 1 + packed.key.key.len() as u64 + INLINE_BYTES;
            if charge > meter.remaining_bytes() {
                return Ok(InventoryProgress::Deferred);
            }
            before_copy(&packed.key, INLINE_BYTES)?;
            let charged = meter.reserve_probes(0, charge);
            debug_assert!(charged);
            Ok(InventoryProgress::Point {
                key: packed.key,
                value: pack.inline_value(slot).to_vec(),
            })
        }
        (None, None) => Ok(InventoryProgress::Exhausted),
        (Some(_), None) => unreachable!("plain point always wins without a pack"),
    }
}

fn read_body(
    connection: &Connection,
    point: PlainPoint,
    meter: &mut Meter,
    before_copy: &mut dyn FnMut(&PointKey, u64) -> Result<(), StoreError>,
) -> Result<InventoryProgress, StoreError> {
    let width = usize::try_from(point.width)
        .map_err(|_| corrupt("finalization inventory value width overflows address space"))?;
    if meter.budget.record_operations == meter.work.record_operations
        || point
            .width
            .checked_add(9 + point.key.key.len() as u64)
            .is_none_or(|bytes| bytes > meter.remaining_bytes())
    {
        return Ok(InventoryProgress::Deferred);
    }
    before_copy(&point.key, point.width)?;
    match read_plain_point(
        connection,
        point.table,
        &point.key,
        meter,
        Some(width),
        None,
    )? {
        InventoryPointProgress::Deferred => Ok(InventoryProgress::Deferred),
        InventoryPointProgress::Point(value) if value.len() == width => {
            Ok(InventoryProgress::Point {
                key: point.key,
                value,
            })
        }
        _ => Err(corrupt(
            "finalization inventory successor changed within the writer view",
        )),
    }
}

#[cfg(test)]
mod tests;
