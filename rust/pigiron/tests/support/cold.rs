//! Native SQLite acceptance helpers for tracing complete cold deliveries.
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};

use pigiron::{
    heap::{encode_value, ObjectId, Value},
    store::{Change, NextHead, Output, PointKey, PrecopyRead, Publication, StoreError, StoreGroup},
};
use rusqlite::{params, Connection};

pub(super) const GRAPH_START: u64 = 10_000;
pub(super) const GRAPH_MAX: u32 = 1_000_000;

pub(super) struct Fixture(PathBuf);

impl Fixture {
    pub(super) fn new() -> Self {
        static SERIAL: AtomicUsize = AtomicUsize::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "pigiron-cold-{}-{}",
                std::process::id(),
                SERIAL.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => panic!("create fixture: {error}"),
            }
        }
    }

    pub(super) fn path(&self) -> PathBuf {
        self.0.join("store.sqlite")
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

pub(super) fn heap_key(tag: u8, id: ObjectId, suffix: &[u8]) -> Vec<u8> {
    [&[tag][..], &id.to_bytes(), suffix].concat()
}

pub(super) fn index_name(index: u64) -> Vec<u8> {
    index
        .to_string()
        .encode_utf16()
        .flat_map(u16::to_be_bytes)
        .collect()
}

/// Create valid ordinary empty objects and a dense references array. The outer
/// transaction owns only prepared statements and one record's temporary buffers.
pub(super) fn populate_graph(path: &Path, graph: ObjectId, count: u32) {
    let mut connection = Connection::open(path).unwrap();
    let tx = connection.transaction().unwrap();
    {
        let mut insert = tx
            .prepare("INSERT INTO pigiron_record VALUES (1,?1,?2)")
            .unwrap();
        if count != 0 {
            let count_bytes = u64::from(count).to_be_bytes();
            insert
                .execute(params![
                    heap_key(10, graph, &[]),
                    [count_bytes, count_bytes].concat()
                ])
                .unwrap();
        }
        for position in 0..u64::from(count) {
            let identity = ObjectId::from_bytes((GRAPH_START + position).to_be_bytes());
            insert
                .execute(params![heap_key(1, identity, &[]), [1u8]])
                .unwrap();
            let name = index_name(position);
            let suffix = [&[2u8][..], &name].concat();
            let ordinal = position.to_be_bytes();
            insert
                .execute(params![
                    heap_key(2, graph, &name),
                    encode_value(&Value::Object(identity))
                ])
                .unwrap();
            insert
                .execute(params![heap_key(22, graph, &name), [1u8]])
                .unwrap();
            insert
                .execute(params![
                    heap_key(11, graph, &ordinal),
                    [&ordinal[..], &suffix].concat()
                ])
                .unwrap();
            insert
                .execute(params![heap_key(12, graph, &suffix), ordinal])
                .unwrap();
        }
    }
    tx.commit().unwrap();
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Trace {
    pub(super) reads: Vec<(PointKey, Option<usize>)>,
    pub(super) artifact_lengths: Vec<(PointKey, Option<usize>)>,
    pub(super) writes: Vec<(PointKey, Option<usize>)>,
    pub(super) outputs: Vec<u8>,
}
pub(super) struct Observed<G> {
    inner: G,
    pub(super) trace: Trace,
}
impl<G> Observed<G> {
    pub(super) fn new(inner: G) -> Self {
        Self {
            inner,
            trace: Trace::default(),
        }
    }
}
impl<G: StoreGroup> StoreGroup for Observed<G> {
    fn checkpoint_format(&self) -> &str {
        self.inner.checkpoint_format()
    }

    fn fail_group(&mut self) {
        self.inner.fail_group();
    }
    fn stage_group(&mut self, changes: &[Change]) -> Result<(), StoreError> {
        self.inner.stage_group(changes)
    }
    fn begin_delivery(&mut self) -> Result<(), StoreError> {
        self.inner.begin_delivery()
    }
    fn stage(&mut self, changes: &[Change], outputs: &[Output]) -> Result<(), StoreError> {
        self.inner.stage(changes, outputs)?;
        self.trace
            .writes
            .extend(changes.iter().map(|change| match change {
                Change::Put(key, bytes) => (key.clone(), Some(bytes.len())),
                Change::Delete(key) => (key.clone(), None),
            }));
        self.trace.outputs.extend(
            outputs
                .iter()
                .flat_map(|output| output.payload.iter().copied()),
        );
        Ok(())
    }
    fn read(&mut self, keys: &[PointKey]) -> Result<Vec<Option<Vec<u8>>>, StoreError> {
        let values = self.inner.read(keys)?;
        self.trace.reads.extend(
            keys.iter()
                .cloned()
                .zip(values.iter().map(|value| value.as_ref().map(Vec::len))),
        );
        Ok(values)
    }
    fn read_bounded(
        &mut self,
        key: &PointKey,
        width: usize,
    ) -> Result<Option<Vec<u8>>, StoreError> {
        let value = self.inner.read_bounded(key, width)?;
        self.trace
            .reads
            .push((key.clone(), value.as_ref().map(Vec::len)));
        Ok(value)
    }
    fn read_bounded_with(
        &mut self,
        key: &PointKey,
        max_bytes: usize,
        approve: &mut dyn FnMut(&[u8]) -> bool,
    ) -> Result<PrecopyRead, StoreError> {
        let value = self.inner.read_bounded_with(key, max_bytes, approve)?;
        let bytes = match &value {
            PrecopyRead::Missing | PrecopyRead::Refused => None,
            PrecopyRead::Present(bytes) => Some(bytes.len()),
        };
        self.trace.reads.push((key.clone(), bytes));
        Ok(value)
    }
    fn read_artifact_len(
        &mut self,
        key: &PointKey,
        max_bytes: usize,
    ) -> Result<Option<usize>, StoreError> {
        let len = self.inner.read_artifact_len(key, max_bytes)?;
        self.trace.artifact_lengths.push((key.clone(), len));
        Ok(len)
    }
    fn finish_delivery(&mut self) -> Result<(), StoreError> {
        self.inner.finish_delivery()
    }
    fn discard_delivery(&mut self) -> Result<(), StoreError> {
        self.inner.discard_delivery()
    }
    fn discard(self) -> Result<(), StoreError> {
        self.inner.discard()
    }
    fn commit(self, revision: NextHead, retire: &[String]) -> Publication {
        self.inner.commit(revision, retire)
    }
}
