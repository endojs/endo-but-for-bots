//! Indexed checks for saved spread builders. Aggregate by header while
//! staging. A verification step never scans an argument list or Array.
use super::{decode_point, Part, Role};
use crate::{
    compiler::SpreadKind,
    heap::{
        corrupt,
        promise::nonzero_word,
        spread::{
            SpreadHeader, SpreadOwner, MAX_SPREAD_TOTAL_BYTES, MAX_SPREAD_TOTAL_ENTRIES,
            SPREAD_COUNTER_KEY,
        },
    },
    store::{PointKey, Space, StoreError},
};
use std::{
    collections::BTreeMap,
    ops::Bound::{Excluded, Unbounded},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub(crate) enum Activation {
    Async(u64),
    Generator(u64),
    AsyncGenerator(u64),
}

impl Activation {
    fn owner(self, slot: u32) -> SpreadOwner {
        match self {
            Self::Async(frame) => SpreadOwner::Suspended { frame, slot },
            Self::Generator(frame) => SpreadOwner::Generator { frame, slot },
            Self::AsyncGenerator(frame) => SpreadOwner::AsyncGenerator { frame, slot },
        }
    }
}

#[derive(Default)]
struct Builder {
    header: Option<SpreadHeader>,
    claim: Option<(SpreadOwner, u32, SpreadKind)>,
    callee: bool,
    receiver: bool,
    count: u32,
    last: Option<u32>,
    sparse: bool,
    bytes: u32,
}

#[derive(Default)]
pub(crate) struct Image {
    floor: Option<u64>,
    rows: BTreeMap<u64, Builder>,
    totals: BTreeMap<Activation, (u32, u32)>,
}

impl Image {
    /// Entries for each builder occur in increasing big-endian dense index
    /// order in the logical inventory. A gap cannot be repaired by later rows.
    pub(crate) fn observe(&mut self, key: &PointKey, record: &[u8]) -> Result<(), StoreError> {
        if key.space == Space::Allocation && key.key == SPREAD_COUNTER_KEY {
            if self.floor.replace(nonzero_word(record)?).is_some() {
                return Err(corrupt("duplicate spread issuance floor"));
            }
            return Ok(());
        }
        match decode_point(key, record)? {
            Some(Role::Header { id, header }) => {
                if self
                    .rows
                    .entry(id)
                    .or_default()
                    .header
                    .replace(header)
                    .is_some()
                {
                    return Err(corrupt("duplicate spread builder"));
                }
            }
            Some(Role::Value {
                id, part, width, ..
            }) => {
                let row = self.rows.entry(id).or_default();
                match part {
                    Part::Callee if !row.callee => row.callee = true,
                    Part::Receiver if !row.receiver => row.receiver = true,
                    Part::Entry { dense, logical }
                        if dense == row.count && row.last.is_none_or(|last| logical > last) =>
                    {
                        row.count += 1;
                        row.last = Some(logical);
                        row.sparse |= logical != dense;
                    }
                    _ => return Err(corrupt("duplicate or unordered saved spread value")),
                }
                row.bytes = row
                    .bytes
                    .checked_add(width)
                    .ok_or_else(|| corrupt("saved spread byte total overflow"))?;
            }
            None => {}
        }
        Ok(())
    }

    /// Called once for each actual slot after validating its activation,
    /// extent and site. The expected kind comes from that verified Code.
    pub(crate) fn accept(
        &mut self,
        owner: Activation,
        slot: u32,
        id: u64,
        offset: u32,
        kind: SpreadKind,
    ) -> Result<(), StoreError> {
        let row = self
            .rows
            .get_mut(&id)
            .ok_or_else(|| corrupt("missing saved spread builder"))?;
        if row
            .claim
            .replace((owner.owner(slot), offset, kind))
            .is_some()
        {
            return Err(corrupt("shared spread builder"));
        }
        let totals = self.totals.entry(owner).or_default();
        totals.0 = totals
            .0
            .checked_add(row.count)
            .filter(|count| *count <= MAX_SPREAD_TOTAL_ENTRIES)
            .ok_or_else(|| corrupt("spread activation entry limit"))?;
        totals.1 = totals
            .1
            .checked_add(row.bytes)
            .filter(|width| *width <= MAX_SPREAD_TOTAL_BYTES)
            .ok_or_else(|| corrupt("spread activation byte limit"))?;
        Ok(())
    }

    pub(crate) fn next_key(&self, after: Option<u64>) -> Option<u64> {
        self.rows
            .range((after.map_or(Unbounded, Excluded), Unbounded))
            .next()
            .map(|(&id, _)| id)
    }

    pub(crate) fn verify(&self, id: u64) -> Result<(), StoreError> {
        let row = self
            .rows
            .get(&id)
            .ok_or_else(|| corrupt("missing saved spread obligation"))?;
        let h = row.header.ok_or_else(|| corrupt("missing spread header"))?;
        if self.floor.is_none_or(|last| id > last)
            || row.claim != Some((h.owner, h.begin, h.kind))
            || row.callee != matches!(h.kind, SpreadKind::Call | SpreadKind::Construct)
            || row.receiver != (h.kind == SpreadKind::Call)
            || row.count != h.entries
            || row.bytes != h.bytes
            || row.last.is_some_and(|logical| logical >= h.next)
            || (row.sparse && h.kind != SpreadKind::Array)
        {
            return Err(corrupt(
                "spread builder disagrees with its activation or values",
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
