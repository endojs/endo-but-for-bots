//! Read-only access to the collected points for the VM's frame restore checks.

use std::{
    collections::{BTreeMap, HashMap},
    rc::Rc,
};

use pigiron_promise_jobs::ContinuationId;

use crate::{
    compiler::{AwaitSite, Function, ScriptProfile, ScriptProgram},
    heap::{continuation::FrameLayout, Heap},
    program_wire::validate_closure_grant,
    store::{
        Change, NextHead, Output, PointKey, PrecopyRead, Publication, StoreError, StoreGroup,
        OBJECT_METHODS_FORMAT,
    },
    vm::class_transfer::validate_class_async_frame,
};

use super::{corrupt, ObjectId, PointRole};

pub(super) type CodeCache = BTreeMap<[u8; 32], Rc<ScriptProgram>>;
pub(super) type SiteCache = HashMap<([u8; 32], u32, u32), Option<Rc<AwaitSite>>>;

pub(super) fn verify_site<'a>(
    layout: &FrameLayout,
    closure: &'a PointRole,
    code_cache: &'a CodeCache,
    sites: &mut SiteCache,
) -> Option<(Rc<AwaitSite>, &'a [ObjectId], &'a Function)> {
    let PointRole::Closure {
        artifact,
        function,
        compartment,
        global,
        scopes,
        ..
    } = closure
    else {
        unreachable!("closure index points to a closure");
    };
    if *artifact != layout.artifact
        || *function != layout.function
        || *compartment != layout.home.0
        || *global != layout.global
    {
        return None;
    }
    let program = code_cache.get(artifact)?;
    let entry = program.functions().get((*function - 1) as usize)?;
    if !entry.is_async || entry.is_generator {
        return None;
    }
    let site = sites
        .entry((*artifact, *function, layout.offset))
        .or_insert_with(|| {
            program
                .await_site_at_offset(*function as usize, layout.offset)
                .map(Rc::new)
        });
    site.as_ref()
        .map(|site| (Rc::clone(site), scopes.as_slice(), entry))
}

/// Reuse restore's layout, scope, receiver, method home and saved-state checks.
/// Pending ownership and exact companion coverage are checked by the caller.
pub(super) fn validate_restore(
    view: &mut FrameView<'_>,
    id: ContinuationId,
    site: &AwaitSite,
    code_cache: &mut CodeCache,
) -> Result<(), StoreError> {
    let header = Heap::new(view).continuation_header(id)?;
    let program = code_cache
        .get(&header.artifact)
        .ok_or_else(|| corrupt("missing verified inventory async frame Code"))?;
    validate_closure_grant(view, header.home.0, program)
        .map_err(|_| corrupt("inventory async frame is missing its closure grant"))?;
    validate_class_async_frame(
        view,
        ScriptProfile::ObjectMethods,
        id,
        header,
        Some(site),
        code_cache,
    )
}

#[derive(Default)]
pub(super) struct FrameView<'a> {
    points: HashMap<(u8, &'a [u8]), &'a [u8]>,
}

impl<'a> FrameView<'a> {
    pub(super) fn insert(&mut self, point: &'a PointKey, body: &'a [u8]) -> bool {
        self.points
            .insert((point.space as u8, &point.key), body)
            .is_none()
    }

    pub(super) fn get(&self, point: &PointKey) -> Option<&'a [u8]> {
        self.points
            .get(&(point.space as u8, point.key.as_slice()))
            .copied()
    }

    fn bounded_body(
        &self,
        point: &PointKey,
        max_bytes: usize,
    ) -> Result<Option<&'a [u8]>, StoreError> {
        let body = self.get(point);
        if body.is_some_and(|body| body.len() > max_bytes) {
            return Err(corrupt("inventory point exceeds its byte limit"));
        }
        Ok(body)
    }
}

fn read_only() -> StoreError {
    corrupt("inventory frame validation view is read-only")
}

impl StoreGroup for FrameView<'_> {
    fn checkpoint_format(&self) -> &str {
        OBJECT_METHODS_FORMAT
    }

    fn fail_group(&mut self) {}

    fn stage_group(&mut self, _: &[Change]) -> Result<(), StoreError> {
        Err(read_only())
    }

    fn begin_delivery(&mut self) -> Result<(), StoreError> {
        Err(read_only())
    }

    fn stage(&mut self, _: &[Change], _: &[Output]) -> Result<(), StoreError> {
        Err(read_only())
    }

    fn read(&mut self, points: &[PointKey]) -> Result<Vec<Option<Vec<u8>>>, StoreError> {
        Ok(points
            .iter()
            .map(|key| self.get(key).map(<[u8]>::to_vec))
            .collect())
    }

    fn read_bounded(
        &mut self,
        point: &PointKey,
        max_bytes: usize,
    ) -> Result<Option<Vec<u8>>, StoreError> {
        Ok(self.bounded_body(point, max_bytes)?.map(<[u8]>::to_vec))
    }

    fn read_bounded_with(
        &mut self,
        point: &PointKey,
        max_bytes: usize,
        approve: &mut dyn FnMut(&[u8]) -> bool,
    ) -> Result<PrecopyRead, StoreError> {
        Ok(match self.bounded_body(point, max_bytes)? {
            None => PrecopyRead::Missing,
            Some(body) if approve(body) => PrecopyRead::Present(body.to_vec()),
            Some(_) => PrecopyRead::Refused,
        })
    }

    fn finish_delivery(&mut self) -> Result<(), StoreError> {
        Err(read_only())
    }

    fn discard_delivery(&mut self) -> Result<(), StoreError> {
        Err(read_only())
    }

    fn discard(self) -> Result<(), StoreError> {
        Ok(())
    }

    fn commit(self, _: NextHead, _: &[String]) -> Publication {
        Publication::Failed(read_only())
    }
}
