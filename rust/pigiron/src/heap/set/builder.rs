//! Detached construction of native Set point records.

use std::collections::BTreeMap;

use super::*;

const INSTALL_BATCH: usize = 128;

pub(crate) struct SetBuilder {
    id: ObjectId,
    metadata: SetMetadata,
    // These are the actual rows that will be staged. The index doubles as
    // the private membership lookup while the wrapper remains unpublished.
    rows: BTreeMap<PointKey, Vec<u8>>,
    scratch: SetScratch,
}

impl SetBuilder {
    pub(crate) fn has(&self, canonical: &SetValueKey) -> bool {
        self.rows
            .contains_key(&member_key(self.id, 0, &canonical.0))
    }

    #[cfg(test)]
    pub(crate) fn append(&mut self, key: SetValueKey) -> Result<(), SetHeapError> {
        self.metered_append(key, &mut |_| true)
    }

    pub(crate) fn metered_append(
        &mut self,
        key: SetValueKey,
        debit: &mut dyn FnMut(u64) -> bool,
    ) -> Result<(), SetHeapError> {
        let ordinal = self.metadata.next;
        let next = ordinal
            .checked_add(1)
            .ok_or_else(|| corrupt("private Set positions exhausted"))?;
        if key.byte_len() > MAX_VALUE_BYTES {
            return Err(corrupt("private Set order record exceeds point limit").into());
        }
        let edits =
            order_index::update(self.metadata.size != 0, ordinal, Mutation::Insert, |node| {
                self.rows
                    .get(&mask_key(self.id, 0, node))
                    .map(|mask| decode_mask(mask))
                    .transpose()
            })
            .map_err(order_error)?;
        let mut new_rows = 2;
        let mut new_bytes = 1 + key.member_key_width() + 8 + 1 + ORDER_KEY_BYTES + key.byte_len();
        let masks = edits
            .into_iter()
            .map(|edit| {
                let key = mask_key(self.id, 0, edit.node);
                if !self.rows.contains_key(&key) {
                    new_rows += 1;
                    new_bytes += row_bytes(&key, 2);
                }
                let value = edit.mask.expect("private Set insert preserves masks");
                (key, value)
            })
            .collect::<Vec<_>>();
        self.scratch.grow(new_rows, new_bytes)?;
        meter_set_insert(&key, &mut CollectionMeter { debit })?;
        let SetValueKey(canonical) = key;
        let member = member_key(self.id, 0, &canonical);
        let order = order_key(self.id, 0, ordinal);
        // The caller has already established uniqueness, with either a
        // captured order selection or an explicit private membership query.
        self.rows.insert(member, ordinal.to_be_bytes().to_vec());
        self.rows.insert(order, canonical);
        self.rows.extend(
            masks
                .into_iter()
                .map(|(key, mask)| (key, mask.to_be_bytes().to_vec())),
        );
        self.metadata.next = next;
        self.metadata.size += 1;
        Ok(())
    }
}

fn row_bytes(point: &PointKey, width: usize) -> usize {
    1 + point.key.len() + width
}

impl<G: StoreGroup> Heap<'_, G> {
    pub(crate) fn allocate_set_builder(&mut self) -> Result<SetBuilder, SetHeapError> {
        check_composition_profile(self.script_profile())?;
        let mut scratch = self.set_scratch();
        // Budget the wrapper metadata before consuming an identity.
        scratch.grow(1, 1 + 9 + 25)?;
        let id = self.reserve_object_identity()?;
        Ok(SetBuilder {
            id,
            metadata: SetMetadata::default(),
            rows: BTreeMap::new(),
            scratch,
        })
    }

    pub(crate) fn install_set_builder(
        &mut self,
        builder: SetBuilder,
    ) -> Result<ObjectId, StoreError> {
        let mut batch = Vec::with_capacity(INSTALL_BATCH);
        for (point, record) in builder.rows {
            batch.push(Change::Put(point, record));
            if batch.len() == INSTALL_BATCH {
                self.stage(&batch)?;
                batch.clear();
            }
        }
        batch.push(object_change(builder.id, Object::Set(builder.metadata)));
        self.stage(&batch)?;
        Ok(builder.id)
    }
}
