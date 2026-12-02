//! Logical checkpoint storage shared by native and WebAssembly adapters.

pub mod memory;
pub use memory::MemoryStore;

/// A checkpoint's committed identity and metadata.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Head {
    pub revision: String,
    pub format_version: String,
    pub frontier: String,
    pub consumer: Vec<u8>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Checkpoint {
    pub revision: String,
    pub format_version: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NextHead {
    pub revision: String,
    pub format_version: String,
    pub consumer: Vec<u8>,
}

/// Physical namespace numbers are part of format version 1.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
#[repr(u8)]
pub enum Space {
    Root = 0,
    Heap = 1,
    Code = 2,
    Execution = 3,
    Allocation = 4,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct PointKey {
    pub space: Space,
    pub key: Vec<u8>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Change {
    Put(PointKey, Vec<u8>),
    Delete(PointKey),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Output {
    pub tag: u32,
    pub payload: Vec<u8>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OutboundRecord {
    pub revision: String,
    pub ordinal: u64,
    pub tag: u32,
    pub payload: Vec<u8>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StoreErrorKind {
    Stale,
    Conflict,
    Contention,
    UnsupportedFormat,
    Corrupt,
    Storage,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StoreError {
    pub kind: StoreErrorKind,
    pub diagnostic: String,
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, output: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(output, "{:?}: {}", self.kind, self.diagnostic)
    }
}

impl std::error::Error for StoreError {}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Publication {
    Committed(Checkpoint),
    Conflict,
    Contention(StoreError),
    Failed(StoreError),
    Indeterminate(StoreError),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Reconciliation {
    Committed(Checkpoint),
    Unpublished,
    Unresolved,
}

pub(crate) const FORMAT: &str = "1";

pub(crate) fn problem(kind: StoreErrorKind, message: impl Into<String>) -> StoreError {
    StoreError {
        kind,
        diagnostic: message.into(),
    }
}

// Decimal input-byte encoding preserves the entire frontier across checkpoints.
pub(crate) fn add_frontier(initial: &str, increment: u64) -> String {
    let mut carry = u128::from(increment);
    let mut result: Vec<_> = initial
        .bytes()
        .rev()
        .map(|byte| {
            carry += u128::from(byte - b'0');
            let digit = char::from(b'0' + (carry % 10) as u8);
            carry /= 10;
            digit
        })
        .collect();
    while carry > 0 {
        result.push(char::from(b'0' + (carry % 10) as u8));
        carry /= 10;
    }
    result.into_iter().rev().collect()
}

/// Open and read committed snapshots and start private checkpoint groups.
///
/// A head is a snapshot token scoped to this store's lineage. Reads through an
/// old token may return [StoreErrorKind::Stale]. Dropping the token releases it.
pub trait Store {
    type Group<'a>: StoreGroup
    where
        Self: 'a;

    /// Return `None` for fresh storage, after validating its format.
    fn snapshot(&self) -> Result<Option<Head>, StoreError>;

    /// Return one point result per key, preserving order and duplicates.
    fn read(&self, snapshot: &Head, keys: &[PointKey]) -> Result<Vec<Option<Vec<u8>>>, StoreError>;

    fn batch(
        &self,
        snapshot: &Head,
        revision: &str,
    ) -> Result<Option<Vec<OutboundRecord>>, StoreError>;

    fn begin(&self, expected: Option<&str>) -> Result<Self::Group<'_>, StoreError>;

    /// Set `settled` only once the original attempt can no longer publish.
    fn reconcile(&self, expected: Option<&str>, attempt: &str, settled: bool) -> Reconciliation {
        if !settled {
            return Reconciliation::Unresolved;
        }
        reconcile_head(self, expected, attempt)
    }
}

fn reconcile_head(
    store: &(impl Store + ?Sized),
    expected: Option<&str>,
    attempt: &str,
) -> Reconciliation {
    match store.snapshot() {
        Ok(Some(head)) if head.revision == attempt => Reconciliation::Committed(Checkpoint {
            revision: head.revision,
            format_version: head.format_version,
        }),
        Ok(head) if head.as_ref().map(|head| head.revision.as_str()) == expected => {
            Reconciliation::Unpublished
        }
        _ => Reconciliation::Unresolved,
    }
}

/// A private checkpoint group with a rollback boundary per delivery.
///
/// Staging, read or rollback failures invalidate the group. Dropping a live
/// group aborts the entire group. All publication outcomes consume the group.
pub trait StoreGroup {
    fn stage_group(&mut self, changes: &[Change]) -> Result<(), StoreError>;
    fn begin_delivery(&mut self) -> Result<(), StoreError>;
    fn stage(&mut self, changes: &[Change], outputs: &[Output]) -> Result<(), StoreError>;
    fn read(&mut self, keys: &[PointKey]) -> Result<Vec<Option<Vec<u8>>>, StoreError>;
    fn finish_delivery(&mut self) -> Result<(), StoreError>;
    fn discard_delivery(&mut self) -> Result<(), StoreError>;
    fn discard(self) -> Result<(), StoreError>;
    fn commit(self, next: NextHead, retire: &[String]) -> Publication;
}
