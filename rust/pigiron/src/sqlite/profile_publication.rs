//! Record only profile checks that still depend on the final private transaction.
use std::collections::BTreeMap;

use crate::{
    compiler::ScriptProfile,
    heap::profile_publication::{
        checks_code_and_grants, is_grant, validate_grant, validate_local_point,
    },
    heap::weak_publication::{self, DirtyPoint},
    store::{Change, PointKey, Space, StoreError, StoreErrorKind},
};

#[derive(Clone, Eq, PartialEq)]
enum Pending {
    Invalid(StoreError),
    Grant([u8; 32]),
    RemovedCode,
    Weak(DirtyPoint),
}

#[derive(Default)]
pub(super) struct PublicationChecks {
    pending: BTreeMap<PointKey, Pending>,
    // First previous state for each change made after SAVEPOINT delivery.
    undo: BTreeMap<PointKey, Option<Pending>>,
}

impl PublicationChecks {
    #[cfg(all(any(test, feature = "native-finalization"), feature = "gc-queries"))]
    pub(super) fn changed_keys(&self) -> impl Iterator<Item = &PointKey> {
        self.pending.keys()
    }

    #[cfg(all(any(test, feature = "native-finalization"), feature = "gc-queries"))]
    pub(super) fn changed(&self, key: &PointKey) -> bool {
        self.pending.contains_key(key)
    }

    // req: ARRSEARCH65-STATE-1, NUMGLOBAL66-STATE-1
    pub(super) fn stage(&mut self, profile: ScriptProfile, changes: &[Change], in_delivery: bool) {
        let check_code = checks_code_and_grants(profile);
        for change in changes {
            let (key, next) = match change {
                Change::Delete(key) if check_code && key.space == Space::Code => {
                    (key, Some(Pending::RemovedCode))
                }
                Change::Delete(key) => (key, None),
                Change::Put(key, value) => {
                    let status = match validate_local_point(profile, key, value) {
                        Err(error) => Some(Pending::Invalid(error)),
                        Ok(()) if check_code && is_grant(key) => Some(Pending::Grant(
                            value
                                .as_slice()
                                .try_into()
                                .expect("validated Code identity"),
                        )),
                        Ok(()) => None,
                    };
                    (key, status)
                }
            };
            let record = match change {
                Change::Delete(_) => None,
                Change::Put(_, value) => Some(value.as_slice()),
            };
            let next = next
                .or_else(|| weak_publication::summarize(profile, key, record).map(Pending::Weak));
            let previous = self.pending.get(key);
            if previous == next.as_ref() {
                continue;
            }
            if in_delivery {
                self.undo
                    .entry(key.clone())
                    .or_insert_with(|| previous.cloned());
            }
            if let Some(status) = next {
                self.pending.insert(key.clone(), status);
            } else {
                self.pending.remove(key);
            }
        }
    }

    pub(super) fn finish_delivery(&mut self) {
        self.undo.clear();
    }

    pub(super) fn discard_delivery(&mut self) {
        for (key, previous) in std::mem::take(&mut self.undo) {
            if let Some(status) = previous {
                self.pending.insert(key, status);
            } else {
                self.pending.remove(&key);
            }
        }
    }

    pub(super) fn validate(
        &self,
        profile: ScriptProfile,
        mut read: impl FnMut(&PointKey, usize) -> Result<Option<Vec<u8>>, StoreError>,
        length: impl FnMut(&PointKey) -> Result<Option<usize>, StoreError>,
        mut previously_published: impl FnMut(&PointKey) -> Result<bool, StoreError>,
        read_previous: impl FnMut(&PointKey, usize) -> Result<Option<Vec<u8>>, StoreError>,
    ) -> Result<(), StoreError> {
        for (key, status) in &self.pending {
            match status {
                Pending::Invalid(error) => return Err(error.clone()),
                Pending::RemovedCode if previously_published(key)? => {
                    return Err(crate::store::problem(
                        StoreErrorKind::Corrupt,
                        "cannot remove published Code without retirement proof",
                    ));
                }
                Pending::RemovedCode | Pending::Weak(_) => {}
                Pending::Grant(identity) => {
                    validate_grant(profile, key, identity, &mut read)?;
                }
            }
        }
        if profile.has_weak_collections() {
            weak_publication::validate(
                profile,
                self.pending.iter().filter_map(|(key, point)| match point {
                    Pending::Weak(point) => Some((key, point)),
                    _ => None,
                }),
                read,
                length,
                read_previous,
            )?;
        }
        Ok(())
    }
}
