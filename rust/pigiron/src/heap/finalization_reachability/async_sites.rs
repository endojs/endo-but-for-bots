//! FINREACH-COVERAGE-1: select an ordinary async suspension site from verified Code.
//!
//! Use the same frozen source for these records, the restored Code, and the
//! structural frame join. Successful site selection checks the proven slot
//! dimensions. It still requires the callable's grant and owned authorities,
//! result capability, exact slot membership, typed values and operand roles,
//! captured scope identities, and pending-completion signature joins.

use std::collections::{btree_map::Entry, BTreeMap};

use super::{closures, roots, RegistrationProfile, PROFILE};
use crate::{
    compiler::{AwaitSite, ClassRole, LoopKind, Phase, ScriptProfile, ScriptProgram},
    heap::{
        continuation::{
            async_frame_site, close_selector, FrameLayout, ResumeOwner, SuspendedHeader,
            ASYNC_CLOSE_PREFIX, PENDING_PREFIX_BYTES,
        },
        corrupt, decode_admitted_object,
        promise::nonzero_word,
        Object, ObjectId,
    },
    store::{PointKey, Space, StoreError},
    vm::closures::CLOSURE_PREFIX,
};

#[cfg(test)]
use crate::heap::continuation::AsyncResumeMode;

#[derive(Clone, Copy, Eq, PartialEq)]
enum Brand {
    Ordinary,
    Function,
    Method,
}

struct Closure {
    artifact: [u8; 32],
    function: u32,
    compartment: u64,
    global: ObjectId,
    scopes: Vec<ObjectId>,
}

// The close selector has its own fixed framing. The held Value body is
// validated by the local frame-role decoder and is outside site selection.
const CLOSE_SELECTOR_BYTES: usize = PENDING_PREFIX_BYTES + 1;

#[derive(Default)]
pub(crate) struct Image {
    profile: RegistrationProfile,
    closures: BTreeMap<ObjectId, Closure>,
    brands: BTreeMap<ObjectId, Brand>,
    globals: BTreeMap<u64, ObjectId>,
    close_selectors: BTreeMap<u64, [u8; CLOSE_SELECTOR_BYTES]>,
}

pub(crate) struct VerifiedSite<'a> {
    pub(crate) site: AwaitSite,
    #[cfg(test)]
    pub(crate) mode: AsyncResumeMode,
    pub(crate) captured_scopes: &'a [ObjectId],
}

fn insert<K: Ord, V>(map: &mut BTreeMap<K, V>, key: K, value: V) -> Result<(), StoreError> {
    match map.entry(key) {
        Entry::Vacant(entry) => {
            entry.insert(value);
            Ok(())
        }
        Entry::Occupied(_) => Err(corrupt("duplicate async site metadata")),
    }
}

impl Image {
    pub(crate) fn for_profile(profile: RegistrationProfile) -> Self {
        Self {
            profile,
            ..Self::default()
        }
    }

    pub(super) fn script_profile(&self) -> ScriptProfile {
        self.profile.script()
    }

    pub(super) fn check_code(
        &self,
        artifact: [u8; 32],
        program: &ScriptProgram,
    ) -> Result<(), StoreError> {
        if program.profile() != self.script_profile() || program.identity() != Some(artifact) {
            return Err(corrupt(
                "async site Code disagrees with frame tuple or identity",
            ));
        }
        Ok(())
    }

    pub(crate) fn observe(&mut self, key: &PointKey, record: &[u8]) -> Result<bool, StoreError> {
        let address = key.key.as_slice();
        match key.space {
            Space::Heap if address.starts_with(&[1]) => {
                let owner = ObjectId::read(&address[1..])?;
                let brand = match decode_admitted_object(record, PROFILE)? {
                    Object::Ordinary => Brand::Ordinary,
                    Object::Function => Brand::Function,
                    Object::MethodFunction => Brand::Method,
                    _ => return Ok(false),
                };
                insert(&mut self.brands, owner, brand)?;
            }
            Space::Root if address.starts_with(b"script-global/") => {
                let Some(roots::Role::GlobalRegistration {
                    compartment,
                    global,
                }) = roots::decode_point(key, record)?
                else {
                    return Err(corrupt("missing async site global registration role"));
                };
                insert(&mut self.globals, compartment, global)?;
            }
            Space::Execution if address.starts_with(CLOSURE_PREFIX) => {
                let Some(closures::Role::Closure {
                    owner,
                    artifact,
                    function,
                    compartment,
                    global,
                    scopes,
                }) = closures::decode_point(key, record)?
                else {
                    return Err(corrupt("missing async site closure role"));
                };
                insert(
                    &mut self.closures,
                    owner,
                    Closure {
                        artifact,
                        function,
                        compartment,
                        global,
                        scopes,
                    },
                )?;
            }
            Space::Execution if address.starts_with(ASYNC_CLOSE_PREFIX) => {
                let id = nonzero_word(&address[ASYNC_CLOSE_PREFIX.len()..])?;
                close_selector(record)?;
                let selector = record[..CLOSE_SELECTOR_BYTES]
                    .try_into()
                    .expect("validated fixed close selector");
                insert(&mut self.close_selectors, id, selector)?;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// The caller supplies freshly verified Code from the same source. This
    /// method makes no storage reads and runs no guest instructions.
    pub(crate) fn verify(
        &self,
        continuation: u64,
        header: SuspendedHeader,
        program: &ScriptProgram,
    ) -> Result<VerifiedSite<'_>, StoreError> {
        if continuation == 0 || !matches!(header.owner, ResumeOwner::PendingReaction(_)) {
            return Err(corrupt("invalid ordinary async continuation at quiescence"));
        }
        let closure = self.check_callee(header.into(), program, true, false)?;
        let function_index = header.function as usize;
        let close = self.close_selectors.get(&continuation).map(|selector| {
            // async_frame_site only reads the fixed selector. A one-byte
            // undefined Value supplies its required body framing without
            // storing or implying verification of the original body.
            let mut framed = [0; CLOSE_SELECTOR_BYTES + 1];
            framed[..CLOSE_SELECTOR_BYTES].copy_from_slice(selector);
            framed
        });
        // The runtime selector has already verified the mode and, for close,
        // its completion coordinates. The graph join needs the selected site.
        let (site, _mode) = async_frame_site(
            program,
            self.script_profile(),
            function_index,
            header.await_offset,
            close.as_ref().map(|bytes| bytes.as_slice()),
        )?;
        check_dimensions(header.into(), &site, closure.scopes.len())?;
        Ok(VerifiedSite {
            site,
            #[cfg(test)]
            mode: _mode,
            captured_scopes: &closure.scopes,
        })
    }
    pub(super) fn check_generator(
        &self,
        layout: FrameLayout,
        program: &ScriptProgram,
        asynchronous: bool,
        site: &AwaitSite,
    ) -> Result<&[ObjectId], StoreError> {
        let closure = self.check_callee(layout, program, asynchronous, true)?;
        check_dimensions(layout, site, closure.scopes.len())?;
        Ok(&closure.scopes)
    }

    fn check_callee(
        &self,
        header: FrameLayout,
        program: &ScriptProgram,
        asynchronous: bool,
        generator: bool,
    ) -> Result<&Closure, StoreError> {
        self.check_code(header.artifact, program)?;
        let function_index = header.function as usize;
        let function = function_index
            .checked_sub(1)
            .and_then(|index| program.functions().get(index))
            .ok_or_else(|| corrupt("async site function is outside Code"))?;
        if function.is_async != asynchronous
            || function.is_generator != generator
            || !matches!(function.class_role, None | Some(ClassRole::Member))
        {
            return Err(corrupt("wrong callable kind for suspended frame"));
        }
        let brand = if function.method.is_some() {
            Brand::Method
        } else {
            Brand::Function
        };
        if self.brands.get(&header.callee) != Some(&brand) {
            return Err(corrupt("async frame callee has the wrong heap brand"));
        }
        let closure = self
            .closures
            .get(&header.callee)
            .ok_or_else(|| corrupt("missing async frame callee closure"))?;
        if closure.artifact != header.artifact
            || closure.function != header.function
            || closure.compartment != header.home.0
            || closure.global != header.global
        {
            return Err(corrupt(
                "async frame disagrees with callee closure coordinates",
            ));
        }
        if function.class_role.is_none()
            && (self.globals.get(&header.home.0) != Some(&header.global)
                || self.brands.get(&header.global) != Some(&Brand::Ordinary))
        {
            return Err(corrupt(
                "async frame callee realm does not match its registered global",
            ));
        }
        Ok(closure)
    }
}

fn check_dimensions(
    header: FrameLayout,
    site: &AwaitSite,
    captures: usize,
) -> Result<(), StoreError> {
    let for_in_count = site
        .active_loops
        .iter()
        .filter(|loop_| loop_.kind == LoopKind::ForIn)
        .count();
    let loop_count = site.active_loops.len() - for_in_count;
    let pending_count = site
        .active_regions
        .iter()
        .filter(|region| region.phase == Phase::Finally)
        .count();
    if header.scope_count as usize != captures + 1 + site.scope_entries.len()
        || header.operand_count as usize != site.operand_count
        || header.saved_completion_count as usize != site.saved_completion_count
        || header.pending_count.map(|count| count as usize) != Some(pending_count)
        || header.loop_count as usize != loop_count
        || header.for_in_count as usize != for_in_count
        || header.pattern_count as usize != site.active_patterns.len()
        || header.reference_count as usize != site.binding_references.len()
        || header.spread_count as usize != site.active_spreads.len()
        || header.literal_count as usize != site.active_object_literals.len()
        || header.class_count.map(|count| count as usize) != Some(site.active_classes.len())
    {
        return Err(corrupt("suspension dimensions disagree with verified Code"));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
