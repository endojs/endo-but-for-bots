//! Capture and restore the private class evaluations live at a suspension site.

use super::*;
use crate::compiler::{ActiveClass, Op};
use crate::heap::classes::{
    class_builder_key, class_builder_owner_key, ClassBuilder, ClassBuilderOwner,
};
use crate::heap::derived::{derived_heritage_key, derived_heritage_owner_key, SavedHeritage};
use crate::vm::classes::{ClassSlot, LiveClass};
use std::{cell::Cell as SlotCell, rc::Rc};

fn builder_owner(id: SuspensionId, slot: u32) -> ClassBuilderOwner {
    ClassBuilderOwner {
        kind: match id {
            SuspensionId::Async(_) => 0,
            SuspensionId::Generator(_) => 1,
            SuspensionId::AsyncGenerator(_) => 2,
        },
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
        for (slot, (class_slot, role)) in (0..).zip(
            std::mem::take(&mut self.frame.classes)
                .into_iter()
                .zip(roles),
        ) {
            let live = class_slot.get();
            self.charge(1)?;
            if live.layout != *role || !seen.insert(live.scope) {
                return Err(invalid_code("invalid active class at suspension"));
            }
            let owner = builder_owner(id, slot);
            let Some((constructor, _)) = live.formed else {
                if !role.preformation {
                    return Err(invalid_code("formed class has no constructor"));
                }
                let reverse = derived_heritage_owner_key(live.scope);
                self.check_class_owner_absent(&reverse)?;
                let heritage = SavedHeritage {
                    scope: live.scope,
                    opener: role.byte_offset,
                };
                self.charge(2)?;
                ownership.push(Change::Put(derived_heritage_key(owner), heritage.encode()));
                ownership.push(Change::Put(reverse, owner.encode()));
                continue;
            };
            self.release_private_owner(live)?;
            let owner_key = class_builder_owner_key(constructor);
            self.check_class_owner_absent(&owner_key)?;
            let stored = ClassBuilder {
                constructor,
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

    fn check_class_owner_absent(&mut self, key: &crate::store::PointKey) -> VmResult<()> {
        self.charge(1)?;
        if self
            .heap
            .group()
            .read_bounded(key, ClassBuilderOwner::WIDTH)?
            .is_some()
        {
            return Err(invalid_code("class builder already has a suspended owner"));
        }
        Ok(())
    }

    fn restore_heritage(
        &mut self,
        owner: ClassBuilderOwner,
        layout: ActiveClass,
        frame: &ClassFrame<'_>,
        ownership: &mut Vec<Change>,
    ) -> VmResult<LiveClass> {
        let forward = derived_heritage_key(owner);
        self.charge(1)?;
        let bytes = self
            .heap
            .group()
            .read_bounded(&forward, SavedHeritage::WIDTH)?
            .ok_or_else(|| invalid_code("missing suspended heritage slot"))?;
        let saved = SavedHeritage::decode(&bytes)?;
        let reverse = derived_heritage_owner_key(saved.scope);
        self.charge(1)?;
        let bytes = self
            .heap
            .group()
            .read_bounded(&reverse, ClassBuilderOwner::WIDTH)?
            .ok_or_else(|| invalid_code("missing suspended heritage owner"))?;
        if ClassBuilderOwner::decode(&bytes)? != owner
            || saved.opener != layout.byte_offset
            || layout.next_member != 0
        {
            return Err(invalid_code(
                "suspended heritage differs from verified site",
            ));
        }
        self.charge(1)?;
        let index = frame
            .scope_prefix
            .checked_add(layout.scope_depth)
            .and_then(|depth| depth.checked_sub(1))
            .ok_or_else(|| invalid_code("invalid heritage scope position"))?;
        if frame.scopes.get(index) != Some(&Some(saved.scope))
            || !self.heap.is_bare_ordinary(saved.scope)?
        {
            return Err(invalid_code("invalid suspended heritage scope"));
        }
        if self.profile.supports_private_class_elements() {
            self.charge(1)?;
            let authority = crate::heap::private_classes::private_class_scope_key(saved.scope);
            if self
                .heap
                .group()
                .read_bounded(
                    &authority,
                    crate::heap::private_classes::PrivateClassScope::WIDTH,
                )?
                .is_some()
            {
                return Err(invalid_code(
                    "preformation scope has private owner authority",
                ));
            }
        }
        let Some((_, Op::DerivedClassBegin { binding, .. })) = frame
            .program
            .class_site_at_offset(frame.header.function, saved.opener)
        else {
            return Err(invalid_code("missing suspended heritage opener"));
        };
        if let Some(binding) = binding {
            self.charge(1)?;
            if !matches!(
                self.read_cell(scoped_key(saved.scope, binding))?,
                Some(super::super::Cell {
                    mutable: false,
                    value: None
                })
            ) {
                return Err(invalid_code("invalid suspended heritage name cell"));
            }
        }
        self.charge(2)?;
        ownership.push(Change::Delete(forward));
        ownership.push(Change::Delete(reverse));
        Ok(LiveClass {
            layout,
            scope: saved.scope,
            formed: None,
            has_private_scope: false,
        })
    }

    pub(super) fn restore_classes(
        &mut self,
        id: SuspensionId,
        roles: &[ActiveClass],
        frame: &ClassFrame<'_>,
        ownership: &mut Vec<Change>,
    ) -> VmResult<Vec<ClassSlot>> {
        let mut classes = Vec::new();
        let mut seen = BTreeSet::new();
        for (slot, role) in (0..).zip(roles) {
            self.charge(1)?;
            let owner = builder_owner(id, slot);
            if role.preformation {
                let class = self.restore_heritage(owner, *role, frame, ownership)?;
                if !seen.insert(class.scope) {
                    return Err(invalid_code("duplicate suspended class scope"));
                }
                classes.push(Rc::new(SlotCell::new(class)));
                continue;
            }
            let forward = class_builder_key(owner.kind, owner.id, slot);
            self.charge(1)?;
            let bytes = self
                .heap
                .group()
                .read_bounded(&forward, ClassBuilder::WIDTH)?
                .ok_or_else(|| invalid_code("missing suspended class slot"))?;
            let stored = ClassBuilder::decode(&bytes)?;
            if stored.opener != role.byte_offset || stored.next_member as usize != role.next_member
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
            if !seen.insert(class.scope) {
                return Err(invalid_code("duplicate suspended class scope"));
            }
            let slot = Rc::new(SlotCell::new(class));
            self.restore_private_scope(&slot, frame.program)?;
            classes.push(slot);
            self.charge(2)?;
            ownership.push(Change::Delete(forward));
            ownership.push(Change::Delete(reverse));
        }
        Ok(classes)
    }
}
