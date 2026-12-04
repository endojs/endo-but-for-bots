use crate::store::{
    Change, NextHead, Output, PointKey, PrecopyPoint, PrecopyRead, Publication, StoreError,
    StoreGroup,
};

pub(super) struct Traced<G> {
    pub(super) group: G,
    pub(super) reads: Vec<(PointKey, usize)>,
    pub(super) writes: Vec<Vec<Change>>,
}

impl<G: StoreGroup> Traced<G> {
    pub(super) fn new(group: G) -> Self {
        Self {
            group,
            reads: Vec::new(),
            writes: Vec::new(),
        }
    }

    pub(super) fn reset(&mut self) {
        self.reads.clear();
        self.writes.clear();
    }
}

impl<G: StoreGroup> StoreGroup for Traced<G> {
    fn checkpoint_format(&self) -> &str {
        self.group.checkpoint_format()
    }

    fn fail_group(&mut self) {
        self.group.fail_group();
    }

    fn stage_group(&mut self, changes: &[Change]) -> Result<(), StoreError> {
        self.writes.push(changes.to_vec());
        self.group.stage_group(changes)
    }

    fn begin_delivery(&mut self) -> Result<(), StoreError> {
        self.group.begin_delivery()
    }

    fn stage(&mut self, changes: &[Change], outputs: &[Output]) -> Result<(), StoreError> {
        self.writes.push(changes.to_vec());
        self.group.stage(changes, outputs)
    }

    fn read(&mut self, keys: &[PointKey]) -> Result<Vec<Option<Vec<u8>>>, StoreError> {
        self.reads
            .extend(keys.iter().cloned().map(|key| (key, usize::MAX)));
        self.group.read(keys)
    }

    fn read_bounded(
        &mut self,
        key: &PointKey,
        max_bytes: usize,
    ) -> Result<Option<Vec<u8>>, StoreError> {
        self.reads.push((key.clone(), max_bytes));
        self.group.read_bounded(key, max_bytes)
    }

    fn read_bounded_with_probe(
        &mut self,
        key: &PointKey,
        max_bytes: usize,
        approve: &mut dyn FnMut(&mut dyn PrecopyPoint) -> Result<bool, StoreError>,
    ) -> Result<PrecopyRead, StoreError> {
        self.reads.push((key.clone(), max_bytes));
        self.group.read_bounded_with_probe(key, max_bytes, approve)
    }

    fn finish_delivery(&mut self) -> Result<(), StoreError> {
        self.group.finish_delivery()
    }

    fn discard_delivery(&mut self) -> Result<(), StoreError> {
        self.group.discard_delivery()
    }

    fn discard(self) -> Result<(), StoreError> {
        self.group.discard()
    }

    fn commit(self, next: NextHead, retire: &[String]) -> Publication {
        self.group.commit(next, retire)
    }
}
