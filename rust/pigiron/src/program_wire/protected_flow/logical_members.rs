//! Index logical member arms and check the topology of both normal edges.

use std::collections::BTreeMap;

use crate::compiler::Op;

use super::{falls_through, Flow, Layout, Structure, WireError, MAX_NESTING};

#[derive(Clone, Copy)]
pub(super) struct Site {
    pub(super) producer: usize,
    pub(super) branch: usize,
    pub(super) setter: usize,
    pub(super) join: usize,
    pub(super) kind: u8,
}

#[derive(Default)]
pub(super) struct LogicalMembers {
    sites: BTreeMap<usize, Site>,
    paths: Vec<Option<usize>>,
}

impl LogicalMembers {
    pub(super) fn at(&self, pc: usize) -> Option<Site> {
        self.sites.get(&pc).copied()
    }

    pub(super) fn producer(&self, pc: usize) -> Option<Site> {
        self.at(pc + 1).filter(|site| site.producer == pc)
    }

    pub(super) fn setter(&self, pc: usize) -> Option<Site> {
        self.path(pc)
            .and_then(|branch| self.at(branch))
            .filter(|site| site.setter == pc)
    }

    pub(super) fn path(&self, pc: usize) -> Option<usize> {
        self.paths.get(pc).copied().flatten()
    }

    pub(super) fn members(&self) -> impl Iterator<Item = Site> + '_ {
        self.sites.values().copied()
    }
}

impl Structure<'_> {
    pub(super) fn index_logical_members(&mut self, ops: &[Op]) -> Result<(), WireError> {
        use Op::*;

        if !ops
            .iter()
            .any(|op| matches!(op, LogicalMemberBranch { .. }))
        {
            return Ok(());
        }
        let mut stack: Vec<Site> = Vec::new();
        self.logical_members.paths.reserve(ops.len());
        for (pc, op) in ops.iter().enumerate() {
            if stack.last().is_some_and(|last| last.join == pc) {
                stack.pop();
            }
            let parent = stack.last().copied();
            self.logical_members
                .paths
                .push(parent.map(|site| site.branch));
            if parent.is_some()
                && self
                    .region_counts
                    .get(pc)
                    .ok_or(WireError::Incompatible)?
                    .checked_add(stack.len())
                    .is_none_or(|n| n > MAX_NESTING)
            {
                return Err(WireError::Bounds);
            }
            let LogicalMemberBranch { mode, target } = op else {
                continue;
            };
            if *mode > 8 {
                return Err(WireError::Format);
            }
            let kind = mode / 3;
            let join = *target as usize;
            if pc == 0
                || join <= pc + 1
                || join >= ops.len()
                || parent.is_some_and(|site| join >= site.setter)
            {
                return Err(WireError::ControlFlow);
            }
            let setter = join - 1;
            let producer = pc - 1;
            let first = match (kind, &ops[producer], &ops[setter]) {
                (0, GetMemberReference, SetMemberReference) | (1, SuperGet(2), SuperFinish(0)) => {
                    producer
                }
                (
                    2,
                    PrivateGet(read),
                    PrivateSet {
                        name: write,
                        mode: 0,
                    },
                ) if read == write && producer > 0 && matches!(ops[producer - 1], Dup) => {
                    self.sequential_entries.insert(producer);
                    producer - 1
                }
                _ => return Err(WireError::ControlFlow),
            };
            for index in [first, producer, setter, join] {
                if self.paths[index] != self.paths[pc]
                    || self.loops.paths[index] != self.loops.paths[pc]
                    || self.patterns[index] != self.patterns[pc]
                    || self.private_paths[index] != self.private_paths[pc]
                    || self.super_heads[index] != self.super_heads[pc]
                {
                    return Err(WireError::ControlFlow);
                }
            }
            if self.logical_members.path(first) != self.logical_members.path(pc)
                || self.logical_members.path(producer) != self.logical_members.path(pc)
                || !falls_through(&ops[setter - 1])
            {
                return Err(WireError::ControlFlow);
            }
            self.sequential_entries.insert(pc);
            self.sequential_entries.insert(setter);
            let site = Site {
                producer,
                branch: pc,
                setter,
                join,
                kind,
            };
            self.logical_members.sites.insert(pc, site);
            stack.push(site);
            if self
                .region_counts
                .get(pc)
                .ok_or(WireError::Incompatible)?
                .checked_add(stack.len())
                .is_none_or(|n| n > MAX_NESTING)
            {
                return Err(WireError::Bounds);
            }
        }
        Ok(())
    }
}

impl Flow<'_> {
    /// The write layout has already dropped the old Value. The short edge
    /// drops the reference instead and leaves the old Value in its first slot.
    pub(super) fn logical_short_layout(
        &self,
        pc: usize,
        mut layout: Layout,
    ) -> Result<Layout, WireError> {
        let (parent, reference) = self
            .expressions
            .pop(layout.expressions)
            .ok_or(WireError::ControlFlow)?;
        if reference.logical != Some(pc) || layout.operands != reference.floor() {
            return Err(WireError::ControlFlow);
        }
        layout.expressions = parent;
        layout.strings = self.string_prefix(layout.strings, reference.position);
        layout.operands = reference.position + 1;
        Ok(layout)
    }
}

#[cfg(test)]
mod tests;
