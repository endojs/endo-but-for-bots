//! Capture and restore the private class evaluations live at a suspension site.

use super::*;
use crate::compiler::ActiveClass;
use crate::heap::classes::{
    class_builder_key, class_builder_owner_key, ClassBuilder, ClassBuilderOwner,
};
use crate::vm::classes::LiveClass;

fn builder_owner(id: SuspensionId, slot: u32) -> ClassBuilderOwner {
    ClassBuilderOwner {
        kind: u8::from(id.is_generator()),
        id: id.word(),
        slot,
    }
}

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn capture_classes(
        &mut self,
        id: SuspensionId,
        roles: &[ActiveClass],
        ownership: &mut Vec<Change>,
    ) -> VmResult<()> {
        if self.frame.classes.len() != roles.len() {
            return Err(invalid_code("class stack differs from verified suspension"));
        }
        let mut seen = BTreeSet::new();
        for (slot, (live, role)) in (0..).zip(
            std::mem::take(&mut self.frame.classes)
                .into_iter()
                .zip(roles),
        ) {
            self.charge(1)?;
            if live.layout != *role || !seen.insert(live.constructor) {
                return Err(invalid_code("invalid active class at suspension"));
            }
            let owner = builder_owner(id, slot);
            let owner_key = class_builder_owner_key(live.constructor);
            self.charge(1)?;
            if self
                .heap
                .group()
                .read_bounded(&owner_key, ClassBuilderOwner::WIDTH)?
                .is_some()
            {
                return Err(invalid_code("class builder already has a suspended owner"));
            }
            let stored = ClassBuilder {
                constructor: live.constructor,
                opener: role.byte_offset,
                next_member: u32::try_from(role.next_member)
                    .map_err(|_| invalid_code("class member ordinal exceeds wire width"))?,
            };
            self.charge(2)?;
            ownership.push(Change::Put(
                class_builder_key(owner.kind, owner.id, slot),
                stored.encode(),
            ));
            ownership.push(Change::Put(owner_key, owner.encode()));
        }
        Ok(())
    }

    pub(super) fn restore_classes(
        &mut self,
        id: SuspensionId,
        roles: &[ActiveClass],
        frame: &ClassFrame<'_>,
        ownership: &mut Vec<Change>,
    ) -> VmResult<Vec<LiveClass>> {
        let mut classes = Vec::new();
        let mut seen = BTreeSet::new();
        for (slot, role) in (0..).zip(roles) {
            self.charge(1)?;
            let owner = builder_owner(id, slot);
            let forward = class_builder_key(owner.kind, owner.id, slot);
            self.charge(1)?;
            let bytes = self
                .heap
                .group()
                .read_bounded(&forward, ClassBuilder::WIDTH)?
                .ok_or_else(|| invalid_code("missing suspended class slot"))?;
            let stored = ClassBuilder::decode(&bytes)?;
            if stored.opener != role.byte_offset
                || stored.next_member as usize != role.next_member
                || !seen.insert(stored.constructor)
            {
                return Err(invalid_code("suspended class differs from verified site"));
            }
            let reverse = class_builder_owner_key(stored.constructor);
            self.charge(1)?;
            let bytes = self
                .heap
                .group()
                .read_bounded(&reverse, ClassBuilderOwner::WIDTH)?
                .ok_or_else(|| invalid_code("missing suspended class owner"))?;
            if ClassBuilderOwner::decode(&bytes)? != owner {
                return Err(invalid_code("suspended class owner mismatch"));
            }
            let class = self.restore_class(*role, stored.constructor, frame)?;
            classes.push(class);
            self.charge(2)?;
            ownership.push(Change::Delete(forward));
            ownership.push(Change::Delete(reverse));
        }
        Ok(classes)
    }
}
