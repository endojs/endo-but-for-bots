#![forbid(unsafe_code)]
//! [`SqliteHeapStore`]: the daemon-side SQLite backend of the Ironhorse
//! snapshot store seam (design
//! `designs/ironhorse-snapshot-store-seam.md` § SQLite schema and
//! operational discipline).
//!
//! This is the backend whose **commit I/O is O(dirty rows)**: an
//! incremental checkpoint upserts only the dirty slot pages and chunk
//! extents inside one SQLite transaction under WAL, where the in-crate
//! reference [`ironhorse_snapshot::store_file::FileStore`] rewrites its
//! whole file per commit. The semantics are pinned by the shared
//! contract, not re-invented here: succession discipline via
//! [`ironhorse_snapshot::store::check_succession`] (the epoch plus the
//! commit token, which pairs each batch with the stored state it was
//! built on), the shared batch admission checks, rows beyond the new
//! geometry dropped on commit, raw row bytes in the crate's canonical
//! encodings, and the same fail-closed gate taxonomy.
//!
//! Operational discipline follows the daemon's SQLite designs
//! (`designs/daemon-endo-rust-sqlite.md`,
//! `designs/daemon-sqlite-shutdown-checkpoint.md`): `journal_mode=WAL`
//! and `foreign_keys=ON` at open, one connection owned by the worker's
//! thread, and an explicit [`SqliteHeapStore::close`] that performs the
//! full last-connection close — after it returns, the `.sqlite` file is
//! self-contained (the WAL is folded in and the `-wal`/`-shm` sidecars
//! removed), so file-level snapshot/handoff of a suspended worker's
//! heap is single-file-safe.
//!
//! The crate lives daemon-side (under `rust/endo/`, in the root
//! workspace) and NOT in the `rust/engine` workspace, which stays
//! `forbid(unsafe_code)` and zero-C (design § Crate and dependency
//! layout); SQLite's C is the same bundled `rusqlite` the daemon
//! already compiles.

use std::cell::{Cell, RefCell};
use std::path::Path;

mod array_owner_proof;
mod array_projection;
mod indexed_array;
mod mutable_map;
mod publication;

#[cfg(test)]
mod cold_open_tests;

#[cfg(feature = "publication-test-hooks")]
#[doc(hidden)]
pub use publication::set_publication_test_hook;
pub mod trial_map;

use ironhorse_snapshot::publication::{
    PendingBatch, PublicationCommit, PublicationHead, PublicationMetadata, PublicationProfile,
    PublicationSnapshot, Reconciliation,
};
use ironhorse_snapshot::store::{
    check_migration_baseline, chunk_extent_count, free_seg_count, indexed_publication_free_limit,
    slot_page_count, HeapStore, StoreError, StoreManifest, INDEXED_PUBLICATION_MAX_MAP_HEADERS,
    INDEXED_PUBLICATION_MAX_SMALL_BYTES, INDEXED_PUBLICATION_MAX_TRANSACTION_BYTES,
    STORE_SCHEMA_VERSION,
};
use ironhorse_snapshot::store_sections::{
    frame_small_state_at, section_count_at, section_hash, split_small_state_at, SectionUpdate,
    SmallSection, SECTIONED_SCHEMA, SMALL_SECTION_COUNT, WEAK_SECTIONS_SCHEMA,
};
use ironhorse_snapshot::{Signature, SnapshotError};
use ironhorse_vm::trial_map::successor::{
    Base as MutableBase, Header as MutableHeader, Inventory as MutableInventory,
    Order as MutableOrder, Row as MutableRow,
};
use ironhorse_vm::trial_map::TrialMapKey;
use rusqlite::{params, Connection, OptionalExtension};

/// Map a rusqlite failure into the store vocabulary. SQLite errors are
/// I/O-class faults (a crashed crank at the machine surface), never
/// silently absorbed, except the two that describe the file itself: one
/// that is not a SQLite database, or whose pages SQLite finds malformed,
/// reads the same on every retry, so it is a corrupt store, like the
/// foreign-database refusal at open.
fn sql_err(e: rusqlite::Error) -> StoreError {
    match e.sqlite_error_code() {
        Some(rusqlite::ErrorCode::NotADatabase) => {
            StoreError::Snapshot(SnapshotError::Corrupt("sqlite: not a database"))
        }
        Some(rusqlite::ErrorCode::DatabaseCorrupt) => StoreError::Snapshot(SnapshotError::Corrupt(
            "sqlite: database disk image is malformed",
        )),
        _ => StoreError::Io(format!("sqlite: {e}")),
    }
}

/// A page/target column read back from the database, range-checked
/// into u32 instead of `as`-truncated: an external writer's negative
/// or oversized value fails closed like a malformed blob would, never
/// wraps into a plausible page number (review nit).
fn page_col(v: i64) -> Result<u32, StoreError> {
    u32::try_from(v).map_err(|_| StoreError::Io(format!("sqlite: page column out of range ({v})")))
}

/// A row's key read back from the database, range-checked into the u32 key
/// space the store writes. An `as` narrowing would wrap a negative key, or
/// truncate one past `u32::MAX` on a 32-bit host, into a plausible index, so
/// one file could alias rows differently by target width. A key outside the
/// range is a corrupt row.
fn row_key(key: i64, what: &'static str) -> Result<u32, StoreError> {
    u32::try_from(key).map_err(|_| StoreError::Snapshot(SnapshotError::Corrupt(what)))
}

/// The `meta` key holding the encoded [`StoreManifest`].
const META_MANIFEST: &str = "manifest";
/// The `meta` key recording that `edge_pairs` mirrors the `page_edges`
/// rows: its value is the big-endian epoch of the manifest
/// whose commit last maintained the index. Only commits write it, in
/// the transaction that maintains the index rows, so a marker naming
/// the committed epoch means a commit that keeps the marker last
/// maintained the current rows; open only reads it, and trusts it
/// without re-deriving the rows. No migration ladder step changes the
/// epoch or writes `page_edges`, so the marker stays valid across
/// migration; a step that ever rewrites the summaries must rebuild the
/// index too. A change to the index's layout must move it to a new
/// table under a new marker key: each build then rebuilds and trusts
/// only its own table, so neither build's open rewrites rows the
/// other's marker covers, and a commit by either moves the epoch past
/// the other's marker. A build that retires the old table must delete
/// its marker in the same transaction, or an older build would recreate
/// the table empty and trust it.
const META_EDGE_PAIRS_EPOCH: &str = "edge_pairs_epoch";
/// The `small_state` row name holding the encoded small state.
const SMALL_NAME: &str = "small";

/// Record that `edge_pairs` is current for `epoch`. The caller owns the
/// commit transaction that brought the index rows to that epoch, so the
/// marker commits (or rolls back) with the rows it describes.
fn write_edge_pairs_epoch(conn: &Connection, epoch: u64) -> Result<(), StoreError> {
    conn.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![META_EDGE_PAIRS_EPOCH, &epoch.to_be_bytes()[..]],
    )
    .map_err(sql_err)?;
    Ok(())
}

/// Whether the stored marker records `edge_pairs` as current for
/// `epoch`. An absent marker, one naming another epoch, or one that is
/// not the 8-byte big-endian blob [`write_edge_pairs_epoch`] writes all
/// read as stale.
fn edge_pairs_current(conn: &Connection, epoch: u64) -> Result<bool, StoreError> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM meta WHERE key = ?1 AND value = ?2)",
        params![META_EDGE_PAIRS_EPOCH, &epoch.to_be_bytes()[..]],
        |r| r.get(0),
    )
    .map_err(sql_err)
}

/// The caller owns a transaction so section rows and their manifest are
/// atomic. A sectioned `schema` writes the sections it frames
/// ([`section_count_at`]): a migration write to an older schema's layout
/// (a fixture's) writes fewer rows than this build's roster.
fn write_small_state(conn: &Connection, schema: u32, bytes: &[u8]) -> Result<(), StoreError> {
    if schema < SECTIONED_SCHEMA {
        conn.execute(
            "INSERT INTO small_state (name, bytes) VALUES (?1, ?2)
             ON CONFLICT(name) DO UPDATE SET bytes = excluded.bytes",
            params![SMALL_NAME, bytes],
        )
        .map_err(sql_err)?;
        return Ok(());
    }
    let sections = split_small_state_at(bytes, schema)?;
    // Schema DDL belongs to the authorized write transaction. Merely opening
    // a legacy store (which may have an incompatible signature) must not edit it.
    conn.execute_batch(&format!(
        "CREATE TABLE IF NOT EXISTS small_sections (
           id INTEGER PRIMARY KEY CHECK (id >= 0 AND id < {SMALL_SECTION_COUNT}),
           bytes BLOB NOT NULL,
           hash BLOB NOT NULL CHECK (length(hash) = 32)
         );"
    ))
    .map_err(sql_err)?;
    let mut upsert = conn
        .prepare(
            "INSERT INTO small_sections (id, bytes, hash) VALUES (?1, ?2, ?3)
         ON CONFLICT(id) DO UPDATE SET bytes = excluded.bytes, hash = excluded.hash",
        )
        .map_err(sql_err)?;
    for (id, payload) in sections.iter().enumerate() {
        let hash = section_hash(SmallSection::from_id(id as u32)?, payload);
        upsert
            .execute(params![id as i64, payload, &hash[..]])
            .map_err(sql_err)?;
    }
    // A write to an older schema's layout leaves no row that layout lacks.
    conn.execute(
        "DELETE FROM small_sections WHERE id >= ?1",
        params![sections.len() as i64],
    )
    .map_err(sql_err)?;
    conn.execute(
        "DELETE FROM small_state WHERE name = ?1",
        params![SMALL_NAME],
    )
    .map_err(sql_err)?;
    Ok(())
}

fn read_section_hashes(conn: &Connection) -> Result<[[u8; 32]; SMALL_SECTION_COUNT], StoreError> {
    let mut stmt = conn
        .prepare("SELECT id, hash FROM small_sections ORDER BY id")
        .map_err(sql_err)?;
    let mut rows = stmt.query([]).map_err(sql_err)?;
    let mut hashes = [[0; 32]; SMALL_SECTION_COUNT];
    for (id, hash) in hashes.iter_mut().enumerate() {
        let row = rows
            .next()
            .map_err(sql_err)?
            .ok_or(StoreError::MissingRow("small section hash", id as u32))?;
        let found: i64 = row.get(0).map_err(sql_err)?;
        if found != id as i64 {
            return Err(StoreError::MissingRow("small section hash", id as u32));
        }
        let bytes: Vec<u8> = row.get(1).map_err(sql_err)?;
        *hash = bytes
            .try_into()
            .map_err(|_| StoreError::Io("sqlite: small section hash length".into()))?;
    }
    if rows.next().map_err(sql_err)?.is_some() {
        return Err(StoreError::Io("sqlite: extra small section hashes".into()));
    }
    Ok(hashes)
}

fn write_section_updates(conn: &Connection, updates: &[SectionUpdate]) -> Result<(), StoreError> {
    let mut upsert = conn
        .prepare(
            "INSERT INTO small_sections (id, bytes, hash) VALUES (?1, ?2, ?3)
         ON CONFLICT(id) DO UPDATE SET bytes = excluded.bytes, hash = excluded.hash",
        )
        .map_err(sql_err)?;
    for update in updates {
        let hash = ironhorse_snapshot::store_sections::section_hash(update.section, &update.bytes);
        upsert
            .execute(params![
                update.section.id() as i64,
                &update.bytes,
                &hash[..]
            ])
            .map_err(sql_err)?;
    }
    Ok(())
}

/// Read the small state back from its section rows, as many as the
/// store's `schema` frames. The stored section digests are not re-derived
/// here: under the store-seam design's trust model the rows are the state,
/// and the digests are change detection only (`validate_store_content`
/// re-derives them).
fn read_sectioned_state(
    conn: &Connection,
    schema: u32,
    observe: impl FnMut(u32, usize),
) -> Result<Vec<u8>, StoreError> {
    let mut observe = observe;
    let mut stmt = conn
        .prepare("SELECT id,bytes FROM small_sections ORDER BY id")
        .map_err(sql_err)?;
    let mut rows = stmt.query([]).map_err(sql_err)?;
    let mut payloads: Vec<Vec<u8>> = Vec::with_capacity(section_count_at(schema));
    for id in 0..section_count_at(schema) {
        let row = rows
            .next()
            .map_err(sql_err)?
            .ok_or(StoreError::MissingRow("small section", id as u32))?;
        let found: i64 = row.get(0).map_err(sql_err)?;
        if found != id as i64 {
            return Err(StoreError::MissingRow("small section", id as u32));
        }
        let bytes: Vec<u8> = row.get(1).map_err(sql_err)?;
        observe(id as u32, bytes.len());
        payloads.push(bytes);
    }
    if rows.next().map_err(sql_err)?.is_some() {
        return Err(StoreError::Io("sqlite: extra small sections".into()));
    }
    let refs: Vec<&[u8]> = payloads.iter().map(Vec::as_slice).collect();
    frame_small_state_at(&refs, schema)
}

const INDEXED_PUBLICATION_GENERATION: &str = "native-publication:indexed-v1:generation";

const EMPTY_CHUNK_FREE_LIST: &str = "native-publication:empty-chunk-free-list:v1";

const ORDERED_FREE_INVENTORY: &str = "native-publication:ordered-free-inventory:v1";

fn free_inventory_generation(manifest: &StoreManifest) -> [u8; 32] {
    let mut generation = [0; 32];
    generation[..24].copy_from_slice(&indexed_publication_generation(manifest));
    generation[24..28].copy_from_slice(&manifest.slot_count.to_be_bytes());
    generation[28..].copy_from_slice(&manifest.free_len.to_be_bytes());
    generation
}

fn free_inventory_current(conn: &Connection, manifest: &StoreManifest) -> Result<bool, StoreError> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM meta WHERE key = ?1 AND value = ?2)",
        params![
            ORDERED_FREE_INVENTORY,
            &free_inventory_generation(manifest)[..]
        ],
        |row| row.get(0),
    )
    .map_err(sql_err)
}

fn chunk_free_list_generation(manifest: &StoreManifest) -> [u8; 32] {
    let mut generation = [0; 32];
    generation[..24].copy_from_slice(&indexed_publication_generation(manifest));
    generation[24..].copy_from_slice(&manifest.chunk_len.to_be_bytes());
    generation
}

fn indexed_publication_generation(manifest: &StoreManifest) -> [u8; 24] {
    let mut generation = [0; 24];
    generation[..8].copy_from_slice(&manifest.epoch.to_be_bytes());
    generation[8..].copy_from_slice(&manifest.token.0);
    generation
}

/// Storage signature for the exclusive indexed native-delivery profile.
pub fn indexed_publication_signature(profile: PublicationProfile) -> Signature {
    IndexedFormat::Original.signature(profile)
}

/// Storage signature for the exclusive Number Map mutation profile.
pub fn mutable_publication_signature(profile: PublicationProfile) -> Signature {
    IndexedFormat::Mutable.signature(profile)
}

/// Storage signature for the exclusive Number Map cursor profile.
pub fn cursor_publication_signature(profile: PublicationProfile) -> Signature {
    IndexedFormat::Cursor.signature(profile)
}

/// Storage signature for the exclusive reference Map cursor profile.
pub fn reference_publication_signature(profile: PublicationProfile) -> Signature {
    IndexedFormat::Reference.signature(profile)
}

/// Storage signature for the exclusive exact collection trial.
pub fn collection_publication_signature(profile: PublicationProfile) -> Signature {
    IndexedFormat::Collection.signature(profile)
}

/// Storage signature for an M4A1 publication with keyed ordinary Array reads.
pub fn array_publication_signature(profile: PublicationProfile) -> Signature {
    IndexedFormat::ArrayCollection.signature(profile)
}

/// Storage signature for the provisional, proof-backed ordinary Array profile.
pub fn array_owner_proof_publication_signature(profile: PublicationProfile) -> Signature {
    IndexedFormat::ArrayOwnerProof.signature(profile)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum IndexedFormat {
    Original,
    Mutable,
    Cursor,
    Reference,
    Collection,
    ReclaimingCollection,
    AllocatorCollection,
    ArrayCollection,
    ArrayOwnerProof,
}

impl IndexedFormat {
    fn supports_mutable_maps(self) -> bool {
        matches!(
            self,
            Self::Mutable
                | Self::Cursor
                | Self::Reference
                | Self::Collection
                | Self::ReclaimingCollection
                | Self::AllocatorCollection
                | Self::ArrayCollection
                | Self::ArrayOwnerProof
        )
    }

    fn supports_collection(self) -> bool {
        matches!(
            self,
            Self::Collection
                | Self::ReclaimingCollection
                | Self::AllocatorCollection
                | Self::ArrayCollection
                | Self::ArrayOwnerProof
        )
    }

    fn signature(self, profile: PublicationProfile) -> Signature {
        let prefix = match self {
            Self::Original => "IH-M4P-1/",
            Self::Mutable => "IH-M4P-2/",
            Self::Cursor => "IH-M4C-1/",
            Self::Reference => "IH-M4R-1/",
            Self::Collection | Self::ReclaimingCollection => "IH-M6G-1/",
            Self::AllocatorCollection => "IH-M6A-1/",
            Self::ArrayCollection => "IH-M4A-1/",
            Self::ArrayOwnerProof => "IH-M4AP-3/",
        };
        use std::fmt::Write as _;
        let mut signature = String::from(prefix);
        for byte in profile {
            write!(signature, "{byte:02x}").expect("write to a String");
        }
        Signature::new(signature)
    }

    fn application_id(self) -> i32 {
        match self {
            Self::Original => SqliteHeapStore::INDEXED_PUBLICATION_ID,
            Self::Mutable => SqliteHeapStore::MUTABLE_PUBLICATION_ID,
            Self::Cursor => SqliteHeapStore::CURSOR_PUBLICATION_ID,
            Self::Reference => SqliteHeapStore::REFERENCE_PUBLICATION_ID,
            Self::Collection => SqliteHeapStore::COLLECTION_PUBLICATION_ID,
            Self::ReclaimingCollection => SqliteHeapStore::RECLAIMING_COLLECTION_PUBLICATION_ID,
            Self::AllocatorCollection => SqliteHeapStore::ALLOCATOR_COLLECTION_PUBLICATION_ID,
            Self::ArrayCollection => SqliteHeapStore::ARRAY_PUBLICATION_ID,
            Self::ArrayOwnerProof => SqliteHeapStore::ARRAY_OWNER_PROOF_PUBLICATION_ID,
        }
    }
}

/// A SQLite-backed [`HeapStore`]. One store per database file; the
/// worker's heap database is daemon-private state in the same trust
/// class as `endo.sqlite`.
#[derive(Debug)]
pub struct SqliteHeapStore {
    conn: Connection,
    publication_profile: Option<PublicationProfile>,
    trial_maps: bool,
    indexed_format: Option<IndexedFormat>,
    mutable_epoch: Cell<u64>,
    trial_slot_count: Cell<u32>,
    trial_counts: Cell<trial_map::TrialReadCounts>,
    trial_accesses: RefCell<Option<Vec<trial_map::TrialReadAccess>>>,
    trial_lease: RefCell<std::sync::Weak<()>>,
}

impl SqliteHeapStore {
    /// Open (creating if absent) the heap store at `path`, applying the
    /// daemon's connection discipline (WAL, foreign keys) and the
    /// schema. A file that is not a SQLite database fails closed here.
    pub fn open(path: impl AsRef<Path>) -> Result<SqliteHeapStore, StoreError> {
        let conn = Connection::open(path).map_err(sql_err)?;
        Self::init(conn, false, None, false)
    }

    /// An in-memory store for tests and ephemeral use. Same schema and
    /// semantics; nothing durable.
    pub fn open_in_memory() -> Result<SqliteHeapStore, StoreError> {
        let conn = Connection::open_in_memory().map_err(sql_err)?;
        Self::init(conn, true, None, false)
    }

    /// Open an opt-in trial history. WAL readers may observe the previous
    /// durable head while its owner holds an uncommitted writer transaction.
    pub fn open_publication(
        path: impl AsRef<Path>,
        profile: PublicationProfile,
    ) -> Result<Self, StoreError> {
        let conn = Connection::open(path).map_err(sql_err)?;
        Self::init(conn, false, Some(profile), false)
    }

    /// Open an already-converted, writer-exclusive pilot snapshot.
    pub fn open_trial_maps(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        let conn = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)
            .map_err(sql_err)?;
        Self::init(conn, false, None, true)
    }

    /// Reserve a fresh private path for one verified indexed bootstrap.
    /// Use a daemon-private directory. The reservation never truncates an
    /// existing file. A failed bootstrap can leave the reserved file unstamped.
    pub fn create_indexed_publication(
        path: impl AsRef<Path>,
        profile: PublicationProfile,
    ) -> Result<Self, StoreError> {
        Self::create_indexed(path.as_ref(), profile, IndexedFormat::Original)
    }

    /// Reserve a fresh history for a private Number Map publication bootstrap.
    pub fn create_mutable_publication(
        path: impl AsRef<Path>,
        profile: PublicationProfile,
    ) -> Result<Self, StoreError> {
        Self::create_indexed(path.as_ref(), profile, IndexedFormat::Mutable)
    }

    /// Reserve a fresh history for a private Number Map cursor bootstrap.
    pub fn create_cursor_publication(
        path: impl AsRef<Path>,
        profile: PublicationProfile,
    ) -> Result<Self, StoreError> {
        Self::create_indexed(path.as_ref(), profile, IndexedFormat::Cursor)
    }

    /// Reserve a fresh history for a private reference Map cursor bootstrap.
    pub fn create_reference_publication(
        path: impl AsRef<Path>,
        profile: PublicationProfile,
    ) -> Result<Self, StoreError> {
        Self::create_indexed(path.as_ref(), profile, IndexedFormat::Reference)
    }

    /// Create a disposable exact collection publication history.
    pub fn create_collection_publication(
        path: impl AsRef<Path>,
        profile: PublicationProfile,
    ) -> Result<Self, StoreError> {
        Self::create_indexed(path.as_ref(), profile, IndexedFormat::Collection)
    }

    /// Reserve a fresh allocator collection history using the existing SQLite layout.
    pub fn create_allocator_collection_publication(
        path: impl AsRef<Path>,
        profile: PublicationProfile,
    ) -> Result<Self, StoreError> {
        Self::create_indexed(path.as_ref(), profile, IndexedFormat::AllocatorCollection)
    }

    /// Reserve a fresh M6P1 history for an M6G1 guest, with bounded physical row reclamation.
    pub fn create_reclaiming_collection_publication(
        path: impl AsRef<Path>,
        profile: PublicationProfile,
    ) -> Result<Self, StoreError> {
        Self::create_indexed(path.as_ref(), profile, IndexedFormat::ReclaimingCollection)
    }

    /// Reserve a fresh M4A1 file. Array rows are published with the canonical snapshot.
    pub fn create_array_publication(
        path: impl AsRef<Path>,
        profile: PublicationProfile,
    ) -> Result<Self, StoreError> {
        Self::create_indexed(path.as_ref(), profile, IndexedFormat::ArrayCollection)
    }

    fn create_indexed(
        path: &Path,
        profile: PublicationProfile,
        format: IndexedFormat,
    ) -> Result<Self, StoreError> {
        let _reservation = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map_err(|err| StoreError::Io(err.to_string()))?;
        let conn = Self::indexed_connection(path)?;
        Self::lock_indexed_connection(&conn, true)?;
        Ok(Self::indexed_store(conn, profile, format, None))
    }

    /// Open an initialized successor history, with exclusive ownership
    /// until the returned connection closes. This takes the ordinary
    /// SQLite WAL locks on a private local path. Use the original path
    /// without hard-link aliases. Let SQLite manage the WAL/SHM files
    /// and close the owner before copying the database.
    pub fn open_indexed_publication(
        path: impl AsRef<Path>,
        profile: PublicationProfile,
    ) -> Result<Self, StoreError> {
        Self::open_indexed(path.as_ref(), profile, IndexedFormat::Original)
    }

    /// Open an initialized Number Map history with exclusive writer ownership.
    pub fn open_mutable_publication(
        path: impl AsRef<Path>,
        profile: PublicationProfile,
    ) -> Result<Self, StoreError> {
        Self::open_indexed(path.as_ref(), profile, IndexedFormat::Mutable)
    }

    /// Open an initialized Number Map cursor history with exclusive writer ownership.
    pub fn open_cursor_publication(
        path: impl AsRef<Path>,
        profile: PublicationProfile,
    ) -> Result<Self, StoreError> {
        Self::open_indexed(path.as_ref(), profile, IndexedFormat::Cursor)
    }

    /// Open an initialized reference Map history with exclusive writer ownership.
    pub fn open_reference_publication(
        path: impl AsRef<Path>,
        profile: PublicationProfile,
    ) -> Result<Self, StoreError> {
        Self::open_indexed(path.as_ref(), profile, IndexedFormat::Reference)
    }

    /// Open a disposable exact collection publication history.
    pub fn open_collection_publication(
        path: impl AsRef<Path>,
        profile: PublicationProfile,
    ) -> Result<Self, StoreError> {
        Self::open_indexed(path.as_ref(), profile, IndexedFormat::Collection)
    }

    /// Open a previously published allocator collection history.
    pub fn open_allocator_collection_publication(
        path: impl AsRef<Path>,
        profile: PublicationProfile,
    ) -> Result<Self, StoreError> {
        Self::open_indexed(path.as_ref(), profile, IndexedFormat::AllocatorCollection)
    }

    /// Open an initialized M6P1 history with exclusive writer ownership.
    pub fn open_reclaiming_collection_publication(
        path: impl AsRef<Path>,
        profile: PublicationProfile,
    ) -> Result<Self, StoreError> {
        Self::open_indexed(path.as_ref(), profile, IndexedFormat::ReclaimingCollection)
    }

    /// Reserve a fresh provisional M4AP file.
    pub fn create_array_owner_proof_publication(
        path: impl AsRef<Path>,
        profile: PublicationProfile,
    ) -> Result<Self, StoreError> {
        Self::create_indexed(path.as_ref(), profile, IndexedFormat::ArrayOwnerProof)
    }

    /// Open a provisional M4AP file and check its current proof generation.
    pub fn open_array_owner_proof_publication(
        path: impl AsRef<Path>,
        profile: PublicationProfile,
    ) -> Result<Self, StoreError> {
        Self::open_indexed(path.as_ref(), profile, IndexedFormat::ArrayOwnerProof)
    }

    /// Open an initialized M4A1 file at a verified publication head.
    pub fn open_array_publication(
        path: impl AsRef<Path>,
        profile: PublicationProfile,
    ) -> Result<Self, StoreError> {
        Self::open_indexed(path.as_ref(), profile, IndexedFormat::ArrayCollection)
    }

    /// Remove up to `limit` retired physical Map rows at the exact published head.
    ///
    /// Reclaiming, allocator and array publication stores accept this operation
    /// when the VM is detached. The limit is 1 through 1,024 rows.
    /// The publication head and the logical retained-history quota are preserved.
    pub fn prune_retired_map_rows(
        &mut self,
        profile: PublicationProfile,
        expected: PublicationHead,
        limit: u32,
    ) -> Result<u32, StoreError> {
        let format = match self.indexed_format {
            Some(
                format @ (IndexedFormat::ReclaimingCollection
                | IndexedFormat::AllocatorCollection
                | IndexedFormat::ArrayCollection
                | IndexedFormat::ArrayOwnerProof),
            ) => format,
            _ => {
                return Err(StoreError::Unsupported(
                    "retired Map row reclamation format",
                ))
            }
        };
        self.check_publication_mode(profile)?;
        if self.trial_lease.get_mut().upgrade().is_some() {
            return Err(StoreError::Unsupported("indexed store is already attached"));
        }
        if !(1..=1024).contains(&limit) {
            return Err(StoreError::Unsupported("retired Map row reclamation limit"));
        }
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(sql_err)?;
        let application_id: i32 = tx
            .query_row("PRAGMA application_id", [], |row| row.get(0))
            .map_err(sql_err)?;
        if application_id == 0 {
            return Err(StoreError::Empty);
        }
        if application_id != format.application_id() {
            return Err(StoreError::Unsupported(
                "retired Map row reclamation format",
            ));
        }
        let manifest =
            publication::read_bounded_meta(&tx, META_MANIFEST, 512)?.ok_or(StoreError::Empty)?;
        let manifest = StoreManifest::decode(&manifest)?;
        Self::check_indexed_envelope(&manifest, profile, format)?;
        Self::check_indexed_generation(&tx, &manifest)?;
        let metadata = Self::read_indexed_metadata_at(&tx, &manifest, profile)?;
        metadata.check_head(expected)?;
        let removed = mutable_map::prune_retired_rows(&tx, &manifest, limit)?;
        #[cfg(any(test, feature = "publication-test-hooks"))]
        publication::notify_fault(false)?;
        tx.commit().map_err(sql_err)?;
        #[cfg(any(test, feature = "publication-test-hooks"))]
        publication::notify_fault(true)?;
        Ok(removed)
    }

    fn open_indexed(
        path: &Path,
        profile: PublicationProfile,
        format: IndexedFormat,
    ) -> Result<Self, StoreError> {
        let conn = Self::indexed_connection(path)?;
        Self::check_indexed_publication(&conn, profile, format)?;
        Self::lock_indexed_connection(&conn, false)?;
        let manifest = Self::check_indexed_publication(&conn, profile, format)?;
        Ok(Self::indexed_store(conn, profile, format, Some(&manifest)))
    }

    fn indexed_connection(path: &Path) -> Result<Connection, StoreError> {
        // No SQLITE_OPEN_CREATE or SQLITE_OPEN_URI. Both entry points
        // take an ordinary filesystem path.
        let conn = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)
            .map_err(sql_err)?;
        #[cfg(test)]
        let conn = cold_open_tests::instrument(conn);
        if conn
            .is_readonly(rusqlite::DatabaseName::Main)
            .map_err(sql_err)?
        {
            return Err(StoreError::Unsupported(
                "read-only indexed publication store",
            ));
        }
        conn.busy_timeout(std::time::Duration::ZERO)
            .map_err(sql_err)?;
        Ok(conn)
    }

    fn lock_indexed_connection(conn: &Connection, create: bool) -> Result<(), StoreError> {
        let locking: String = conn
            .query_row("PRAGMA locking_mode=EXCLUSIVE", [], |r| r.get(0))
            .map_err(sql_err)?;
        if locking != "exclusive" {
            return Err(StoreError::Unsupported(
                "indexed publication requires exclusive locking",
            ));
        }
        let journal = if create {
            "PRAGMA journal_mode=WAL"
        } else {
            "PRAGMA journal_mode"
        };
        let journal: String = conn.query_row(journal, [], |r| r.get(0)).map_err(sql_err)?;
        if journal != "wal" {
            return Err(StoreError::Unsupported("indexed publication requires WAL"));
        }
        conn.execute_batch(
            "PRAGMA synchronous=FULL;
             PRAGMA wal_autocheckpoint=1000;
             PRAGMA foreign_keys=ON;
             BEGIN IMMEDIATE;
             COMMIT;",
        )
        .map_err(sql_err)?;
        Ok(())
    }

    fn check_indexed_publication(
        conn: &Connection,
        profile: PublicationProfile,
        format: IndexedFormat,
    ) -> Result<StoreManifest, StoreError> {
        let read = conn.unchecked_transaction().map_err(sql_err)?;
        let app_id: i32 = read
            .query_row("PRAGMA application_id", [], |r| r.get(0))
            .map_err(sql_err)?;
        if app_id != format.application_id() {
            return Err(StoreError::Unsupported(
                "incompatible indexed publication open mode",
            ));
        }
        let manifest =
            publication::read_bounded_meta(&read, META_MANIFEST, 512)?.ok_or(StoreError::Empty)?;
        let manifest = StoreManifest::decode(&manifest)?;
        Self::check_indexed_envelope(&manifest, profile, format)?;
        match format {
            IndexedFormat::Original => {
                if mutable_map::has_layout(&read)? {
                    return Err(StoreError::Unsupported("mixed native Map layouts"));
                }
                trial_map::check_layout(&read, &manifest, true)?;
            }
            IndexedFormat::Mutable
            | IndexedFormat::Cursor
            | IndexedFormat::Reference
            | IndexedFormat::Collection
            | IndexedFormat::ReclaimingCollection
            | IndexedFormat::AllocatorCollection
            | IndexedFormat::ArrayCollection
            | IndexedFormat::ArrayOwnerProof => {
                mutable_map::check_format(&read, &manifest, format.supports_collection())?;
            }
        }
        if matches!(
            format,
            IndexedFormat::ArrayCollection | IndexedFormat::ArrayOwnerProof
        ) {
            indexed_array::check_layout(&read)?;
            array_projection::check_generation(&read, &manifest)?;
        }
        if format == IndexedFormat::ArrayOwnerProof {
            array_owner_proof::check_head(&read, &manifest)?;
        }
        Self::check_indexed_generation(&read, &manifest)?;
        Self::check_indexed_layout(&read, format)?;
        publication::check_marker_index(&read)?;
        Self::read_indexed_metadata_at(&read, &manifest, profile)?;
        read.commit().map_err(sql_err)?;
        Ok(manifest)
    }

    fn check_indexed_generation(
        conn: &Connection,
        manifest: &StoreManifest,
    ) -> Result<(), StoreError> {
        let generation = indexed_publication_generation(manifest);
        let current: bool = conn
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM meta WHERE key = ?1 AND value = ?2)",
                params![INDEXED_PUBLICATION_GENERATION, &generation[..]],
                |row| row.get(0),
            )
            .map_err(sql_err)?;
        if !current {
            return Err(StoreError::Unsupported(
                "indexed publication generation is stale",
            ));
        }
        Ok(())
    }

    fn check_indexed_layout(conn: &Connection, format: IndexedFormat) -> Result<(), StoreError> {
        let (sections, bytes): (usize, usize) = conn
            .query_row(
                "SELECT count(*), coalesce(sum(width), 0) FROM
             (SELECT length(bytes) + 4 AS width FROM small_sections LIMIT ?1)",
                [SMALL_SECTION_COUNT + 1],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(sql_err)?;
        if sections != SMALL_SECTION_COUNT || bytes > INDEXED_PUBLICATION_MAX_SMALL_BYTES {
            return Err(StoreError::Unsupported(
                "indexed publication small-state limits",
            ));
        }
        let meter = ironhorse_snapshot::MeterImage::current();
        let mut expected = Vec::new();
        expected.extend_from_slice(&(meter.cost_table_version.len() as u32).to_be_bytes());
        expected.extend_from_slice(meter.cost_table_version.as_bytes());
        expected.extend_from_slice(&meter.cost_table_digest);
        let valid_meter: bool = conn
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM small_sections WHERE id = ?1
             AND length(bytes) = 24 + length(?2) AND substr(bytes, 25) = ?2)",
                params![SmallSection::Meter.id(), expected],
                |row| row.get(0),
            )
            .map_err(sql_err)?;
        if !valid_meter {
            return Err(StoreError::Unsupported(
                "indexed publication meter mismatch",
            ));
        }
        if format.supports_mutable_maps() {
            return Ok(());
        }
        let excess_headers: bool = conn
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM trial_map_header LIMIT 1 OFFSET ?1)",
                [INDEXED_PUBLICATION_MAX_MAP_HEADERS],
                |row| row.get(0),
            )
            .map_err(sql_err)?;
        if excess_headers {
            return Err(StoreError::Unsupported(
                "indexed publication Map header limit",
            ));
        }
        Ok(())
    }

    fn check_indexed_envelope(
        manifest: &StoreManifest,
        profile: PublicationProfile,
        format: IndexedFormat,
    ) -> Result<(), StoreError> {
        if manifest.store_schema != STORE_SCHEMA_VERSION
            || manifest.version != ironhorse_snapshot::Version::current()
            || manifest.slot_count > 16_000_000
            || manifest.chunk_len > 512 * 1024 * 1024
            || manifest.free_len
                > indexed_publication_free_limit(format == IndexedFormat::AllocatorCollection)
            || manifest.collect_every != 0
        {
            return Err(StoreError::Unsupported(
                "unexpected indexed publication envelope",
            ));
        }
        ironhorse_snapshot::store::check_open_gates(manifest, &format.signature(profile))
    }

    fn indexed_store(
        conn: Connection,
        profile: PublicationProfile,
        format: IndexedFormat,
        manifest: Option<&StoreManifest>,
    ) -> Self {
        Self {
            conn,
            publication_profile: Some(profile),
            trial_maps: true,
            indexed_format: Some(format),
            mutable_epoch: Cell::new(manifest.map_or(0, |m| m.epoch)),
            trial_slot_count: Cell::new(manifest.map_or(0, |m| m.slot_count)),
            trial_counts: Cell::default(),
            trial_accesses: RefCell::default(),
            trial_lease: RefCell::default(),
        }
    }

    fn require_mutable_publication(&self) -> Result<(), StoreError> {
        if !self.supports_mutable_publication() {
            return Err(StoreError::Unsupported("mutable Map storage"));
        }
        Ok(())
    }

    fn indexed_publication(&self) -> Option<PublicationProfile> {
        self.publication_profile
            .filter(|_| self.indexed_format.is_some())
    }

    /// The `PRAGMA application_id` stamp: `IRON` as a big-endian u32 —
    /// the SQLite analogue of the file store's magic. A SQLite database
    /// that is not a heap store fails closed at open instead of being
    /// silently adopted as "empty" and grafted with our schema (the
    /// review's foreign-database finding).
    const APPLICATION_ID: i32 = i32::from_be_bytes(*b"IRON");
    // Fixture-only discriminator. An older ordinary heap reader must
    // refuse the file before it can overlook the native publication rows.
    const PUBLICATION_FIXTURE_ID: i32 = i32::from_be_bytes(*b"M3T1");

    const INDEXED_PUBLICATION_ID: i32 = i32::from_be_bytes(*b"M4P1");

    const MUTABLE_PUBLICATION_ID: i32 = i32::from_be_bytes(*b"M4P2");

    const CURSOR_PUBLICATION_ID: i32 = i32::from_be_bytes(*b"M4C1");

    const REFERENCE_PUBLICATION_ID: i32 = i32::from_be_bytes(*b"M4R1");

    const COLLECTION_PUBLICATION_ID: i32 = i32::from_be_bytes(*b"M6G1");

    const RECLAIMING_COLLECTION_PUBLICATION_ID: i32 = i32::from_be_bytes(*b"M6P1");
    const ARRAY_PUBLICATION_ID: i32 = i32::from_be_bytes(*b"M4A1");
    const ARRAY_OWNER_PROOF_PUBLICATION_ID: i32 = i32::from_be_bytes(*b"M4AP");
    const ALLOCATOR_COLLECTION_PUBLICATION_ID: i32 = i32::from_be_bytes(*b"M6A1");

    const TRIAL_MAP_ID: i32 = i32::from_be_bytes(*b"M4T1");

    fn init(
        conn: Connection,
        in_memory: bool,
        publication_profile: Option<PublicationProfile>,
        trial_maps: bool,
    ) -> Result<SqliteHeapStore, StoreError> {
        // A read-only database (a write-protected file, or a `mode=ro`
        // URI) cannot take the exclusive lock below: SQLite runs BEGIN
        // IMMEDIATE there as a plain read transaction, with no lock and no
        // error. Such a store could never commit either, so refuse it here,
        // before the fresh-store stamp below tries to write, rather than at
        // its first checkpoint. The refusal is a capability the medium
        // lacks, not a transient I/O fault, so a supervisor does not retry
        // it.
        if conn
            .is_readonly(rusqlite::DatabaseName::Main)
            .map_err(sql_err)?
        {
            return Err(StoreError::Unsupported(
                "open a read-only sqlite database (open locks it for writing)",
            ));
        }
        // Foreign-database gate before anything else touches the file.
        let app_id: i32 = conn
            .query_row("PRAGMA application_id", [], |r| r.get(0))
            .map_err(sql_err)?;
        let expected_app_id = if trial_maps {
            Self::TRIAL_MAP_ID
        } else if publication_profile.is_some() {
            Self::PUBLICATION_FIXTURE_ID
        } else {
            Self::APPLICATION_ID
        };
        if (trial_maps
            || matches!(
                app_id,
                Self::TRIAL_MAP_ID
                    | Self::INDEXED_PUBLICATION_ID
                    | Self::MUTABLE_PUBLICATION_ID
                    | Self::CURSOR_PUBLICATION_ID
                    | Self::REFERENCE_PUBLICATION_ID
                    | Self::COLLECTION_PUBLICATION_ID
                    | Self::RECLAIMING_COLLECTION_PUBLICATION_ID
                    | Self::ALLOCATOR_COLLECTION_PUBLICATION_ID
                    | Self::ARRAY_PUBLICATION_ID
                    | Self::ARRAY_OWNER_PROOF_PUBLICATION_ID
            ))
            && app_id != expected_app_id
        {
            return Err(StoreError::Unsupported("incompatible native Map open mode"));
        }
        if mutable_map::has_layout(&conn)? {
            return Err(StoreError::Unsupported("mixed native Map layouts"));
        }
        if app_id == 0 {
            // Unstamped: acceptable only for a genuinely fresh database
            // (no tables at all) — an unstamped populated database is
            // some other subsystem's data, not ours to adopt.
            let tables: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type='table'",
                    [],
                    |r| r.get(0),
                )
                .map_err(sql_err)?;
            if tables != 0 {
                return Err(StoreError::Snapshot(SnapshotError::Corrupt(
                    "sqlite: foreign database (populated, unstamped)",
                )));
            }
            conn.execute_batch(&format!("PRAGMA application_id = {expected_app_id}"))
                .map_err(sql_err)?;
        } else if app_id != expected_app_id {
            if matches!(app_id, Self::APPLICATION_ID | Self::PUBLICATION_FIXTURE_ID) {
                return Err(StoreError::Unsupported(
                    "incompatible native publication open mode",
                ));
            }
            // Not a heap store, which a retry cannot change: the file
            // store's foreign-magic refusal, in the same vocabulary.
            return Err(StoreError::Snapshot(SnapshotError::Corrupt(
                "sqlite: foreign database (application_id)",
            )));
        }

        if trial_maps {
            let manifest = Self::stored_manifest(&conn)?.ok_or(StoreError::Empty)?;
            trial_map::check_fixture_format(&conn, &manifest)?;
        } else if trial_map::has_layout(&conn)? {
            return Err(StoreError::Unsupported("legacy open of native Map fixture"));
        }

        // WAL + foreign keys per the daemon defaults
        // (daemon-endo-rust-sqlite), plus the busy wait and the pinned
        // autocheckpoint threshold those designs specify. The
        // journal-mode pragma reports the resulting mode; anything but
        // `wal` (or `memory`, for the in-memory tests) means the
        // documented WAL discipline is not actually in force, and the
        // silent fallback the review flagged must fail closed instead.
        conn.busy_timeout(std::time::Duration::from_millis(5000))
            .map_err(sql_err)?;
        // Enforce the documented single-writer-per-path model instead
        // of assuming it (the collaborator review's finding): under
        // EXCLUSIVE locking a connection never releases a lock it has
        // taken, and open takes the database's exclusive lock below, so
        // a stray second opener fails closed with SQLITE_BUSY at its
        // first query (our application_id gate) rather than silently
        // racing. In-memory databases report "exclusive" trivially
        // (nothing shares them).
        if publication_profile.is_none() {
            let lock_mode: String = conn
                .query_row("PRAGMA locking_mode=EXCLUSIVE", [], |r| r.get(0))
                .map_err(sql_err)?;
            if !lock_mode.eq_ignore_ascii_case("exclusive") {
                return Err(StoreError::Io(format!(
                    "sqlite: locking_mode=EXCLUSIVE refused (got {lock_mode})"
                )));
            }
        }
        let mode: String = conn
            .query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))
            .map_err(sql_err)?;
        // "memory" is acceptable ONLY for a genuinely in-memory
        // connection — keyed on how WE opened it, not on the reported
        // string, so an on-disk database claiming a memory journal
        // (no crash durability at all) fails closed (review nit).
        if mode != "wal" && !(in_memory && mode == "memory") {
            return Err(StoreError::Io(format!(
                "sqlite: journal_mode=WAL refused (got {mode})"
            )));
        }
        // Take that lock now, explicitly. SQLite acquires it at the
        // connection's first write transaction (the application_id read
        // above ran before EXCLUSIVE was set), and opening a current
        // store writes nothing: its edge index is trusted below, not
        // rebuilt. An empty IMMEDIATE transaction takes the lock without
        // writing a page, and EXCLUSIVE keeps it until close. The
        // per-open edge rebuild used to take it as a side effect; with
        // neither, a second connection could open, read, and write a
        // store this one had just opened. (A read-only database, where
        // this takes no lock, was refused at the top.)
        conn.execute_batch("BEGIN IMMEDIATE; COMMIT;")
            .map_err(sql_err)?;
        conn.execute_batch("PRAGMA wal_autocheckpoint = 1000")
            .map_err(sql_err)?;
        // Pin durability explicitly rather than riding the build-time
        // default: FULL syncs the WAL on every commit, which is the
        // acked-checkpoint-survives-power-loss contract the machine
        // layer's fsync discipline assumes. Verified by read-back like
        // the two pragmas above — `synchronous` is exactly the one
        // whose silent absence breaks the stated contract (the review
        // found it fired blind while its siblings were checked).
        conn.execute_batch("PRAGMA synchronous = FULL")
            .map_err(sql_err)?;
        let sync: i64 = conn
            .query_row("PRAGMA synchronous", [], |r| r.get(0))
            .map_err(sql_err)?;
        if sync != 2 {
            return Err(StoreError::Io(format!(
                "sqlite: synchronous=FULL refused (got {sync})"
            )));
        }
        if trial_maps {
            // Recheck the admission tuple under the lifetime writer lock.
            let actual: i32 = conn
                .query_row("PRAGMA application_id", [], |r| r.get(0))
                .map_err(sql_err)?;
            if actual != expected_app_id {
                return Err(StoreError::Unsupported("incompatible native Map open mode"));
            }
            let manifest = Self::stored_manifest(&conn)?.ok_or(StoreError::Empty)?;
            trial_map::check_fixture_format(&conn, &manifest)?;
            conn.execute_batch("PRAGMA foreign_keys=ON")
                .map_err(sql_err)?;
            return Ok(SqliteHeapStore {
                conn,
                publication_profile,
                trial_maps,
                indexed_format: None,
                mutable_epoch: Cell::default(),
                trial_slot_count: Cell::new(manifest.slot_count),
                trial_counts: Cell::default(),
                trial_accesses: RefCell::default(),
                trial_lease: RefCell::default(),
            });
        }
        conn.execute_batch("PRAGMA foreign_keys=ON")
            .map_err(sql_err)?;
        Self::create_heap_layout(&conn)?;
        // Fail closed on an unsupported schema BEFORE the derived-table
        // rebuild below can write anything: a store this build cannot
        // use — too new to decode, or too old to migrate — must be
        // refused with its bytes untouched, not clobbered by
        // `rebuild_edge_pairs` (a committed DELETE+INSERT) and only THEN
        // refused (review wave 4, F1). A supported-old store (migratable)
        // and the current schema both pass; the DDL above is
        // content-neutral (CREATE ... IF NOT EXISTS never drops a row) so
        // it may precede this read, but the rebuild may not. A fresh
        // (unstamped) store has no manifest and reads as `None`.
        //
        // The DECODE is the gate: `StoreManifest::decode` already refuses
        // any schema outside [MIN_SUPPORTED, VERSION]. What this call
        // site contributes is its POSITION, so the explicit range check
        // that used to stand here was unreachable and is gone (review
        // wave 5).
        let manifest = Self::stored_manifest(&conn)?;
        // Trial metadata and the heap must agree before compatibility
        // checks can reach either guest restore or an index rebuild.
        if let Some(profile) = publication_profile {
            if manifest.is_some() || publication::exists(&conn)? {
                let read = conn.unchecked_transaction().map_err(sql_err)?;
                publication::read_current_metadata(&read, profile)?;
                read.commit().map_err(sql_err)?;
            }
        } else if publication::exists(&conn)? {
            return Err(StoreError::Unsupported(
                "legacy open of a native publication store",
            ));
        }

        // Trust the edge index the file records as current for its epoch
        // (issue #1330): opening such a store reads one marker and
        // rewrites nothing. Only a store whose current rows no
        // marker-keeping commit wrote is rebuilt. A fresh store has
        // nothing to rebuild; its first commit writes every page's pairs
        // and the marker.
        if let Some(m) = &manifest {
            if !edge_pairs_current(&conn, m.epoch)? {
                Self::rebuild_edge_pairs(&conn)?;
            }
        }
        // Open does NOT migrate. A supported-old store opens as-is and
        // the caller upgrades it with `migrate_store`, which gates the
        // restamp on the callback-table signature this connection has no
        // way to know (review wave 4, F2). The EXCLUSIVE locking taken
        // above still makes that later in-place restamp safe.
        Ok(SqliteHeapStore {
            conn,
            publication_profile,
            trial_maps,
            indexed_format: None,
            mutable_epoch: Cell::default(),
            trial_slot_count: Cell::default(),
            trial_counts: Cell::default(),
            trial_accesses: RefCell::default(),
            trial_lease: RefCell::default(),
        })
    }

    fn create_heap_layout(conn: &Connection) -> Result<(), StoreError> {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS meta (
               key   TEXT PRIMARY KEY,
               value BLOB NOT NULL
             );
             CREATE TABLE IF NOT EXISTS slot_pages (
               page  INTEGER PRIMARY KEY,
               bytes BLOB NOT NULL
             );
             CREATE TABLE IF NOT EXISTS chunk_exts (
               ext   INTEGER PRIMARY KEY,
               bytes BLOB NOT NULL
             );
             CREATE TABLE IF NOT EXISTS small_state (
               name  TEXT PRIMARY KEY,
               bytes BLOB NOT NULL
             );
             -- Page-edge summaries (store seam phase 6): the sorted
             -- outgoing page targets per slot page, as big-endian u32s.
             CREATE TABLE IF NOT EXISTS page_edges (
               page    INTEGER PRIMARY KEY,
               targets BLOB NOT NULL
             );
             -- Free-list segments (store seam phase 9): big-endian u32
             -- entries.
             CREATE TABLE IF NOT EXISTS free_segs (
               seg   INTEGER PRIMARY KEY,
               bytes BLOB NOT NULL
             );
             -- One row set per side-table ledger row, populated as the
             -- Pending atoms land paired with their store rows (design
             -- § Side tables: the ledger governs the schema).
             CREATE TABLE IF NOT EXISTS side_tables (
               name  TEXT NOT NULL,
               key   BLOB NOT NULL,
               bytes BLOB NOT NULL,
               PRIMARY KEY (name, key)
             );
             -- Normalized page-edge pairs (the query-driven GC layer,
             -- store seam phase 10): one row per (target, page) edge,
             -- DERIVED from page_edges — rebuildable —
             -- maintained in the same commit transaction. Open trusts
             -- it while meta.edge_pairs_epoch names the committed
             -- epoch, so an edit here that leaves that marker in place
             -- is trusted by the collectors that read it. The primary
             -- key answers \"which pages reference target?\" (the
             -- reverse index no blob encoding can); the page index
             -- answers forward adjacency, which is what lets
             -- reachability run as a recursive CTE inside SQLite
             -- instead of reifying the whole edge set into Rust.
             CREATE TABLE IF NOT EXISTS edge_pairs (
               target INTEGER NOT NULL,
               page   INTEGER NOT NULL,
               PRIMARY KEY (target, page)
             ) WITHOUT ROWID;
             CREATE INDEX IF NOT EXISTS edge_pairs_by_page
               ON edge_pairs (page);",
        )
        .map_err(sql_err)
    }

    /// Rebuild `edge_pairs` from the `page_edges` rows. Open runs this
    /// only when the store does not record its index as current for the
    /// committed epoch (see [`META_EDGE_PAIRS_EPOCH`]): a store from
    /// before the table or the marker existed, or one last committed by
    /// a build that does not keep the marker. A crash mid-rebuild, or
    /// between creating the table and filling it, leaves the marker as
    /// stale as it found it, so the next open rebuilds again.
    ///
    /// The rebuild leaves the marker alone. Only a commit, the store's
    /// authorized write, records the marker, so open leaves a store it may
    /// yet refuse (an incompatible boot layout or signature is found only
    /// later, by the caller's `migrate_store` or resume) exactly
    /// as every open used to: rebuilding an index that already mirrors
    /// its summaries rewrites the same rows. A stale store therefore
    /// rebuilds at each open until its first commit under this build
    /// records the marker.
    ///
    /// A store whose marker is current is trusted instead (issue #1330),
    /// as the store seam's trust model (its phase 13) trusts every row:
    /// open does not re-derive the index, and so no longer pays an
    /// O(edges) write transaction for it. While the store is open, the
    /// EXCLUSIVE locking mode keeps other SQLite writers out as our own
    /// commits maintain the index and its marker transactionally. The
    /// marker records which epoch the index was maintained for, not
    /// whether its rows are right: a bug in commit-time maintenance
    /// persists across reopens, and an offline edit of `page_edges` must
    /// delete the marker so that the next open rebuilds the index.
    fn rebuild_edge_pairs(conn: &Connection) -> Result<(), StoreError> {
        let tx = conn.unchecked_transaction().map_err(sql_err)?;
        tx.execute("DELETE FROM edge_pairs", []).map_err(sql_err)?;
        {
            let mut read = tx
                .prepare("SELECT page, targets FROM page_edges")
                .map_err(sql_err)?;
            let mut insert = tx
                .prepare("INSERT OR REPLACE INTO edge_pairs (target, page) VALUES (?1, ?2)")
                .map_err(sql_err)?;
            let rows = read
                .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Vec<u8>>(1)?)))
                .map_err(sql_err)?;
            for row in rows {
                let (page, blob) = row.map_err(sql_err)?;
                if blob.len() % 4 != 0 {
                    return Err(StoreError::Io("sqlite: malformed page edges".to_string()));
                }
                for c in blob.chunks_exact(4) {
                    let target = u32::from_be_bytes(c.try_into().unwrap());
                    insert
                        .execute(params![target as i64, page])
                        .map_err(sql_err)?;
                }
            }
        }
        tx.commit().map_err(sql_err)
    }

    /// The full last-connection close of the shutdown-checkpoint
    /// contract: checkpoints the WAL into the main file and removes the
    /// sidecars, leaving a self-contained single file safe to copy or
    /// hand off. Consume-on-close mirrors the daemon's "no database
    /// request after close" invariant.
    ///
    /// The single-file invariant holds only once this returns `Ok`: a
    /// dropped (not closed) store runs `Connection`'s `Drop`, which
    /// swallows any checkpoint error, and may leave live `-wal`/`-shm`
    /// sidecars beside the file. Committed epochs are still durable
    /// either way (WAL + `synchronous=FULL`); only the
    /// one-self-contained-file property needs the explicit close.
    pub fn close(self) -> Result<(), StoreError> {
        self.conn.close().map_err(|(_conn, e)| sql_err(e))
    }

    fn stored_manifest(conn: &Connection) -> Result<Option<StoreManifest>, StoreError> {
        let bytes: Option<Vec<u8>> = conn
            .query_row(
                "SELECT value FROM meta WHERE key = ?1",
                params![META_MANIFEST],
                |row| row.get(0),
            )
            .optional()
            .map_err(sql_err)?;
        match bytes {
            None => Ok(None),
            Some(b) => Ok(Some(StoreManifest::decode(&b)?)),
        }
    }

    // --- query-driven GC capabilities (store seam phase 10) ---
    //
    // `pages_referencing` is backend-specific (the trait grows a
    // reverse-edge surface when the generational collector needs it
    // from every backend); reachability and the summary count are
    // ALSO served through the `HeapStore` trait overrides below, so
    // the summary-driven partial collector's decision query runs as
    // the CTE on this backend with no caller change.

    /// The pages whose summaries reference `target` — the reverse
    /// query the normalized pairs exist for: O(in-degree) by primary
    /// key, no blob decode, no whole-edge-set reification. The
    /// generational mark asks exactly this for each page a crank
    /// dirtied.
    pub fn pages_referencing(&self, target: u32) -> Result<Vec<u32>, StoreError> {
        let mut stmt = self
            .conn
            .prepare("SELECT page FROM edge_pairs WHERE target = ?1 ORDER BY page")
            .map_err(sql_err)?;
        let rows = stmt
            .query_map(params![target as i64], |r| r.get::<_, i64>(0))
            .map_err(sql_err)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(page_col(r.map_err(sql_err)?)?);
        }
        Ok(out)
    }

    /// Page reachability computed INSIDE SQLite as a recursive CTE
    /// over the normalized pairs — the query-driven twin of
    /// [`ironhorse_snapshot::store::reachable_pages`], which reads
    /// the WHOLE edge set into Rust first (O(pages) transfer per
    /// call, regardless of how much is reachable). Same answer by
    /// construction — locked by a parity test — with transfer
    /// proportional to the ANSWER; the store bench compares their
    /// scaling. Roots ride a temp table, so root-set size never hits
    /// SQL length limits.
    pub fn reachable_pages_sql(
        &self,
        roots: &[u32],
    ) -> Result<std::collections::BTreeSet<u32>, StoreError> {
        self.conn
            .execute_batch(
                "CREATE TEMP TABLE IF NOT EXISTS reach_roots (p INTEGER PRIMARY KEY);
                 DELETE FROM reach_roots;",
            )
            .map_err(sql_err)?;
        {
            let mut ins = self
                .conn
                .prepare("INSERT OR IGNORE INTO reach_roots (p) VALUES (?1)")
                .map_err(sql_err)?;
            for &r in roots {
                ins.execute(params![r as i64]).map_err(sql_err)?;
            }
        }
        let mut stmt = self
            .conn
            .prepare(
                "WITH RECURSIVE reach(p) AS (
                   SELECT p FROM reach_roots
                   UNION
                   SELECT e.target FROM edge_pairs e JOIN reach ON e.page = reach.p
                 )
                 SELECT p FROM reach",
            )
            .map_err(sql_err)?;
        let rows = stmt
            .query_map([], |r| r.get::<_, i64>(0))
            .map_err(sql_err)?;
        let mut out = std::collections::BTreeSet::new();
        for r in rows {
            out.insert(page_col(r.map_err(sql_err)?)?);
        }
        self.conn
            .execute("DELETE FROM reach_roots", [])
            .map_err(sql_err)?;
        Ok(out)
    }
}

impl HeapStore for SqliteHeapStore {
    fn trial_map_headers(
        &self,
    ) -> Result<Vec<ironhorse_vm::trial_map::TrialMapHeader>, StoreError> {
        if self.trial_maps && !self.supports_mutable_publication() {
            trial_map::headers(self)
        } else {
            Ok(Vec::new())
        }
    }

    fn trial_map_by_key(
        &self,
        owner: u32,
        key: ironhorse_vm::trial_map::TrialMapKey,
    ) -> Result<Option<ironhorse_vm::trial_map::TrialMapRow>, StoreError> {
        if self.supports_mutable_publication() {
            return Err(StoreError::Unsupported(
                "legacy lookup on mutable Map store",
            ));
        }
        self.require_trial_maps()?;
        trial_map::read_row(self, owner, Some(key), 0)
    }

    fn trial_map_order_block(
        &self,
        owner: u32,
        first: u32,
        count: u32,
    ) -> Result<Vec<ironhorse_vm::trial_map::TrialMapRow>, StoreError> {
        if self.supports_mutable_publication() {
            return Err(StoreError::Unsupported(
                "legacy lookup on mutable Map store",
            ));
        }
        self.require_trial_maps()?;
        trial_map::order_block(self, owner, first, count)
    }

    fn visit_trial_map_order(
        &self,
        owner: u32,
        visit: &mut dyn FnMut(ironhorse_vm::trial_map::TrialMapRow),
    ) -> Result<(), StoreError> {
        if self.supports_mutable_publication() {
            return Err(StoreError::Unsupported(
                "legacy lookup on mutable Map store",
            ));
        }
        self.require_trial_maps()?;
        trial_map::visit_order(self, owner, visit)
    }

    fn trial_map_by_ordinal(
        &self,
        owner: u32,
        ordinal: u32,
    ) -> Result<ironhorse_vm::trial_map::TrialMapRow, StoreError> {
        if self.supports_mutable_publication() {
            return Err(StoreError::Unsupported(
                "legacy lookup on mutable Map store",
            ));
        }
        self.require_trial_maps()?;
        trial_map::read_row(self, owner, None, ordinal)?
            .ok_or(StoreError::MissingRow("trial map order", ordinal))
    }

    fn supports_mutable_publication(&self) -> bool {
        self.indexed_format
            .is_some_and(IndexedFormat::supports_mutable_maps)
    }

    fn supports_cursor_publication(&self) -> bool {
        self.indexed_format == Some(IndexedFormat::Cursor) || self.supports_reference_publication()
    }

    fn supports_collection_publication(&self) -> bool {
        self.indexed_format
            .is_some_and(IndexedFormat::supports_collection)
    }

    fn supports_allocator_publication(&self) -> bool {
        self.indexed_format == Some(IndexedFormat::AllocatorCollection)
    }

    fn supports_array_publication(&self) -> bool {
        matches!(
            self.indexed_format,
            Some(IndexedFormat::ArrayCollection | IndexedFormat::ArrayOwnerProof)
        )
    }

    fn supports_array_owner_proof_publication(&self) -> bool {
        self.indexed_format == Some(IndexedFormat::ArrayOwnerProof)
    }

    fn indexed_array_header(
        &self,
        owner: u32,
    ) -> Result<Option<ironhorse_snapshot::store::StoredArrayHeader>, StoreError> {
        if !self.supports_array_publication() {
            return Err(StoreError::Unsupported("indexed Array storage required"));
        }
        if self.supports_array_owner_proof_publication() {
            return array_owner_proof::header(
                &self.conn,
                &self.trial_counts,
                &self.manifest()?,
                owner,
            );
        }
        indexed_array::read_header(&self.conn, &self.trial_counts, owner)
    }

    fn indexed_array_point(
        &self,
        owner: u32,
        index: u32,
    ) -> Result<ironhorse_snapshot::store::StoredArrayPoint, StoreError> {
        if !self.supports_array_publication() {
            return Err(StoreError::Unsupported("indexed Array storage required"));
        }
        let point = if self.supports_array_owner_proof_publication() {
            array_owner_proof::point(
                &self.conn,
                &self.trial_counts,
                &self.manifest()?,
                owner,
                index,
            )?
        } else {
            indexed_array::read_point(&self.conn, &self.trial_counts, owner, index)?
        };
        if let ironhorse_snapshot::store::StoredArrayPoint::Present(value) = point {
            array_projection::check_value(self, &self.manifest()?, value)?;
        }
        Ok(point)
    }

    fn indexed_array_headers(
        &self,
    ) -> Result<Vec<ironhorse_vm::indexed_array::IndexedArrayHeader>, StoreError> {
        if !self.supports_array_publication() {
            return Err(StoreError::Unsupported("indexed Array storage required"));
        }
        let headers = indexed_array::restore_headers(&self.conn, &self.trial_counts)?;
        if self.supports_array_owner_proof_publication() {
            array_owner_proof::check_complete_headers(
                &self.conn,
                &self.trial_counts,
                &self.manifest()?,
                &headers,
            )?;
        }
        Ok(headers)
    }

    fn indexed_array_reference_pages(&self, owner: u32) -> Result<Vec<(u32, u32)>, StoreError> {
        if !self.supports_array_owner_proof_publication() {
            return Err(StoreError::Unsupported("indexed Array reference pages"));
        }
        indexed_array::read_refs_by_page(&self.conn, &self.trial_counts, owner)
    }

    fn indexed_array_items(
        &self,
        owner: u32,
    ) -> Result<Vec<(u32, ironhorse_vm::Slot)>, StoreError> {
        if !self.supports_array_publication() {
            return Err(StoreError::Unsupported("indexed Array storage required"));
        }
        let items = indexed_array::read_items(&self.conn, &self.trial_counts, owner)?
            .ok_or(StoreError::MissingRow("indexed Array owner", owner))?;
        if self.supports_array_owner_proof_publication() {
            array_owner_proof::check_complete_items(&self.conn, &self.trial_counts, owner, &items)?;
        }
        let manifest = self.manifest()?;
        for &(_, value) in &items {
            array_projection::check_value(self, &manifest, value)?;
        }
        Ok(items)
    }

    fn supports_reference_publication(&self) -> bool {
        self.indexed_format == Some(IndexedFormat::Reference)
            || self.supports_collection_publication()
    }

    fn mutable_map_directory(&self) -> Result<(Vec<MutableHeader>, MutableInventory), StoreError> {
        self.require_mutable_publication()?;
        mutable_map::directory(self)
    }

    fn mutable_map_by_key(
        &self,
        base: MutableBase,
        key: TrialMapKey,
    ) -> Result<Option<MutableRow>, StoreError> {
        self.require_mutable_publication()?;
        mutable_map::select(self, base, Some(key), 0)
    }

    fn mutable_map_at_or_after(
        &self,
        base: MutableBase,
        q: u64,
    ) -> Result<Option<MutableRow>, StoreError> {
        self.require_mutable_publication()?;
        mutable_map::select(self, base, None, q)
    }

    fn mutable_map_predecessor(
        &self,
        base: MutableBase,
        ordinal: u64,
    ) -> Result<Option<MutableOrder>, StoreError> {
        self.require_mutable_publication()?;
        mutable_map::neighbor(self, base, ordinal, true)
    }

    fn mutable_map_successor(
        &self,
        base: MutableBase,
        ordinal: u64,
    ) -> Result<Option<MutableOrder>, StoreError> {
        self.require_mutable_publication()?;
        mutable_map::neighbor(self, base, ordinal, false)
    }

    fn acquire_record_lease(&self) -> Result<std::sync::Arc<()>, StoreError> {
        self.require_trial_maps()?;
        let mut current = self.trial_lease.borrow_mut();
        if current.upgrade().is_some() {
            return Err(StoreError::Unsupported("indexed store is already attached"));
        }
        let lease = std::sync::Arc::new(());
        *current = std::sync::Arc::downgrade(&lease);
        Ok(lease)
    }

    fn has_no_reusable_chunks(&self, manifest: &StoreManifest) -> Result<bool, StoreError> {
        if self.indexed_format.is_none() {
            return Ok(false);
        }
        self.conn
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM meta WHERE key = ?1 AND value = ?2)",
                params![
                    EMPTY_CHUNK_FREE_LIST,
                    &chunk_free_list_generation(manifest)[..]
                ],
                |row| row.get(0),
            )
            .map_err(sql_err)
    }

    fn supports_slot_records(&self) -> bool {
        self.trial_maps
    }

    fn has_verified_free_inventory(&self, manifest: &StoreManifest) -> Result<bool, StoreError> {
        if !self.supports_allocator_publication() {
            return Ok(false);
        }
        free_inventory_current(&self.conn, manifest)
    }

    fn committed_slot_is_free(&self, index: u32) -> Result<bool, StoreError> {
        if !self.supports_allocator_publication() && !self.supports_array_owner_proof_publication()
        {
            return Err(StoreError::Unsupported("selective allocator membership"));
        }
        trial_map::committed_slot_is_free(self, index)
    }

    fn read_verified_free_segment(
        &self,
        seg: u32,
        expected_entries: usize,
    ) -> Result<Vec<u32>, StoreError> {
        if !self.supports_allocator_publication() {
            return Err(StoreError::Unsupported("selective allocator order"));
        }
        trial_map::read_verified_free_segment(self, seg, expected_entries)
    }

    fn indexed_slot_projections(
        &self,
        page: u32,
        slot_count: usize,
    ) -> Result<(Vec<u32>, Vec<Vec<u32>>), StoreError> {
        self.require_trial_maps()?;
        trial_map::indexed_slot_projections(self, page, slot_count)
    }

    fn supports_indexed_slot_page_patches(&self) -> bool {
        self.trial_maps
    }

    fn read_slot_record(&self, index: u32) -> Result<Vec<u8>, StoreError> {
        self.require_trial_maps()?;
        trial_map::read_slot_record(self, index)
    }

    fn read_slot_records(&self, indices: &[u32]) -> Result<Vec<Vec<u8>>, StoreError> {
        trial_map::read_slot_records(self, indices)
    }

    fn slot_page_byte_len(&self, page: u32) -> Result<usize, StoreError> {
        trial_map::slot_page_byte_len(self, page)
    }

    fn manifest(&self) -> Result<StoreManifest, StoreError> {
        if self.indexed_publication().is_some() && self.trial_slot_count.get() == 0 {
            return Err(StoreError::Empty);
        }
        Self::stored_manifest(&self.conn)?.ok_or(StoreError::Empty)
    }

    /// One IMMEDIATE transaction: the durable manifest must still be
    /// `from`, and then `to` and the small state (in `to`'s layout) replace
    /// it, and the row-leaf hashes the schemas before 36 kept are dropped
    /// with their table. The edge marker stays valid, since no ladder step
    /// changes the epoch or writes `page_edges`; a `to` at another epoch
    /// drops it, so the next open rebuilds the index. A step that rewrote
    /// the summaries would have to rebuild `edge_pairs` in this
    /// transaction, or the next commit would mark a stale index current.
    fn replace_for_migration(
        &mut self,
        from: &StoreManifest,
        to: &StoreManifest,
        small: &[u8],
    ) -> Result<(), StoreError> {
        if self.trial_maps {
            return Err(StoreError::Unsupported("migration of a native Map fixture"));
        }
        if self.publication_profile.is_some() {
            return Err(StoreError::Unsupported(
                "migration of a native publication store",
            ));
        }
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(sql_err)?;
        let durable = Self::stored_manifest(&tx)?.ok_or(StoreError::Empty)?;
        check_migration_baseline(&durable, from)?;
        // The section table's DDL bounds the ids at its roster: a store
        // sectioned before schema 37 bounds them at the 32 of its day, so the
        // step that appends the weak-reference sections rebuilds the table
        // (`write_small_state` writes every row either way).
        if (SECTIONED_SCHEMA..WEAK_SECTIONS_SCHEMA).contains(&from.store_schema)
            && to.store_schema >= WEAK_SECTIONS_SCHEMA
        {
            tx.execute("DROP TABLE IF EXISTS small_sections", [])
                .map_err(sql_err)?;
        }
        write_small_state(&tx, to.store_schema, small)?;
        tx.execute("DROP TABLE IF EXISTS leaf_hashes", [])
            .map_err(sql_err)?;
        // The edge-index marker attests the index at the stored epoch. No
        // ladder step moves the epoch; a manifest that does must not
        // inherit an attestation no commit made for it.
        if to.epoch != durable.epoch {
            tx.execute(
                "DELETE FROM meta WHERE key = ?1",
                params![META_EDGE_PAIRS_EPOCH],
            )
            .map_err(sql_err)?;
        }
        tx.execute(
            "INSERT INTO meta (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![META_MANIFEST, to.encode()],
        )
        .map_err(sql_err)?;
        tx.commit().map_err(sql_err)
    }

    // Trait-level query overrides (store seam phase 10): the partial
    // collector's decision queries run indexed on this backend — the
    // summary-count gate as a COUNT(*), reachability as the recursive
    // CTE — with the dense defaults' exact semantics (dense/CTE parity
    // and MemoryStore equivalence locked in tests/query_gc.rs).

    fn summary_page_count(&self) -> Result<u32, StoreError> {
        // Empty-store parity with the dense default (which fails with
        // `Empty` through `page_edges`), and contiguity, not just
        // cardinality: `{0,1,3,4,X}` has the right COUNT while page 2
        // is missing — the dense default fails closed on that gap, so
        // this override must too (review finding).
        if Self::stored_manifest(&self.conn)?.is_none() {
            return Err(StoreError::Empty);
        }
        // Keys are unique, so once the least and greatest are u32 pages,
        // `COUNT == MAX + 1` means contiguous from page 0. Unchecked, a
        // negative key could stand in for a missing page 0: `{-1, 1}` has
        // the right count.
        let (count, least, greatest): (i64, Option<i64>, Option<i64>) = self
            .conn
            .query_row(
                "SELECT COUNT(*), MIN(page), MAX(page) FROM page_edges",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .map_err(sql_err)?;
        const OUT_OF_RANGE: &str = "sqlite: page edges key out of range";
        for key in [least, greatest].into_iter().flatten() {
            row_key(key, OUT_OF_RANGE)?;
        }
        let extent = greatest.map_or(0, |page| page + 1);
        if count != extent {
            return Err(StoreError::Io(format!(
                "sqlite: page_edges not contiguous ({count} rows, extent {extent})"
            )));
        }
        row_key(count, OUT_OF_RANGE)
    }

    fn reachable_page_set(
        &self,
        roots: &[u32],
    ) -> Result<std::collections::BTreeSet<u32>, StoreError> {
        // Same empty-store parity as above; the dense default errors
        // before BFS on any backend without a committed epoch.
        if Self::stored_manifest(&self.conn)?.is_none() {
            return Err(StoreError::Empty);
        }
        self.reachable_pages_sql(roots)
    }

    /// Generational seed query, answered from the reverse index:
    /// candidates with an inbound edge from a page OUTSIDE the
    /// candidate set — transfer proportional to the ANSWER, like the
    /// CTE (the dense default reads the whole edge table).
    fn externally_referenced(&self, targets: &[u32]) -> Result<Vec<u32>, StoreError> {
        // Empty-store parity with the dense default, which fails with
        // `Empty` through `page_edges` while this override would answer
        // `[]` off an empty `edge_pairs` (review wave 4, GC-P3b). Not
        // reachable through `generational_collect` — it reads the
        // manifest first — but the backends must be interchangeable at
        // the trait surface, not merely along the one path that happens
        // to check first.
        if Self::stored_manifest(&self.conn)?.is_none() {
            return Err(StoreError::Empty);
        }
        self.conn
            .execute_batch(
                "CREATE TEMP TABLE IF NOT EXISTS gen_targets (p INTEGER PRIMARY KEY);
                 DELETE FROM gen_targets;",
            )
            .map_err(sql_err)?;
        {
            let mut ins = self
                .conn
                .prepare("INSERT OR IGNORE INTO gen_targets (p) VALUES (?1)")
                .map_err(sql_err)?;
            for &t in targets {
                ins.execute(params![t as i64]).map_err(sql_err)?;
            }
        }
        let mut stmt = self
            .conn
            .prepare(
                "SELECT DISTINCT e.target FROM edge_pairs e
                 WHERE e.target IN (SELECT p FROM gen_targets)
                   AND e.page NOT IN (SELECT p FROM gen_targets)",
            )
            .map_err(sql_err)?;
        let rows = stmt
            .query_map([], |r| r.get::<_, i64>(0))
            .map_err(sql_err)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(page_col(r.map_err(sql_err)?)?);
        }
        self.conn
            .execute("DELETE FROM gen_targets", [])
            .map_err(sql_err)?;
        out.sort_unstable();
        Ok(out)
    }

    /// Region-bounded reachability for the generational pass: the
    /// recursive walk never leaves the candidate set, so its transfer
    /// is bounded by the mutated region, not the heap.
    fn reachable_within(
        &self,
        roots: &[u32],
        within: &[u32],
    ) -> Result<std::collections::BTreeSet<u32>, StoreError> {
        // Empty-store parity with the dense default (review wave 4,
        // GC-P3b) — see `externally_referenced` above.
        if Self::stored_manifest(&self.conn)?.is_none() {
            return Err(StoreError::Empty);
        }
        self.conn
            .execute_batch(
                "CREATE TEMP TABLE IF NOT EXISTS gen_within (p INTEGER PRIMARY KEY);
                 CREATE TEMP TABLE IF NOT EXISTS gen_roots (p INTEGER PRIMARY KEY);
                 DELETE FROM gen_within; DELETE FROM gen_roots;",
            )
            .map_err(sql_err)?;
        {
            let mut ins = self
                .conn
                .prepare("INSERT OR IGNORE INTO gen_within (p) VALUES (?1)")
                .map_err(sql_err)?;
            for &w in within {
                ins.execute(params![w as i64]).map_err(sql_err)?;
            }
            let mut ins = self
                .conn
                .prepare(
                    "INSERT OR IGNORE INTO gen_roots (p)
                     SELECT ?1 WHERE ?1 IN (SELECT p FROM gen_within)",
                )
                .map_err(sql_err)?;
            for &r in roots {
                ins.execute(params![r as i64]).map_err(sql_err)?;
            }
        }
        let mut stmt = self
            .conn
            .prepare(
                "WITH RECURSIVE reach(p) AS (
                   SELECT p FROM gen_roots
                   UNION
                   SELECT e.target FROM edge_pairs e JOIN reach ON e.page = reach.p
                   WHERE e.target IN (SELECT p FROM gen_within)
                 )
                 SELECT p FROM reach",
            )
            .map_err(sql_err)?;
        let rows = stmt
            .query_map([], |r| r.get::<_, i64>(0))
            .map_err(sql_err)?;
        let mut out = std::collections::BTreeSet::new();
        for r in rows {
            out.insert(page_col(r.map_err(sql_err)?)?);
        }
        self.conn
            .execute_batch("DELETE FROM gen_within; DELETE FROM gen_roots;")
            .map_err(sql_err)?;
        Ok(out)
    }

    /// `edge_pairs` is derived from `page_edges`: one row per distinct
    /// (target, page) edge, no more. Open trusts it while its marker names
    /// the committed epoch, so the full validator is where an index that
    /// commit-time maintenance got wrong, or an offline edit left stale,
    /// shows up.
    fn check_derived_indexes(&self) -> Result<(), StoreError> {
        const DISAGREES: StoreError = StoreError::Snapshot(SnapshotError::Corrupt(
            "sqlite: edge_pairs disagrees with page_edges",
        ));
        let mut expected: Vec<(i64, i64)> = self
            .page_edges()?
            .iter()
            .enumerate()
            .flat_map(|(page, targets)| targets.iter().map(move |&t| (i64::from(t), page as i64)))
            .collect();
        expected.sort_unstable();
        expected.dedup();
        // Both sides are sorted, so compare as the rows stream in and stop
        // at the first difference; a value no summary could hold (out of
        // range, or not an integer at all) is a difference like any other.
        let mut stmt = self
            .conn
            .prepare("SELECT target, page FROM edge_pairs ORDER BY target, page")
            .map_err(sql_err)?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, rusqlite::types::Value>(0)?,
                    r.get::<_, rusqlite::types::Value>(1)?,
                ))
            })
            .map_err(sql_err)?;
        let mut expected = expected.into_iter();
        for row in rows {
            let pair = match row.map_err(sql_err)? {
                (rusqlite::types::Value::Integer(t), rusqlite::types::Value::Integer(p)) => {
                    Some((t, p))
                }
                _ => None,
            };
            if pair.is_none() || pair != expected.next() {
                return Err(DISAGREES);
            }
        }
        if expected.next().is_some() {
            return Err(DISAGREES);
        }
        Ok(())
    }

    fn read_small_state(&self) -> Result<Vec<u8>, StoreError> {
        let manifest = Self::stored_manifest(&self.conn)?.ok_or(StoreError::Empty)?;
        if manifest.store_schema >= SECTIONED_SCHEMA {
            let frame = read_sectioned_state(&self.conn, manifest.store_schema, |id, bytes| {
                if self.trial_maps {
                    self.record_trial_access(trial_map::TrialReadAccess::SmallSection {
                        id,
                        bytes,
                    });
                }
            })?;
            if self.supports_array_owner_proof_publication() {
                let mut payloads = ironhorse_snapshot::store_sections::split_small_state(&frame)?;
                let arrays_id = SmallSection::Arrays.id() as usize;
                let arguments = ironhorse_snapshot::image::encode_arguments_array_rows(
                    payloads[arrays_id],
                    payloads[SmallSection::ArgumentsBrands.id() as usize],
                )?;
                let expected_hash = ironhorse_snapshot::store_sections::section_hash(
                    SmallSection::Arrays,
                    payloads[arrays_id],
                );
                if read_section_hashes(&self.conn)?[arrays_id] != expected_hash {
                    return Err(StoreError::Snapshot(SnapshotError::Corrupt(
                        "physical Arguments section digest disagrees with payload",
                    )));
                }
                if arguments != payloads[arrays_id] {
                    return Err(StoreError::Snapshot(SnapshotError::Corrupt(
                        "ordinary Array row in physical Arguments payload",
                    )));
                }
                let mut arrays = ironhorse_snapshot::image::decode_arrays(payloads[arrays_id])?;
                for header in self.indexed_array_headers()? {
                    arrays.push(ironhorse_snapshot::image::ArrayImage {
                        owner: header.owner,
                        length: header.length,
                        items: self.indexed_array_items(header.owner)?,
                    });
                }
                arrays.sort_unstable_by_key(|row| row.owner);
                if arrays.windows(2).any(|rows| rows[0].owner == rows[1].owner) {
                    return Err(StoreError::Snapshot(SnapshotError::Corrupt(
                        "duplicate Array export owner",
                    )));
                }
                let encoded = ironhorse_snapshot::image::encode_arrays(&arrays);
                payloads[arrays_id] = &encoded;
                return ironhorse_snapshot::store_sections::frame_small_state(&payloads);
            }
            return Ok(frame);
        }
        self.conn
            .query_row(
                "SELECT bytes FROM small_state WHERE name = ?1",
                params![SMALL_NAME],
                |row| row.get(0),
            )
            .optional()
            .map_err(sql_err)?
            .ok_or(StoreError::Io(
                "sqlite: committed store has no small-state row".to_string(),
            ))
    }

    fn read_indexed_attach_state(
        &self,
        manifest: &StoreManifest,
    ) -> Result<
        (
            Vec<u8>,
            Option<ironhorse_snapshot::store::ColdArrayMetadata>,
        ),
        StoreError,
    > {
        if !self.supports_array_owner_proof_publication() {
            return Ok((self.read_small_state()?, None));
        }
        let metadata =
            array_owner_proof::read_attachment(&self.conn, manifest, &self.trial_counts)?;
        let frame = read_sectioned_state(&self.conn, manifest.store_schema, |id, bytes| {
            if id == SmallSection::Arrays.id() {
                let mut counts = self.trial_counts.get();
                counts.array.proof_summary_bytes += bytes as u64;
                self.trial_counts.set(counts);
            } else {
                self.record_trial_access(trial_map::TrialReadAccess::SmallSection { id, bytes });
            }
        })?;
        Ok((frame, Some(metadata)))
    }

    fn small_section_hashes(&self) -> Result<[[u8; 32]; SMALL_SECTION_COUNT], StoreError> {
        let manifest = Self::stored_manifest(&self.conn)?.ok_or(StoreError::Empty)?;
        // The inventory is this build's roster; a store at an older schema
        // frames fewer sections, and only the migration ladder reads it.
        if manifest.store_schema < WEAK_SECTIONS_SCHEMA {
            return Err(StoreError::NeedsMigration {
                found: manifest.store_schema,
            });
        }
        read_section_hashes(&self.conn)
    }

    fn read_slot_page(&self, page: u32) -> Result<Vec<u8>, StoreError> {
        // Empty-store gate for point-read parity: all three backends
        // report `Empty` for a store with no committed epoch, and
        // `MissingRow` only for a committed store lacking the row
        // (the review's parity table).
        if Self::stored_manifest(&self.conn)?.is_none() {
            return Err(StoreError::Empty);
        }
        self.conn
            .query_row(
                "SELECT bytes FROM slot_pages WHERE page = ?1",
                params![page as i64],
                |row| row.get(0),
            )
            .optional()
            .map_err(sql_err)?
            .ok_or(StoreError::MissingRow("slot page", page))
            .inspect(|bytes: &Vec<u8>| {
                if self.trial_maps {
                    self.record_trial_access(trial_map::TrialReadAccess::SlotPage {
                        page,
                        bytes: bytes.len(),
                    });
                }
            })
    }

    fn read_chunk_extent(&self, ext: u32) -> Result<Vec<u8>, StoreError> {
        if Self::stored_manifest(&self.conn)?.is_none() {
            return Err(StoreError::Empty);
        }
        self.conn
            .query_row(
                "SELECT bytes FROM chunk_exts WHERE ext = ?1",
                params![ext as i64],
                |row| row.get(0),
            )
            .optional()
            .map_err(sql_err)?
            .ok_or(StoreError::MissingRow("chunk extent", ext))
            .inspect(|bytes: &Vec<u8>| {
                if self.trial_maps {
                    self.record_trial_access(trial_map::TrialReadAccess::ChunkExtent {
                        extent: ext,
                        bytes: bytes.len(),
                    });
                }
            })
    }

    fn inventory(&self) -> Result<(Vec<usize>, Vec<usize>), StoreError> {
        // Metadata-only: `length(bytes)` never materializes the BLOBs,
        // so the metadata-scale validator reads no row contents.
        let _ = self.manifest()?;
        // Built from the rows actually present (ORDER BY page), never
        // pre-sized from the manifest's geometry — a garbled slot_count
        // must fail validation, not force an allocation (the
        // malformed-count discipline). Contiguity is enforced here; the
        // count-vs-geometry comparison is validate_store's.
        let mut pages: Vec<usize> = Vec::new();
        let mut stmt = self
            .conn
            .prepare("SELECT page, length(bytes) FROM slot_pages ORDER BY page")
            .map_err(sql_err)?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))
            .map_err(sql_err)?;
        for row in rows {
            let (page, len) = row.map_err(sql_err)?;
            let page = row_key(page, "sqlite: slot page key out of range")?;
            if page as usize != pages.len() {
                return Err(StoreError::MissingRow("slot page", pages.len() as u32));
            }
            pages.push(len as usize);
        }

        let mut exts: Vec<usize> = Vec::new();
        let mut stmt = self
            .conn
            .prepare("SELECT ext, length(bytes) FROM chunk_exts ORDER BY ext")
            .map_err(sql_err)?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))
            .map_err(sql_err)?;
        for row in rows {
            let (ext, len) = row.map_err(sql_err)?;
            let ext = row_key(ext, "sqlite: chunk extent key out of range")?;
            if ext as usize != exts.len() {
                return Err(StoreError::MissingRow("chunk extent", exts.len() as u32));
            }
            exts.push(len as usize);
        }
        Ok((pages, exts))
    }

    fn page_edges(&self) -> Result<Vec<Vec<u32>>, StoreError> {
        let Some(m) = Self::stored_manifest(&self.conn)? else {
            return Err(StoreError::Empty);
        };
        let mut stmt = self
            .conn
            .prepare("SELECT page, targets FROM page_edges ORDER BY page")
            .map_err(sql_err)?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Vec<u8>>(1)?)))
            .map_err(sql_err)?;
        let mut out: Vec<Vec<u32>> = Vec::new();
        for row in rows {
            let (page, blob) = row.map_err(sql_err)?;
            let page = row_key(page, "sqlite: page edges key out of range")?;
            if page as usize != out.len() {
                return Err(StoreError::MissingRow("page edges", out.len() as u32));
            }
            if blob.len() % 4 != 0 {
                return Err(StoreError::Io("sqlite: malformed page edges".to_string()));
            }
            out.push(
                blob.chunks_exact(4)
                    .map(|c| u32::from_be_bytes(c.try_into().unwrap()))
                    .collect(),
            );
        }
        // Contiguity above rules out interior gaps; this rules out a
        // truncated TAIL — the case the review showed reads as "no
        // outgoing edges" and turns the partial collector maximal.
        let expected = slot_page_count(m.slot_count);
        if out.len() != expected as usize {
            return Err(StoreError::SummaryCount {
                expected,
                found: out.len() as u32,
            });
        }
        Ok(out)
    }

    fn read_free_seg(&self, seg: u32) -> Result<Vec<u8>, StoreError> {
        if Self::stored_manifest(&self.conn)?.is_none() {
            return Err(StoreError::Empty);
        }
        self.conn
            .query_row(
                "SELECT bytes FROM free_segs WHERE seg = ?1",
                params![seg as i64],
                |row| row.get(0),
            )
            .optional()
            .map_err(sql_err)?
            .ok_or(StoreError::MissingRow("free segment", seg))
            .inspect(|bytes: &Vec<u8>| {
                if self.trial_maps {
                    self.record_trial_access(trial_map::TrialReadAccess::FreeSegment {
                        segment: seg,
                        bytes: bytes.len(),
                    });
                }
            })
    }

    fn read_free_seg_exact(&self, seg: u32, expected: usize) -> Result<Vec<u8>, StoreError> {
        // The caller already checked the pinned manifest. Keep the length
        // projection separate from the payload so a damaged row never
        // copies an unexpected number of bytes into a Rust Vec.
        let (found, bytes): (usize, Option<Vec<u8>>) = self
            .conn
            .query_row(
                "SELECT length(bytes), CASE WHEN length(bytes) = ?2 THEN bytes END
                 FROM free_segs WHERE seg = ?1",
                params![seg, expected],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .map_err(sql_err)?
            .ok_or(StoreError::MissingRow("free segment", seg))?;
        let bytes = bytes.ok_or(StoreError::RowLength {
            kind: "free segment",
            index: seg,
            expected,
            found,
        })?;
        if self.trial_maps {
            self.record_trial_access(trial_map::TrialReadAccess::FreeSegment {
                segment: seg,
                bytes: bytes.len(),
            });
        }
        Ok(bytes)
    }

    fn commit_verified(
        &mut self,
        verify: &mut ironhorse_snapshot::store::CommitVerifier<'_>,
    ) -> Result<(), StoreError> {
        self.commit_checkpoint(verify, None)
    }

    fn commit_publication_verified(
        &mut self,
        publication: &PublicationCommit<'_>,
        verify: &mut ironhorse_snapshot::store::CommitVerifier<'_>,
    ) -> Result<(), StoreError> {
        self.commit_checkpoint(verify, Some(publication))
    }

    fn is_publication_store(&self) -> Result<bool, StoreError> {
        Ok(self.publication_profile.is_some())
    }

    fn read_publication_metadata(
        &self,
        profile: PublicationProfile,
    ) -> Result<PublicationMetadata, StoreError> {
        self.check_publication_mode(profile)?;
        let read = self.conn.unchecked_transaction().map_err(sql_err)?;
        if let Some(format) = self.indexed_format {
            let manifest = Self::stored_manifest(&read)?.ok_or(StoreError::Empty)?;
            let metadata = Self::read_indexed_metadata_at(&read, &manifest, profile)?;
            let refresh = format.supports_mutable_maps()
                && (self.mutable_epoch.get() != manifest.epoch
                    || self.trial_slot_count.get() != manifest.slot_count);
            if refresh {
                Self::check_indexed_envelope(&manifest, profile, format)?;
                Self::check_indexed_generation(&read, &manifest)?;
            }
            read.commit().map_err(sql_err)?;
            if refresh {
                // A lost commit reply can leave the in-memory geometry behind.
                // The manifest paired with this proof is authoritative.
                self.mutable_epoch.set(manifest.epoch);
                self.trial_slot_count.set(manifest.slot_count);
            }
            Ok(metadata)
        } else {
            let metadata = publication::read_current_metadata(&read, profile)?;
            read.commit().map_err(sql_err)?;
            Ok(metadata)
        }
    }

    fn read_publication(
        &self,
        profile: PublicationProfile,
    ) -> Result<PublicationSnapshot, StoreError> {
        self.check_publication_mode(profile)?;
        let read = self.conn.unchecked_transaction().map_err(sql_err)?;
        let snapshot = publication::read_snapshot(&read, profile)?;
        read.commit().map_err(sql_err)?;
        Ok(snapshot)
    }

    fn read_publication_batch(
        &self,
        profile: PublicationProfile,
        head: PublicationHead,
    ) -> Result<Option<PendingBatch>, StoreError> {
        if self.indexed_publication().is_some() {
            self.read_indexed_publication_batch(profile, head)
        } else {
            Ok(self
                .read_publication(profile)?
                .pending
                .into_iter()
                .find(|batch| batch.proof.committed == head))
        }
    }

    fn dispose_publication(
        &mut self,
        profile: PublicationProfile,
        expected: PublicationHead,
        batch: PublicationHead,
        transaction: &[u8],
    ) -> Result<(), StoreError> {
        self.check_publication_mode(profile)?;
        let indexed = self.indexed_publication().is_some();
        if indexed {
            Self::check_indexed_transaction(transaction)?;
        }
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(sql_err)?;
        let result = (|| {
            let manifest = Self::stored_manifest(&tx)?.ok_or(StoreError::Empty)?;
            let metadata = if indexed {
                Self::read_indexed_metadata_at(&tx, &manifest, profile)?
            } else {
                publication::read_metadata(&tx)?.ok_or(StoreError::Unsupported(
                    "legacy store has no native publication state",
                ))?
            };
            metadata.check_checkpoint(manifest.token, manifest.cranks)?;
            let next = metadata.dispose(profile, expected, batch, transaction)?;
            if indexed {
                publication::delete_indexed_batch(&tx, batch)?;
            } else {
                publication::delete_batch(&tx, batch)?;
            }
            publication::write_metadata(&tx, &next)?;
            Ok(())
        })();
        finish_publication_transaction(tx, result)
    }
}

impl SqliteHeapStore {
    /// Read one pending batch by exact commit identity without walking the backlog.
    pub fn read_indexed_publication_batch(
        &self,
        profile: PublicationProfile,
        head: PublicationHead,
    ) -> Result<Option<PendingBatch>, StoreError> {
        if self.indexed_publication() != Some(profile) {
            return Err(StoreError::Unsupported(
                "incompatible indexed publication open mode",
            ));
        }
        let read = self.conn.unchecked_transaction().map_err(sql_err)?;
        let manifest = Self::stored_manifest(&read)?.ok_or(StoreError::Empty)?;
        let metadata = Self::read_indexed_metadata_at(&read, &manifest, profile)?;
        if head.revision > metadata.head.revision {
            return Err(StoreError::Unsupported(
                "indexed publication batch is ahead of the head",
            ));
        }
        let batch = publication::read_batch(&read, head)?;
        if let (Some(pending), Some(proof)) = (&batch, metadata.last_proof) {
            if proof.committed.revision == head.revision && pending.proof != proof {
                return Err(StoreError::Unsupported(
                    "indexed publication batch disagrees with latest proof",
                ));
            }
        }
        read.commit().map_err(sql_err)?;
        Ok(batch)
    }

    fn read_indexed_metadata_at(
        conn: &Connection,
        manifest: &StoreManifest,
        profile: PublicationProfile,
    ) -> Result<PublicationMetadata, StoreError> {
        let metadata = publication::read_indexed_metadata(conn)?.ok_or(StoreError::Unsupported(
            "missing indexed publication metadata",
        ))?;
        metadata.check_profile(profile)?;
        metadata.check_checkpoint(manifest.token, manifest.cranks)?;
        Self::check_indexed_transaction(&metadata.transaction)?;

        let checkpoints = manifest
            .epoch
            .checked_sub(1)
            .ok_or(StoreError::Unsupported("indexed publication epoch is zero"))?;
        let bad_head = StoreError::Unsupported("indexed publication proof/head mismatch");
        if checkpoints > metadata.frontier || (checkpoints == 0) != (metadata.frontier == 0) {
            return Err(bad_head);
        }
        let Some(publication) = metadata.last_proof else {
            return Ok(metadata);
        };
        let revision = publication.committed.revision;
        if revision < checkpoints {
            return Err(bad_head);
        }
        if let Some(disposition) = metadata.last_disposition {
            if disposition.committed.revision == revision {
                return Err(bad_head);
            }
            if disposition.committed.revision > revision {
                if disposition.committed != metadata.head {
                    return Err(bad_head);
                }
                let state = PublicationSnapshot {
                    metadata,
                    pending: Vec::new(),
                };
                return if state.reconcile_disposition(
                    disposition.expected,
                    disposition.batch,
                    &state.transaction,
                    false,
                ) == Reconciliation::Committed
                {
                    Ok(state.metadata)
                } else {
                    Err(bad_head)
                };
            }
        }
        if publication.committed != metadata.head {
            return Err(bad_head);
        }
        Ok(metadata)
    }

    fn check_indexed_transaction(transaction: &[u8]) -> Result<(), StoreError> {
        if transaction.len() > INDEXED_PUBLICATION_MAX_TRANSACTION_BYTES {
            return Err(StoreError::Unsupported(
                "indexed publication transaction limit",
            ));
        }
        Ok(())
    }

    fn check_publication_mode(&self, profile: PublicationProfile) -> Result<(), StoreError> {
        if self.publication_profile != Some(profile) {
            return Err(StoreError::Unsupported(
                "incompatible native publication open mode",
            ));
        }
        Ok(())
    }

    fn commit_checkpoint(
        &mut self,
        verify: &mut ironhorse_snapshot::store::CommitVerifier<'_>,
        publication: Option<&PublicationCommit<'_>>,
    ) -> Result<(), StoreError> {
        match publication {
            Some(PublicationCommit::Bootstrap { profile, .. }) => {
                self.check_publication_mode(*profile)?
            }
            Some(PublicationCommit::Publish(request)) => {
                self.check_publication_mode(request.profile)?
            }
            None if self.publication_profile.is_some() => {
                return Err(StoreError::Unsupported(
                    "legacy commit to a native publication store",
                ));
            }
            None => {}
        }
        let indexed_profile = self.indexed_publication();
        if indexed_profile.is_some() {
            match publication {
                Some(PublicationCommit::Bootstrap { transaction, .. }) => {
                    Self::check_indexed_transaction(transaction)?;
                }
                Some(PublicationCommit::Publish(request)) => {
                    Self::check_indexed_transaction(&request.transaction)?;
                    publication::check_indexed_outbox(&request.effects)?;
                }
                None => {}
            }
        }
        let indexed_bootstrap = indexed_profile.is_some()
            && matches!(publication, Some(PublicationCommit::Bootstrap { .. }));
        let mutable = self.supports_mutable_publication();
        let reference = self.supports_reference_publication();
        let collection = self.supports_collection_publication();
        let array_index = self.supports_array_publication();
        let array_proof = self.supports_array_owner_proof_publication();
        let diagnostics = trial_map::TrialDiagnostics {
            counts: &self.trial_counts,
            accesses: &self.trial_accesses,
        };
        // IMMEDIATE: take the writer lock up front so a concurrent
        // commit serializes under busy_timeout instead of surfacing
        // SQLITE_BUSY_SNAPSHOT on the mid-transaction read-to-write
        // upgrade (the collaborator review's finding). rusqlite rolls
        // the transaction back on any early return.
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(sql_err)?;
        let mut next_trial_slot_count = self.trial_slot_count.get();
        let mut next_mutable_epoch = self.mutable_epoch.get();
        let result = (|| {
            let reserved = indexed_bootstrap && self.trial_slot_count.get() == 0;
            let stored = if reserved {
                let empty: bool = tx
                    .query_row(
                        "SELECT NOT EXISTS (SELECT 1 FROM sqlite_schema)",
                        [],
                        |row| row.get(0),
                    )
                    .map_err(sql_err)?;
                let app_id: i32 = tx
                    .query_row("PRAGMA application_id", [], |row| row.get(0))
                    .map_err(sql_err)?;
                if !empty || app_id != 0 {
                    return Err(StoreError::Unsupported(
                        "indexed bootstrap requires a reserved empty file",
                    ));
                }
                None
            } else {
                Self::stored_manifest(&tx)?
            };
            let admitted = verify(stored.as_ref())?;
            let (updates, retired) = admitted.trial_map_changes();
            let indexed_slots = admitted.indexed_slot_changes();
            let patched_slot_pages = admitted.indexed_slot_page_patches();
            let mutable_seed = admitted.mutable_map_seed();
            let mutable_changes = admitted.mutable_map_changes();
            let mutable_retired = admitted.mutable_map_retirement();
            let empty_chunk_free_list = admitted.has_no_reusable_chunks();
            let array_projection = admitted.array_projection();
            let batch = admitted.batch();
            if mutable {
                next_mutable_epoch = batch.manifest.epoch;
            }
            if let (Some(profile), Some(format)) = (indexed_profile, self.indexed_format) {
                Self::check_indexed_envelope(&batch.manifest, profile, format)?;
            }
            if (mutable
                && (!updates.is_empty()
                    || !retired.is_empty()
                    || mutable_seed.is_some() != indexed_bootstrap))
                || (!mutable && (mutable_seed.is_some() || !mutable_changes.is_empty()))
                || (indexed_bootstrap && !mutable_changes.is_empty())
                || (mutable_retired.is_some()
                    && (!collection || !mutable_changes.is_empty() || indexed_bootstrap))
            {
                return Err(StoreError::Unsupported("mixed native Map write set"));
            }
            let plan = if let Some(publication) = publication {
                let metadata = if reserved {
                    None
                } else if let (Some(profile), Some(manifest)) = (indexed_profile, stored.as_ref()) {
                    Some(Self::read_indexed_metadata_at(&tx, manifest, profile)?)
                } else {
                    publication::read_metadata(&tx)?
                };
                match (publication, stored.as_ref()) {
                    (PublicationCommit::Bootstrap { .. }, Some(manifest)) => {
                        return Err(StoreError::NotEmpty {
                            epoch: manifest.epoch,
                        });
                    }
                    (PublicationCommit::Publish(request), Some(manifest)) => {
                        if let Some(metadata) = &metadata {
                            metadata.check_checkpoint(manifest.token, manifest.cranks)?;
                        }
                        let pending = if indexed_profile.is_some() {
                            publication::indexed_marker_pending(&tx, &request.id)?
                        } else {
                            publication::marker_pending(&tx, &request.id)?
                        };
                        if pending {
                            return Err(StoreError::Unsupported(
                                "reuse of a native publication marker",
                            ));
                        }
                    }
                    _ => {}
                }
                Some(publication.plan(metadata.as_ref(), &batch.manifest)?)
            } else {
                None
            };
            if indexed_bootstrap {
                if let Some(manifest) = &stored {
                    return Err(StoreError::NotEmpty {
                        epoch: manifest.epoch,
                    });
                }
                Self::create_heap_layout(&tx)?;
                if mutable_seed.is_some() {
                    trial_map::create_projection_layout(&tx)?;
                    mutable_map::create_layout(&tx, collection)?;
                } else {
                    trial_map::create_layout(&tx)?;
                }
                publication::create_marker_index(&tx)?;
                trial_map::seed_slot_pages(&tx, &batch.slot_pages)?;
                trial_map::sync_free_slots(
                    &tx,
                    &batch.free_segs,
                    0,
                    batch.manifest.free_len,
                    batch.manifest.slot_count,
                    &self.trial_counts,
                )?;
                if let Some(seed) = mutable_seed {
                    mutable_map::seed(&tx, seed, batch.manifest.slot_count, reference)?;
                }
                next_trial_slot_count = batch.manifest.slot_count;
            } else if self.trial_maps {
                let signature = match (indexed_profile, self.indexed_format) {
                    (Some(profile), Some(format)) => format.signature(profile),
                    _ => trial_map::trial_signature(),
                };
                ironhorse_snapshot::store::check_open_gates(&batch.manifest, &signature)?;
                let indexed_slots = indexed_slots.ok_or(StoreError::Unsupported(
                    "native Map fixture requires an attached indexed checkpoint",
                ))?;
                let mut counts = self.trial_counts.get();
                counts.slot_record_update_attempts += indexed_slots.len() as u64;
                self.trial_counts.set(counts);
                trial_map::record_write_attempt(&self.trial_counts, updates, retired);
                if !retired.is_empty() {
                    trial_map::retire(&tx, retired)?;
                }
                if !updates.is_empty() {
                    trial_map::update(&tx, updates)?;
                }
                if let Some(header) = mutable_retired {
                    // The rest of the group can have allocated an ordinary
                    // object in the reclaimed slot. Remove the old binding
                    // before storing the candidate records for that slot.
                    let base = stored.as_ref().ok_or(StoreError::Empty)?;
                    mutable_map::retire(&tx, base, header, diagnostics)?;
                }
                trial_map::sync_slot_records(
                    &tx,
                    indexed_slots,
                    stored.as_ref().map_or(0, |manifest| manifest.slot_count),
                    batch.manifest.slot_count,
                )?;
                trial_map::sync_free_slots(
                    &tx,
                    &batch.free_segs,
                    stored.as_ref().map_or(0, |manifest| manifest.free_len),
                    batch.manifest.free_len,
                    batch.manifest.slot_count,
                    &self.trial_counts,
                )?;
                if mutable && mutable_retired.is_none() {
                    let base = stored.as_ref().ok_or(StoreError::Empty)?;
                    mutable_map::update(
                        &tx,
                        base,
                        &batch.manifest,
                        mutable_changes,
                        reference,
                        collection,
                        diagnostics,
                    )?;
                }
                next_trial_slot_count = batch.manifest.slot_count;
            } else if indexed_slots.is_some() || !updates.is_empty() || !retired.is_empty() {
                return Err(StoreError::Unsupported(
                    "indexed Map changes on legacy store",
                ));
            }
            if !patched_slot_pages.is_empty() {
                trial_map::patch_slot_pages(
                    &tx,
                    patched_slot_pages,
                    indexed_slots.expect("verified patches carry slot records"),
                    stored.as_ref().ok_or(StoreError::Empty)?.slot_count,
                    batch.manifest.slot_count,
                    diagnostics,
                )?;
            }
            let pages = slot_page_count(batch.manifest.slot_count);
            let exts = chunk_extent_count(batch.manifest.chunk_len);

            let mut upsert_page = tx
                .prepare(
                    "INSERT INTO slot_pages (page, bytes) VALUES (?1, ?2)
                     ON CONFLICT(page) DO UPDATE SET bytes = excluded.bytes",
                )
                .map_err(sql_err)?;
            for (page, bytes) in &batch.slot_pages {
                upsert_page
                    .execute(params![*page as i64, bytes])
                    .map_err(sql_err)?;
            }
            let mut upsert_ext = tx
                .prepare(
                    "INSERT INTO chunk_exts (ext, bytes) VALUES (?1, ?2)
                     ON CONFLICT(ext) DO UPDATE SET bytes = excluded.bytes",
                )
                .map_err(sql_err)?;
            for (ext, bytes) in &batch.chunk_extents {
                upsert_ext
                    .execute(params![*ext as i64, bytes])
                    .map_err(sql_err)?;
            }

            // Drop rows beyond the new geometry (the commit contract:
            // a shrink across a GC compaction must not leave stale
            // extents for a later, larger geometry to resurrect).
            tx.execute(
                "DELETE FROM slot_pages WHERE page >= ?1",
                params![pages as i64],
            )
            .map_err(sql_err)?;
            tx.execute(
                "DELETE FROM chunk_exts WHERE ext >= ?1",
                params![exts as i64],
            )
            .map_err(sql_err)?;

            {
                let n_frees = free_seg_count(batch.manifest.free_len);
                let mut upsert_seg = tx
                    .prepare(
                        "INSERT INTO free_segs (seg, bytes) VALUES (?1, ?2)
                         ON CONFLICT(seg) DO UPDATE SET bytes = excluded.bytes",
                    )
                    .map_err(sql_err)?;
                for (seg, bytes) in &batch.free_segs {
                    upsert_seg
                        .execute(params![*seg as i64, bytes])
                        .map_err(sql_err)?;
                }
                drop(upsert_seg);
                tx.execute(
                    "DELETE FROM free_segs WHERE seg >= ?1",
                    params![n_frees as i64],
                )
                .map_err(sql_err)?;
            }

            // Page-edge summaries (phase 6): upsert the dirty pages'
            // summaries, drop those beyond the new geometry. Grown
            // pages are necessarily dirty, so every page in range has
            // a row by induction. The normalized `edge_pairs` twin
            // (phase 10) is maintained in the SAME transaction from
            // the same batch rows, so the derived index can never
            // drift from its source across a commit.
            {
                let mut upsert = tx
                    .prepare(
                        "INSERT INTO page_edges (page, targets) VALUES (?1, ?2)
                         ON CONFLICT(page) DO UPDATE SET targets = excluded.targets",
                    )
                    .map_err(sql_err)?;
                let mut clear_pairs = tx
                    .prepare("DELETE FROM edge_pairs WHERE page = ?1")
                    .map_err(sql_err)?;
                let mut insert_pair = tx
                    .prepare("INSERT OR REPLACE INTO edge_pairs (target, page) VALUES (?1, ?2)")
                    .map_err(sql_err)?;
                for (page, targets) in &batch.page_edges {
                    let mut blob = Vec::with_capacity(targets.len() * 4);
                    for t in targets {
                        blob.extend_from_slice(&t.to_be_bytes());
                    }
                    upsert
                        .execute(params![*page as i64, blob])
                        .map_err(sql_err)?;
                    clear_pairs
                        .execute(params![*page as i64])
                        .map_err(sql_err)?;
                    for t in targets {
                        insert_pair
                            .execute(params![*t as i64, *page as i64])
                            .map_err(sql_err)?;
                    }
                }
                drop(upsert);
                drop(clear_pairs);
                drop(insert_pair);
                tx.execute(
                    "DELETE FROM page_edges WHERE page >= ?1",
                    params![pages as i64],
                )
                .map_err(sql_err)?;
                // Mirror the page_edges normalization VERBATIM: pairs
                // are dropped exactly when their page's row is dropped.
                // (An earlier `OR target >= ?1` disjunct implemented a
                // different normalization than the open-time rebuild —
                // dead code on honest histories, and on a crafted
                // shrink it manufactured a commit/rebuild oscillation;
                // the review killed it.)
                tx.execute(
                    "DELETE FROM edge_pairs WHERE page >= ?1",
                    params![pages as i64],
                )
                .map_err(sql_err)?;
                // The pairs now mirror this batch's summaries: record
                // that for the epoch this transaction commits, so the
                // next open trusts the index instead of rebuilding it.
                write_edge_pairs_epoch(&tx, batch.manifest.epoch)?;
            }

            if let Some(previous) = stored.as_ref() {
                let updates = ironhorse_snapshot::store_sections::batch_updates(batch)?;
                if array_index {
                    array_projection::update(
                        &tx,
                        diagnostics,
                        &updates,
                        array_projection.as_ref(),
                        array_proof,
                        previous,
                        &batch.manifest,
                    )?;
                }
                write_section_updates(&tx, &updates)?;
            } else {
                // Initial sparse writes require all sections, so framing here is
                // bounded by the initial full snapshot, never a warmed checkpoint.
                let mut small = ironhorse_snapshot::store_sections::merge_framed(None, batch)?;
                if indexed_bootstrap && !mutable {
                    let mut state = ironhorse_snapshot::SmallState::decode(&small)?;
                    trial_map::seed_maps(&tx, &mut state)?;
                    small = state.encode();
                }
                if array_index {
                    if let Some(arguments) = array_projection::bootstrap(
                        &tx,
                        &self.trial_counts,
                        &small,
                        array_proof,
                        &batch.manifest,
                    )? {
                        let mut sections =
                            ironhorse_snapshot::store_sections::split_small_state(&small)?;
                        sections[SmallSection::Arrays.id() as usize] = &arguments;
                        small = ironhorse_snapshot::store_sections::frame_small_state(&sections)?;
                    }
                }
                write_small_state(&tx, batch.manifest.store_schema, &small)?;
            }
            tx.execute(
                "INSERT INTO meta (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![META_MANIFEST, batch.manifest.encode()],
            )
            .map_err(sql_err)?;
            if let Some((metadata, pending)) = plan {
                if let Some(batch) = &pending {
                    publication::write_batch(&tx, batch)?;
                }
                publication::write_metadata(&tx, &metadata)?;
            }
            if let Some(format) = self.indexed_format {
                if format == IndexedFormat::AllocatorCollection {
                    // An older writer may leave a marker for a previous generation.
                    // Only verified bootstrap, or a verified predecessor followed by
                    // this transaction's packed and membership updates, proves the new order.
                    let qualified = match stored.as_ref() {
                        Some(old) => free_inventory_current(&tx, old)?,
                        None => indexed_bootstrap,
                    };
                    if qualified {
                        if stored
                            .as_ref()
                            .is_some_and(|m| m.slot_count > batch.manifest.slot_count)
                        {
                            let outside: bool = tx.query_row(
                                "SELECT EXISTS (SELECT 1 FROM trial_free_slot WHERE slot >= ?1)",
                                [batch.manifest.slot_count], |row| row.get(0),
                            ).map_err(sql_err)?;
                            if outside {
                                return Err(StoreError::Unsupported(
                                    "free slot outside reduced arena",
                                ));
                            }
                        }
                        tx.execute(
                            "INSERT INTO meta (key, value) VALUES (?1, ?2)
                             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                            params![
                                ORDERED_FREE_INVENTORY,
                                &free_inventory_generation(&batch.manifest)[..]
                            ],
                        )
                        .map_err(sql_err)?;
                    }
                }
                if empty_chunk_free_list {
                    tx.execute(
                        "INSERT INTO meta (key, value) VALUES (?1, ?2)
                         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                        params![
                            EMPTY_CHUNK_FREE_LIST,
                            &chunk_free_list_generation(&batch.manifest)[..]
                        ],
                    )
                    .map_err(sql_err)?;
                } else {
                    tx.execute("DELETE FROM meta WHERE key = ?1", [EMPTY_CHUNK_FREE_LIST])
                        .map_err(sql_err)?;
                }
                Self::check_indexed_layout(&tx, format)?;
                let generation = indexed_publication_generation(&batch.manifest);
                tx.execute(
                    "INSERT INTO meta (key, value) VALUES (?1, ?2)
                     ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    params![INDEXED_PUBLICATION_GENERATION, &generation[..]],
                )
                .map_err(sql_err)?;
            }
            if indexed_bootstrap {
                let format = self.indexed_format.expect("indexed bootstrap format");
                tx.pragma_update(None, "application_id", format.application_id())
                    .map_err(sql_err)?;
            }
            Ok(())
        })();
        if publication.is_some() {
            let finished = finish_publication_transaction(tx, result);
            if finished.is_ok() {
                self.trial_slot_count.set(next_trial_slot_count);
                self.mutable_epoch.set(next_mutable_epoch);
            } else if self.indexed_format == Some(IndexedFormat::Original)
                && matches!(finished, Err(StoreError::PublicationUncertain(_)))
            {
                // Preserve the historical geometry refresh on a lost reply.
                // Mutable Map histories refresh when reconciliation validates the durable head.
                if let Ok(Some(manifest)) = Self::stored_manifest(&self.conn) {
                    self.trial_slot_count.set(manifest.slot_count);
                }
            }
            finished
        } else {
            result?;
            tx.commit().map_err(sql_err)?;
            self.trial_slot_count.set(next_trial_slot_count);
            Ok(())
        }
    }
}

fn finish_publication_transaction(
    tx: rusqlite::Transaction<'_>,
    writes: Result<(), StoreError>,
) -> Result<(), StoreError> {
    #[cfg(any(test, feature = "publication-test-hooks"))]
    let writes = writes.and_then(|()| publication::notify_fault(false));
    if let Err(error) = writes {
        tx.rollback().map_err(|rollback| {
            StoreError::PublicationUncertain(format!("{error}; rollback: {rollback}"))
        })?;
        return Err(error);
    }
    tx.commit()
        .map_err(|error| StoreError::PublicationUncertain(error.to_string()))?;
    #[cfg(any(test, feature = "publication-test-hooks"))]
    publication::notify_fault(true)
        .map_err(|error| StoreError::PublicationUncertain(error.to_string()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ironhorse_snapshot::machine::{
        begin_store_session, checkpoint_to_store, resume_from_store, MachineSnapshot,
    };
    use ironhorse_snapshot::store::HeapStoreCommit;
    use ironhorse_snapshot::store::{
        export_to_container, image_to_batch, image_to_batch_unchecked, import_from_container,
        store_to_image, validate_store, CommitToken, STORE_SCHEMA_VERSION,
    };
    use ironhorse_snapshot::{Signature, SnapshotError};
    use ironhorse_vm::Interp;
    use std::path::PathBuf;

    fn sig() -> Signature {
        Signature::new("ironhorse-worker-v1")
    }

    #[test]
    fn sparse_checkpoints_write_only_changes_and_retry_from_persisted_sections() {
        use ironhorse_snapshot::store_sections::SmallSection;
        let mut machine = Interp::new();
        let (code, names) =
            ironhorse_compile::compile_atoms("var a = []; for(var i=0;i<10000;i++) a[i]=i; 0")
                .unwrap();
        machine.link_intrinsics(&ironhorse_vm::parse_symbols(&names));
        assert!(machine.run(&code).completed);
        let mut store = SqliteHeapStore::open_in_memory().unwrap();
        let mut session = begin_store_session(machine, &sig(), &mut store)
            .map_err(|(_, e)| e)
            .unwrap();
        store
            .conn
            .execute_batch(
                "CREATE TEMP TABLE section_writes (id INTEGER, size INTEGER);
             CREATE TEMP TRIGGER count_sections AFTER UPDATE ON main.small_sections
             BEGIN INSERT INTO section_writes VALUES (NEW.id, length(NEW.bytes)); END;",
            )
            .unwrap();
        let (hot, _) = ironhorse_compile::compile_atoms("1 + 1").unwrap();
        for cold in [false, true] {
            store
                .conn
                .execute("DELETE FROM section_writes", [])
                .unwrap();
            if cold {
                // A resumed session reads the stored section digests.
                session = resume_from_store(&store, &sig()).unwrap();
            }
            assert!(session.machine_mut().run(&hot).completed);
            checkpoint_to_store(&mut session, &sig(), &mut store).unwrap();
            let writes: Vec<i64> = store
                .conn
                .prepare("SELECT id FROM section_writes ORDER BY id")
                .unwrap()
                .query_map([], |r| r.get(0))
                .unwrap()
                .map(Result::unwrap)
                .collect();
            assert_eq!(writes, vec![SmallSection::Meter.id() as i64]);
            assert_eq!(
                store_to_image(&store).unwrap(),
                session
                    .machine()
                    .snapshot_image(&sig())
                    .unwrap()
                    .into_image()
            );
        }
        let before = store.manifest().unwrap();
        let before_small = store.read_small_state().unwrap();
        let (change, names) = ironhorse_compile::compile_atoms("var a; a[0] = 42").unwrap();
        let change = session
            .machine_mut()
            .relink_crank(&change, &ironhorse_vm::parse_symbols(&names))
            .unwrap();
        assert!(session.machine_mut().run(&change).completed);
        store
            .conn
            .execute_batch(
                "CREATE TEMP TRIGGER abort_array_section BEFORE UPDATE ON small_sections
             WHEN NEW.id = 6 BEGIN SELECT RAISE(ABORT, 'array write failure'); END;",
            )
            .unwrap();
        assert!(
            matches!(checkpoint_to_store(&mut session, &sig(), &mut store), Err(StoreError::Io(msg))
            if msg.contains("array write failure"))
        );
        assert_eq!(store.manifest().unwrap(), before);
        assert_eq!(store.read_small_state().unwrap(), before_small);
        store
            .conn
            .execute_batch("DROP TRIGGER abort_array_section")
            .unwrap();
        checkpoint_to_store(&mut session, &sig(), &mut store).unwrap();
        assert_eq!(
            store_to_image(&store).unwrap(),
            session
                .machine()
                .snapshot_image(&sig())
                .unwrap()
                .into_image()
        );
    }

    #[test]
    fn section_migration_preserves_bytes_and_rolls_back_partial_inserts() {
        use ironhorse_snapshot::store::{migrate_store, StoreManifest};
        use ironhorse_snapshot::store_sections::small_state_at_schema;
        let mut machine = Interp::new();
        let (code, names) = ironhorse_compile::compile_atoms(
            "var a = [1, 'kept', 3]; var m = new Map([[1, 'value']]); 0",
        )
        .unwrap();
        machine.link_intrinsics(&ironhorse_vm::parse_symbols(&names));
        assert!(machine.run(&code).completed);
        let image = machine.snapshot_image(&sig()).unwrap();
        let mut store = SqliteHeapStore::open_in_memory().unwrap();
        store
            .commit(&image_to_batch(&image, 1, CommitToken::ZERO))
            .unwrap();
        let small = store.read_small_state().unwrap();
        let current = store.manifest().unwrap();
        // A schema-27 store keeps its small state whole, with the 32
        // sections of its day.
        let old = StoreManifest {
            store_schema: 27,
            ..current.clone()
        };
        let legacy = small_state_at_schema(&small, old.store_schema).unwrap();
        store
            .replace_for_migration(&current, &old, &legacy)
            .unwrap();
        store
            .conn
            .execute("DELETE FROM small_sections", [])
            .unwrap();
        // And the row-leaf hashes every schema before 36 kept, which only a
        // completed migration drops.
        store
            .conn
            .execute_batch(
                "CREATE TABLE leaf_hashes (
                   kind INTEGER NOT NULL, idx INTEGER NOT NULL, hash BLOB NOT NULL,
                   PRIMARY KEY (kind, idx)
                 );
                 INSERT INTO leaf_hashes VALUES (0, 0, zeroblob(32));",
            )
            .unwrap();
        let leaf_rows = |store: &SqliteHeapStore| -> Option<i64> {
            store
                .conn
                .query_row("SELECT count(*) FROM leaf_hashes", [], |r| r.get(0))
                .ok()
        };
        assert_eq!(leaf_rows(&store), Some(1));
        let next = image_to_batch(&image, old.epoch + 1, old.token);
        assert!(matches!(
            store.commit(&next),
            Err(StoreError::NeedsMigration { found: 27 })
        ));
        assert_eq!(store.manifest().unwrap(), old);
        store
            .conn
            .execute_batch(
                "CREATE TEMP TRIGGER abort_section_migration BEFORE INSERT ON small_sections
             WHEN NEW.id = 16 BEGIN SELECT RAISE(ABORT, 'migration insert failure'); END;",
            )
            .unwrap();
        assert!(
            matches!(migrate_store(&mut store, &sig()), Err(StoreError::Io(message))
            if message.contains("migration insert failure"))
        );
        assert_eq!(store.manifest().unwrap(), old);
        assert_eq!(store.read_small_state().unwrap(), legacy);
        assert_eq!(leaf_rows(&store), Some(1));
        assert_eq!(
            store
                .conn
                .query_row("SELECT count(*) FROM small_sections", [], |r| r
                    .get::<_, i64>(0))
                .unwrap(),
            0
        );
        store
            .conn
            .execute_batch("DROP TRIGGER abort_section_migration")
            .unwrap();
        // A real v27 database has no section table at all. DDL must roll back
        // with the payload rows if the final manifest write fails.
        store
            .conn
            .execute_batch(
                "DROP TABLE small_sections;
             CREATE TEMP TRIGGER abort_migration_manifest BEFORE UPDATE ON meta
             WHEN NEW.key = 'manifest'
             BEGIN SELECT RAISE(ABORT, 'migration manifest failure'); END;",
            )
            .unwrap();
        assert!(
            matches!(migrate_store(&mut store, &sig()), Err(StoreError::Io(message))
            if message.contains("migration manifest failure"))
        );
        assert_eq!(store.manifest().unwrap(), old);
        assert_eq!(store.read_small_state().unwrap(), legacy);
        assert_eq!(leaf_rows(&store), Some(1));
        assert_eq!(
            store
                .conn
                .query_row(
                    "SELECT count(*) FROM sqlite_master WHERE name = 'small_sections'",
                    [],
                    |r| r.get::<_, i64>(0),
                )
                .unwrap(),
            0
        );
        store
            .conn
            .execute_batch("DROP TRIGGER abort_migration_manifest")
            .unwrap();
        assert!(migrate_store(&mut store, &sig()).unwrap());
        assert_eq!(
            leaf_rows(&store),
            None,
            "the migration drops the leaf table"
        );
        assert_eq!(store.read_small_state().unwrap(), small);
        assert_eq!(&store_to_image(&store).unwrap(), image.image());
        // The epoch, the counters and the token carry over.
        assert_eq!(store.manifest().unwrap(), current);
        assert_eq!(
            store
                .conn
                .query_row("SELECT count(*) FROM small_sections", [], |r| r
                    .get::<_, i64>(0))
                .unwrap(),
            SMALL_SECTION_COUNT as i64
        );
        assert_eq!(
            store
                .conn
                .query_row("SELECT count(*) FROM small_state", [], |r| r
                    .get::<_, i64>(0))
                .unwrap(),
            0
        );
        assert!(!migrate_store(&mut store, &sig()).unwrap());
    }

    /// The migration write compares, inside its transaction, the durable
    /// manifest with the one the migration read, and writes nothing (the
    /// old row-leaf hashes included) when another writer moved the store.
    #[test]
    fn the_migration_write_refuses_a_moved_store() {
        use ironhorse_snapshot::store::StoreManifest;
        let mut machine = Interp::new();
        assert!(machine.run(&PROG_A).completed);
        let image = machine.snapshot_image(&sig()).unwrap();
        let mut store = SqliteHeapStore::open_in_memory().unwrap();
        store
            .commit(&image_to_batch(&image, 1, CommitToken::ZERO))
            .unwrap();
        store
            .conn
            .execute_batch(
                "CREATE TABLE leaf_hashes (
                   kind INTEGER NOT NULL, idx INTEGER NOT NULL, hash BLOB NOT NULL,
                   PRIMARY KEY (kind, idx)
                 );
                 INSERT INTO leaf_hashes VALUES (0, 0, zeroblob(32));",
            )
            .unwrap();
        let current = store.manifest().unwrap();
        let small = store.read_small_state().unwrap();
        let moved = StoreManifest {
            epoch: current.epoch + 1,
            ..current.clone()
        };
        let older = StoreManifest {
            store_schema: STORE_SCHEMA_VERSION - 1,
            ..current.clone()
        };
        let label = |m: &StoreManifest| {
            format!(
                "schema {} epoch {} token {}",
                m.store_schema, m.epoch, m.token
            )
        };
        assert_eq!(
            store.replace_for_migration(&moved, &older, &small),
            Err(StoreError::BaselineMismatch {
                expected: label(&moved),
                found: label(&current),
            })
        );
        assert_eq!(store.manifest().unwrap(), current);
        assert_eq!(
            store
                .conn
                .query_row("SELECT count(*) FROM leaf_hashes", [], |r| r
                    .get::<_, i64>(0))
                .unwrap(),
            1
        );
    }

    /// The edge-index marker attests the index at the stored epoch: a
    /// migration write that keeps the epoch keeps it, and one whose manifest
    /// names another epoch drops it, so the next open rebuilds the index
    /// rather than trusting one no commit maintained for that epoch.
    #[test]
    fn a_migration_write_that_moves_the_epoch_drops_the_edge_marker() {
        use ironhorse_snapshot::store::StoreManifest;
        let mut machine = Interp::new();
        assert!(machine.run(&PROG_A).completed);
        let image = machine.snapshot_image(&sig()).unwrap();
        let mut store = SqliteHeapStore::open_in_memory().unwrap();
        store
            .commit(&image_to_batch(&image, 1, CommitToken::ZERO))
            .unwrap();
        let marker = |store: &SqliteHeapStore| {
            store
                .conn
                .query_row(
                    "SELECT value FROM meta WHERE key = ?1",
                    params![META_EDGE_PAIRS_EPOCH],
                    |r| r.get::<_, Vec<u8>>(0),
                )
                .optional()
                .unwrap()
        };
        let current = store.manifest().unwrap();
        let small = store.read_small_state().unwrap();
        store
            .replace_for_migration(&current, &current, &small)
            .unwrap();
        assert_eq!(marker(&store), Some(1u64.to_be_bytes().to_vec()));
        let moved = StoreManifest {
            epoch: current.epoch + 1,
            ..current.clone()
        };
        store
            .replace_for_migration(&current, &moved, &small)
            .unwrap();
        assert_eq!(marker(&store), None);
    }

    #[test]
    fn normal_commits_cannot_change_store_schema() {
        let mut machine = Interp::new();
        assert!(machine.run(&PROG_A).completed);
        let image = machine.snapshot_image(&sig()).unwrap();
        for schema in [STORE_SCHEMA_VERSION - 1, STORE_SCHEMA_VERSION + 1] {
            let mut store = SqliteHeapStore::open_in_memory().unwrap();
            let first = image_to_batch(&image, 1, CommitToken::ZERO);
            store.commit(&first).unwrap();
            let mut next = image_to_batch(&image, 2, first.manifest.token);
            next.manifest.store_schema = schema;
            assert!(matches!(
                store.commit(&next),
                Err(StoreError::Snapshot(SnapshotError::Corrupt(
                    "checkpoint requires current store schema"
                )))
            ));
            assert_eq!(store.manifest().unwrap(), first.manifest);
            assert_eq!(&store_to_image(&store).unwrap(), image.image());
        }
    }

    // The captured oracle bytecodes the engine-side store tests use:
    // PROG_A completes "6", PROG_B completes "1".
    const PROG_A: [u8; 44] = [
        0x0b, 0x00, 0x4b, 0xe0, 0x38, 0x00, 0x00, 0x2e, 0x13, 0x0b, 0x01, 0x9e, 0x01, 0x86, 0x01,
        0x00, 0x02, 0x00, 0xe6, 0x01, 0x92, 0x5c, 0x01, 0x72, 0x01, 0x01, 0xbb, 0x44, 0x58, 0x92,
        0x42, 0xe0, 0x89, 0x02, 0x00, 0x72, 0x04, 0x28, 0x72, 0x05, 0xab, 0x01, 0xbb, 0xa9,
    ];
    const PROG_B: [u8; 51] = [
        0x0b, 0x00, 0x4b, 0xe0, 0x38, 0x00, 0x00, 0x2e, 0x1c, 0x0b, 0x00, 0xe0, 0x38, 0x00, 0x00,
        0x2e, 0x06, 0x0b, 0x00, 0x72, 0x01, 0xbb, 0x44, 0x58, 0x92, 0x42, 0xe0, 0x89, 0x01, 0x00,
        0x72, 0x04, 0x28, 0xab, 0x00, 0xbb, 0x44, 0x58, 0x92, 0x42, 0xe0, 0x89, 0x01, 0x00, 0x72,
        0x04, 0x28, 0xab, 0x00, 0xbb, 0xa9,
    ];

    /// Scratch-dir guard (the tests/common twin): pre-cleans any
    /// prior run's leftover, creates the directory, and removes it
    /// on drop — success or panic. Declare it before any store so
    /// the store drops first.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> TempDir {
            // Per-PROCESS and per-CALL unique: keying on the bare name
            // meant two concurrent `cargo test` runs of this crate
            // resolved to the SAME directory and the `remove_dir_all`
            // below deleted each other's fixtures mid-run (review wave 5).
            static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let unique = format!(
                "{name}-{}-{}",
                std::process::id(),
                SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            );
            let path = std::env::temp_dir().join(unique);
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            TempDir(path)
        }
    }

    impl std::ops::Deref for TempDir {
        type Target = std::path::Path;
        fn deref(&self) -> &std::path::Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn tmp_dir(name: &str) -> TempDir {
        TempDir::new(&format!("ironhorse-sqlite-store-{name}"))
    }

    #[test]
    fn refused_commit_leaves_the_store_untouched() {
        // wave-3 reorder lock: every commit verification (succession,
        // grown region, boundary rows, lengths, summaries) now
        // runs BEFORE the first table mutation, so a refused batch
        // leaves the store at its prior epoch by construction — the
        // transaction rollback is the backstop for I/O failures, not
        // the mechanism a refusal depends on.
        let mut m = Interp::new();
        assert!(m.run(&PROG_A).completed);
        let image1 = m.snapshot_image_for_testing(&sig()).expect("gated image");
        let mut store = SqliteHeapStore::open_in_memory().unwrap();
        store
            .commit(&image_to_batch_unchecked(&image1, 1, CommitToken::ZERO))
            .unwrap();
        let prev = store.manifest().unwrap();

        // The engine suite's crafted omit-the-tail batch: shrink
        // chunk_len within the tail extent and drop that extent.
        let mut image2 = image1.clone();
        assert!(image2.chunks.len() >= 8, "fixture carries chunk bytes");
        image2.chunks.truncate(image2.chunks.len() - 4);
        let tail_ext = chunk_extent_count(image2.chunks.len() as u64) - 1;
        let mut crafted = image_to_batch_unchecked(&image2, 2, prev.token);
        crafted.chunk_extents.retain(|(e, _)| *e != tail_ext);
        // Wrapped: the omission is in the CALLER's batch, so the store is
        // not implicated and a supervisor refuses the request rather than
        // tearing the session down (review finding F157).
        assert_eq!(
            store.commit(&crafted),
            Err(StoreError::BatchRejected(Box::new(StoreError::MissingRow(
                "chunk extent",
                tail_ext
            ))))
        );

        assert_eq!(
            store.manifest().unwrap(),
            prev,
            "prior manifest intact after the refusal"
        );
        validate_store(&store, &sig()).expect("the refused commit left a valid store");
        store
            .commit(&image_to_batch_unchecked(&image2, 2, prev.token))
            .expect("the well-formed twin still commits");
        assert_eq!(store.manifest().unwrap().epoch, 2);
    }

    /// Exercise rollback after mutation has actually started. The trigger
    /// fires on `small_sections`, after pages, extents, free rows, and both
    /// edge tables have been updated inside the transaction.
    #[test]
    fn sql_abort_after_row_mutation_rolls_back() {
        let mut m = Interp::new();
        assert!(m.run(&PROG_A).completed);
        let image1 = m.snapshot_image_for_testing(&sig()).expect("gated image");
        let mut store = SqliteHeapStore::open_in_memory().unwrap();
        store
            .commit(&image_to_batch_unchecked(&image1, 1, CommitToken::ZERO))
            .unwrap();
        let prior = store.manifest().unwrap();
        let prior_image = store_to_image(&store).unwrap();
        let prior_counts: Vec<i64> = [
            "slot_pages",
            "chunk_exts",
            "free_segs",
            "page_edges",
            "edge_pairs",
            "small_state",
            "small_sections",
            "meta",
        ]
        .iter()
        .map(|table| {
            store
                .conn
                .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
                .unwrap()
        })
        .collect();

        assert!(m.run(&PROG_B).completed);
        let image2 = m.snapshot_image_for_testing(&sig()).expect("gated image");
        let batch2 = image_to_batch_unchecked(&image2, 2, prior.token);

        store
            .conn
            .execute_batch(
                "CREATE TEMP TRIGGER abort_late_commit
                 BEFORE UPDATE ON small_sections
                 BEGIN SELECT RAISE(ABORT, 'late commit failure'); END;",
            )
            .unwrap();
        match store.commit(&batch2) {
            Err(StoreError::Io(msg)) => {
                assert!(
                    msg.contains("late commit failure"),
                    "named SQL failure: {msg}"
                )
            }
            other => panic!("late SQL abort must refuse the commit: {other:?}"),
        }

        assert_eq!(
            store.manifest().unwrap(),
            prior,
            "manifest stayed at the previous epoch"
        );
        assert_eq!(
            store_to_image(&store).unwrap(),
            prior_image,
            "all content rolled back"
        );
        for (table, count) in [
            "slot_pages",
            "chunk_exts",
            "free_segs",
            "page_edges",
            "edge_pairs",
            "small_state",
            "small_sections",
            "meta",
        ]
        .iter()
        .zip(prior_counts)
        {
            let after: i64 = store
                .conn
                .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
                .unwrap();
            assert_eq!(after, count, "{table} row set rolled back");
        }
        validate_store(&store, &sig()).expect("the previous epoch still validates");
        drop(resume_from_store(&store, &sig()).expect("the previous epoch still resumes"));
        // The edge marker was rewritten inside the aborted transaction
        // too; it must roll back with the pairs it would have covered.
        assert!(
            edge_pairs_current(&store.conn, prior.epoch).unwrap(),
            "the edge marker still names the previous epoch"
        );

        store
            .conn
            .execute_batch("DROP TRIGGER abort_late_commit")
            .unwrap();
        store.commit(&batch2).expect("the honest retry succeeds");
        assert_eq!(store.manifest().unwrap().epoch, 2);
        assert!(
            edge_pairs_current(&store.conn, 2).unwrap(),
            "the durable retry records its own epoch"
        );
    }

    /// The edge marker is compared as the exact 8-byte big-endian
    /// epoch: anything else a foreign hand could leave in the row — a
    /// SQL integer holding the right number, a truncated blob — reads as
    /// stale, so open rebuilds rather than trusting it.
    #[test]
    fn edge_marker_other_than_the_encoded_epoch_reads_as_stale() {
        let mut m = Interp::new();
        assert!(m.run(&PROG_A).completed);
        let image = m.snapshot_image_for_testing(&sig()).expect("gated image");
        let mut store = SqliteHeapStore::open_in_memory().unwrap();
        assert!(
            !edge_pairs_current(&store.conn, 1).unwrap(),
            "a fresh store records no marker"
        );
        store
            .commit(&image_to_batch_unchecked(&image, 1, CommitToken::ZERO))
            .unwrap();
        assert!(edge_pairs_current(&store.conn, 1).unwrap());
        assert!(!edge_pairs_current(&store.conn, 2).unwrap());
        for (what, value) in [
            ("integer", rusqlite::types::Value::Integer(1)),
            ("short blob", rusqlite::types::Value::Blob(vec![1])),
            (
                "little-endian blob",
                rusqlite::types::Value::Blob(1u64.to_le_bytes().to_vec()),
            ),
        ] {
            store
                .conn
                .execute(
                    "UPDATE meta SET value = ?1 WHERE key = ?2",
                    params![value, META_EDGE_PAIRS_EPOCH],
                )
                .unwrap();
            assert!(
                !edge_pairs_current(&store.conn, 1).unwrap(),
                "{what} marker reads as stale"
            );
        }
    }

    #[test]
    fn empty_store_reports_empty() {
        let store = SqliteHeapStore::open_in_memory().unwrap();
        assert_eq!(store.manifest().unwrap_err(), StoreError::Empty);
        assert_eq!(
            validate_store(&store, &sig()).unwrap_err(),
            StoreError::Empty
        );
    }

    /// The identity lock through SQLite: container → store → container
    /// is byte-identical.
    #[test]
    fn container_import_export_is_byte_identical() {
        let mut m = Interp::new();
        assert!(m.run(&PROG_A).completed);
        let bytes = m
            .write_snapshot(&sig())
            .expect("quiescent machine snapshots");

        let mut store = SqliteHeapStore::open_in_memory().unwrap();
        import_from_container(&bytes, &sig(), &mut store).expect("imports");
        validate_store(&store, &sig()).expect("validates");
        assert_eq!(export_to_container(&store).unwrap(), bytes);
    }

    /// The central invariant, through SQLite: after full and
    /// incremental checkpoints alike, the store equals the live
    /// machine and exports byte-identically to the machine's own blob.
    #[test]
    fn store_tracks_live_machine() {
        let mut store = SqliteHeapStore::open_in_memory().unwrap();
        let mut m = Interp::new();
        assert!(m.run(&PROG_A).completed);
        let mut session = begin_store_session(m, &sig(), &mut store)
            .map_err(|(_, e)| e)
            .unwrap();
        assert_eq!(
            store_to_image(&store).unwrap(),
            session
                .machine()
                .snapshot_image_for_testing(&sig())
                .expect("gated image")
        );

        assert!(session.machine_mut().run(&PROG_B).completed);
        checkpoint_to_store(&mut session, &sig(), &mut store).unwrap();
        assert_eq!(
            store_to_image(&store).unwrap(),
            session
                .machine()
                .snapshot_image_for_testing(&sig())
                .expect("gated image")
        );
        assert_eq!(
            export_to_container(&store).unwrap(),
            session
                .machine()
                .write_snapshot(&sig())
                .expect("quiescent machine snapshots")
        );
    }

    /// The row-6 bar through SQLite on disk: suspend after crank A,
    /// close the database fully, reopen, resume, run crank B — result
    /// and computron count equal the uninterrupted machine's.
    #[test]
    fn resume_across_full_close_equals_uninterrupted() {
        let dir = tmp_dir("resume");
        let path = dir.join("worker-heap.sqlite");

        let mut uninterrupted = Interp::new();
        assert!(uninterrupted.run(&PROG_A).completed);
        let ub = uninterrupted.run(&PROG_B);
        assert!(ub.completed);

        let mut store = SqliteHeapStore::open(&path).unwrap();
        let mut m1 = Interp::new();
        assert!(m1.run(&PROG_A).completed);
        drop(
            begin_store_session(m1, &sig(), &mut store)
                .map_err(|(_, e)| e)
                .unwrap(),
        );
        store.close().expect("full close");

        // The full-close contract (daemon-sqlite-shutdown-checkpoint):
        // after the last connection closes, the WAL is folded in and
        // the sidecars are gone — the file is single-file-safe.
        let wal = dir.join("worker-heap.sqlite-wal");
        let shm = dir.join("worker-heap.sqlite-shm");
        assert!(!wal.exists(), "WAL sidecar must be gone after close");
        assert!(!shm.exists(), "SHM sidecar must be gone after close");

        let store = SqliteHeapStore::open(&path).unwrap();
        let mut session = resume_from_store(&store, &sig()).expect("resumes");
        assert_eq!(session.epoch(), 1);
        let b2 = session.machine_mut().run(&PROG_B);
        assert_eq!(b2.result, ub.result);
        assert_eq!(
            b2.computrons, ub.computrons,
            "meter continued through the SQLite round-trip"
        );
    }

    /// Incremental commits persist: checkpoint, close, reopen, and the
    /// merged state (dirty rows over preserved rows) reads back
    /// exactly; the epoch discipline holds across the reopen.
    #[test]
    fn incremental_checkpoints_persist_and_epoch_holds_across_reopen() {
        let dir = tmp_dir("incremental");
        let path = dir.join("worker-heap.sqlite");

        let mut store = SqliteHeapStore::open(&path).unwrap();
        let mut m = Interp::new();
        assert!(m.run(&PROG_A).completed);
        let mut session = begin_store_session(m, &sig(), &mut store)
            .map_err(|(_, e)| e)
            .unwrap();
        assert!(session.machine_mut().run(&PROG_B).completed);
        checkpoint_to_store(&mut session, &sig(), &mut store).unwrap();
        let expected = session
            .machine()
            .snapshot_image_for_testing(&sig())
            .expect("gated image");
        store.close().unwrap();

        let mut store = SqliteHeapStore::open(&path).unwrap();
        assert_eq!(store.manifest().unwrap().epoch, 2);
        assert_eq!(store_to_image(&store).unwrap(), expected);

        // A replayed batch is refused after reopen.
        let stale = image_to_batch_unchecked(&expected, 2, CommitToken::ZERO);
        assert_eq!(
            store.commit(&stale).unwrap_err(),
            StoreError::EpochMismatch {
                expected: 3,
                found: 2
            }
        );
    }

    /// The geometry-drop contract: a shrink deletes stale rows in the
    /// same transaction (SELECT count agrees with the new geometry).
    #[test]
    fn commit_drops_rows_beyond_the_new_geometry() {
        let mut store = SqliteHeapStore::open_in_memory().unwrap();
        let mut m = Interp::new();
        assert!(m.run(&PROG_A).completed);
        let image = m.snapshot_image_for_testing(&sig()).expect("gated image");
        store
            .commit(&image_to_batch_unchecked(&image, 1, CommitToken::ZERO))
            .unwrap();
        assert!(
            !image.chunks.is_empty(),
            "fixture must carry chunk bytes for the shrink to mean anything"
        );

        // A real compaction rewrites every stored chunk offset with the
        // bytes it moves; mirror that coherence (the wave-6 W6-14 heap
        // gate refuses an image whose slots point into chunks it lacks)
        // by degrading chunk-bearing slots to chunk-free values in
        // place - chain links, ids, and accounting untouched.
        let mut shrunk = image.clone();
        shrunk.chunks = Vec::new();
        for slot in shrunk.slots.iter_mut().chain(shrunk.stack.iter_mut()) {
            if slot.chunk_ref().is_some() {
                slot.kind = ironhorse_vm::Kind::Integer;
                slot.value = ironhorse_vm::Payload::Integer(0);
            }
        }
        shrunk.function_state = ironhorse_vm::snapshot_api::FunctionStateSnapshot::default();
        let prev = store.manifest().unwrap().token;
        let mut batch = image_to_batch_unchecked(&shrunk, 2, prev);
        batch.chunk_extents.clear();
        store.commit(&batch).unwrap();

        let exts: i64 = store
            .conn
            .query_row("SELECT COUNT(*) FROM chunk_exts", [], |r| r.get(0))
            .unwrap();
        assert_eq!(exts, 0, "stale extents deleted transactionally");
        assert_eq!(store_to_image(&store).unwrap().chunks, Vec::<u8>::new());
    }

    /// A page whose outgoing summary transitions non-empty → EMPTY
    /// across commits must have its stale pairs cleared: the
    /// commit-side maintenance deletes a traveling page's pairs
    /// BEFORE inserting the (possibly zero) new ones, and guarding
    /// that delete behind `!targets.is_empty()` would pass every
    /// other suite while leaving ghost edges that inflate the CTE's
    /// reachability forever (review-wave-2 coverage finding). The
    /// empty-transition batch is legitimate by construction:
    /// `image_to_batch_unchecked` re-derives the summaries from the mutated
    /// rows, so the batch stays self-consistent through the commit's
    /// summary coupling.
    #[test]
    fn commit_clears_pairs_when_a_page_loses_all_edges() {
        use ironhorse_snapshot::store::SLOTS_PER_PAGE;

        let mut store = SqliteHeapStore::open_in_memory().unwrap();
        let mut m = Interp::new();
        assert!(m.run(&PROG_A).completed);
        let image1 = m.snapshot_image_for_testing(&sig()).expect("gated image");
        store
            .commit(&image_to_batch_unchecked(&image1, 1, CommitToken::ZERO))
            .unwrap();

        // Pick a page with outgoing edges (the boot region guarantees
        // cross-page references exist).
        let p: i64 = store
            .conn
            .query_row(
                "SELECT page FROM edge_pairs ORDER BY page LIMIT 1",
                [],
                |r| r.get(0),
            )
            .expect("fixture has at least one outgoing edge");
        let before: i64 = store
            .conn
            .query_row(
                "SELECT COUNT(*) FROM edge_pairs WHERE page = ?1",
                params![p],
                |r| r.get(0),
            )
            .unwrap();
        assert!(before > 0, "picked page starts with pairs");

        // Zero the page's records: no references, null next — its
        // derived summary becomes the empty list.
        let mut image2 = image1.clone();
        let start = p as usize * SLOTS_PER_PAGE as usize;
        let end = (start + SLOTS_PER_PAGE as usize).min(image2.slots.len());
        for s in &mut image2.slots[start..end] {
            *s = ironhorse_vm::Slot::undefined();
        }
        let prev = store.manifest().unwrap().token;
        store
            .commit(&image_to_batch_unchecked(&image2, 2, prev))
            .unwrap();

        let after: i64 = store
            .conn
            .query_row(
                "SELECT COUNT(*) FROM edge_pairs WHERE page = ?1",
                params![p],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(after, 0, "empty transition clears the page's stale pairs");

        // And the whole index still mirrors the committed rows: every
        // decoded blob edge has its pair and nothing else remains.
        let blob_edges: i64 = store
            .conn
            .query_row(
                "SELECT COALESCE(SUM(length(targets) / 4), 0) FROM page_edges",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let pairs: i64 = store
            .conn
            .query_row("SELECT COUNT(*) FROM edge_pairs", [], |r| r.get(0))
            .unwrap();
        assert_eq!(
            blob_edges, pairs,
            "pairs mirror the committed rows after the transition"
        );
    }

    /// A file that is not a SQLite database fails closed at open, as a
    /// corrupt store a retry cannot change.
    #[test]
    fn foreign_file_fails_closed() {
        let dir = tmp_dir("foreign");
        let path = dir.join("not-a-db.sqlite");
        std::fs::write(&path, b"IHSTORE1 this is the wrong kind of store").unwrap();
        let error = SqliteHeapStore::open(&path).unwrap_err();
        assert_eq!(
            error,
            StoreError::Snapshot(SnapshotError::Corrupt("sqlite: not a database"))
        );
        assert_eq!(
            error.classify(),
            ironhorse_snapshot::store::StoreFailure::Poisoned
        );
    }

    /// A SQLite database that is not a heap store (another application's
    /// id, or tables without our stamp) is refused at open as a foreign
    /// store, the file store's foreign-magic refusal in the same
    /// vocabulary, which a retry cannot change.
    #[test]
    fn foreign_sqlite_database_is_refused_as_foreign() {
        let dir = tmp_dir("foreign-sqlite");
        for (name, setup, refusal) in [
            (
                "stamped.sqlite",
                "PRAGMA application_id = 7; CREATE TABLE t (x);",
                "sqlite: foreign database (application_id)",
            ),
            (
                "unstamped.sqlite",
                "CREATE TABLE t (x);",
                "sqlite: foreign database (populated, unstamped)",
            ),
        ] {
            let path = dir.join(name);
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(setup).unwrap();
            conn.close().unwrap();
            let error = SqliteHeapStore::open(&path).unwrap_err();
            assert_eq!(error, StoreError::Snapshot(SnapshotError::Corrupt(refusal)));
            assert_ne!(
                error.classify(),
                ironhorse_snapshot::store::StoreFailure::Transient,
                "a foreign database is not worth retrying"
            );
        }
    }

    /// Review wave 4, F1: an unsupported-schema store fails closed at
    /// open BEFORE `rebuild_edge_pairs` (a committed DELETE+INSERT) runs,
    /// so the store's rows are untouched by an open that refuses it. The
    /// canary `edge_pairs` row — not derivable from any `page_edges`
    /// summary, so a rebuild would delete it and never restore it —
    /// survives the refused open, proving the derived-table rebuild did
    /// not run. The edge marker is deleted too, so the index is stale
    /// and only the gate's position keeps the rebuild from running: an
    /// index its marker covers would survive any open, refused or not.
    #[test]
    fn unsupported_schema_refused_before_rebuild_touches_rows() {
        let dir = tmp_dir("unsupported-schema");
        let path = dir.join("worker-heap.sqlite");

        // A valid current-schema store to edit.
        let mut store = SqliteHeapStore::open(&path).unwrap();
        let mut m = Interp::new();
        assert!(m.run(&PROG_A).completed);
        let mut session = begin_store_session(m, &sig(), &mut store)
            .map_err(|(_, e)| e)
            .unwrap();
        assert!(session.machine_mut().run(&PROG_B).completed);
        checkpoint_to_store(&mut session, &sig(), &mut store).unwrap();
        drop(session);

        // Plant the canary and restamp the manifest to an unsupported
        // (too-new) schema, all under this store's connection.
        const CANARY_TARGET: i64 = 7_654_321;
        const CANARY_PAGE: i64 = 1_234_567;
        store
            .conn
            .execute(
                "INSERT INTO edge_pairs (target, page) VALUES (?1, ?2)",
                params![CANARY_TARGET, CANARY_PAGE],
            )
            .unwrap();
        let blob: Vec<u8> = store
            .conn
            .query_row(
                "SELECT value FROM meta WHERE key = ?1",
                params![META_MANIFEST],
                |r| r.get(0),
            )
            .unwrap();
        let mut manifest = StoreManifest::decode(&blob).unwrap();
        manifest.store_schema = STORE_SCHEMA_VERSION + 1;
        store
            .conn
            .execute(
                "UPDATE meta SET value = ?1 WHERE key = ?2",
                params![manifest.encode(), META_MANIFEST],
            )
            .unwrap();
        assert_eq!(
            store
                .conn
                .execute(
                    "DELETE FROM meta WHERE key = ?1",
                    params![META_EDGE_PAIRS_EPOCH],
                )
                .unwrap(),
            1,
            "the committed store carried an edge marker to delete"
        );
        store.close().unwrap();

        // Reopen: the schema gate refuses before the rebuild.
        match SqliteHeapStore::open(&path) {
            Err(StoreError::Snapshot(SnapshotError::Corrupt(msg))) => {
                assert!(msg.contains("schema"), "named failure: {msg}");
            }
            other => panic!("expected unsupported-schema refusal, got {other:?}"),
        }

        // The canary survives: `rebuild_edge_pairs` never ran.
        let conn = Connection::open(&path).unwrap();
        let hits: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM edge_pairs WHERE target = ?1 AND page = ?2",
                params![CANARY_TARGET, CANARY_PAGE],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(hits, 1, "refused open left the derived table untouched");
    }

    /// Cross-backend parity: the SQLite store and the in-crate memory
    /// reference agree byte-for-byte on the same checkpoint history.
    #[test]
    fn agrees_with_the_memory_reference_backend() {
        use ironhorse_snapshot::store::MemoryStore;
        let mut sqlite = SqliteHeapStore::open_in_memory().unwrap();
        let mut memory = MemoryStore::new();

        let mut m = Interp::new();
        assert!(m.run(&PROG_A).completed);
        let image1 = m.snapshot_image_for_testing(&sig()).expect("gated image");
        let first = image_to_batch_unchecked(&image1, 1, CommitToken::ZERO);
        sqlite.commit(&first).unwrap();
        memory.commit(&first).unwrap();

        assert!(m.run(&PROG_B).completed);
        let image2 = m.snapshot_image_for_testing(&sig()).expect("gated image");
        let second = image_to_batch_unchecked(&image2, 2, first.manifest.token);
        sqlite.commit(&second).unwrap();
        memory.commit(&second).unwrap();

        assert_eq!(
            export_to_container(&sqlite).unwrap(),
            export_to_container(&memory).unwrap(),
            "backends are interchangeable byte-for-byte"
        );
    }
}
