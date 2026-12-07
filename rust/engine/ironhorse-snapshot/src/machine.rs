//! File/CAS snapshots and paged-store checkpoint/restore operations.
//!
//! [`MachineSnapshot`] extends `ironhorse_vm::Interp` because the VM owns the
//! interpreter while this crate owns encoding and persistence validation.
//! The write verbs stream the container straight from the live arenas and
//! side tables (`crate::stream`): a sizing pass fixes every atom's length,
//! then the bytes go to the sink, a file (hashed on the way), any
//! `io::Write`, or one exactly pre-sized buffer, with no image of the
//! machine and no intermediate payload buffers in between. CAS publication
//! uses a content-addressed name and the read path validates content identity.
//!
//! Persistence requires a completed, quiescent crank and admitted side-table state.
//! A halted crank can retain live registers even when tables appear empty; it must
//! rewind rather than commit. Functions, proxies, accessors, generators and promises
//! have carried representations subject to the current [`crate::sidetable`] policies.
//! A resumed guest function is callable; historical dependency-gate arguments that
//! assume it is uncallable no longer apply. Live unsupported activations still refuse.
//!
//! The outer Endo integration uses these operations directly; it is not a guarantee
//! that xsnap's supervisor API or the full daemon worker protocol is unchanged.
//! See `rust/engine/ARCHITECTURE.md` and the carry/persist-gate tests.

use crate::store::HeapStoreCommit;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Write};
use std::path::Path;
use std::rc::{Rc, Weak};

use crate::format::{Signature, SnapshotError};
use crate::image::{
    read_validated_machine, GatedImage, MachineImage, MeterImage, ValidatedSnapshot,
};
use crate::publication::{PublicationHead, PublicationProfile};
use crate::sha256::{hex, Sha256};
use crate::sink::WriteSink;
#[cfg(test)]
use crate::store::image_to_batch_unchecked as image_to_batch;
use crate::store::{
    chunk_extent_count, chunk_extent_len, derive_page_edges, encode_free_seg, free_seg_count,
    mint_token, slot_page_count, CheckpointBatch, CommitToken, CommitTokenSource, HeapStore,
    RandomTokens, SmallState, StoreError, StoreManifest, FREE_SEG_ENTRIES, STORE_SCHEMA_VERSION,
};
use crate::store_sections::SMALL_SECTION_COUNT;
use crate::stream::LiveSnapshot;
use ironhorse_vm::trial_map::{successor as mutable_map, TrialMapKey};
use ironhorse_vm::{Interp, RestoreSession};

/// An error from the file/CAS snapshot surface: either an I/O failure or a
/// container decode/validation failure. (Kept distinct from
/// [`SnapshotError`], which is pure decode and stays `Eq`; `io::Error` is
/// not `Eq`.)
#[derive(Debug)]
pub enum MachineSnapshotError {
    Io(io::Error),
    Snapshot(SnapshotError),
    /// The machine is not at a quiescent crank boundary:
    /// its last crank halted. A halt may leave pending microtasks /
    /// frames / an exception that no snapshot carries; even one that
    /// leaves every table empty (a top-level meter abort, the dispatch
    /// ceiling, a decode fault) leaves the boundary registers rooted,
    /// which a resumed twin would not share. Rewind or
    /// complete a crank before persisting; see `tests/persist_gates.rs`.
    NotQuiescent,
    /// The heap holds live state that `Interp::stored_unpersistable_row`
    /// cannot carry. A resumed machine would answer wrong values,
    /// so persistence refuses with the row's name.
    PendingStateUnsupported {
        row: &'static str,
    },
}

impl std::fmt::Display for MachineSnapshotError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MachineSnapshotError::Io(e) => write!(f, "snapshot io error: {e}"),
            MachineSnapshotError::Snapshot(e) => write!(f, "snapshot decode error: {e}"),
            MachineSnapshotError::NotQuiescent => {
                write!(f, "machine is not at a quiescent crank boundary")
            }
            MachineSnapshotError::PendingStateUnsupported { row } => {
                write!(
                    f,
                    "heap holds live {row}: that side table does not travel yet"
                )
            }
        }
    }
}

impl std::error::Error for MachineSnapshotError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            MachineSnapshotError::Io(e) => Some(e),
            MachineSnapshotError::Snapshot(e) => Some(e),
            _ => None,
        }
    }
}

impl From<io::Error> for MachineSnapshotError {
    fn from(e: io::Error) -> Self {
        MachineSnapshotError::Io(e)
    }
}
impl From<SnapshotError> for MachineSnapshotError {
    fn from(e: SnapshotError) -> Self {
        MachineSnapshotError::Snapshot(e)
    }
}

/// Removes an unpublished CAS temporary on every exit path.
struct CasTemporary(std::path::PathBuf);
impl Drop for CasTemporary {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn cas_temporary(dir: &Path) -> io::Result<(CasTemporary, File)> {
    loop {
        let suffix = crate::store_file::temporary_suffix();
        let path = dir.join(format!(".snapshot-{suffix}.tmp"));
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(file) => return Ok((CasTemporary(path), file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
}

/// A writer that digests exactly the bytes its inner writer accepts, so
/// [`MachineSnapshot::write_snapshot_to_file`]'s CAS key is the hash of the
/// file and never of a re-buffered copy.
struct HashingWriter<'a> {
    inner: &'a mut File,
    hasher: Sha256,
}

impl Write for HashingWriter<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let accepted = self.inner.write(buf)?;
        self.hasher.update(&buf[..accepted]);
        Ok(accepted)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

/// The xsnap-shaped machine snapshot surface, implemented for the ironhorse
/// [`Interp`] (the engine's machine). See the module docs.
pub trait MachineSnapshot {
    /// The persist preconditions: a quiescent crank
    /// boundary and no live state a resume cannot bring back. Required,
    /// not defaulted: every implementor must explicitly establish
    /// admission before handing out an image; see `tests/persist_gates.rs`.
    fn persist_gate(&self) -> Result<(), MachineSnapshotError>;

    /// Build the plain-data [`MachineImage`] of this machine under
    /// `signature` (its host callback-table version) — the arenas, the
    /// value stack, the program symbol names, the metering state, and
    /// the side-table rows — after [`Self::persist_gate`] admits it.
    ///
    /// The immutable proof prevents mutation between admission and encoding.
    /// The image writer and full-batch builders consume this proof; unchecked
    /// tooling encoders are separate, explicitly named operations. The
    /// container write verbs below run the same gate over the live machine
    /// and stream from it under a shared borrow, which is the same proof;
    /// incremental checkpoints run the live gate directly over their bound
    /// machine. An image costs a copy of the heap, so the write verbs never
    /// build one.
    fn snapshot_image(&self, signature: &Signature) -> Result<GatedImage, MachineSnapshotError>;

    /// Test tooling that deliberately discards the persistence proof.
    #[cfg(feature = "unchecked-tooling")]
    fn snapshot_image_for_testing(
        &self,
        signature: &Signature,
    ) -> Result<MachineImage, MachineSnapshotError> {
        self.snapshot_image(signature).map(GatedImage::into_image)
    }

    /// Serialize this machine to the in-memory `XS_M` container bytes:
    /// the bytes [`crate::image::write_machine`] gives for
    /// [`Self::snapshot_image`], streamed from the live machine into one
    /// exactly pre-sized buffer instead. Refuses whatever `snapshot_image`
    /// refuses — a machine that fails [`Self::persist_gate`], or one that
    /// stores a property id outside the name and symbol-key tables
    /// (`Snapshot(Corrupt(..))`) — so the blob verbs carry exactly the
    /// preconditions `begin_store_session` does.
    fn write_snapshot(&self, signature: &Signature) -> Result<Vec<u8>, MachineSnapshotError>;

    /// Stream the container to `out` — a file, a socket, a hasher — and
    /// return its length. The same bytes and the same refusals as
    /// [`Self::write_snapshot`]; the sizing pass runs before the first
    /// byte is written, so a refused machine writes nothing, while an I/O
    /// error leaves whatever `out` accepted before it.
    fn write_snapshot_to(
        &self,
        signature: &Signature,
        out: &mut dyn Write,
    ) -> Result<u64, MachineSnapshotError>;

    /// Stream the container to `file`, hashing the bytes on the way, and
    /// return the hex digest after the file is flushed and synced, so the
    /// caller may safely rename it into the CAS (the
    /// [`Self::suspend_to_cas`] contract). Nothing of the container is
    /// held in memory: the writer hands the file 64 KiB at a time, and the
    /// digest covers exactly the bytes the file accepted.
    fn write_snapshot_to_file(
        &self,
        signature: &Signature,
        file: File,
    ) -> Result<String, MachineSnapshotError> {
        let mut file = file;
        let mut hashing = HashingWriter {
            inner: &mut file,
            hasher: Sha256::new(),
        };
        self.write_snapshot_to(signature, &mut hashing)?;
        let digest = hashing.hasher.finalize();
        file.flush()?;
        file.sync_all()?;
        Ok(hex(&digest))
    }

    /// Write this machine's snapshot into the CAS directory `cas_dir`: to a
    /// temp file, then atomically rename it to `{cas_dir}/{sha256_hex}`.
    /// Returns the hex digest (the CAS key the supervisor records as an
    /// ephemeral GC root while the worker is suspended).
    fn suspend_to_cas(
        &self,
        signature: &Signature,
        cas_dir: &Path,
    ) -> Result<String, MachineSnapshotError> {
        std::fs::create_dir_all(cas_dir)?;
        let (temporary, file) = cas_temporary(cas_dir)?;
        let hash = self.write_snapshot_to_file(signature, file)?;
        let final_path = cas_dir.join(&hash);
        std::fs::rename(&temporary.0, &final_path)?;
        // Durable publish: the rename is final only once the CAS
        // directory itself is synced (same discipline as the file
        // store's commit).
        File::open(cas_dir)?.sync_all()?;
        Ok(hash)
    }
}

impl MachineSnapshot for Interp {
    fn persist_gate(&self) -> Result<(), MachineSnapshotError> {
        if !self.is_quiescent() {
            return Err(MachineSnapshotError::NotQuiescent);
        }
        if let Some(row) = self.stored_unpersistable_row() {
            return Err(MachineSnapshotError::PendingStateUnsupported { row });
        }
        Ok(())
    }

    fn write_snapshot(&self, signature: &Signature) -> Result<Vec<u8>, MachineSnapshotError> {
        let live = LiveSnapshot::admit(self, signature)?;
        Ok(live.sized()?.write_to_vec()?)
    }

    fn write_snapshot_to(
        &self,
        signature: &Signature,
        out: &mut dyn Write,
    ) -> Result<u64, MachineSnapshotError> {
        let live = LiveSnapshot::admit(self, signature)?;
        let sized = live.sized()?;
        let mut sink = WriteSink::new(out);
        sized.write_into(&mut sink)?;
        Ok(sink.finish()?)
    }

    fn snapshot_image(&self, signature: &Signature) -> Result<GatedImage, MachineSnapshotError> {
        self.persist_gate()?;
        snapshot_image_after_gate(self, signature)
    }
}

fn snapshot_image_after_gate(
    interp: &Interp,
    signature: &Signature,
) -> Result<GatedImage, MachineSnapshotError> {
    signature.check_boot()?;
    let image = ungated_image(interp, signature);
    // The id-space audit: with
    // string keys living in the NAME table and symbol keys traveling
    // in the SYMB table, a LIVE machine cannot store an id outside
    // both — ids only ever come from minting. Finding one would mean
    // this process corrupted its own tables; refuse rather than hand
    // out the contradiction. Asked of the IMAGE, so the witness is
    // what a store or blob would actually hold, and asked here so
    // the gate and the store verbs admit the same images.
    if image.stored_unregistered_key_id().is_some() {
        return Err(MachineSnapshotError::Snapshot(SnapshotError::Corrupt(
            "stored property id outside the name and symbol-key tables",
        )));
    }
    Ok(GatedImage::new(image)?)
}

/// Build the plain-data image of `interp` WITHOUT consulting the persist
/// gate. Only `snapshot_image_after_gate` calls it after applying the
/// ordinary container gate or the trusted publication gate.
fn ungated_image(interp: &Interp, signature: &Signature) -> MachineImage {
    // The carried atoms (see the suspend-point contract): arenas +
    // stack + the name table + meter, plus the side-table ledger's
    // serialized rows (arrays, collections, `Symbol.for` registry)
    // and the symbol-key id table (SYMB). String keys — program
    // symbols and runtime-interned names alike — travel inside the
    // NAME table since the id-space unification, so the KEYS atom
    // is retired and travels empty.
    let tables = side_tables_of(interp);
    let (next_id, pairs) = interp.symbol_key_table();
    let image = MachineImage::from_arenas(
        signature.clone(),
        interp.slots(),
        interp.chunks(),
        interp.stack_slots(),
        interp.program_symbol_names().to_vec(),
        Vec::new(),
        crate::image::SymbolKeyImage { next_id, pairs },
    )
    .with_meter(interp.meter_state());
    tables
        .attach_to(image)
        .with_name_floor(interp.installed_names_floor())
}

// Generate an expression macro rather than an owned-source function: callers
// have already moved core fields (stack/names) when transferring side tables.
macro_rules! define_side_table_transfer {
    (($d:tt); $($field:ident,)*) => {
        macro_rules! side_tables_from {
            ($d source:ident) => {
                SideTableImages { $($field: $d source.$field,)* }
            };
        }
    };
}

/// The machine's serialized side-table views (ledger rows `Arrays`/
/// `Collections`/`SymbolRegistry`/`ErrorData`/`ArrayBuffers`/
/// `TypedArrays`/`DataViews`/`Dates`), converted from the vm's tuple
/// snapshots into the image structs, in the vm's canonical
/// (ascending) order.
macro_rules! define_live_side_tables {
    ($($section:ident {
        image_field: $field:ident,
        builder: $builder:ident,
        live: [$($live_field:ident: $ty:ty => ($interp:ident, $dirty:ident $(, $membership:ident)?) $extract:block)?],
        $($rest:tt)*
    })*) => {
        struct SideTableImages {
            $($($live_field: $ty,)?) *
        }
        impl SideTableImages {
            fn attach_to(self, mut image: MachineImage) -> MachineImage {
                $($(image.$live_field = self.$live_field;)?) *
                image
            }
        }
        define_side_table_transfer!(($); $($($live_field,)?) *);
        fn side_tables_of_selected(
            interp: &Interp,
            dirty: ironhorse_vm::SnapshotDirty,
            committed_is_free: Option<&dyn Fn(u32) -> bool>,
        ) -> SideTableImages {
            SideTableImages {
                $($($live_field: {
                    let $interp = interp;
                    let $dirty = dirty;
                    $(let $membership = committed_is_free;)?
                    $extract
                },)?) *
            }
        }
        /// The machine's small state, mirroring [`MachineSnapshot::snapshot_image`]
        /// exactly (the KEYS section is retired — string keys travel inside the
        /// NAME table since the id-space unification; the ledger rows — arrays,
        /// collections, registry since schema 7 and errors since schema 9 —
        /// travel alongside, and the symbol-key table travels in the symbols
        /// section).
        pub(crate) fn small_state_of(interp: &Interp, dirty: ironhorse_vm::SnapshotDirty) -> SmallState {
            small_state_with_membership(interp, dirty, None)
        }

        fn small_state_with_membership(
            interp: &Interp,
            dirty: ironhorse_vm::SnapshotDirty,
            committed_is_free: Option<&dyn Fn(u32) -> bool>,
        ) -> SmallState {
            let tables = side_tables_of_selected(interp, dirty, committed_is_free);
            let (next_id, pairs) = if dirty.contains(ironhorse_vm::SnapshotSection::Symbols) {
                interp.symbol_key_table()
            } else {
                Default::default()
            };
            SmallState {
                $($($live_field: tables.$live_field,)?) *
                stack: interp.stack_slots().to_vec(),
                slot_free: Vec::new(),
                keys: Vec::new(),
                names: if dirty.contains(ironhorse_vm::SnapshotSection::Names) {
                    #[cfg(test)]
                    extraction_counts::record(ironhorse_vm::SnapshotSection::Names);
                    interp.program_symbol_names().to_vec()
                } else {
                    Vec::new()
                },
                symbols: crate::image::SymbolKeyImage { next_id, pairs },
                meter: MeterImage::of(interp.meter_state()),
                // Canonicalized like `with_name_floor`: a floor at the table
                // length is the restore default and travels as `None`.
                name_floor: {
                    let floor = interp.installed_names_floor();
                    (floor as usize != interp.program_symbol_names().len()).then_some(floor)
                },
            }
        }

    };
}
crate::snapshot_roster::snapshot_payloads!(define_live_side_tables);

fn side_tables_of(interp: &Interp) -> SideTableImages {
    side_tables_of_selected(interp, ironhorse_vm::SnapshotDirty::all(), None)
}

/// Reinstate the ledger side tables on a restored machine from their
/// image rows — [`Interp::restore_bulk_side_tables`]'s image-typed
/// front door, shared by every resume path (container, eager store,
/// lazy store). A malformed kind code was already refused at decode,
/// so the restore cannot fail on validated input — but "cannot" is a
/// claim about the decoders, not a proof, so a `false` return is a
/// STRUCTURED refusal, never a debug-only assert: a release build must
/// refuse the row set, not continue with silently missing exotic state.
// Expand the roster's successor chain into straight-line restore calls.
// The dollar token is passed explicitly because this defines a nested macro.
macro_rules! define_restore_chain {
    (($d:tt); $($section:ident => $next:ident [$($field:ident),+] ($interp:ident) $body:block)*) => {
        #[deny(unused_variables)]
        fn restore_side_tables(
            interp: &mut RestoreSession,
            tables: SideTableImages,
        ) -> Result<(), crate::format::SnapshotError> {
            restore_with_indexed_maps(interp, tables, |_| Ok(()))
        }

        fn restore_with_indexed_maps(
            interp: &mut RestoreSession,
            mut tables: SideTableImages,
            after_bulk: impl FnOnce(&mut RestoreSession) -> Result<(), crate::format::SnapshotError>,
        ) -> Result<(), crate::format::SnapshotError> {
            use crate::format::SnapshotError;
            // Prune collected boot-native metadata before runtime function
            // clusters can reuse those slots, and restore relocated names.
            let shared = tables.function_state.shared.take();
            let native_names = tables.function_state.native_names.take();
            if interp.restore_native_names(native_names.as_deref()).is_err() {
                return Err(SnapshotError::Corrupt(
                    "side-table restore: malformed native names",
                ));
            }
            interp.restore_shared_machine(shared).map_err(|_| SnapshotError::Corrupt("invalid shared machine state"))?;
            // Arrays restores ordinary collections. Install the distinct
            // indexed owners immediately afterwards, before iterator restore.
            macro_rules! after_step {
                (Arrays) => { after_bulk(interp)?; };
                ($d other:ident) => {};
            }
            macro_rules! restore_step {
                $(( $section, $d current_interp:ident, $d current_tables:ident) => {{
                    $(let $field = $d current_tables.$field;)+
                    {
                        let $interp = &mut *$d current_interp;
                        $body
                    }
                    after_step!($section);
                    restore_step!($next, $d current_interp, $d current_tables);
                }};)*
                (End, $d current_interp:ident, $d current_tables:ident) => {};
            }
            restore_step!(Arrays, interp, tables);
            // RestoreSession::finish owns cross-table validation and migrations.
            Ok(())
        }
    };
}

macro_rules! define_restore_steps {
    ($($section:ident {
        image_field: $field:ident,
        builder: $builder:ident,
        live: [$($live:tt)*],
        bounds: [$($bounds:tt)*],
        gate: [$($gate:tt)*],
        restore: [$($next:ident, [$($consumed:ident),+], ($interp:ident) $body:block)?],
        $($rest:tt)*
    })*) => {
        define_restore_chain!(($); $($($section => $next [$($consumed),+] ($interp) $body)?) *);
    };
}
crate::snapshot_roster::snapshot_payloads!(define_restore_steps);

/// Rebuild a live [`Interp`] from a [`ValidatedSnapshot`]: a fresh
/// boot machine with the image's serializable state reinstated (the
/// arenas, stack, program symbol names, and metering state). The
/// boot-derived intrinsics/prototypes come from the fresh boot at their
/// deterministic slot indices, matching the image's boot region. See
/// [`RestoreSession::restore_snapshot_state`].
///
/// The proof wrapper prevents mutation between validation and restore.
/// Restoration remains fallible while the VM keeps belt-and-braces
/// revalidation for derived state; every such refusal is structured on all
/// build profiles.
pub fn image_to_interp(
    snapshot: ValidatedSnapshot,
) -> Result<Interp, crate::format::SnapshotError> {
    image_to_interp_inner(snapshot, false)
}

fn image_to_interp_inner(
    snapshot: ValidatedSnapshot,
    publication: bool,
) -> Result<Interp, SnapshotError> {
    let image = snapshot.into_image();
    let meter = image.meter.to_state();
    let (slots, chunks) = image.try_to_arenas()?;
    let mut interp = if publication {
        Interp::begin_publication_restore()
    } else {
        Interp::begin_restore()
    };
    interp
        .restore_snapshot_state(slots, chunks, image.stack, image.names, meter)
        .map_err(|_| SnapshotError::Corrupt("arena restore failed"))?;
    // The installed-names floor: adopt the live floor
    // when it traveled, so names interned during the last install pass
    // stay lazily installable exactly as they were live. Bounds were
    // validated at decode.
    if let Some(floor) = image.name_floor {
        if interp.restore_installed_names_floor(floor).is_err() {
            return Err(crate::format::SnapshotError::Corrupt(
                "installed-names floor does not restore",
            ));
        }
    }
    // The symbol-key id table (SYMB): re-bind each stored id to its
    // descriptor slot and reinstate the top-down mint counter, so a
    // symbol-keyed property reads back under the same id and a later
    // mint cannot reuse a stored number.
    if !interp
        .restore_symbol_key_table(image.symbols.next_id, &image.symbols.pairs)
        .is_ok()
    {
        return Err(crate::format::SnapshotError::Corrupt(
            "symbol-key table does not restore",
        ));
    }
    // The side-table ledger rows (arrays, collections, registry):
    // restored through the counted accessors so the side-ref page
    // counts rebuild in lockstep.
    restore_side_tables(&mut interp, side_tables_from!(image))?;
    finish_restore(interp)
}

// Keep the existing capability-refusal diagnostic on every adoption path,
// including lazy stores. Other cross-row failures use the session category.
fn finish_restore(session: RestoreSession) -> Result<Interp, SnapshotError> {
    session.finish().map_err(|error| {
        SnapshotError::Corrupt(if error.row == "promise_cluster" {
            "side-table restore: malformed promise capability"
        } else {
            "restore session did not validate"
        })
    })
}

/// Rebuild a machine from `XS_M` container bytes, enforcing the ironhorse
/// `VERS` discriminator, the callback-table `SIGN` signature, and the
/// cost-table version (all fail closed). The metering analogue of
/// `fxReadSnapshot`'s signature gate is the `METR` cost-table check.
pub fn from_snapshot_bytes(buf: &[u8], expected_sig: &Signature) -> Result<Interp, SnapshotError> {
    let snapshot = read_validated_machine(buf, expected_sig)?;
    image_to_interp(snapshot)
}

/// Rebuild a machine from a snapshot file. Streams the file into memory,
/// then decodes and reinstates it (the arenas are already an in-memory
/// image; the on-the-fly discipline that matters for the CAS is on the
/// *write* path, where the digest is computed without re-buffering).
pub fn from_snapshot_file(
    mut file: File,
    expected_sig: &Signature,
) -> Result<Interp, MachineSnapshotError> {
    use std::io::Read;
    let mut buf = Vec::new();
    file.read_to_end(&mut buf)?;
    Ok(from_snapshot_bytes(&buf, expected_sig)?)
}

/// Restore a machine from a CAS-stored snapshot blob (`{cas_dir}/{sha256}`).
pub fn resume_from_cas(
    cas_dir: &Path,
    sha256: &str,
    expected_sig: &Signature,
) -> Result<Interp, MachineSnapshotError> {
    if sha256.len() != 64
        || !sha256
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(SnapshotError::Corrupt("CAS digest is not canonical SHA-256").into());
    }
    let bytes = std::fs::read(cas_dir.join(sha256))?;
    if crate::sha256::hex_sha256(&bytes) != sha256 {
        return Err(SnapshotError::Corrupt("CAS content digest mismatch").into());
    }
    Ok(from_snapshot_bytes(&bytes, expected_sig)?)
}

// --- the store-backed checkpoint surface
//
// The blob verbs above serialize the whole heap every time; these
// verbs pair a machine with a `HeapStore` so that after one full
// write, every later checkpoint commits only the pages and extents the
// machine actually dirtied since the previous one. Same suspend-point
// contract as the blob path: a checkpoint is taken at machine
// quiescence between cranks, never mid-dispatch.

/// Which store a lazily resumed machine's page source reads from, so the
/// session can tell whether a commit advanced the machine's own backing.
/// Under the store-seam design's trust model a store has one writer (the
/// SQLite backend's exclusive lock, the file store's single-writer rule),
/// so a bound session's fault reads its row without re-checking the store's
/// epoch or commit token; a session whose store moved is refused by the
/// checkpoint's pairing.
///
/// An unbound machine ([`StoreSession::into_machine`]) has no checkpoint
/// left to refuse it, and still faults from this store until it is rebound
/// or dropped: its faults check the pairing instead ([`Self::unbound`]).
struct LazyPin {
    verified_free_inventory: bool,
    /// The (epoch, token) of the store state the machine's backing
    /// describes: the one the session resumed from, advanced by each
    /// checkpoint that lands in the pinned store.
    backed: (u64, CommitToken),
    /// Shared with the page source. The session's tracking sets it as it
    /// is dropped (so at [`StoreSession::into_machine`]) to the states the
    /// machine can fault from, [`Self::backed`] and the session's own last
    /// commit, after which every fault first checks that the store holds
    /// one of them, so another session's commit to the same store refuses
    /// the unbound machine's next fault rather than mixing the two commits'
    /// rows into a heap that a later rebind or snapshot would persist.
    ///
    /// The session's own commit counts because a commit that reached the
    /// pinned store through a forwarding wrapper leaves [`Self::backed`]
    /// behind; its token is random, so a store holds it only by holding
    /// that commit, and a page none of the session's commits since
    /// [`Self::backed`] wrote reads as the backing describes it (the pages
    /// they wrote stay resident).
    unbound: std::rc::Rc<std::cell::Cell<Option<UnboundPairing>>>,
    /// Address of the pinned store's data (the `S` inside the
    /// `Rc<RefCell<S>>` the page source reads through). The session
    /// advances the machine's backing after a commit only when the
    /// committed store IS the pinned store: a commit into a
    /// byte-identical twin store passes succession, but advancing the
    /// backing would let the machine evict pages the pinned store does
    /// not hold. Compared by address rather than by re-reading the
    /// manifest because during a same-store commit the caller
    /// necessarily holds the `RefCell`'s mutable borrow to pass
    /// `&mut dyn HeapStore`, so any probe through the `RefCell` would
    /// re-enter it. The `Rc` held by the page source keeps the
    /// allocation alive for the pin's whole lifetime, so the address
    /// cannot be recycled. A caller that commits through a forwarding
    /// wrapper around the pinned store fails the comparison, so the
    /// commit is acknowledged conservatively: the pages it wrote stay
    /// resident and unevictable instead of being re-faulted from a
    /// backing that does not hold them.
    store_addr: *const (),
    /// Committed extent geometry for typed point validation on M4P1.
    indexed_chunk_len: Option<std::rc::Rc<std::cell::Cell<u64>>>,
}

/// The store states an unbound machine may fault from: its backing's, then
/// its session's own last commit or adoption. See [`LazyPin::unbound`].
type UnboundPairing = [(u64, CommitToken); 2];

/// The panic payload a store-backed page source unwinds with when a row
/// read fails (a missing row, an I/O error, or a fault while the caller
/// holds the store for a commit, an engine defect reported as
/// [`StoreError::EngineInvariant`]): the store's own error, so the resume
/// paths and the host can report it as a [`StoreError`] rather than a
/// crashed crank. Raised with [`std::panic::resume_unwind`], which skips
/// the panic hook, and caught with [`catch_store_fault`] or
/// [`store_fault_of`]; every catch site between the fault and the host
/// re-raises a payload it does not recognize. A host catches it around
/// whatever runs the machine, because one that escapes ends its thread
/// without the panic hook's message. A machine a fault unwound out of is
/// mid-crank and must be rewound, like any other crashed crank;
/// [`begin_store_session`] lets the fault unwind and drops the machine.
#[derive(Debug)]
pub struct StoreFault(pub StoreError);

/// The [`StoreError`] a caught panic payload carries, if it is a
/// [`StoreFault`]; any other payload comes back unchanged for the caller
/// to re-raise.
pub fn store_fault_of(
    payload: Box<dyn std::any::Any + Send>,
) -> Result<StoreError, Box<dyn std::any::Any + Send>> {
    payload.downcast::<StoreFault>().map(|fault| fault.0)
}

/// Run `f`, turning a [`StoreFault`] unwind into its error and re-raising
/// every other panic.
pub fn catch_store_fault<T>(f: impl FnOnce() -> Result<T, StoreError>) -> Result<T, StoreError> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(result) => result,
        Err(payload) => match store_fault_of(payload) {
            Ok(error) => Err(error),
            Err(payload) => std::panic::resume_unwind(payload),
        },
    }
}

/// A machine's binding to one store: the session **owns the machine**,
/// so a dirty set can only ever be committed by the session that
/// watched it accumulate. A second session cannot consume the same
/// machine's dirty bits while another store still needs them. The session also
/// records the store's [`CommitToken`], and every checkpoint and
/// collection compares the stored (epoch, token) pair with its own first.
/// A store at another epoch (a copy that has since taken a commit of its
/// own, say) fails a checkpoint with [`StoreError::EpochMismatch`]; one at
/// the session's epoch but with another token (an equal-epoch fork, a
/// diverged copy, a foreign store) fails it with
/// [`StoreError::BaselineMismatch`], as either fails a collection.
///
/// Obtained from [`begin_store_session`] (full first write into an
/// empty store) or [`resume_from_store`]/[`resume_from_store_lazy`]
/// (adopting a store's content). [`StoreSession::into_machine`]
/// unbinds — after which the machine's dirty bits no longer describe
/// any store baseline, and the only safe re-binding is a fresh full
/// write or a resume.
pub struct StoreSession {
    interp: Interp,
    tracking: StoreTracking,
}

/// A lazy session's machine can outlive its tracking (through
/// [`StoreSession::into_machine`], or taken out of the session any other
/// way): arm the unbound machine's pairing check as the tracking goes.
impl Drop for StoreTracking {
    fn drop(&mut self) {
        if let Some(pin) = &self.pin {
            pin.unbound
                .set(Some([pin.backed, (self.epoch, self.token)]));
        }
    }
}

struct StagedCollection {
    expected: PublicationHead,
    retired: Option<mutable_map::Header>,
}

type CanonicalArrays = Rc<RefCell<Option<Vec<crate::image::ArrayImage>>>>;

struct StoreTracking {
    indexed_publication: bool,
    mutable_publication: bool,
    cursor_publication: bool,
    reference_publication: bool,
    collection_profile: Option<PublicationProfile>,
    staged_collection: Option<StagedCollection>,
    mutable_small_lengths: Option<[usize; SMALL_SECTION_COUNT]>,
    canonical_arrays: Option<CanonicalArrays>,
    // Only indexed sessions retain an owner set. A collected owner is
    // retired before a later incarnation can reuse its stored rows.
    durable_trial_maps: std::collections::BTreeSet<u32>,
    backing_authority: Option<ironhorse_vm::BackingCommitAuthority>,
    snapshot_baseline: ironhorse_vm::SnapshotBaseline,
    epoch: u64,
    /// The token of the commit this session last made or adopted.
    token: CommitToken,
    /// Where this session's commit tokens come from.
    tokens: Box<dyn CommitTokenSource>,
    /// Present on lazily resumed sessions: a checkpoint that lands in
    /// the pinned store advances the machine's backing to the committed
    /// geometry, so the rows it wrote become evictable and re-faultable.
    pin: Option<LazyPin>,
    /// Slot pages dirtied (or grown) since the last collection this
    /// session ran — the generational collector's candidate set,
    /// accumulated from each checkpoint's traveling page rows and
    /// cleared when a collection consumes it. A fresh RESUME starts
    /// empty (a generational pass right after resume frees nothing —
    /// retention-only, sound).
    gen_dirty: std::collections::BTreeSet<u32>,
    /// The store's small-state section digests as of this session's last
    /// commit or adoption: computed at begin, read from the store by the
    /// first checkpoint after a resume, and advanced by each successful
    /// checkpoint. A checkpoint sends only the sections whose digests
    /// changed. The pairing check keeps them exact: a checkpoint proceeds
    /// only while the store holds the state this session last committed,
    /// so a commit that failed, landed or not, leaves nothing to rebuild.
    section_digests: Option<[[u8; 32]; SMALL_SECTION_COUNT]>,
    /// The machine's acknowledgement of the free list as the store holds
    /// it, `free_len` entries long: the arena's low-water mark since then
    /// names the segments a checkpoint ships.
    free_ack: ironhorse_vm::FreeListAck,
    free_len: u32,
    /// Total COMPLETED cranks the STORE has absorbed — the durable
    /// counter the cadence schedule is derived from (store schema 8).
    /// Seeded from the manifest at begin/resume and written back by
    /// every checkpoint, so it survives a suspend and the schedule
    /// cannot fork across one.
    ///
    /// The session does not advance this itself: it has no notion of a
    /// crank. The caller that does — `PersistentMachine` — sets it with
    /// [`StoreSession::set_cranks`] before checkpointing.
    cranks: u64,
    collect_every: u32,
    collections: u64,
}

impl std::fmt::Debug for StoreSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoreSession")
            .field("epoch", &self.tracking.epoch)
            .field("token", &self.tracking.token)
            .finish_non_exhaustive()
    }
}

impl StoreSession {
    /// The store epoch this session last committed or adopted.
    pub fn epoch(&self) -> u64 {
        self.tracking.epoch
    }

    /// The commit token of the store state this session last committed or
    /// adopted.
    pub fn token(&self) -> CommitToken {
        self.tracking.token
    }

    /// Draw this session's later commit tokens from `source`. A resumed
    /// session draws from [`RandomTokens`] until this is called, and on a
    /// target where that refuses (`wasm32-unknown-unknown`) its first
    /// checkpoint refuses with [`StoreError::TokenSource`], leaving the
    /// session paired with its store; the embedder sets its host's source
    /// here before checkpointing. The source must keep tokens distinct
    /// ([`CommitTokenSource`]); a reproducible one, as tests use, gives up
    /// the distinctness the pairing relies on.
    pub fn set_token_source(&mut self, source: Box<dyn CommitTokenSource>) {
        self.tracking.tokens = source;
    }

    /// Total COMPLETED cranks this store has absorbed — the durable
    /// counter a cadence schedule must key off if it is to survive a
    /// suspend (see [`StoreManifest::cranks`]).
    pub fn cranks(&self) -> u64 {
        self.tracking.cranks
    }

    /// Record the store's completed-crank total, to be written by the
    /// next checkpoint. The session cannot derive this — it has no
    /// notion of a crank — so the caller that does owns it.
    pub fn set_cranks(&mut self, cranks: u64) {
        self.tracking.cranks = cranks;
    }

    /// Collection cadence committed at genesis (zero disables scheduling).
    pub fn collect_every(&self) -> u32 {
        self.tracking.collect_every
    }

    /// Durable collection events, including explicit collections.
    pub fn collections(&self) -> u64 {
        self.tracking.collections
    }

    /// Record a completed collection before checkpointing it atomically.
    pub fn set_collections(&mut self, collections: u64) {
        self.tracking.collections = collections;
    }

    /// The bound machine.
    pub fn machine(&self) -> &Interp {
        &self.interp
    }

    /// The bound machine, mutably (run cranks through this).
    pub fn machine_mut(&mut self) -> &mut Interp {
        &mut self.interp
    }

    /// Run a provisional delivery on an attached indexed publication history.
    /// Only an explicit `DeliveryError::UnchangedAdmission` permits reusing
    /// the session after refusal. Otherwise reconstruct it from the committed
    /// publication head before retrying.
    pub fn run_indexed_delivery(
        &mut self,
        bytecode: &[u8],
        names: &[ironhorse_vm::SymbolName],
        limits: ironhorse_vm::DeliveryLimits,
        control: ironhorse_vm::DeliveryControl,
    ) -> Result<Result<ironhorse_vm::DeliveryOutcome, ironhorse_vm::DeliveryError>, StoreError>
    {
        let Some(authority) = self
            .tracking
            .backing_authority
            .as_ref()
            .filter(|_| self.tracking.indexed_publication)
        else {
            return Err(StoreError::Unsupported(
                "indexed publication session required",
            ));
        };
        catch_store_fault(|| {
            Ok(self.interp.run_indexed_native_delivery(
                authority,
                bytecode,
                names,
                limits,
                control,
                |payload| payload.is::<StoreFault>(),
            ))
        })
    }

    /// Run an authorized child delivery on the attached publication history.
    /// After a store fault or a guest delivery error other than
    /// `DeliveryError::UnchangedAdmission`, restore the committed head before retrying.
    pub fn run_indexed_child_delivery(
        &mut self,
        script: &ironhorse_vm::aot::AuthorizedCombinedScript<'_, '_>,
        limits: ironhorse_vm::DeliveryLimits,
        control: ironhorse_vm::DeliveryControl,
        catalog: std::rc::Rc<ironhorse_vm::aot::NativeChildCatalog>,
    ) -> Result<Result<ironhorse_vm::DeliveryOutcome, ironhorse_vm::DeliveryError>, StoreError>
    {
        self.run_authorized_indexed_child(|interp, authority| {
            script.run_indexed_child_delivery(
                interp,
                authority,
                limits,
                control,
                catalog,
                |payload| payload.is::<StoreFault>(),
            )
        })
    }

    /// Run or replay a retained authorized child delivery on the attached history.
    /// The backing and recovery rules are the same as for a borrowed entry.
    pub fn run_indexed_owned_child_delivery(
        &mut self,
        script: &ironhorse_vm::aot::OwnedAuthorizedCombinedScript,
        limits: ironhorse_vm::DeliveryLimits,
        control: ironhorse_vm::DeliveryControl,
        catalog: std::rc::Rc<ironhorse_vm::aot::NativeChildCatalog>,
    ) -> Result<Result<ironhorse_vm::DeliveryOutcome, ironhorse_vm::DeliveryError>, StoreError>
    {
        self.run_authorized_indexed_child(|interp, authority| {
            script.run_indexed_child_delivery(
                interp,
                authority,
                limits,
                control,
                catalog,
                |payload| payload.is::<StoreFault>(),
            )
        })
    }

    fn run_authorized_indexed_child(
        &mut self,
        run: impl FnOnce(
            &mut Interp,
            &ironhorse_vm::BackingCommitAuthority,
        ) -> Result<ironhorse_vm::DeliveryOutcome, ironhorse_vm::DeliveryError>,
    ) -> Result<Result<ironhorse_vm::DeliveryOutcome, ironhorse_vm::DeliveryError>, StoreError>
    {
        let Some(authority) = self
            .tracking
            .backing_authority
            .as_ref()
            .filter(|_| self.tracking.indexed_publication)
        else {
            return Err(StoreError::Unsupported(
                "indexed publication session required",
            ));
        };
        catch_store_fault(|| Ok(run(&mut self.interp, authority)))
    }

    /// Stage an exact collection at the committed head of a collection trial.
    /// The caller must discard and reattach the session after a failed collection.
    pub fn run_indexed_collection(
        &mut self,
        store: &dyn HeapStore,
        expected: PublicationHead,
        limits: ironhorse_vm::DeliveryLimits,
    ) -> Result<Result<ironhorse_vm::DeliveryOutcome, ironhorse_vm::DeliveryError>, StoreError>
    {
        self.run_indexed_collection_with_geometry(
            store,
            expected,
            limits,
            ironhorse_vm::NativeCollectionGeometry::Trial,
        )
    }

    /// Stage exact collection using the geometry selected by the trusted catalog.
    pub fn run_indexed_collection_with_geometry(
        &mut self,
        store: &dyn HeapStore,
        expected: PublicationHead,
        limits: ironhorse_vm::DeliveryLimits,
        geometry: ironhorse_vm::NativeCollectionGeometry,
    ) -> Result<Result<ironhorse_vm::DeliveryOutcome, ironhorse_vm::DeliveryError>, StoreError>
    {
        self.run_indexed_collection_core(store, expected, limits, geometry, None)
    }

    /// Stage exact collection on a shared native child history bound to this
    /// catalog. Publication and recovery use the same boundary as standalone
    /// indexed collection.
    pub fn run_indexed_child_collection_with_geometry(
        &mut self,
        store: &dyn HeapStore,
        expected: PublicationHead,
        limits: ironhorse_vm::DeliveryLimits,
        geometry: ironhorse_vm::NativeCollectionGeometry,
        catalog: &ironhorse_vm::aot::NativeChildCatalog,
    ) -> Result<Result<ironhorse_vm::DeliveryOutcome, ironhorse_vm::DeliveryError>, StoreError>
    {
        self.run_indexed_collection_core(store, expected, limits, geometry, Some(catalog))
    }

    fn run_indexed_collection_core(
        &mut self,
        store: &dyn HeapStore,
        expected: PublicationHead,
        limits: ironhorse_vm::DeliveryLimits,
        geometry: ironhorse_vm::NativeCollectionGeometry,
        catalog: Option<&ironhorse_vm::aot::NativeChildCatalog>,
    ) -> Result<Result<ironhorse_vm::DeliveryOutcome, ironhorse_vm::DeliveryError>, StoreError>
    {
        use ironhorse_vm::{
            DeliveryCompletion, DeliveryError, DeliveryOutcome, NativeCollectionError,
        };

        let (Some(profile), Some(authority)) = (
            self.tracking.collection_profile,
            self.tracking.backing_authority.as_ref(),
        ) else {
            return Err(StoreError::Unsupported(
                "collection publication session required",
            ));
        };
        let supplied: *const dyn HeapStore = store;
        if !self.tracking.pin.as_ref().is_some_and(|pin| {
            supplied.cast::<()>() == pin.store_addr
                && pin.backed == (self.tracking.epoch, self.tracking.token)
        }) {
            return Err(StoreError::Unsupported(
                "collection requires the original backing",
            ));
        }
        let metadata = store.read_publication_metadata(profile)?;
        metadata.check_head(expected)?;
        let manifest = store.manifest()?;
        check_pairing(&self.tracking, &manifest)?;
        metadata.check_checkpoint(manifest.token, manifest.cranks)?;
        if !self.interp.is_publication_quiescent()
            || self.tracking.staged_collection.is_some()
            || self.tracking.cranks != manifest.cranks
            || self.tracking.collections != manifest.collections
            || !self.interp.mutable_map_deltas().is_empty()
            || !self.interp.slots().dirty_pages().is_empty()
            || !self.interp.chunks().dirty_extents().is_empty()
        {
            return Err(StoreError::MachineNotQuiescent);
        }
        let prior_sections = match self.tracking.section_digests {
            Some(digests) => digests,
            None => store.small_section_hashes()?,
        };
        let dirty = self
            .interp
            .snapshot_dirty_sections(&self.tracking.snapshot_baseline);
        let (small, dirty) = if store.supports_array_owner_proof_publication() {
            let mut touched_arguments = false;
            if dirty.contains(ironhorse_vm::SnapshotSection::Arrays) {
                for owner in self
                    .interp
                    .touched_array_owners(&self.tracking.snapshot_baseline)
                    .ok_or(StoreError::MachineNotQuiescent)?
                {
                    if !self.interp.array_owner_is_arguments(owner) {
                        return Err(StoreError::MachineNotQuiescent);
                    }
                    touched_arguments = true;
                }
            }
            proof_arguments_state(
                &self.interp,
                &self.tracking.snapshot_baseline,
                dirty,
                touched_arguments,
                None,
            )
        } else {
            (small_state_of(&self.interp, dirty), dirty)
        };
        for section in crate::store_sections::SmallSection::ALL {
            if dirty.contains(section.vm_section()) {
                let bytes = small.encode_section_for_profile(section, true);
                let digest = crate::store_sections::section_hash(section, &bytes);
                if digest != prior_sections[section.id() as usize] {
                    return Err(StoreError::MachineNotQuiescent);
                }
            }
        }
        let collections = manifest
            .collections
            .checked_add(1)
            .ok_or(StoreError::Unsupported("collection count exhausted"))?;
        let result = catch_store_fault(|| {
            let limits = geometry.limits(limits.fuel);
            Ok(match catalog {
                Some(catalog) => self.interp.collect_native_indexed_child_with_geometry(
                    authority,
                    manifest.epoch,
                    limits,
                    geometry,
                    catalog,
                ),
                None => self.interp.collect_native_indexed_with_geometry(
                    authority,
                    manifest.epoch,
                    limits,
                    geometry,
                ),
            })
        })?;
        let outcome = match result {
            Ok(outcome) => outcome,
            Err(NativeCollectionError::Budget {
                receipt,
                attempted_raw,
            }) => {
                return Ok(Err(DeliveryError::Fuel {
                    attempted_raw: u64::try_from(attempted_raw).ok(),
                    attempted_whole: u64::try_from(attempted_raw >> 16).ok(),
                    last_settled_raw: receipt.raw,
                }));
            }
            Err(NativeCollectionError::Boundary) => return Err(StoreError::MachineNotQuiescent),
            Err(NativeCollectionError::ChildHistory) => {
                return Ok(Err(DeliveryError::UnchangedAdmission(
                    ironhorse_vm::Halt::Refused("delivery:child-history"),
                )));
            }
            Err(NativeCollectionError::Attachment) => {
                return Err(StoreError::Unsupported(
                    "collection backing authority mismatch",
                ));
            }
            Err(NativeCollectionError::Geometry) => {
                return Err(StoreError::Unsupported("collection geometry limit"));
            }
            Err(NativeCollectionError::Lookup(_) | NativeCollectionError::InvalidGraph) => {
                return Err(StoreError::Snapshot(SnapshotError::Corrupt(
                    "invalid indexed collection traversal",
                )));
            }
        };
        self.tracking.section_digests = Some(prior_sections);
        self.tracking.collections = collections;
        self.tracking.staged_collection = Some(StagedCollection {
            expected,
            retired: outcome.retired,
        });
        self.tracking.gen_dirty.clear();
        Ok(Ok(DeliveryOutcome {
            completion: DeliveryCompletion::Return,
            receipt: outcome.receipt,
            outputs: Vec::new(),
            dispatched: 0,
            gross_raw: outcome.gross_raw,
        }))
    }

    /// Stage eligible finalization callbacks and the jobs they enqueue.
    pub fn run_indexed_notification(
        &mut self,
        limits: ironhorse_vm::DeliveryLimits,
        control: ironhorse_vm::DeliveryControl,
    ) -> Result<Result<ironhorse_vm::DeliveryOutcome, ironhorse_vm::DeliveryError>, StoreError>
    {
        let Some(authority) = self
            .tracking
            .backing_authority
            .as_ref()
            .filter(|_| self.tracking.collection_profile.is_some())
        else {
            return Err(StoreError::Unsupported(
                "collection publication session required",
            ));
        };
        catch_store_fault(|| {
            Ok(self
                .interp
                .run_indexed_native_notification(authority, limits, control, |payload| {
                    payload.is::<StoreFault>()
                }))
        })
    }

    /// Stage eligible callbacks and their jobs under the shared-child catalog.
    /// As with ordinary notification, the caller owns publication and rewind.
    pub fn run_indexed_child_notification(
        &mut self,
        limits: ironhorse_vm::DeliveryLimits,
        control: ironhorse_vm::DeliveryControl,
        catalog: std::rc::Rc<ironhorse_vm::aot::NativeChildCatalog>,
    ) -> Result<Result<ironhorse_vm::DeliveryOutcome, ironhorse_vm::DeliveryError>, StoreError>
    {
        let Some(authority) = self
            .tracking
            .backing_authority
            .as_ref()
            .filter(|_| self.tracking.collection_profile.is_some())
        else {
            return Err(StoreError::Unsupported(
                "collection publication session required",
            ));
        };
        catch_store_fault(|| {
            Ok(self.interp.run_indexed_native_child_notification(
                authority,
                limits,
                control,
                catalog,
                |payload| payload.is::<StoreFault>(),
            ))
        })
    }

    /// Unbind, discarding the store baseline. The returned machine's
    /// dirty bits are meaningless as an incremental baseline.
    ///
    /// A lazily resumed machine still faults from the session's store; from
    /// here on each fault first checks that the store holds the state the
    /// machine's backing describes or the session's own last commit, and
    /// unwinds with a [`StoreFault`] carrying [`StoreError::EpochMismatch`]
    /// or [`StoreError::BaselineMismatch`] once it holds neither. The
    /// session's tracking arms that check as it goes, so a machine taken out
    /// of a session some other way is checked from the session's drop on.
    pub fn into_machine(self) -> Interp {
        self.interp
    }
}

/// The manifest of the machine's current arenas at `epoch`. The field
/// formulas are exactly [`MachineImage::from_arenas`]'s, so a store
/// checkpointed incrementally exports byte-identically to a blob
/// written by [`MachineSnapshot::write_snapshot`].
fn manifest_of(interp: &Interp, signature: &Signature, epoch: u64, cranks: u64) -> StoreManifest {
    StoreManifest {
        version: crate::format::Version::current(),
        store_schema: STORE_SCHEMA_VERSION,
        signature: signature.clone(),
        creation: crate::image::CreationParams {
            initial_slot_count: interp.slots().capacity(),
            initial_chunk_bytes: interp.chunks().byte_size() as u32,
        },
        slot_count: interp.slots().capacity(),
        slot_live: interp.slots().live_count(),
        chunk_len: interp.chunks().byte_size() as u64,
        free_len: interp.slots().free_list_len() as u32,
        epoch,
        cranks,
        collect_every: 0,
        collections: 0,
        // Minted by the checkpoint that builds the batch.
        token: CommitToken::ZERO,
    }
}

/// Bind a machine to an **empty** store with a full epoch-1 write and
/// return the session for later incremental checkpoints. A store that
/// already holds an epoch is refused ([`StoreError::NotEmpty`]) —
/// adopting existing content is [`resume_from_store`]'s job.
///
/// A machine unbound from an earlier lazy session is read in full from
/// that session's store first; a row read that fails there unwinds as a
/// [`StoreFault`] rather than returning, and the machine goes with it.
pub fn begin_store_session(
    interp: Interp,
    signature: &Signature,
    store: &mut dyn HeapStore,
) -> Result<StoreSession, (Interp, StoreError)> {
    begin_store_session_with_cadence(interp, signature, store, 0)
}

/// Bind a fresh store with its immutable collection cadence.
pub fn begin_store_session_with_cadence(
    interp: Interp,
    signature: &Signature,
    store: &mut dyn HeapStore,
    collect_every: u32,
) -> Result<StoreSession, (Interp, StoreError)> {
    begin_store_session_with_tokens(
        interp,
        signature,
        store,
        collect_every,
        Box::new(RandomTokens),
    )
}

/// Bind a fresh store with its immutable collection cadence, drawing the
/// session's commit tokens, the first included, from `tokens` rather than
/// [`RandomTokens`]. On a target where [`RandomTokens`] refuses
/// (`wasm32-unknown-unknown`) the embedder supplies its host's randomness
/// here. The source must keep tokens distinct ([`CommitTokenSource`]). One
/// that cannot mint is refused with its own error, or with
/// [`StoreError::TokenSource`], before the machine is touched.
pub fn begin_store_session_with_tokens(
    mut interp: Interp,
    signature: &Signature,
    store: &mut dyn HeapStore,
    collect_every: u32,
    tokens: Box<dyn CommitTokenSource>,
) -> Result<StoreSession, (Interp, StoreError)> {
    match begin_store_core(&mut interp, signature, store, collect_every, tokens, None) {
        Ok(tracking) => Ok(StoreSession { interp, tracking }),
        Err(error) => Err((interp, error)),
    }
}

/// Consume a private initializer and install its point-indexed history.
/// Only indexed attachment may expose the resulting machine. Returning the
/// offline interpreter would leave it using the unpartitioned collection.
pub fn bootstrap_mutable_publication(
    mut interp: Interp,
    signature: &Signature,
    store: &mut dyn HeapStore,
    profile: crate::publication::PublicationProfile,
    initial_transaction: &[u8],
) -> Result<(), StoreError> {
    if !store.supports_mutable_publication() || !store.supports_slot_records() {
        return Err(StoreError::Unsupported(
            "mutable publication store required",
        ));
    }
    initialize_publication(&mut interp, signature, store, profile, initial_transaction).map(drop)
}

/// Initialize a fresh native-delivery trial history with frontier zero.
pub fn begin_publication_store_session(
    mut interp: Interp,
    signature: &Signature,
    store: &mut dyn HeapStore,
    profile: crate::publication::PublicationProfile,
    initial_transaction: &[u8],
) -> Result<StoreSession, (Interp, StoreError)> {
    if store.supports_mutable_publication() {
        return Err((
            interp,
            StoreError::Unsupported("use bootstrap_mutable_publication"),
        ));
    }
    match initialize_publication(&mut interp, signature, store, profile, initial_transaction) {
        Ok(tracking) => Ok(StoreSession { interp, tracking }),
        Err(error) => Err((interp, error)),
    }
}

fn initialize_publication(
    interp: &mut Interp,
    signature: &Signature,
    store: &mut dyn HeapStore,
    profile: crate::publication::PublicationProfile,
    initial_transaction: &[u8],
) -> Result<StoreTracking, StoreError> {
    let publication = crate::publication::PublicationCommit::Bootstrap {
        profile,
        transaction: initial_transaction,
    };
    begin_store_core(
        interp,
        signature,
        store,
        0,
        Box::new(RandomTokens),
        Some(&publication),
    )
}

fn begin_store_core(
    interp: &mut Interp,
    signature: &Signature,
    store: &mut dyn HeapStore,
    collect_every: u32,
    mut tokens: Box<dyn CommitTokenSource>,
    publication: Option<&crate::publication::PublicationCommit<'_>>,
) -> Result<StoreTracking, StoreError> {
    if publication.is_none()
        && (store.supports_mutable_publication()
            || (store.supports_slot_records() && store.is_publication_store()?))
    {
        return Err(StoreError::Unsupported(
            "indexed publication bootstrap required",
        ));
    }
    if let Some(crate::publication::PublicationCommit::Bootstrap { profile, .. }) = publication {
        crate::mutable_map::check_mode(store, signature, profile)?;
    }
    if publication.is_some() && interp.has_pending_jobs() {
        return Err(StoreError::MachineNotQuiescent);
    }
    match store.manifest() {
        Err(StoreError::Empty) => {}
        Ok(m) => return Err(StoreError::NotEmpty { epoch: m.epoch }),
        Err(e) => return Err(e),
    }
    // Mint the first token before touching the machine: a source that
    // cannot mint hands it back as it came, its backing and dirt intact.
    let token = mint_token(&mut *tokens, CommitToken::ZERO)?;
    // The persist gate, on the data path: the ONLY way to
    // an image of this machine is the gated `snapshot_image`, whose
    // refusals are re-phrased as `StoreError`s so the machine travels
    // back beside them. Its predicates, in order: a QUIESCENT crank
    // boundary (a halted crank may leave pending
    // microtasks, a populated call stack, live handlers, a set
    // exception and a mid-frame value stack, and even a table-empty
    // halt leaves the boundary registers rooted, hence the lifecycle
    // latch; the managed lifecycle rewinds halted cranks),
    // unsupported live state refused by row name, and
    // the stored-key-id audit of the image itself.
    //
    // A machine unbound from an earlier lazy session faults its remaining
    // pages in from that session's store here. A read that fails unwinds
    // as a [`StoreFault`] and takes the machine with it: the fault can
    // interrupt the image mid-walk (a property-index synchronization,
    // say), so the machine cannot travel back as a usable one beside an
    // error, and the error is the old store's, not this one's.
    let image = if publication.is_some() {
        if !interp.is_publication_quiescent() {
            Err(MachineSnapshotError::NotQuiescent)
        } else if let Some(row) = interp.stored_unpersistable_row_for_publication(false) {
            Err(MachineSnapshotError::PendingStateUnsupported { row })
        } else {
            snapshot_image_after_gate(interp, signature)
        }
    } else {
        interp.snapshot_image(signature)
    };
    let image = match image {
        Ok(image) => image,
        Err(MachineSnapshotError::NotQuiescent) => {
            return Err(StoreError::MachineNotQuiescent);
        }
        Err(MachineSnapshotError::PendingStateUnsupported { row }) => {
            return Err(StoreError::PendingStateUnsupported { row });
        }
        Err(MachineSnapshotError::Snapshot(e)) => return Err(StoreError::Snapshot(e)),
        // Unreachable for `Interp` (`snapshot_image` does no I/O); kept
        // so the match stays exhaustive if the error type grows an arm.
        Err(MachineSnapshotError::Io(e)) => return Err(StoreError::Io(e.to_string())),
    };
    // A machine unbound from an earlier session may still carry that
    // session's lazy backing. The image above faulted every page in, each
    // fault checking that the old store still held the state the backing
    // describes or the old session's own last commit ([`LazyPin::unbound`]),
    // so stop relying on the backing now: nothing is evicted and nothing
    // faults from the old store again.
    interp.abandon_backing();
    let mut batch = crate::store::image_to_batch_with_cadence(
        &image,
        1,
        CommitToken::ZERO,
        collect_every,
        token,
    );
    // A failed commit hands the machine back with its dirt intact.
    // Fresh record-backed publication stores will attach under a lease after
    // this commit. Resident publication and legacy stores advertise no summary.
    let indexed_publication = store.supports_slot_records();
    match publication {
        Some(publication) if store.supports_mutable_publication() => {
            let mode = crate::mutable_map::Mode::for_store(store);
            let seed = crate::mutable_map::partition_seed(&mut batch, mode)?;
            crate::store::commit_mutable_with_retirement(
                store,
                crate::store::SessionCheckpoint::from_arena(
                    &batch,
                    interp.chunks(),
                    indexed_publication,
                ),
                Some(&seed),
                &[],
                None,
                publication,
                None,
                false,
            )?;
        }
        Some(publication) => crate::store::commit_session_publication(
            store,
            crate::store::SessionCheckpoint::from_arena(
                &batch,
                interp.chunks(),
                indexed_publication,
            ),
            publication,
        )?,
        None => store.commit(&batch)?,
    }
    // Only a successful commit clears the bitmaps: a failed commit
    // forgets nothing and the next attempt re-offers the same dirt.
    interp.acknowledge_arena_commit();
    // The epoch-1 batch carries the whole small state, so the stored
    // section digests are the ones it derives.
    let section_digests = crate::store_sections::split_small_state(&batch.small)
        .ok()
        .map(|sections| *crate::store_sections::SectionLeaves::from_payloads(&sections).hashes());
    // The full write dirtied EVERY page: the first generational pass
    // after a begin degenerates to a full partial collect, which is
    // exactly right for a fresh store.
    let gen_dirty: std::collections::BTreeSet<u32> =
        (0..crate::store::slot_page_count(batch.manifest.slot_count)).collect();
    let snapshot_baseline = interp.acknowledge_snapshot();
    Ok(StoreTracking {
        indexed_publication: false,
        mutable_publication: false,
        cursor_publication: false,
        reference_publication: false,
        collection_profile: None,
        staged_collection: None,
        mutable_small_lengths: None,
        canonical_arrays: None,
        durable_trial_maps: Default::default(),
        snapshot_baseline,
        gen_dirty,
        epoch: 1,
        token: batch.manifest.token,
        tokens,
        pin: None,
        backing_authority: None,
        section_digests,
        free_ack: interp.acknowledge_free_list(),
        free_len: batch.manifest.free_len,
        // A fresh store has absorbed no cranks; the first checkpoint
        // records however many the caller reports.
        cranks: 0,
        collect_every,
        collections: 0,
    })
}

/// Commit the machine's state since the session's last checkpoint:
/// the dirty slot pages and chunk extents, plus the whole (small)
/// manifest and small state. Returns the new epoch.
///
/// The session/store pairing is verified first — a store whose epoch
/// is not the session's fails closed with [`StoreError::EpochMismatch`],
/// and one at the session's epoch with another commit token with
/// [`StoreError::BaselineMismatch`], rather than absorbing a dirty set
/// computed against some other baseline (the missed-page corruption
/// this seam must make unrepresentable).
pub fn checkpoint_to_store(
    session: &mut StoreSession,
    signature: &Signature,
    store: &mut dyn HeapStore,
) -> Result<u64, StoreError> {
    checkpoint_to_store_core(
        &mut session.interp,
        &mut session.tracking,
        signature,
        store,
        None,
    )
}

/// Publish a quiescent trial session through the ordinary incremental heap
/// checkpoint, atomically with its consumed frontier and staged effects.
/// The session's crank count must equal that frontier after applying the
/// request. The backend enforces the equality under its commit isolation.
pub fn checkpoint_publication_to_store(
    session: &mut StoreSession,
    signature: &Signature,
    store: &mut dyn HeapStore,
    request: &crate::publication::PublicationRequest,
) -> Result<(), StoreError> {
    checkpoint_to_store_core(
        &mut session.interp,
        &mut session.tracking,
        signature,
        store,
        Some(&crate::publication::PublicationCommit::Publish(request)),
    )
    .map(|_| ())
}

fn checkpoint_to_store_core(
    interp: &mut Interp,
    tracking: &mut StoreTracking,
    signature: &Signature,
    store: &mut dyn HeapStore,
    publication: Option<&crate::publication::PublicationCommit<'_>>,
) -> Result<u64, StoreError> {
    let indexed_publication_store =
        store.supports_slot_records() && store.is_publication_store()?;
    if indexed_publication_store != tracking.indexed_publication
        || store.supports_mutable_publication() != tracking.mutable_publication
        || store.supports_cursor_publication() != tracking.cursor_publication
        || store.supports_reference_publication() != tracking.reference_publication
        || store.supports_collection_publication() != tracking.collection_profile.is_some()
        || store.supports_array_publication() != tracking.canonical_arrays.is_some()
        || (indexed_publication_store && publication.is_none())
    {
        return Err(StoreError::Unsupported(
            "indexed publication checkpoint required",
        ));
    }
    let landed_in_backing = {
        let committed: *const dyn HeapStore = &*store;
        tracking
            .pin
            .as_ref()
            .is_some_and(|pin| committed.cast::<()>() == pin.store_addr)
    };
    if tracking.canonical_arrays.is_some() && !landed_in_backing {
        return Err(StoreError::Unsupported(
            "indexed Arrays require the original backing",
        ));
    }
    let verified_free_inventory = tracking
        .pin
        .as_ref()
        .is_some_and(|pin| pin.verified_free_inventory);
    if verified_free_inventory && !landed_in_backing {
        return Err(StoreError::Unsupported(
            "verified free inventory requires checkpoint into its backing store",
        ));
    }
    if let Some(collection) = &tracking.staged_collection {
        if !matches!(publication, Some(crate::publication::PublicationCommit::Publish(request))
            if request.expected == collection.expected)
        {
            return Err(StoreError::Unsupported(
                "collection publication head mismatch",
            ));
        }
    }
    signature.check_boot()?;
    if let Some(authority) = &tracking.backing_authority {
        interp.check_backing_authority(authority).map_err(|_| {
            StoreError::Snapshot(SnapshotError::Corrupt(
                "commit authority does not match the machine's backing",
            ))
        })?;
    }
    // Runtime-interned property ids remain resumable: string keys live
    // in the NAME table (persisted every checkpoint via the small
    // state) and symbol keys travel in the SYMB table, so a live
    // machine's stored ids are always resumable by construction.
    // `begin_store_session`, `import_from_container` and publication
    // (`snapshot_image`, `write_snapshot`) keep the full-image audit;
    // resume trusts the store it adopts.
    //
    // The incremental path's gate. It cannot ride `snapshot_image`: a
    // checkpoint builds its batch from the DIRTY pages and the small
    // state, never from a full image, which is what keeps it O(dirty).
    // So the predicates run inline here, in the same order as the gated
    // image so a machine refuses by the same name on
    // either verb: the quiescence gate first (a halted
    // crank must be rewound, never checkpointed — see
    // begin_store_session), then the pending rows, walked over the
    // dirty pages only (the clean pages were admitted by the checkpoint
    // that committed them). The stored-key-id audit is not repeated
    // here: a live machine's stored ids come only from minting, and the
    // audit exists for bytes crossing into or out of a store, which
    // begin, import and publication run it on.
    let quiescent = if publication.is_some() {
        interp.is_publication_quiescent()
    } else {
        interp.is_quiescent()
    };
    if !quiescent {
        return Err(StoreError::MachineNotQuiescent);
    }
    let stored = store.manifest()?;
    if stored.epoch != tracking.epoch {
        return Err(StoreError::EpochMismatch {
            expected: tracking.epoch,
            found: stored.epoch,
        });
    }
    if stored.token != tracking.token {
        // Equal height, different lineage: a fork, a diverged copy, or a
        // foreign store — the case a bare epoch counter cannot see.
        return Err(StoreError::BaselineMismatch {
            expected: tracking.token.to_hex(),
            found: stored.token.to_hex(),
        });
    }
    // The paired writer already holds the backing's exclusive borrow. Use
    // its verified membership projection for point queries during the gate
    // and dirty-section extraction. The arena still decides when to query
    // committed membership and applies local allocation/sweep state first.
    if verified_free_inventory && !store.has_verified_free_inventory(&stored)? {
        return Err(StoreError::Unsupported(
            "verified free inventory is no longer available",
        ));
    }
    let lookup = |index| {
        store
            .committed_slot_is_free(index)
            .unwrap_or_else(|error| raise_store_fault(error))
    };
    let committed_is_free = verified_free_inventory.then_some(&lookup as &dyn Fn(u32) -> bool);
    let unpersistable = catch_store_fault(|| {
        Ok(if publication.is_some() {
            interp.stored_unpersistable_row_for_publication_with_membership(true, committed_is_free)
        } else {
            interp.stored_unpersistable_row_at_checkpoint()
        })
    })?;
    if let Some(row) = unpersistable {
        return Err(StoreError::PendingStateUnsupported { row });
    }
    let epoch = tracking.epoch.checked_add(1).ok_or(StoreError::Snapshot(
        crate::format::SnapshotError::Corrupt("store epoch exhausted"),
    ))?;
    // The stored section digests, read once after a resume and retained
    // from then on (see `StoreTracking::section_digests`).
    let prior_sections = match tracking.section_digests {
        Some(digests) => digests,
        None => {
            let digests = store.small_section_hashes()?;
            tracking.section_digests = Some(digests);
            digests
        }
    };
    let mut manifest = manifest_of(interp, signature, epoch, tracking.cranks);
    manifest.collect_every = tracking.collect_every;
    manifest.collections = tracking.collections;
    manifest.token = mint_token(&mut *tracking.tokens, tracking.token)?;

    // Dirty rows only — never the whole heap. `page_records`/
    // `extent_bytes` copy one page/extent out of the arena (dirty rows
    // are resident by construction, lazy or not), and the encoding is
    // the same canonical record codec the full path uses. The range
    // filter mirrors the chunk side's — the slot bitmap cannot exceed
    // the geometry today (slot space never shrinks), so it is the
    // same belt-and-braces, an unindexable panic traded for a row the
    // commit's row-index check would refuse.
    let (slot_pages, page_edges, indexed_slots) =
        if let Some(indices) = interp.slots().dirty_record_indices() {
            let committed: *const dyn HeapStore = &*store;
            if !tracking
                .pin
                .as_ref()
                .is_some_and(|pin| committed.cast::<()>() == pin.store_addr)
            {
                return Err(StoreError::Unsupported(
                    "indexed Maps require the original backing",
                ));
            }
            let dirty: Vec<_> = indices
                .into_iter()
                .map(|index| {
                    interp
                        .slots()
                        .slot_record_for_checkpoint(index)
                        .map(|slot| (index, slot))
                        .ok_or(StoreError::MissingRow("resident dirty slot record", index))
                })
                .collect::<Result<_, _>>()?;
            let (pages, edges, changes) = crate::store::prepare_indexed_slot_pages(
                store,
                stored.slot_count,
                manifest.slot_count,
                dirty.into_iter(),
            )?;
            (pages, edges, Some(changes))
        } else {
            let page_count = slot_page_count(manifest.slot_count);
            let mut page_edges: Vec<(u32, Vec<u32>)> = Vec::new();
            let slot_pages: Vec<(u32, Vec<u8>)> = interp
                .slots()
                .dirty_pages()
                .into_iter()
                .filter(|&p| p < page_count)
                .map(|page| {
                    let records = interp.slots().page_records(page);
                    // The page-edge summary falls out of the records
                    // already in hand — a pure function of page content.
                    page_edges.push((page, derive_page_edges(page, &records)));
                    let mut bytes =
                        Vec::with_capacity(records.len() * crate::slot_codec::SLOT_RECORD_BYTES);
                    for slot in &records {
                        crate::slot_codec::encode_slot(slot, &mut bytes);
                    }
                    (page, bytes)
                })
                .collect();
            (slot_pages, page_edges, None)
        };
    // The chunk bitmap tracks the current geometry (compaction resizes
    // it), so every dirty extent is in range by construction; the
    // guard is belt-and-braces against a future bitmap bug.
    let ext_count = chunk_extent_count(manifest.chunk_len);
    let chunk_extents: Vec<(u32, Vec<u8>)> = interp
        .chunks()
        .dirty_extents()
        .into_iter()
        .filter(|&e| e < ext_count)
        .map(|e| (e, interp.chunks().extent_bytes(e)))
        .collect();

    // Select before extraction and encoding; hash only dirty candidates.
    let dirty = interp.snapshot_dirty_sections(&tracking.snapshot_baseline);
    use ironhorse_vm::SnapshotSection::{ArgumentsBrands, Arrays};
    let proof_arrays = store.supports_array_owner_proof_publication();
    let array_projection_candidate = !proof_arrays
        && tracking.canonical_arrays.is_some()
        && (dirty.contains(Arrays) || dirty.contains(ArgumentsBrands));
    let proof_array_candidate =
        proof_arrays && (dirty.contains(Arrays) || dirty.contains(ArgumentsBrands));
    let owners: Vec<_> = if proof_array_candidate {
        interp
            .touched_array_owners(&tracking.snapshot_baseline)
            .ok_or(StoreError::Unsupported(
                "proof Array checkpoint baseline changed",
            ))?
            .collect()
    } else {
        Vec::new()
    };
    let (mut small, physical_dirty) = catch_store_fault(|| {
        Ok(if proof_array_candidate {
            let touched_arguments = owners
                .iter()
                .any(|&owner| interp.array_owner_is_arguments(owner));
            proof_arguments_state(
                interp,
                &tracking.snapshot_baseline,
                dirty,
                touched_arguments,
                committed_is_free,
            )
        } else {
            let extract = if array_projection_candidate {
                dirty.with(ArgumentsBrands).with(Arrays)
            } else {
                dirty
            };
            (
                small_state_with_membership(interp, extract, committed_is_free),
                dirty,
            )
        })
    })?;
    let mut proof_previous = Vec::new();
    let mut proof_next = Vec::new();
    if proof_array_candidate {
        for &owner in &owners {
            if let Some(header) = store.indexed_array_header(owner)? {
                proof_previous.push(crate::image::ArrayImage {
                    owner,
                    length: header.length,
                    items: store.indexed_array_items(owner)?,
                });
            }
        }
        let shadow = tracking
            .canonical_arrays
            .as_ref()
            .expect("Array candidate backing");
        *shadow.borrow_mut() = Some(proof_previous);
        let candidate = catch_store_fault(|| {
            Ok(owners
                .iter()
                .copied()
                .filter_map(|owner| {
                    if interp.array_owner_is_arguments(owner) {
                        return None;
                    }
                    interp
                        .resident_array_snapshot(owner)
                        .map(array_snapshot_image)
                })
                .collect::<Vec<_>>())
        });
        proof_previous = shadow
            .borrow_mut()
            .take()
            .expect("prepared Array candidates");
        proof_next = candidate?;
    }
    let mut next_sections = prior_sections;
    let mut next_mutable_lengths = tracking.mutable_small_lengths;
    let small_updates: Vec<_> = crate::store_sections::SmallSection::ALL
        .into_iter()
        .filter(|section| physical_dirty.contains(section.vm_section()))
        .filter_map(|section| {
            let bytes = small.encode_section_for_profile(section, tracking.cursor_publication);
            let digest = crate::store_sections::section_hash(section, &bytes);
            let id = section.id() as usize;
            (digest != prior_sections[id]).then(|| {
                next_sections[id] = digest;
                if let Some(lengths) = &mut next_mutable_lengths {
                    lengths[id] = bytes.len();
                }
                crate::store_sections::SectionUpdate { section, bytes }
            })
        })
        .collect();
    if next_mutable_lengths.is_some_and(|lengths| {
        lengths.iter().sum::<usize>() + SMALL_SECTION_COUNT * 4
            > crate::store::INDEXED_PUBLICATION_MAX_SMALL_BYTES
    }) {
        return Err(StoreError::Unsupported(
            "mutable publication small-state limit",
        ));
    }
    if verified_free_inventory
        && interp
            .slots()
            .free_list_unchanged_prefix(&tracking.free_ack)
            .is_none()
    {
        return Err(StoreError::EngineInvariant(
            "verified free inventory lost its checkpoint baseline".into(),
        ));
    }
    let free_segs = catch_store_fault(|| {
        Ok(changed_free_segs(
            interp.slots(),
            &tracking.free_ack,
            tracking.free_len,
        ))
    })?;
    let next_arrays = (array_projection_candidate
        && small_updates
            .iter()
            .any(|update| matches!(update.section.vm_section(), Arrays | ArgumentsBrands)))
    .then(|| {
        small
            .arrays
            .retain(|row| small.arguments_brands.binary_search(&row.owner).is_err());
        std::mem::take(&mut small.arrays)
    });
    let prior_arrays = next_arrays
        .as_ref()
        .zip(tracking.canonical_arrays.as_ref())
        .map(|(_, arrays)| {
            std::cell::Ref::map(arrays.borrow(), |rows| {
                rows.as_ref().expect("prepared Array baseline")
            })
        });
    let array_projection = if proof_arrays {
        Some(crate::store::ArrayProjectionTransition {
            previous: &proof_previous,
            next: &proof_next,
        })
    } else {
        prior_arrays
            .as_ref()
            .zip(next_arrays.as_ref())
            .map(|(previous, next)| crate::store::ArrayProjectionTransition { previous, next })
    };
    let batch = CheckpointBatch {
        prev_token: tracking.token,
        manifest,
        small: Vec::new(),
        small_updates: Some(small_updates),
        slot_pages,
        chunk_extents,
        free_segs,
        page_edges,
    };
    let checkpoint = crate::store::SessionCheckpoint::from_arena(
        &batch,
        interp.chunks(),
        tracking.indexed_publication && publication.is_some() && store.supports_slot_records(),
    )
    .with_array_projection(array_projection);
    if tracking.mutable_publication {
        let publication =
            publication.ok_or(StoreError::Unsupported("mutable publication required"))?;
        let deltas = interp.mutable_map_deltas();
        crate::store::commit_mutable_with_retirement(
            store,
            checkpoint,
            None,
            &deltas,
            indexed_slots.as_ref(),
            publication,
            tracking
                .staged_collection
                .as_ref()
                .and_then(|collection| collection.retired),
            tracking.staged_collection.is_some(),
        )?;
        interp.acknowledge_mutable_maps(epoch);
        tracking.staged_collection = None;
    } else if let Some(indexed_slots) = indexed_slots {
        let owners = interp.trial_map_owners();
        let retired: Vec<_> = tracking
            .durable_trial_maps
            .difference(&owners)
            .copied()
            .collect();
        let updates = interp.trial_map_updates();
        crate::store::commit_indexed(
            store,
            checkpoint,
            &updates,
            &retired,
            &indexed_slots,
            publication,
        )?;
        interp.acknowledge_trial_maps();
        tracking.durable_trial_maps = owners;
    } else {
        match publication {
            Some(publication) => {
                crate::store::commit_session_publication(store, checkpoint, publication)?
            }
            None => store.commit(&batch)?,
        }
    }
    drop(prior_arrays);
    if let Some((arrays, next)) = tracking.canonical_arrays.as_ref().zip(next_arrays) {
        *arrays.borrow_mut() = Some(next);
    }
    tracking.section_digests = Some(next_sections);
    tracking.mutable_small_lengths = next_mutable_lengths;
    tracking.free_ack = interp.acknowledge_free_list();
    tracking.free_len = batch.manifest.free_len;
    // Accumulate the traveled slot pages into the generational
    // candidate set (dirtied ∪ grown — exactly what this commit
    // shipped); a collection consumes and clears it.
    tracking
        .gen_dirty
        .extend(batch.page_edges.iter().map(|(p, _)| *p));
    // Did this commit land in the PINNED store — the one the machine's
    // faults read from — decided by address identity (borrow-free, see
    // [`LazyPin`])? A commit into an identical TWIN leaves the pin, and
    // the pinned store's content, exactly where the faults need them.
    //
    // Taken BEFORE the dirty bits are cleared, because the arenas need
    // the answer to decide which pages are still safe to evict: clean is
    // not the same as backed, and a twin commit makes them differ. See
    // `tests/store_checkpoint.rs::evict_after_a_twin_store_checkpoint_keeps_the_modified_body`.
    if !landed_in_backing {
        interp.acknowledge_arena_commit();
    }
    tracking.snapshot_baseline = interp.acknowledge_snapshot();
    tracking.epoch = epoch;
    tracking.token = batch.manifest.token;
    if landed_in_backing {
        if let Some(pin) = tracking.pin.as_mut() {
            pin.backed = (epoch, batch.manifest.token);
            if let Some(len) = &pin.indexed_chunk_len {
                len.set(batch.manifest.chunk_len);
            }
        }
        // The arenas' lazy backing advances to the committed geometry:
        // rows appended past the attach-time range are now store-backed
        // (evictable, re-faultable), and the tail row's expected fault
        // length is the committed one. A re-fault of a row this commit
        // wrote reads the committed bytes, which is all it needs.
        interp
            .acknowledge_backing_commit(
                tracking
                    .backing_authority
                    .as_mut()
                    .expect("lazy session has backing authority"),
            )
            .map_err(|_| {
                let message = "commit authority does not match the machine's backing";
                if publication.is_some() {
                    StoreError::PublicationUncertain(message.into())
                } else {
                    StoreError::Snapshot(SnapshotError::Corrupt(message))
                }
            })?;
    }
    Ok(epoch)
}

/// The free-list segment rows a checkpoint ships: those from the arena's
/// low-water mark on, where the list may differ from the one the store
/// holds (`ack`, `stored_len` entries long). LIFO churn touches only the
/// tail, so this is O(1) segments in heap size. An arena that does not
/// honor `ack` (a replaced arena, or one acknowledged since) ships every
/// segment.
fn changed_free_segs(
    slots: &ironhorse_vm::SlotArena,
    ack: &ironhorse_vm::FreeListAck,
    stored_len: u32,
) -> Vec<(u32, Vec<u8>)> {
    let len = slots.free_list_len() as u32;
    // Past the stored length nothing can be unchanged, whatever the mark.
    let first = match slots
        .free_list_unchanged_prefix(ack)
        .map(|unchanged| (unchanged as u32).min(stored_len))
    {
        // The list is the stored one.
        Some(unchanged) if unchanged == len && len == stored_len => return Vec::new(),
        Some(unchanged) => unchanged / FREE_SEG_ENTRIES,
        None => 0,
    };
    (first..free_seg_count(len))
        .map(|seg| (seg, encode_free_seg(&slots.free_list_segment(seg))))
        .collect()
}

/// Rebuild a machine from a store (eager reification: every page and
/// extent is read now; [`resume_from_store_lazy`] is the on-demand
/// mode) and return it with the session bound at the store's epoch.
///
/// Open runs the compatibility gates (format readability, the store
/// schema range, the signature with its boot fingerprint), then reads
/// and decodes the whole store ([`crate::store::store_to_image`]),
/// whose decoding and bounds checks guard the restore against engine
/// bugs. It does not re-verify the store's content: under the
/// store-seam design's trust model the store is the machine it holds,
/// and [`crate::store::validate_store`] and
/// [`crate::store::validate_store_content`] are the explicit checks.
///
/// The session draws its commit tokens from [`RandomTokens`] until
/// [`StoreSession::set_token_source`] gives it another; resuming mints none.
pub fn resume_from_store(
    store: &dyn HeapStore,
    expected_sig: &Signature,
) -> Result<StoreSession, StoreError> {
    refuse_trial_restore(store)?;
    let (session, _) = resume_store_core(store, expected_sig, None)?;
    Ok(session)
}

/// Resume an opt-in history after checking the exact admitted profile.
pub fn resume_publication_from_store(
    store: &dyn HeapStore,
    expected_sig: &Signature,
    profile: crate::publication::PublicationProfile,
) -> Result<(StoreSession, crate::publication::PublicationSnapshot), StoreError> {
    refuse_eager_indexed_publication(store)?;
    let publication = store.read_publication(profile)?;
    let session = resume_publication_at(store, expected_sig, &publication.metadata)?;
    Ok((session, publication))
}

/// Restore the trial heap and control data without loading the pending outbox.
pub fn resume_publication_machine_from_store(
    store: &dyn HeapStore,
    expected_sig: &Signature,
    profile: crate::publication::PublicationProfile,
) -> Result<(StoreSession, crate::publication::PublicationMetadata), StoreError> {
    refuse_eager_indexed_publication(store)?;
    let metadata = store.read_publication_metadata(profile)?;
    let session = resume_publication_at(store, expected_sig, &metadata)?;
    Ok((session, metadata))
}

/// Restore from control data the caller has already checked against its
/// expected head. Validate the actual manifest before reading heap bodies.
pub fn resume_publication_at(
    store: &dyn HeapStore,
    expected_sig: &Signature,
    metadata: &crate::publication::PublicationMetadata,
) -> Result<StoreSession, StoreError> {
    let (session, _) = resume_publication_at_with_small_state_len(store, expected_sig, metadata)?;
    Ok(session)
}

/// Eagerly restore at a checked publication head and return the byte length
/// of the encoded small-state frame read during that restore.
pub fn resume_publication_at_with_small_state_len(
    store: &dyn HeapStore,
    expected_sig: &Signature,
    metadata: &crate::publication::PublicationMetadata,
) -> Result<(StoreSession, usize), StoreError> {
    refuse_eager_indexed_publication(store)?;
    let (session, small_state_len) = resume_store_core(store, expected_sig, Some(metadata))?;
    metadata.check_checkpoint(session.token(), session.cranks())?;
    // Under the trusted single-owner contract the head stays fixed.
    // Reject concurrent fault/control writers instead of returning a
    // restore assembled from multiple durable states.
    let after = store.read_publication_metadata(metadata.profile)?;
    after.check_head(metadata.head)?;
    Ok((session, small_state_len))
}

/// Restore the exclusive record-backed publication history at a checked
/// head. Read control before any heap bodies and confirm it after attaching.
pub fn resume_indexed_publication_at<S: HeapStore + 'static>(
    store: std::rc::Rc<std::cell::RefCell<S>>,
    expected_sig: &Signature,
    metadata: &crate::publication::PublicationMetadata,
) -> Result<StoreSession, StoreError> {
    resume_indexed_publication(store, expected_sig, metadata, false)
}

/// Restore indexed publication with a verified allocator source when the
/// current store generation admits one. Such a session must publish directly
/// into the backing store supplied here under the retained record lease.
/// Histories without exact verification use the eager allocator path.
pub fn resume_paired_indexed_publication_at<S: HeapStore + 'static>(
    store: std::rc::Rc<std::cell::RefCell<S>>,
    expected_sig: &Signature,
    metadata: &crate::publication::PublicationMetadata,
) -> Result<StoreSession, StoreError> {
    resume_indexed_publication(store, expected_sig, metadata, true)
}

fn resume_indexed_publication<S: HeapStore + 'static>(
    store: std::rc::Rc<std::cell::RefCell<S>>,
    expected_sig: &Signature,
    metadata: &crate::publication::PublicationMetadata,
    allow_verified_free_inventory: bool,
) -> Result<StoreSession, StoreError> {
    let (opened, record_lease) = {
        let store = store.borrow();
        if !store.supports_slot_records() || !store.is_publication_store()? {
            return Err(StoreError::Unsupported(
                "indexed publication store required",
            ));
        }
        let record_lease = store.acquire_record_lease()?;
        crate::mutable_map::check_mode(&*store, expected_sig, &metadata.profile)?;
        let before = store.read_publication_metadata(metadata.profile)?;
        before.check_profile(metadata.profile)?;
        before.check_head(metadata.head)?;
        let manifest = store.manifest()?;
        metadata.check_checkpoint(manifest.token, manifest.cranks)?;
        before.check_checkpoint(manifest.token, manifest.cranks)?;
        let opened = crate::store::open_indexed_publication_state(
            &*store,
            manifest,
            expected_sig,
            allow_verified_free_inventory,
        )?;
        (opened, record_lease)
    };
    let mut session = attach_lazy_store(store.clone(), opened, Some(record_lease))?;
    if store.borrow().supports_collection_publication() {
        session.tracking.collection_profile = Some(metadata.profile);
    }

    metadata.check_checkpoint(session.token(), session.cranks())?;
    let store = store.borrow();
    let after = store.read_publication_metadata(metadata.profile)?;
    after.check_profile(metadata.profile)?;
    after.check_head(metadata.head)?;
    let manifest = store.manifest()?;
    after.check_checkpoint(manifest.token, manifest.cranks)?;
    if manifest.epoch != session.epoch() {
        return Err(StoreError::EpochMismatch {
            expected: session.epoch(),
            found: manifest.epoch,
        });
    }
    Ok(session)
}

fn refuse_eager_indexed_publication(store: &dyn HeapStore) -> Result<(), StoreError> {
    if store.supports_slot_records() && store.is_publication_store()? {
        return Err(StoreError::Unsupported(
            "indexed publication requires record-backed restore",
        ));
    }
    Ok(())
}

fn refuse_trial_restore(store: &dyn HeapStore) -> Result<(), StoreError> {
    if store.is_publication_store()? {
        return Err(StoreError::Unsupported(
            "legacy restore of a native publication store",
        ));
    }
    Ok(())
}

fn resume_store_core(
    store: &dyn HeapStore,
    expected_sig: &Signature,
    expected: Option<&crate::publication::PublicationMetadata>,
) -> Result<(StoreSession, usize), StoreError> {
    let manifest = store.manifest()?;
    if let Some(metadata) = expected {
        metadata.check_checkpoint(manifest.token, manifest.cranks)?;
    }
    crate::store::check_open_gates(&manifest, expected_sig)?;
    let (image, small_state_len) = crate::store::store_to_image_at(store, &manifest)?;
    let interp = image_to_interp_inner(
        ValidatedSnapshot::from_validated_image(image),
        expected.is_some(),
    )
    .map_err(StoreError::Snapshot)?;
    // Restore can normalize older payloads; preserve that dirt until committed.
    let snapshot_baseline = interp.snapshot_baseline();
    // The list was built from the stored one; keep what restore itself
    // popped for the first checkpoint, as the snapshot baseline keeps
    // restore's dirt. No restore pops today, so only the VM's
    // `a_free_list_baseline_keeps_the_build_time_mark` pins the difference
    // from acknowledging here.
    let free_ack = interp.free_list_baseline();
    let session = StoreSession {
        interp,
        tracking: StoreTracking {
            indexed_publication: false,
            mutable_publication: false,
            cursor_publication: false,
            reference_publication: false,
            collection_profile: None,
            staged_collection: None,
            mutable_small_lengths: None,
            canonical_arrays: None,
            durable_trial_maps: Default::default(),
            snapshot_baseline,
            gen_dirty: std::collections::BTreeSet::new(),
            epoch: manifest.epoch,
            token: manifest.token,
            tokens: Box::new(RandomTokens),
            pin: None,
            backing_authority: None,
            // The first checkpoint reads them from the store.
            section_digests: None,
            free_ack,
            free_len: manifest.free_len,
            cranks: manifest.cranks,
            collect_every: manifest.collect_every,
            collections: manifest.collections,
        },
    };
    Ok((session, small_state_len))
}

/// The [`ironhorse_vm::PageSource`] adapter over a shared [`HeapStore`].
/// Reads go through the `RefCell` so the
/// same store object also serves `commit` at checkpoint time (`&mut`
/// via `borrow_mut`); faults happen only mid-crank and commits only
/// between cranks, so the borrows never overlap.
///
/// A fault reads the committed row and hands it to the arena, which
/// checks its length and references before installing it. A bound
/// session's fault does not re-check the store's epoch or commit token:
/// the store is trusted (the store-seam design's trust model), and the
/// session's next checkpoint checks the pairing. An unbound machine's
/// fault checks it first ([`LazyPin::unbound`]). A failed read
/// unwinds with a [`StoreFault`] carrying the store's error; a row that
/// does not decode panics with a named message, the crashed-crank path
/// the [`ironhorse_vm::PageSource`] contract describes.
struct StorePageSource<S: HeapStore> {
    empty_chunk_free_list: bool,
    attachment_membership: Weak<AttachmentMembership>,
    record_lease: Option<std::sync::Arc<()>>,
    indexed_chunk_len: Option<std::rc::Rc<std::cell::Cell<u64>>>,
    store: std::rc::Rc<std::cell::RefCell<S>>,
    /// Ordinary Array rows admitted at attachment and advanced only after the
    /// paired store commits. Checkpointing can read them under the writer borrow.
    canonical_arrays: Option<CanonicalArrays>,
    proof_arrays: bool,
    /// [`LazyPin::unbound`]: the states an unbound machine's faults check
    /// the store against.
    unbound: std::rc::Rc<std::cell::Cell<Option<UnboundPairing>>>,
}

// Covers the distinct membership probes of the retained-child cold wake
// fixture. A dispersed attachment keeps its first answers and consults the
// store for every other slot after the cap.
const ATTACHMENT_MEMBERSHIP_CAPACITY: usize = 4096;

#[derive(Default)]
struct AttachmentMembership(RefCell<BTreeMap<u32, bool>>);

impl AttachmentMembership {
    fn get(
        &self,
        index: u32,
        load: impl FnOnce() -> Result<bool, StoreError>,
    ) -> Result<bool, StoreError> {
        if let Some(&answer) = self.0.borrow().get(&index) {
            return Ok(answer);
        }
        let answer = load()?;
        let mut answers = self.0.borrow_mut();
        if answers.len() < ATTACHMENT_MEMBERSHIP_CAPACITY {
            answers.insert(index, answer);
        }
        Ok(answer)
    }
}

/// Unwind out of a fault with the store's own error; see [`StoreFault`].
fn raise_store_fault(error: StoreError) -> ! {
    std::panic::resume_unwind(Box::new(StoreFault(error)))
}

impl<S: HeapStore> StorePageSource<S> {
    /// The store, for one read. A fault while the caller holds the store
    /// mutably for a commit (a checkpoint that walks a page it never
    /// faulted) is an engine defect; it is reported as a store fault
    /// rather than as an anonymous borrow panic.
    ///
    /// For an unbound machine the store must still hold the state the
    /// backing describes or the session's own last commit. The check and
    /// the read that follows share one borrow, so no commit through this
    /// handle lands between them.
    fn store(&self) -> std::cell::Ref<'_, S> {
        let store = self.store.try_borrow().unwrap_or_else(|_| {
            raise_store_fault(StoreError::EngineInvariant(
                "lazy fault while the store is borrowed for a commit".to_string(),
            ))
        });
        if let Some(pairing) = self.unbound.get() {
            let stored = store.manifest().unwrap_or_else(|e| raise_store_fault(e));
            if !pairing.contains(&(stored.epoch, stored.token)) {
                // Name the state at the stored epoch, if either is, and
                // otherwise the session's own.
                raise_store_fault(
                    match pairing.iter().find(|(epoch, _)| *epoch == stored.epoch) {
                        Some((_, token)) => StoreError::BaselineMismatch {
                            expected: token.to_hex(),
                            found: stored.token.to_hex(),
                        },
                        None => StoreError::EpochMismatch {
                            expected: pairing[1].0,
                            found: stored.epoch,
                        },
                    },
                );
            }
        }
        store
    }

    fn allocator_store(&self) -> std::cell::Ref<'_, S> {
        let store = self.store();
        // An unbound allocator must still have its own exact verified
        // generation. Even a session commit written elsewhere cannot
        // replace the baseline for the allocator's local membership overlay.
        if let Some([backed, _]) = self.unbound.get() {
            let manifest = store.manifest().unwrap_or_else(|e| raise_store_fault(e));
            if (manifest.epoch, manifest.token) != backed
                || !store
                    .has_verified_free_inventory(&manifest)
                    .unwrap_or_else(|e| raise_store_fault(e))
            {
                raise_store_fault(StoreError::Unsupported(
                    "verified free inventory is no longer available",
                ));
            }
        }
        store
    }

    fn decode_indexed_slot(index: u32, bytes: &[u8]) -> ironhorse_vm::Slot {
        if bytes.len() != crate::slot_codec::SLOT_RECORD_BYTES {
            raise_store_fault(StoreError::RowLength {
                kind: "slot record",
                index,
                expected: crate::slot_codec::SLOT_RECORD_BYTES,
                found: bytes.len(),
            });
        }
        crate::slot_codec::decode_slot(bytes).unwrap_or_else(|_| {
            raise_store_fault(StoreError::Snapshot(SnapshotError::Corrupt(
                "invalid indexed slot",
            )))
        })
    }

    fn canonical_array(&self, owner: u32) -> std::cell::Ref<'_, crate::image::ArrayImage> {
        let missing = || -> ! {
            raise_store_fault(StoreError::Snapshot(SnapshotError::Corrupt(
                "array source is missing an admitted owner",
            )))
        };
        let rows = self.canonical_arrays.as_ref().unwrap_or_else(|| missing());
        std::cell::Ref::map(rows.borrow(), |rows| {
            let rows = rows.as_ref().unwrap_or_else(|| missing());
            let offset = rows
                .binary_search_by_key(&owner, |row| row.owner)
                .unwrap_or_else(|_| missing());
            &rows[offset]
        })
    }
}

impl<S: HeapStore> ironhorse_vm::indexed_array::IndexedArraySource for StorePageSource<S> {
    fn owner(&self, owner: u32) -> Option<ironhorse_vm::indexed_array::IndexedArrayHeader> {
        use ironhorse_vm::{Kind, Payload};
        let expected = if self.proof_arrays {
            None
        } else {
            Some(self.snapshot_owner(owner)?)
        };
        let store = self.store();
        let physical = store
            .indexed_array_header(owner)
            .unwrap_or_else(|e| raise_store_fault(e));
        let header = if let Some(expected) = expected {
            if !physical.is_some_and(|row| {
                (row.owner, row.length, row.item_count, row.attributed_count)
                    == (
                        expected.owner,
                        expected.length,
                        expected.item_count,
                        expected.attributed_count,
                    )
            }) {
                self.corrupt(owner, "indexed array owner disagrees with ARRY");
            }
            expected
        } else {
            let row = physical?;
            ironhorse_vm::indexed_array::IndexedArrayHeader {
                owner: row.owner,
                length: row.length,
                item_count: row.item_count,
                attributed_count: row.attributed_count,
                refs_by_page: store
                    .indexed_array_reference_pages(owner)
                    .unwrap_or_else(|e| raise_store_fault(e)),
            }
        };
        let manifest = store.manifest().unwrap_or_else(|e| raise_store_fault(e));
        if self.proof_arrays {
            let page_count = manifest.slot_count.div_ceil(ironhorse_vm::SLOTS_PER_PAGE);
            let references: u64 = header
                .refs_by_page
                .iter()
                .map(|&(_, count)| u64::from(count))
                .sum();
            if header.owner != owner
                || header.item_count > header.length
                || header.attributed_count > header.item_count
                || header
                    .refs_by_page
                    .iter()
                    .any(|&(page, count)| page >= page_count || count == 0)
                || references > 2 * u64::from(header.item_count)
            {
                self.corrupt(owner, "invalid indexed Array owner summary");
            }
        }
        let is_live = |index: u32| {
            index < manifest.slot_count
                && !store
                    .committed_slot_is_free(index)
                    .unwrap_or_else(|e| raise_store_fault(e))
        };
        let bytes = store
            .read_slot_record(owner)
            .unwrap_or_else(|e| raise_store_fault(e));
        let slot = Self::decode_indexed_slot(owner, &bytes);
        if !is_live(owner)
            || slot.kind != Kind::Instance
            || !matches!(slot.value, Payload::None | Payload::Reference(_))
        {
            self.corrupt(owner, "indexed array owner is not a live instance");
        }
        slot.each_ref_slot(|target| {
            if !target.is_null() && !is_live(target.0) {
                self.corrupt(owner, "indexed array owner has an invalid live edge");
            }
        });
        Some(header)
    }

    fn owner_ids(&self) -> Vec<u32> {
        let Some(rows) = &self.canonical_arrays else {
            return Vec::new();
        };
        if let Some(rows) = rows.borrow().as_ref() {
            return rows.iter().map(|row| row.owner).collect();
        }
        self.store()
            .indexed_array_headers()
            .unwrap_or_else(|e| raise_store_fault(e))
            .into_iter()
            .map(|row| row.owner)
            .collect()
    }

    fn snapshot_owner(
        &self,
        owner: u32,
    ) -> Option<ironhorse_vm::indexed_array::IndexedArrayHeader> {
        let rows = self.canonical_arrays.as_ref()?.borrow();
        let Some(rows) = rows.as_ref() else {
            return self.owner(owner);
        };
        let offset = rows.binary_search_by_key(&owner, |row| row.owner).ok()?;
        Some(array_header(&rows[offset]))
    }

    fn snapshot_length(&self, owner: u32) -> Option<u32> {
        let rows = self.canonical_arrays.as_ref()?.borrow();
        let Some(rows) = rows.as_ref() else {
            return self.owner(owner).map(|row| row.length);
        };
        let offset = rows.binary_search_by_key(&owner, |row| row.owner).ok()?;
        Some(rows[offset].length)
    }

    fn item(&self, owner: u32, index: u32) -> Option<ironhorse_vm::Slot> {
        use crate::store::StoredArrayPoint;
        if self.proof_arrays {
            return match self
                .store()
                .indexed_array_point(owner, index)
                .unwrap_or_else(|e| raise_store_fault(e))
            {
                StoredArrayPoint::Present(slot) => Some(slot),
                StoredArrayPoint::Hole | StoredArrayPoint::OutsideLength => None,
                _ => self.corrupt(owner, "indexed array owner disappeared"),
            };
        }
        let canonical = self.canonical_array(owner);
        let expected = canonical
            .items
            .binary_search_by_key(&index, |&(item_index, _)| item_index)
            .ok()
            .map(|offset| &canonical.items[offset].1);
        let found = self
            .store()
            .indexed_array_point(owner, index)
            .unwrap_or_else(|error| raise_store_fault(error));
        match (expected, found) {
            (Some(expected), StoredArrayPoint::Present(slot))
                if crate::image::same_stored_array_item(expected, &slot) =>
            {
                Some(slot)
            }
            (None, StoredArrayPoint::Hole) if index < canonical.length => None,
            (None, StoredArrayPoint::OutsideLength) if index >= canonical.length => None,
            _ => self.corrupt(owner, "indexed array point disagrees with ARRY"),
        }
    }

    fn items(&self, owner: u32) -> Vec<(u32, ironhorse_vm::Slot)> {
        let found = self
            .store()
            .indexed_array_items(owner)
            .unwrap_or_else(|error| raise_store_fault(error));
        if self.proof_arrays {
            return found;
        }
        let canonical = self.canonical_array(owner);
        if found.len() != canonical.items.len()
            || !found
                .iter()
                .zip(&canonical.items)
                .all(|((index, slot), (expected, value))| {
                    index == expected && crate::image::same_stored_array_item(slot, value)
                })
        {
            self.corrupt(owner, "indexed array row disagrees with ARRY");
        }
        found
    }

    fn snapshot_items(&self, owner: u32) -> Vec<(u32, ironhorse_vm::Slot)> {
        if self.proof_arrays
            && self
                .canonical_arrays
                .as_ref()
                .is_some_and(|rows| rows.borrow().is_none())
        {
            return self.items(owner);
        }
        self.canonical_array(owner).items.clone()
    }

    fn corrupt(&self, _owner: u32, array_reason: &'static str) -> ! {
        raise_store_fault(StoreError::Snapshot(SnapshotError::Corrupt(array_reason)))
    }
}

impl<S: HeapStore> ironhorse_vm::trial_map::TrialMapSource for StorePageSource<S> {
    fn by_key(
        &self,
        owner: u32,
        key: ironhorse_vm::trial_map::TrialMapKey,
    ) -> Option<ironhorse_vm::trial_map::TrialMapRow> {
        self.store()
            .trial_map_by_key(owner, key)
            .unwrap_or_else(|error| raise_store_fault(error))
    }

    fn order_block(
        &self,
        owner: u32,
        first: u32,
        count: u32,
    ) -> Vec<ironhorse_vm::trial_map::TrialMapRow> {
        self.store()
            .trial_map_order_block(owner, first, count)
            .unwrap_or_else(|error| raise_store_fault(error))
    }

    fn visit_order(&self, owner: u32, visit: &mut dyn FnMut(ironhorse_vm::trial_map::TrialMapRow)) {
        self.store()
            .visit_trial_map_order(owner, visit)
            .unwrap_or_else(|error| raise_store_fault(error));
    }

    fn by_ordinal(&self, owner: u32, ordinal: u32) -> ironhorse_vm::trial_map::TrialMapRow {
        self.store()
            .trial_map_by_ordinal(owner, ordinal)
            .unwrap_or_else(|error| raise_store_fault(error))
    }
}

impl<S: HeapStore> mutable_map::Source for StorePageSource<S> {
    fn by_key(
        &self,
        base: mutable_map::Base,
        key: TrialMapKey,
    ) -> Result<Option<mutable_map::Row>, mutable_map::SourceFault> {
        Ok(self
            .store()
            .mutable_map_by_key(base, key)
            .unwrap_or_else(|error| raise_store_fault(error)))
    }

    fn at_or_after(
        &self,
        base: mutable_map::Base,
        q: u64,
    ) -> Result<Option<mutable_map::Row>, mutable_map::SourceFault> {
        Ok(self
            .store()
            .mutable_map_at_or_after(base, q)
            .unwrap_or_else(|error| raise_store_fault(error)))
    }

    fn predecessor(
        &self,
        base: mutable_map::Base,
        ordinal: u64,
    ) -> Result<Option<mutable_map::Order>, mutable_map::SourceFault> {
        Ok(self
            .store()
            .mutable_map_predecessor(base, ordinal)
            .unwrap_or_else(|error| raise_store_fault(error)))
    }

    fn successor(
        &self,
        base: mutable_map::Base,
        ordinal: u64,
    ) -> Result<Option<mutable_map::Order>, mutable_map::SourceFault> {
        Ok(self
            .store()
            .mutable_map_successor(base, ordinal)
            .unwrap_or_else(|error| raise_store_fault(error)))
    }
}

impl<S: HeapStore> ironhorse_vm::PageSource for StorePageSource<S> {
    fn free_slot_segment(&self, segment: u32, entries: usize) -> Vec<u32> {
        self.allocator_store()
            .read_verified_free_segment(segment, entries)
            .unwrap_or_else(|error| raise_store_fault(error))
    }

    fn is_committed_slot_free(&self, index: u32) -> bool {
        let store = self.allocator_store();
        let load = || store.committed_slot_is_free(index);
        let answer = match self.attachment_membership.upgrade() {
            Some(memo) => memo.get(index, load),
            None => load(),
        };
        answer.unwrap_or_else(|error| raise_store_fault(error))
    }

    fn invalid_free_slot_segment(&self, _segment: u32, reason: &'static str) -> ! {
        raise_store_fault(StoreError::Snapshot(SnapshotError::Corrupt(reason)))
    }

    fn has_no_reusable_chunks(&self) -> bool {
        self.empty_chunk_free_list
    }

    fn supports_slot_records(&self) -> bool {
        self.store().supports_slot_records()
    }

    fn invalid_slot_record(&self, index: u32, reason: &'static str) -> ! {
        if self.record_lease.is_none() {
            // Preserve the historical lazy page fault classification.
            panic!(
                "lazy heap fault: slot page {} {reason}",
                index / ironhorse_vm::SLOTS_PER_PAGE
            );
        }
        raise_store_fault(StoreError::Snapshot(SnapshotError::Corrupt(reason)))
    }

    fn slot_record(&self, index: u32) -> ironhorse_vm::Slot {
        let bytes = self
            .store()
            .read_slot_record(index)
            .unwrap_or_else(|e| raise_store_fault(e));
        Self::decode_indexed_slot(index, &bytes)
    }

    fn slot_records(&self, indices: &[u32]) -> Vec<ironhorse_vm::Slot> {
        let records = self
            .store()
            .read_slot_records(indices)
            .unwrap_or_else(|e| raise_store_fault(e));
        if records.len() != indices.len() {
            raise_store_fault(StoreError::Snapshot(SnapshotError::Corrupt(
                "invalid indexed slot batch length",
            )));
        }
        indices
            .iter()
            .zip(records)
            .map(|(&index, bytes)| Self::decode_indexed_slot(index, &bytes))
            .collect()
    }

    fn slot_page(&self, page: u32) -> Vec<ironhorse_vm::Slot> {
        let bytes = match self.store().read_slot_page(page) {
            Ok(bytes) => bytes,
            Err(error) => raise_store_fault(error),
        };
        crate::slot_codec::decode_slots(&bytes)
            .unwrap_or_else(|e| panic!("lazy heap fault: slot page {page} decode: {e:?}"))
    }

    fn chunk_extent(&self, ext: u32) -> Vec<u8> {
        let bytes = self
            .store()
            .read_chunk_extent(ext)
            .unwrap_or_else(|error| raise_store_fault(error));
        if let Some(len) = &self.indexed_chunk_len {
            let expected = chunk_extent_len(len.get(), ext);
            if expected == 0 || bytes.len() != expected {
                raise_store_fault(StoreError::RowLength {
                    kind: "chunk extent",
                    index: ext,
                    expected,
                    found: bytes.len(),
                });
            }
        }
        bytes
    }
}

/// Rebuild a machine from a store with **lazy reification**. Open reads
/// the manifest, the small state and the free list, runs the
/// compatibility gates and the small state's bounds gate, and attaches
/// the arenas over a [`ironhorse_vm::PageSource`] that faults slot pages
/// and chunk extents in on first touch, so row reads follow the wake
/// crank's working set.
///
/// A fault reads the committed row, and the arena checks its length and
/// references before installing it; clean backed rows can be evicted
/// and fault again (`tests/store_checkpoint.rs`). A row read that fails
/// while the machine is restored (the restore walks the global object,
/// faulting the pages it touches) comes back as this function's error;
/// one that fails in a later crank unwinds as a [`StoreFault`], which
/// the host catches and rewinds on. The store rides in
/// an `Rc<RefCell<…>>` so the returned machine's fault path and the
/// caller's later [`checkpoint_to_store`] (`&mut *store.borrow_mut()`)
/// share it.
///
/// The session draws its commit tokens from [`RandomTokens`] until
/// [`StoreSession::set_token_source`] gives it another; resuming mints none.
pub fn resume_from_store_lazy<S: HeapStore + 'static>(
    store: std::rc::Rc<std::cell::RefCell<S>>,
    expected_sig: &Signature,
) -> Result<StoreSession, StoreError> {
    refuse_trial_restore(&*store.borrow())?;
    let opened = crate::store::open_store(&*store.borrow(), expected_sig)?;
    attach_lazy_store(store, opened, None)
}

/// On a proof store the physical Arrays section contains only Arguments. An
/// ordinary Array edit has no dependency on the contents of that frame.
fn proof_arguments_state(
    interp: &Interp,
    baseline: &ironhorse_vm::SnapshotBaseline,
    dirty: ironhorse_vm::SnapshotDirty,
    touched_arguments: bool,
    committed_is_free: Option<&dyn Fn(u32) -> bool>,
) -> (SmallState, ironhorse_vm::SnapshotDirty) {
    use ironhorse_vm::SnapshotSection::{ArgumentsBrands, Arrays};
    let mut other = dirty.without(Arrays);
    if !interp.arguments_brands_changed(baseline) {
        other = other.without(ArgumentsBrands);
    }
    if !touched_arguments && !other.contains(ArgumentsBrands) {
        return (
            small_state_with_membership(interp, other, committed_is_free),
            other,
        );
    }
    let mut small =
        small_state_with_membership(interp, other.with(ArgumentsBrands), committed_is_free);
    small.arrays = small
        .arguments_brands
        .iter()
        .copied()
        .filter_map(|owner| interp.resident_array_snapshot(owner))
        .map(array_snapshot_image)
        .collect();
    (small, other.with(Arrays))
}

fn array_snapshot_image(
    (owner, length, items): ironhorse_vm::snapshot_api::ArraySnapshot,
) -> crate::image::ArrayImage {
    crate::image::ArrayImage {
        owner,
        length,
        items,
    }
}

fn array_header(row: &crate::image::ArrayImage) -> ironhorse_vm::indexed_array::IndexedArrayHeader {
    let mut refs = std::collections::BTreeMap::<u32, u32>::new();
    let mut attributed = 0;
    for &(_, slot) in &row.items {
        attributed += u32::from(slot.flag != 0);
        slot.each_ref_slot(|index| {
            if !index.is_null() {
                *refs
                    .entry(index.0 / ironhorse_vm::SLOTS_PER_PAGE)
                    .or_default() += 1;
            }
        });
    }
    ironhorse_vm::indexed_array::IndexedArrayHeader {
        owner: row.owner,
        length: row.length,
        item_count: row.items.len() as u32,
        attributed_count: attributed,
        refs_by_page: refs.into_iter().collect(),
    }
}

fn partition_indexed_arrays(
    small: &mut crate::store::SmallState,
    headers: &[ironhorse_vm::indexed_array::IndexedArrayHeader],
) -> Result<Vec<crate::image::ArrayImage>, StoreError> {
    let corrupt = || {
        StoreError::Snapshot(SnapshotError::Corrupt(
            "indexed array directory disagrees with ARRY",
        ))
    };
    let mut eager = Vec::new();
    let mut indexed = Vec::new();
    let mut headers = headers.iter();
    for row in std::mem::take(&mut small.arrays) {
        if small.arguments_brands.binary_search(&row.owner).is_ok() {
            eager.push(row);
            continue;
        }
        let header = headers.next().ok_or_else(corrupt)?;
        if *header != array_header(&row) {
            return Err(corrupt());
        }
        indexed.push(row);
    }
    if headers.next().is_some() {
        return Err(corrupt());
    }
    small.arrays = eager;
    Ok(indexed)
}

fn attach_lazy_store<S: HeapStore + 'static>(
    store: std::rc::Rc<std::cell::RefCell<S>>,
    crate::store::OpenedStore {
        manifest,
        mut small,
        cold_array_metadata,
        small_section_lengths,
        verified_free_inventory,
    }: crate::store::OpenedStore,
    publication_lease: Option<std::sync::Arc<()>>,
) -> Result<StoreSession, StoreError> {
    let indexed_publication = publication_lease.is_some();
    if small
        .function_state
        .shared
        .as_ref()
        .is_some_and(|shared| shared.native_children.is_some())
        && manifest.version.format_version < 27
    {
        return Err(StoreError::Snapshot(SnapshotError::Corrupt(
            "native child history requires format 27",
        )));
    }
    let record_lease = if indexed_publication {
        publication_lease
    } else if store.borrow().supports_slot_records() {
        Some(store.borrow().acquire_record_lease()?)
    } else {
        None
    };
    let mutable_publication = store.borrow().supports_mutable_publication();
    let cursor_publication = store.borrow().supports_cursor_publication();
    let reference_publication = store.borrow().supports_reference_publication();
    let collection_publication = store.borrow().supports_collection_publication();
    let mutable_small_lengths = mutable_publication.then_some(small_section_lengths);
    let mutable_maps = if mutable_publication {
        if !indexed_publication || record_lease.is_none() {
            return Err(StoreError::Unsupported(
                "mutable Maps require indexed publication",
            ));
        }
        let (headers, inventory) = store.borrow().mutable_map_directory()?;
        if headers.len() > 1 || (!collection_publication && headers.is_empty()) {
            return Err(StoreError::Snapshot(SnapshotError::Corrupt(
                "invalid mutable Map directory",
            )));
        }
        Some((headers, inventory))
    } else {
        None
    };
    let trial_maps = if mutable_publication {
        Vec::new()
    } else {
        store.borrow().trial_map_headers()?
    };
    if indexed_publication && trial_maps.len() > crate::store::INDEXED_PUBLICATION_MAX_MAP_HEADERS {
        return Err(StoreError::Unsupported(
            "indexed publication Map header limit",
        ));
    }
    if !trial_maps.is_empty() && record_lease.is_none() {
        return Err(StoreError::Unsupported(
            "indexed Maps require exclusive record access",
        ));
    }
    if trial_maps.iter().any(|header| {
        small
            .collections
            .binary_search_by_key(&header.owner, |collection| collection.owner)
            .is_ok()
    }) {
        return Err(StoreError::Snapshot(SnapshotError::Corrupt(
            "trial map also present in COLL",
        )));
    }
    // Refuse bad side-table references before reifying any arena. The
    // verified membership projection and the ordered source share the
    // generation held by the record lease. Admission and lazy restore
    // share this memo. The page source retains only a weak reference, so
    // failed attachment or later execution cannot reuse the answers.
    let attachment_membership = (verified_free_inventory && manifest.free_len != 0)
        .then(|| Rc::new(AttachmentMembership::default()));
    catch_store_fault(|| {
        let store = store.borrow();
        let committed_is_free = |index| {
            attachment_membership.as_ref().is_some_and(|memo| {
                memo.get(index, || store.committed_slot_is_free(index))
                    .unwrap_or_else(|e| raise_store_fault(e))
            })
        };
        let owner_is_free = |index| {
            if verified_free_inventory {
                committed_is_free(index)
            } else {
                small.slot_free.contains(&index)
            }
        };
        let cursor_map = mutable_maps
            .as_ref()
            .filter(|_| cursor_publication)
            .and_then(|(headers, _)| headers.first());
        if let Some((headers, _)) = &mutable_maps {
            for header in headers {
                if header.owner >= manifest.slot_count
                    || owner_is_free(header.owner)
                    || small
                        .collections
                        .binary_search_by_key(&header.owner, |row| row.owner)
                        .is_ok()
                    || small
                        .iterators
                        .iter()
                        .any(|row| (5..=7).contains(&row.kind) && row.iterable == header.owner)
                {
                    return Err(StoreError::Snapshot(SnapshotError::Corrupt(
                        "invalid mutable Map directory",
                    )));
                }
            }
        }
        if verified_free_inventory {
            crate::image::check_small_state_bounds_with_membership(
                &small,
                manifest.slot_count,
                manifest.chunk_len as usize,
                &trial_maps,
                cursor_map,
                committed_is_free,
            )?;
        } else {
            crate::image::check_small_state_bounds_with_trial_maps(
                &small,
                manifest.slot_count,
                manifest.chunk_len as usize,
                &trial_maps,
                cursor_map,
            )?;
        }
        Ok(())
    })?;
    let proof_arrays = cold_array_metadata.is_some();
    let (array_headers, canonical_arrays) = if store.borrow().supports_array_publication() {
        if !indexed_publication || record_lease.is_none() {
            return Err(StoreError::Unsupported(
                "indexed arrays require indexed publication",
            ));
        }
        if proof_arrays {
            if small
                .arrays
                .iter()
                .any(|row| small.arguments_brands.binary_search(&row.owner).is_err())
            {
                return Err(StoreError::Snapshot(SnapshotError::Corrupt(
                    "ordinary Array in Arguments attachment",
                )));
            }
            (Vec::new(), Some(Rc::new(RefCell::new(None))))
        } else {
            let headers = store.borrow().indexed_array_headers()?;
            let rows = partition_indexed_arrays(&mut small, &headers)?;
            (headers, Some(Rc::new(RefCell::new(Some(rows)))))
        }
    } else {
        (Vec::new(), None)
    };
    let unbound = std::rc::Rc::new(std::cell::Cell::new(None));
    let indexed_chunk_len =
        indexed_publication.then(|| std::rc::Rc::new(std::cell::Cell::new(manifest.chunk_len)));
    let pin = LazyPin {
        verified_free_inventory,
        backed: (manifest.epoch, manifest.token),
        unbound: unbound.clone(),
        indexed_chunk_len: indexed_chunk_len.clone(),
        // `RefCell::as_ptr` addresses the `S` itself — the same address
        // a later `&mut *store.borrow_mut()` coerced to
        // `&mut dyn HeapStore` carries into [`checkpoint_to_store`].
        store_addr: store.as_ptr().cast::<()>().cast_const(),
    };
    let empty_chunk_free_list = indexed_publication
        && record_lease.is_some()
        && store.borrow().has_no_reusable_chunks(&manifest)?;
    let source = Rc::new(StorePageSource {
        empty_chunk_free_list,
        attachment_membership: attachment_membership
            .as_ref()
            .map_or_else(Weak::new, Rc::downgrade),
        store,
        unbound,
        record_lease,
        indexed_chunk_len,
        canonical_arrays: canonical_arrays.clone(),
        proof_arrays,
    });
    let (interp, backing_authority) = catch_store_fault(|| {
        let arenas = if verified_free_inventory {
            ironhorse_vm::BackingCommitAuthority::lazy_arenas_with_ordered_free(
                manifest.slot_count,
                manifest.free_len as usize,
                manifest.slot_live,
                manifest.chunk_len as usize,
                source.clone(),
            )
        } else {
            ironhorse_vm::BackingCommitAuthority::lazy_arenas(
                manifest.slot_count,
                small.slot_free,
                manifest.slot_live,
                manifest.chunk_len as usize,
                source.clone(),
            )
        };
        let (slots, chunks, backing_authority) = arenas.map_err(|_| {
            StoreError::Snapshot(SnapshotError::Corrupt("invalid lazy arena metadata"))
        })?;
        let mut interp = if indexed_publication {
            Interp::begin_publication_restore()
        } else {
            Interp::begin_restore()
        };
        interp
            .restore_snapshot_state(
                slots,
                chunks,
                small.stack.clone(),
                small.names.clone(),
                small.meter.to_state(),
            )
            .map_err(|_| StoreError::Snapshot(SnapshotError::Corrupt("arena restore failed")))?;
        // The installed-names floor, exactly as the container
        // path adopts it; bounds were validated by `SmallState::decode`.
        if let Some(floor) = small.name_floor {
            if interp.restore_installed_names_floor(floor).is_err() {
                return Err(StoreError::Snapshot(crate::format::SnapshotError::Corrupt(
                    "installed-names floor does not restore",
                )));
            }
        }
        // The symbol-key id table rides the small state too, restored
        // before anything can mint.
        if !interp
            .restore_symbol_key_table(small.symbols.next_id, &small.symbols.pairs)
            .is_ok()
        {
            return Err(StoreError::Snapshot(crate::format::SnapshotError::Corrupt(
                "symbol-key table does not restore",
            )));
        }
        // Ordinary side tables are restored eagerly. The indexed array
        // profile retains canonical ARRY but installs its admitted ordinary
        // rows as cold before dependent iterator and Promise records.
        restore_with_indexed_maps(&mut interp, side_tables_from!(small), |session| {
            if let Some(cold) = cold_array_metadata {
                session
                    .restore_cold_array_owners(source.clone(), cold.charge, &cold.reference_pages)
                    .map_err(|_| SnapshotError::Corrupt("invalid cold Array baseline"))?;
            } else if !array_headers.is_empty() {
                session
                    .restore_indexed_arrays(array_headers, source.clone())
                    .map_err(|_| SnapshotError::Corrupt("invalid indexed array header"))?;
            }
            if let Some((headers, inventory)) = mutable_maps {
                use ironhorse_vm::trial_map::successor::Group;
                let group = if collection_publication {
                    Group::new_collection_reference(source, manifest.epoch, &headers, inventory)
                } else if reference_publication {
                    Group::new_reference(source, manifest.epoch, &headers, inventory)
                } else if cursor_publication {
                    Group::new_cursor(source, manifest.epoch, &headers, inventory)
                } else {
                    Group::new_point_only(source, manifest.epoch, &headers, inventory)
                }
                .map_err(|_| SnapshotError::Corrupt("invalid mutable Map group baseline"))?;
                session
                    .restore_mutable_maps(&headers, group)
                    .map_err(|_| SnapshotError::Corrupt("invalid mutable Map header"))?;
            } else if !trial_maps.is_empty() {
                session
                    .restore_trial_maps(&trial_maps, source)
                    .map_err(|_| SnapshotError::Corrupt("invalid indexed Map header"))?;
            }
            Ok(())
        })
        .map_err(StoreError::Snapshot)?;
        let interp = finish_restore(interp).map_err(StoreError::Snapshot)?;
        Ok((interp, backing_authority))
    })?;
    drop(attachment_membership);
    // Restore can normalize older payloads; preserve that dirt until committed.
    let snapshot_baseline = interp.snapshot_baseline();
    // The list was built from the stored one; keep what restore itself
    // popped for the first checkpoint, as the snapshot baseline keeps
    // restore's dirt. No restore pops today, so only the VM's
    // `a_free_list_baseline_keeps_the_build_time_mark` pins the difference
    // from acknowledging here.
    let free_ack = interp.free_list_baseline();
    Ok(StoreSession {
        interp,
        tracking: StoreTracking {
            indexed_publication,
            mutable_publication,
            cursor_publication,
            reference_publication,
            collection_profile: None,
            staged_collection: None,
            mutable_small_lengths,
            canonical_arrays,
            durable_trial_maps: trial_maps.iter().map(|header| header.owner).collect(),
            snapshot_baseline,
            gen_dirty: std::collections::BTreeSet::new(),
            epoch: manifest.epoch,
            token: manifest.token,
            tokens: Box::new(RandomTokens),
            pin: Some(pin),
            backing_authority: Some(backing_authority),
            // The first checkpoint reads them from the store.
            section_digests: None,
            free_ack,
            free_len: manifest.free_len,
            cranks: manifest.cranks,
            collect_every: manifest.collect_every,
            collections: manifest.collections,
        },
    })
}

/// The collectors' pairing: the store must hold the state this session last
/// committed or adopted, or the summaries they decide from describe some
/// other heap.
fn check_pairing(tracking: &StoreTracking, manifest: &StoreManifest) -> Result<(), StoreError> {
    if manifest.epoch != tracking.epoch || manifest.token != tracking.token {
        return Err(StoreError::BaselineMismatch {
            expected: tracking.token.to_hex(),
            found: manifest.token.to_hex(),
        });
    }
    Ok(())
}

/// Exact whole-machine collection at a clean, current checkpoint boundary.
///
/// Unlike partial collection this processes weak edges and reclaims chunk
/// storage. It can fault in the full heap and dirty relocated records; the
/// consumer must checkpoint the result to make the collection durable.
/// Scheduling and collection-event counters belong to the consumer.
/// Collector panics retain the VM's permanent failure latch; discard or rewind
/// that session before further execution or persistence.
pub fn full_collect(
    session: &mut StoreSession,
    store: &dyn HeapStore,
) -> Result<ironhorse_vm::gc::GcStats, StoreError> {
    full_collect_core(&mut session.interp, &mut session.tracking, store)
}

fn full_collect_core(
    interp: &mut Interp,
    tracking: &mut StoreTracking,
    store: &dyn HeapStore,
) -> Result<ironhorse_vm::gc::GcStats, StoreError> {
    if tracking.indexed_publication {
        return Err(StoreError::Unsupported("indexed publication maintenance"));
    }
    if !interp.is_quiescent() {
        return Err(StoreError::MachineNotQuiescent);
    }
    if interp.slots().slot_record_residency().is_some() {
        let supplied: *const dyn HeapStore = store;
        if !tracking
            .pin
            .as_ref()
            .is_some_and(|pin| supplied.cast::<()>() == pin.store_addr)
        {
            return Err(StoreError::Unsupported(
                "indexed collection requires the original backing",
            ));
        }
        if interp.has_trial_map_edits() || interp.trial_map_owners() != tracking.durable_trial_maps
        {
            return Err(StoreError::Unsupported(
                "checkpoint indexed edits before collection",
            ));
        }
    }
    assert!(
        interp.slots().dirty_pages().is_empty() && interp.chunks().dirty_extents().is_empty(),
        "full collect requires a clean checkpoint boundary (dirty rows present)"
    );
    let manifest = store.manifest()?;
    check_pairing(tracking, &manifest)?;
    let stats = interp
        .collect_garbage()
        .map_err(|_| StoreError::MachineNotQuiescent)?;
    if !interp.is_quiescent() {
        return Err(StoreError::MachineNotQuiescent);
    }
    tracking.gen_dirty.clear();
    Ok(stats)
}

/// **Summary-driven partial collection**: free
/// every page unreachable from the machine's GC roots and side-table
/// references, deciding arena reachability ENTIRELY from the store's
/// persisted page-edge summaries — zero row-content reads, no
/// full-heap reification.
///
/// The root set is [`ironhorse_vm::Interp::gc_roots`] **plus**
/// [`ironhorse_vm::Interp::side_table_ref_slots`]: the stored
/// summaries carry only arena edges, so every side-table-held
/// reference (an Array's elements, a Map entry, a captured closure
/// record, a suspended frame) roots its page directly — the
/// page-granular equivalent of the full collector's `extra_edges`
/// hook. Without it, an object reachable only through a side table
/// would be freed while live.
///
/// Page-conservative by design, twice over: garbage co-resident with
/// live data in a reachable page survives, and a side-table entry
/// whose key is dead still roots its values' pages until the full
/// [`ironhorse_vm::Interp::collect_garbage`] reclaims exactly (only
/// it compacts chunk space). Deterministic: a pure function of store
/// content and machine state — which also means the *schedule* of
/// partial collections is part of a replica's decision sequence,
/// exactly like the full collector's (it rewrites the free list, so
/// a replica that collects and one that does not diverge in
/// subsequent allocation order).
/// Sessions using only partial collection never reclaim chunk space. They
/// must recycle the worker before its chunk ceiling is reached, or explicitly
/// run the full collector under their consumer's collection policy. Consumers
/// requiring replica-identical heaps must coordinate collection. Partial
/// collection does not introduce allocation-triggered full GC.
///
/// Contract: call at a checkpoint boundary while the session has no
/// dirty rows — the summaries describe the committed state, and dirt
/// would make them stale. A dirty machine panics with a named message
/// (a caller bug, like the fault contract).
///
/// Returns the number of slots freed. Freeing never dirties (no
/// record byte changes), so the next checkpoint carries the
/// reclamation as free-list state alone.
pub fn partial_collect(
    session: &mut StoreSession,
    store: &dyn HeapStore,
) -> Result<u32, StoreError> {
    partial_collect_core(&mut session.interp, &mut session.tracking, store)
}

fn partial_collect_core(
    interp: &mut Interp,
    tracking: &mut StoreTracking,
    store: &dyn HeapStore,
) -> Result<u32, StoreError> {
    if tracking.indexed_publication {
        return Err(StoreError::Unsupported("indexed publication maintenance"));
    }
    if !tracking.durable_trial_maps.is_empty() {
        return Err(StoreError::Unsupported(
            "indexed Maps require exact collection",
        ));
    }
    if !interp.is_quiescent() {
        return Err(StoreError::MachineNotQuiescent);
    }
    assert!(
        interp.slots().dirty_pages().is_empty() && interp.chunks().dirty_extents().is_empty(),
        "partial collect requires a clean checkpoint boundary (dirty rows present)"
    );
    let manifest = store.manifest()?;
    check_pairing(tracking, &manifest)?;
    let total = slot_page_count(manifest.slot_count);
    // Refuse a summary count that disagrees with the geometry BEFORE
    // deciding anything from the summaries: reachability treats an
    // absent entry as "no outgoing edges", so a truncated store would
    // read as maximal garbage and free live pages. Metadata-scale via
    // the trait (the dense default counts the full read; indexed
    // backends answer with a COUNT).
    let found = store.summary_page_count()?;
    if found != total {
        return Err(StoreError::SummaryCount {
            expected: total,
            found,
        });
    }
    let mut root_pages: std::collections::BTreeSet<u32> = std::collections::BTreeSet::new();
    for r in interp.gc_roots() {
        if !r.is_null() {
            root_pages.insert(r.0 / crate::store::SLOTS_PER_PAGE);
        }
    }
    // The side-table roots come as the page-bit projection: the same
    // single-body enumeration as `side_table_ref_slots` (parity-locked),
    // without materializing the O(live) index vector.
    for (p, hit) in interp.side_table_ref_page_bits().into_iter().enumerate() {
        if hit {
            root_pages.insert(p as u32);
        }
    }
    // The projection can discover counted-state corruption and poison
    // the machine. Refuse before querying or applying a collection.
    if !interp.is_quiescent() {
        return Err(StoreError::MachineNotQuiescent);
    }
    // The decision query goes through the trait so an indexed backend
    // answers it with transfer proportional to the ANSWER (the SQLite
    // recursive CTE) instead of the dense whole-edge-set read.
    let roots: Vec<u32> = root_pages.into_iter().collect();
    let reached = store.reachable_page_set(&roots)?;
    let dead: Vec<u32> = (0..total).filter(|p| !reached.contains(p)).collect();
    let freed = interp
        .free_pages(&dead)
        .map_err(|_| StoreError::MachineNotQuiescent)?;
    // Pruning a dead bulk row can discover an undercount masked in
    // the bitmap by another reference to the same page.
    if !interp.is_quiescent() {
        return Err(StoreError::MachineNotQuiescent);
    }
    // A full partial collect re-examines everything, so the
    // generational candidate set restarts empty.
    tracking.gen_dirty.clear();
    Ok(freed)
}

/// **Summary-generational collection**: the
/// steady-state variant of [`partial_collect`] whose work is bounded
/// by the MUTATED region, not the live heap. Candidates are only the
/// pages dirtied (or grown) since the last collection this session
/// ran; a candidate survives when it is
///
/// 1. a current ROOT page (arena roots or side-table refs),
/// 2. referenced from an UN-dirtied old page (whose stored edges are
///    its current edges — the reverse-index seed), or
/// 3. reachable from either seed class through summary edges WITHIN
///    the dirty region (edges leaving the region land on old pages,
///    which this pass never frees).
///
/// Old-generation garbage is deliberately retained — the periodic
/// [`partial_collect`] (or the full in-memory collector) reclaims it;
/// every page this pass frees, a full partial pass would also free
/// (retention-only divergence, locked by test). Timing stays a pure
/// function of store content and the session's own checkpoint
/// history. Returns the number of slots freed.
///
/// # Not resume-invariant — do NOT wire this to `collect_every`
///
/// The candidate set is `gen_dirty`, which a resume seeds EMPTY while a
/// continuous session keeps accumulating. Two replicas running the same
/// program under the same `CadencePolicy` therefore free DIFFERENT pages
/// if one suspends and resumes mid-window, and the free list is
/// container-visible — so the replicas' bytes diverge.
///
/// This is latent today and must stay that way: `PersistentMachine`'s
/// scheduled collection calls [`full_collect`], which traces the whole retained
/// graph independently of `gen_dirty`, and this collector is reached only from
/// tests. The `CadencePolicy` replica
/// claim ("same policy ⟹ same bytes") assumes a resume-invariant
/// collector. Anyone flipping `collect_every` to this one must first make
/// the candidate set depend on durable state rather than session
/// lifetime.
pub fn generational_collect(
    session: &mut StoreSession,
    store: &dyn HeapStore,
) -> Result<u32, StoreError> {
    generational_collect_core(&mut session.interp, &mut session.tracking, store)
}

fn generational_collect_core(
    interp: &mut Interp,
    tracking: &mut StoreTracking,
    store: &dyn HeapStore,
) -> Result<u32, StoreError> {
    if tracking.indexed_publication {
        return Err(StoreError::Unsupported("indexed publication maintenance"));
    }
    if !tracking.durable_trial_maps.is_empty() {
        return Err(StoreError::Unsupported(
            "indexed Maps require exact collection",
        ));
    }
    if !interp.is_quiescent() {
        return Err(StoreError::MachineNotQuiescent);
    }
    assert!(
        interp.slots().dirty_pages().is_empty() && interp.chunks().dirty_extents().is_empty(),
        "generational collect requires a clean checkpoint boundary (dirty rows present)"
    );
    let manifest = store.manifest()?;
    check_pairing(tracking, &manifest)?;
    let total = slot_page_count(manifest.slot_count);
    let found = store.summary_page_count()?;
    if found != total {
        return Err(StoreError::SummaryCount {
            expected: total,
            found,
        });
    }
    let dirty: Vec<u32> = tracking
        .gen_dirty
        .iter()
        .copied()
        .filter(|p| *p < total)
        .collect();
    if dirty.is_empty() {
        return Ok(0);
    }
    let dirty_set: std::collections::BTreeSet<u32> = dirty.iter().copied().collect();

    // Seed class 1: candidate pages that are current roots.
    let mut seeds: std::collections::BTreeSet<u32> = std::collections::BTreeSet::new();
    for r in interp.gc_roots() {
        if !r.is_null() {
            let p = r.0 / crate::store::SLOTS_PER_PAGE;
            if dirty_set.contains(&p) {
                seeds.insert(p);
            }
        }
    }
    for (p, hit) in interp.side_table_ref_page_bits().into_iter().enumerate() {
        if hit && dirty_set.contains(&(p as u32)) {
            seeds.insert(p as u32);
        }
    }
    if !interp.is_quiescent() {
        return Err(StoreError::MachineNotQuiescent);
    }
    // Seed class 2: candidates referenced from outside the region.
    for t in store.externally_referenced(&dirty)? {
        seeds.insert(t);
    }
    // Expansion within the region only.
    let seed_vec: Vec<u32> = seeds.into_iter().collect();
    let kept = store.reachable_within(&seed_vec, &dirty)?;
    let dead: Vec<u32> = dirty.into_iter().filter(|p| !kept.contains(p)).collect();
    let freed = interp
        .free_pages(&dead)
        .map_err(|_| StoreError::MachineNotQuiescent)?;
    if !interp.is_quiescent() {
        return Err(StoreError::MachineNotQuiescent);
    }
    tracking.gen_dirty.clear();
    Ok(freed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ironhorse_vm::COST_TABLE_VERSION;

    fn sig() -> Signature {
        Signature::new("ironhorse-worker-v1")
    }

    #[test]
    fn native_child_history_cannot_enter_ordinary_restore() {
        use ironhorse_vm::snapshot_api::NativeChildSnapshot;

        let mut image = Interp::new_native_child_delivery()
            .snapshot_image_for_testing(&sig())
            .unwrap();
        image
            .function_state
            .shared
            .as_mut()
            .unwrap()
            .native_children = Some(NativeChildSnapshot {
            root: 0,
            catalog_digest: [1; 32],
            next_child: 1,
            environment_identities: Vec::new(),
            associations: Vec::new(),
            lexicals: Vec::new(),
        });
        let version = image.version.format_version;
        image.version.format_version = 26;
        assert_eq!(
            crate::image::check_machine_image_bounds(&image),
            Err(SnapshotError::Corrupt(
                "native child history requires format 27"
            ))
        );
        image.version.format_version = version;
        let publication = ValidatedSnapshot::from_validated_image(image.clone());
        assert!(image_to_interp_inner(publication, true).is_ok());
        assert!(image_to_interp(ValidatedSnapshot::from_validated_image(image)).is_err());
    }

    // Exercise the structured restore boundary directly: these corrupt rows
    // are normally refused by decoding before VM adoption is attempted.
    fn restore_rows(mutate: impl FnOnce(&mut SideTableImages)) -> Result<(), SnapshotError> {
        let mut rows = SideTableImages {
            arrays: vec![],
            index_props: vec![],
            collections: vec![],
            registry: vec![],
            errors: vec![],
            buffers: vec![],
            typed_arrays: vec![],
            data_views: vec![],
            wrappers: vec![],
            regexps: vec![],
            dates: vec![],
            function_state: Default::default(),
            proxy_state: Default::default(),
            accessors: vec![],
            intl_bound_functions: vec![],
            private_elements: Default::default(),
            disposable_stacks: vec![],
            weak_refs: vec![],
            finalization_registries: vec![],
            generators: vec![],
            promise_cluster: Default::default(),
            arguments_brands: vec![],
            temporal: Default::default(),
            intl: Default::default(),
            iterators: vec![],
        };
        mutate(&mut rows);
        let source = Interp::new();
        let meter = source.meter_state();
        let (next_symbol_key, symbol_keys) = source.symbol_key_table();
        let (slots, chunks) = source.into_arenas();
        let mut session = Interp::begin_restore();
        session
            .restore_snapshot_state(slots, chunks, Vec::new(), Vec::new(), meter)
            .map_err(|_| SnapshotError::Corrupt("arena restore failed"))?;
        session
            .restore_symbol_key_table(next_symbol_key, &symbol_keys)
            .map_err(|_| SnapshotError::Corrupt("symbol-key table does not restore"))?;
        restore_side_tables(&mut session, rows)?;
        finish_restore(session).map(|_| ())
    }

    #[test]
    fn restore_boundary_rejects_a_cyclic_proxy_before_exposing_the_machine() {
        let owner = Interp::new()
            .function_state_snapshot()
            .native_names
            .unwrap()[0]
            .0;
        assert_eq!(
            restore_rows(|rows| {
                rows.proxy_state
                    .proxies
                    .push(ironhorse_vm::snapshot_api::ProxyRow {
                        owner,
                        target: owner,
                        handler: owner,
                        revoked: false,
                    });
            }),
            Err(SnapshotError::Corrupt("restore session did not validate"))
        );
    }

    #[test]
    fn restore_boundary_reports_exact_side_table_failures() {
        use crate::image::{CollectionImage, ErrorImage, RegExpImage, TypedArrayImage};
        use ironhorse_vm::snapshot_api::{
            AccessorRow, GeneratorRow, PrivateAccessorRow, ProxyRevokerRow,
        };
        use ironhorse_vm::Slot;
        assert_eq!(restore_rows(|_| {}), Ok(()));
        assert_eq!(
            restore_rows(|rows| rows.collections.push(CollectionImage {
                owner: 1,
                kind: 255,
                table_length: 8,
                entries: vec![],
            })),
            Err(SnapshotError::Corrupt(
                "side-table restore: unknown kind code"
            ))
        );
        assert_eq!(
            restore_rows(|rows| rows.errors.push(ErrorImage {
                owner: 1,
                name: "NotAnError".into(),
                message: None,
                frames: vec![],
            })),
            Err(SnapshotError::Corrupt(
                "side-table restore: malformed Errors row"
            ))
        );
        assert_eq!(
            restore_rows(|rows| rows.typed_arrays.push(TypedArrayImage {
                owner: 1,
                kind: 255,
                buffer: 2,
                offset: 0,
                length: 0,
            })),
            Err(SnapshotError::Corrupt(
                "side-table restore: malformed typed-array family"
            ))
        );
        assert_eq!(
            restore_rows(|rows| rows.regexps.push(RegExpImage {
                owner: 1,
                source: "[".into(),
                flags: "".into(),
                last_index_bits: 0,
            })),
            Err(SnapshotError::Corrupt(
                "side-table restore: invalid persisted regexp state"
            ))
        );
        assert_eq!(
            restore_rows(|rows| rows.proxy_state.revokers.push(ProxyRevokerRow {
                owner: 1,
                proxy: 2,
                name_chunk: u32::MAX
            })),
            Err(SnapshotError::Corrupt(
                "side-table restore: malformed proxy state"
            ))
        );
        assert_eq!(
            restore_rows(|rows| rows.generators.push(GeneratorRow {
                owner: 1,
                state: 255,
                frame: None,
            })),
            Err(SnapshotError::Corrupt(
                "side-table restore: malformed generator state"
            ))
        );
        assert_eq!(
            restore_rows(|rows| rows.accessors.push(AccessorRow {
                owner: 1,
                id: 1,
                get: Some(Slot::integer(1)),
                set: None,
            })),
            Err(SnapshotError::Corrupt(
                "side-table restore: malformed accessor state"
            ))
        );
        assert_eq!(
            restore_rows(
                |rows| rows.private_elements.accessors.push(PrivateAccessorRow {
                    receiver: 1,
                    brand: 2,
                    get: None,
                    set: Some(Slot::integer(1)),
                })
            ),
            Err(SnapshotError::Corrupt(
                "side-table restore: malformed private elements"
            ))
        );
    }

    #[test]
    fn restore_boundary_reports_vm_owned_row_validation() {
        use crate::image::{DateImage, WrapperImage};
        assert_eq!(
            restore_rows(|rows| rows.arguments_brands.push(u32::MAX)),
            Err(SnapshotError::Corrupt(
                "side-table restore: malformed ArgumentsBrands row"
            ))
        );
        assert_eq!(
            restore_rows(|rows| rows.dates.push(DateImage {
                owner: u32::MAX,
                value_bits: 0,
            })),
            Err(SnapshotError::Corrupt(
                "side-table restore: malformed Dates row"
            ))
        );
        assert_eq!(
            restore_rows(|rows| rows.wrappers.push(WrapperImage {
                owner: u32::MAX,
                value: ironhorse_vm::Slot::integer(1),
            })),
            Err(SnapshotError::Corrupt(
                "side-table restore: malformed Wrappers row"
            ))
        );
        assert_eq!(
            restore_rows(|rows| rows.disposable_stacks.push(
                ironhorse_vm::snapshot_api::DisposableStackRow {
                    owner: u32::MAX,
                    disposed: false,
                    asynchronous: false,
                    records: vec![],
                }
            )),
            Err(SnapshotError::Corrupt(
                "side-table restore: malformed DisposableStacks row"
            ))
        );
        assert_eq!(
            restore_rows(
                |rows| rows.weak_refs.push(ironhorse_vm::snapshot_api::WeakRefRow {
                    owner: u32::MAX,
                    target: u32::MAX,
                })
            ),
            Err(SnapshotError::Corrupt(
                "side-table restore: malformed WeakRefs row"
            ))
        );
        assert_eq!(
            restore_rows(|rows| rows.finalization_registries.push(
                ironhorse_vm::snapshot_api::FinalizationRegistryRow {
                    owner: u32::MAX,
                    callback: ironhorse_vm::Slot::of(
                        ironhorse_vm::Kind::Reference,
                        ironhorse_vm::Payload::Reference(ironhorse_vm::SlotIndex(1)),
                    ),
                    changed: false,
                    cells: vec![],
                }
            )),
            Err(SnapshotError::Corrupt(
                "side-table restore: malformed FinalizationRegistries row"
            ))
        );
    }

    #[test]
    fn restore_boundary_reports_remaining_language_failures() {
        use ironhorse_vm::snapshot_api::{
            BoundFunctionRow, IntlBoundFunctionRow, IteratorRow, PromiseReactionRow, PromiseRow,
            SegmentsData,
        };
        use ironhorse_vm::value::SlotIndex;
        use ironhorse_vm::{Kind, Payload, Slot};
        assert_eq!(restore_rows(|_| {}), Ok(()));
        assert_eq!(
            restore_rows(|rows| rows.function_state.native_names = Some(vec![(0, 4)])),
            Err(SnapshotError::Corrupt(
                "side-table restore: malformed native names"
            ))
        );
        assert_eq!(
            restore_rows(|rows| rows.intl.segments.push((
                1,
                SegmentsData {
                    units: vec![],
                    segments: vec![(0, 1, false)],
                    granularity: "grapheme".into(),
                }
            ))),
            Err(SnapshotError::Corrupt(
                "side-table restore: malformed intl record"
            ))
        );
        assert_eq!(
            restore_rows(|rows| rows.intl_bound_functions.push(IntlBoundFunctionRow {
                kind: 255,
                function: u32::MAX,
                owner: 1,
                name: "bad".into(),
                name_chunk: u32::MAX,
                arity: 0,
            })),
            Err(SnapshotError::Corrupt(
                "side-table restore: malformed Intl bound-function state"
            ))
        );
        assert_eq!(
            restore_rows(
                |rows| rows.function_state.bound_functions.push(BoundFunctionRow {
                    owner: 1,
                    target: 2,
                    this_arg: Slot::undefined(),
                    args: vec![],
                })
            ),
            Err(SnapshotError::Corrupt(
                "side-table restore: malformed retained function state"
            ))
        );
        assert_eq!(
            restore_rows(|rows| rows.promise_cluster.promises.push(PromiseRow {
                owner: 1,
                state: 255,
                result: Slot::undefined(),
                ever_handled: false,
                reactions: vec![],
            })),
            Err(SnapshotError::Corrupt(
                "side-table restore: malformed promise cluster"
            ))
        );
        assert_eq!(
            restore_rows(|rows| rows.promise_cluster.promises.push(PromiseRow {
                owner: 1,
                state: 0,
                result: Slot::undefined(),
                ever_handled: true,
                reactions: vec![PromiseReactionRow {
                    kind: 0,
                    a: 0,
                    b: 0,
                    on_fulfilled: Slot::undefined(),
                    on_rejected: Slot::undefined(),
                    resolve: Slot::of(Kind::Reference, Payload::Reference(SlotIndex(1))),
                    reject: Slot::of(Kind::Reference, Payload::Reference(SlotIndex(1))),
                }],
            })),
            Err(SnapshotError::Corrupt(
                "side-table restore: malformed promise capability"
            ))
        );
        assert_eq!(
            restore_rows(|rows| rows.temporal.plains.push((1, 255, 2026, [0; 8]))),
            Err(SnapshotError::Corrupt(
                "side-table restore: malformed temporal record"
            ))
        );
        assert_eq!(
            restore_rows(|rows| rows.iterators.push(IteratorRow {
                owner: 1,
                kind: 255,
                iterable: 2,
                index: 0,
                done: false,
                result: 3,
                enum_keys: vec![],
                str_bytes: vec![],
            })),
            Err(SnapshotError::Corrupt(
                "side-table restore: malformed iterator cursor"
            ))
        );
    }

    #[test]
    fn restore_boundary_reports_name_floor_and_symbol_table_failures() {
        let image = Interp::new().snapshot_image_for_testing(&sig()).unwrap();
        // Deliberately bypass admission to test restoration's own backstops.
        // No external caller can mutate a real ValidatedSnapshot this way.
        let restore =
            |image| image_to_interp(ValidatedSnapshot::from_validated_image(image)).map(|_| ());
        assert_eq!(restore(image.clone()), Ok(()));
        let mut invalid = image.clone();
        invalid.name_floor = Some(u32::MAX);
        assert_eq!(
            restore(invalid),
            Err(SnapshotError::Corrupt(
                "installed-names floor does not restore"
            ))
        );
        let mut invalid = image;
        invalid.symbols.next_id = 0;
        assert_eq!(
            restore(invalid),
            Err(SnapshotError::Corrupt("symbol-key table does not restore"))
        );
    }

    /// A checkpoint reads no page the machine never faulted, even after
    /// the heap grew past its backing: under the store-seam design's trust
    /// model the stored rows are the machine. A never-faulted row that no
    /// longer decodes is carried forward by the commit, and it is the full
    /// validator, or the row's own fault, that refuses it.
    #[test]
    fn checkpoint_commits_around_never_faulted_pages() {
        use crate::store::{validate_store_content, HeapStore, HeapStoreCommit};
        use crate::store_file::FileStore;
        use ironhorse_vm::{Opcode, Slot, SLOTS_PER_PAGE};
        let mut image = Interp::new().snapshot_image_for_testing(&sig()).unwrap();
        let count = (image.slots.len() as u32).div_ceil(SLOTS_PER_PAGE) * SLOTS_PER_PAGE
            + 2 * SLOTS_PER_PAGE;
        image.slots.resize(count as usize, Slot::undefined());
        image.slot_free.clear();
        image.slot_live = count;
        let page = count / SLOTS_PER_PAGE - 1;
        let dir = crate::test_dir::TempDir::new("deferred-checkpoint-trust");
        let path = dir.join("heap.ihstore");
        let mut store = FileStore::open(&path).unwrap();
        store
            .commit(&image_to_batch(&image, 1, CommitToken::ZERO))
            .unwrap();
        let shared = std::rc::Rc::new(std::cell::RefCell::new(store));
        let mut session = resume_from_store_lazy(shared.clone(), &sig()).unwrap();
        assert!(!session.machine().slots().is_fully_resident());
        assert!(
            session
                .machine_mut()
                .run(&[
                    Opcode::XS_CODE_OBJECT as u8,
                    Opcode::XS_CODE_POP as u8,
                    Opcode::XS_CODE_RETURN as u8,
                ])
                .completed
        );
        assert!(session.machine().slots().capacity() > count);
        let original = std::fs::read(&path).unwrap();
        let read_len =
            |at: usize| u32::from_be_bytes(original[at..at + 4].try_into().unwrap()) as usize;
        let small_header = 12 + read_len(8);
        let directory = small_header + 4 + read_len(small_header) + 8;
        let entry = directory + page as usize * 12;
        let offset = u64::from_be_bytes(original[entry..entry + 8].try_into().unwrap()) as usize;
        let mut corrupt = original.clone();
        corrupt[offset] = 255; // invalid Kind in an otherwise complete page
        std::fs::write(&path, &corrupt).unwrap();
        checkpoint_to_store(&mut session, &sig(), &mut *shared.borrow_mut()).unwrap();
        assert_eq!(shared.borrow().manifest().unwrap().epoch, 2);
        assert_eq!(
            validate_store_content(&*shared.borrow(), &sig()).err(),
            Some(StoreError::Snapshot(SnapshotError::Corrupt(
                "store slot page record"
            )))
        );
        let fault = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            session.machine().slots().touch_page(page)
        }))
        .expect_err("the undecodable row dies at its fault");
        let message = fault.downcast_ref::<String>().expect("named fault");
        assert!(message.contains("decode"), "{message}");
    }

    /// A row read that fails under a lazy fault unwinds as a typed
    /// [`StoreFault`] carrying the store's own error, which the host turns
    /// back into that error; restore faults come back from resume itself.
    #[test]
    fn a_failed_row_read_unwinds_as_the_stores_error() {
        use crate::store::{HeapStore, HeapStoreCommit};
        use crate::store_file::FileStore;
        use ironhorse_vm::{Slot, SLOTS_PER_PAGE};
        let mut image = Interp::new().snapshot_image_for_testing(&sig()).unwrap();
        let count =
            (image.slots.len() as u32).div_ceil(SLOTS_PER_PAGE) * SLOTS_PER_PAGE + SLOTS_PER_PAGE;
        image.slots.resize(count as usize, Slot::undefined());
        image.slot_free.clear();
        image.slot_live = count;
        let page = count / SLOTS_PER_PAGE - 1;
        let dir = crate::test_dir::TempDir::new("store-fault");
        let path = dir.join("heap.ihstore");
        let mut store = FileStore::open(&path).unwrap();
        store
            .commit(&image_to_batch(&image, 1, CommitToken::ZERO))
            .unwrap();
        let shared = std::rc::Rc::new(std::cell::RefCell::new(store));
        let session = resume_from_store_lazy(shared.clone(), &sig()).unwrap();
        // Truncate the file below the row: its read now fails as I/O.
        let original = std::fs::read(&path).unwrap();
        std::fs::write(
            &path,
            &original[..file_store_slot_row_offset(&original, page)],
        )
        .unwrap();
        let expected = shared.borrow().read_slot_page(page).unwrap_err();
        let caught = catch_store_fault(|| {
            session.machine().slots().touch_page(page);
            Ok(())
        });
        assert_eq!(caught, Err(expected));
        // Any other panic passes through the catch untouched.
        let other =
            std::panic::catch_unwind(|| catch_store_fault::<()>(|| panic!("not a store fault")))
                .expect_err("re-raised");
        assert_eq!(other.downcast_ref::<&str>(), Some(&"not a store fault"));
    }

    /// Where a file store keeps slot page `page`'s row: the offset its
    /// directory entry records.
    fn file_store_slot_row_offset(file: &[u8], page: u32) -> usize {
        let read_len =
            |at: usize| u32::from_be_bytes(file[at..at + 4].try_into().unwrap()) as usize;
        let small_header = 12 + read_len(8);
        let directory = small_header + 4 + read_len(small_header) + 8;
        let entry = directory + page as usize * 12;
        u64::from_be_bytes(file[entry..entry + 8].try_into().unwrap()) as usize
    }

    struct RestoreProbeStore {
        inner: crate::store::MemoryStore,
        failing_page: Option<u32>,
        array_publication: bool,
        array_header: Option<ironhorse_vm::indexed_array::IndexedArrayHeader>,
        array_items: Vec<(u32, ironhorse_vm::Slot)>,
    }

    impl HeapStore for RestoreProbeStore {
        fn manifest(&self) -> Result<StoreManifest, StoreError> {
            self.inner.manifest()
        }
        fn read_small_state(&self) -> Result<Vec<u8>, StoreError> {
            self.inner.read_small_state()
        }
        fn read_slot_page(&self, page: u32) -> Result<Vec<u8>, StoreError> {
            if Some(page) == self.failing_page {
                return Err(StoreError::Io("injected read failure".to_string()));
            }
            self.inner.read_slot_page(page)
        }
        fn read_chunk_extent(&self, ext: u32) -> Result<Vec<u8>, StoreError> {
            self.inner.read_chunk_extent(ext)
        }
        fn inventory(&self) -> Result<(Vec<usize>, Vec<usize>), StoreError> {
            self.inner.inventory()
        }
        fn read_free_seg(&self, seg: u32) -> Result<Vec<u8>, StoreError> {
            self.inner.read_free_seg(seg)
        }
        fn page_edges(&self) -> Result<Vec<Vec<u32>>, StoreError> {
            self.inner.page_edges()
        }
        fn supports_array_publication(&self) -> bool {
            self.array_publication
        }
        fn indexed_array_headers(
            &self,
        ) -> Result<Vec<ironhorse_vm::indexed_array::IndexedArrayHeader>, StoreError> {
            Ok(self.array_header.iter().cloned().collect())
        }
        fn indexed_array_point(
            &self,
            _owner: u32,
            index: u32,
        ) -> Result<crate::store::StoredArrayPoint, StoreError> {
            use crate::store::StoredArrayPoint;
            Ok(self
                .array_items
                .iter()
                .find(|&&(key, _)| key == index)
                .map_or(StoredArrayPoint::Hole, |&(_, value)| {
                    StoredArrayPoint::Present(value)
                }))
        }
        fn indexed_array_items(
            &self,
            _owner: u32,
        ) -> Result<Vec<(u32, ironhorse_vm::Slot)>, StoreError> {
            Ok(self.array_items.clone())
        }
        fn commit_verified(
            &mut self,
            verify: &mut crate::store::CommitVerifier<'_>,
        ) -> Result<(), StoreError> {
            self.inner.commit_verified(verify)
        }
    }

    #[test]
    fn indexed_array_adapter_rejects_missing_admitted_owner_items() {
        use ironhorse_vm::{indexed_array::IndexedArraySource, Slot};
        use std::{
            cell::{Cell, RefCell},
            rc::Rc,
        };

        let source = StorePageSource {
            empty_chunk_free_list: false,
            attachment_membership: Weak::new(),
            record_lease: None,
            indexed_chunk_len: None,
            store: Rc::new(RefCell::new(RestoreProbeStore {
                inner: crate::store::MemoryStore::new(),
                failing_page: None,
                array_publication: true,
                array_header: None,
                array_items: vec![],
            })),
            proof_arrays: false,
            canonical_arrays: Some(Rc::new(RefCell::new(Some(vec![
                crate::image::ArrayImage {
                    owner: 42,
                    length: 2,
                    items: vec![(0, Slot::integer(17))],
                },
            ])))),
            unbound: Rc::new(Cell::new(None)),
        };
        // Both indices are absent in storage, but only index 1 is a hole.
        assert_eq!(source.item(42, 1), None);
        assert_eq!(
            catch_store_fault(|| Ok(source.item(42, 0))),
            Err(StoreError::Snapshot(SnapshotError::Corrupt(
                "indexed array point disagrees with ARRY"
            )))
        );
        assert_eq!(
            catch_store_fault(|| Ok(source.items(42))),
            Err(StoreError::Snapshot(SnapshotError::Corrupt(
                "indexed array row disagrees with ARRY"
            )))
        );
        assert_eq!(
            catch_store_fault(|| Ok(source.item(43, 0))),
            Err(StoreError::Snapshot(SnapshotError::Corrupt(
                "array source is missing an admitted owner"
            )))
        );
    }

    #[test]
    fn indexed_array_restore_checks_directory_and_owner_shape() {
        use crate::store::{HeapStoreCommit, MemoryStore};
        use ironhorse_vm::{indexed_array::IndexedArrayHeader, Kind, Slot};
        use std::{cell::RefCell, rc::Rc, sync::Arc};

        let mut image = Interp::new().snapshot_image_for_testing(&sig()).unwrap();
        let owner = (0..image.slots.len() as u32)
            .find(|&i| {
                !image.slot_free.contains(&i) && image.slots[i as usize].kind != Kind::Instance
            })
            .unwrap();
        image.arrays.push(crate::image::ArrayImage {
            owner,
            length: 1,
            items: vec![(0, Slot::integer(17))],
        });
        let header = IndexedArrayHeader {
            owner,
            length: 1,
            item_count: 1,
            attributed_count: 0,
            refs_by_page: vec![],
        };
        let mut inner = MemoryStore::new();
        inner
            .commit(&image_to_batch(&image, 1, CommitToken::ZERO))
            .unwrap();
        let store = Rc::new(RefCell::new(RestoreProbeStore {
            inner,
            failing_page: None,
            array_publication: true,
            array_header: Some(IndexedArrayHeader {
                length: 2,
                ..header.clone()
            }),
            array_items: vec![],
        }));
        let attach = || {
            let opened = crate::store::open_store(&*store.borrow(), &sig()).unwrap();
            attach_lazy_store(store.clone(), opened, Some(Arc::new(())))
        };
        assert!(matches!(
            attach(),
            Err(StoreError::Snapshot(SnapshotError::Corrupt(
                "indexed array directory disagrees with ARRY"
            )))
        ));
        store.borrow_mut().array_header = Some(header);
        assert!(matches!(
            attach(),
            Err(StoreError::Snapshot(SnapshotError::Corrupt(
                "invalid indexed array header"
            )))
        ));
    }

    #[test]
    fn indexed_array_restore_respects_default_and_persisted_array_prototype() {
        use crate::store::{HeapStoreCommit, MemoryStore};
        use ironhorse_vm::indexed_array::IndexedArrayHeader;
        use std::{cell::RefCell, rc::Rc, sync::Arc};

        let runs = [
            (
                "0;",
                "Array.isArray(Array.prototype) && Array.prototype.length === 0;",
            ),
            (
                "Array.prototype[3] = 42;",
                "Array.isArray(Array.prototype) && Array.prototype.length === 4 \
                    && !(2 in Array.prototype) && Array.prototype[3] === 42 && [][3] === 42;",
            ),
        ];
        for (seed, observation) in runs {
            let mut interp = Interp::new();
            let execute = |vm: &mut Interp, script| {
                let (code, names) = ironhorse_compile::compile_atoms(script).unwrap();
                let code = vm
                    .relink_crank(&code, &ironhorse_vm::parse_symbols(&names))
                    .unwrap();
                let outcome = vm.run(&code);
                assert!(outcome.completed);
                outcome
            };
            execute(&mut interp, seed);
            let image = interp.snapshot_image_for_testing(&sig()).unwrap();
            let (array_header, array_items) = if let Some(array) = image.arrays.first() {
                assert_eq!(image.arrays.len(), 1);
                (
                    Some(IndexedArrayHeader {
                        owner: array.owner,
                        length: array.length,
                        item_count: 1,
                        attributed_count: 0,
                        refs_by_page: vec![],
                    }),
                    array.items.clone(),
                )
            } else {
                (None, vec![])
            };
            let mut inner = MemoryStore::new();
            inner
                .commit(&image_to_batch(&image, 1, CommitToken::ZERO))
                .unwrap();
            let store = Rc::new(RefCell::new(RestoreProbeStore {
                inner,
                failing_page: None,
                array_publication: true,
                array_header,
                array_items,
            }));
            let opened = crate::store::open_store(&*store.borrow(), &sig()).unwrap();
            let mut resumed = attach_lazy_store(store, opened, Some(Arc::new(()))).unwrap();
            assert_eq!(execute(resumed.machine_mut(), observation).result, "true");
        }
    }

    /// A row read that fails while resume restores the machine is resume's
    /// own error: eager resume reads every row, and the lazy restore faults
    /// the rows it walks under [`catch_store_fault`]. Only page 0 fails, so
    /// lazy open's own read of the tail page passes and the restore's fault
    /// is what meets the failure.
    #[test]
    fn a_row_read_that_fails_during_restore_is_the_resumes_error() {
        use crate::store::HeapStoreCommit;
        use ironhorse_vm::{Slot, SLOTS_PER_PAGE};
        let mut image = Interp::new().snapshot_image_for_testing(&sig()).unwrap();
        let count =
            (image.slots.len() as u32).div_ceil(SLOTS_PER_PAGE) * SLOTS_PER_PAGE + SLOTS_PER_PAGE;
        image.slots.resize(count as usize, Slot::undefined());
        image.slot_free.clear();
        image.slot_live = count;
        let mut inner = crate::store::MemoryStore::new();
        inner
            .commit(&image_to_batch(&image, 1, CommitToken::ZERO))
            .unwrap();
        let store = RestoreProbeStore {
            inner,
            failing_page: Some(0),
            array_publication: false,
            array_header: None,
            array_items: vec![],
        };
        let injected = || Some(StoreError::Io("injected read failure".to_string()));
        assert_eq!(resume_from_store(&store, &sig()).err(), injected());
        let lazy = resume_from_store_lazy(std::rc::Rc::new(std::cell::RefCell::new(store)), &sig());
        assert_eq!(lazy.err(), injected());
    }

    fn ran_one() -> Interp {
        let (code, symbols) = ironhorse_compile::compile_atoms("1").unwrap();
        let mut machine = Interp::new();
        machine.link_intrinsics(&ironhorse_vm::parse_symbols(&symbols));
        assert!(machine.run(&code).completed);
        machine
    }

    /// Checkpoints and collections pair a session with its store on the
    /// commit token: another store at the session's epoch, with the same
    /// content but its own commit, is refused before anything is read or
    /// written, while a byte-identical copy pairs.
    #[test]
    fn checkpoints_and_collections_pair_on_the_commit_token() {
        use crate::store::{HeapStore, MemoryStore};
        let mut ours = MemoryStore::new();
        let mut theirs = MemoryStore::new();
        let mut session = begin_store_session(ran_one(), &sig(), &mut ours)
            .map_err(|(_, error)| error)
            .unwrap();
        begin_store_session(ran_one(), &sig(), &mut theirs)
            .map_err(|(_, error)| error)
            .unwrap();
        let (mine, other) = (ours.manifest().unwrap(), theirs.manifest().unwrap());
        assert_eq!((mine.epoch, session.token()), (other.epoch, mine.token));
        assert_ne!(mine.token, other.token);
        let refused = Some(StoreError::BaselineMismatch {
            expected: mine.token.to_hex(),
            found: other.token.to_hex(),
        });
        assert_eq!(full_collect(&mut session, &theirs).err(), refused);
        assert_eq!(partial_collect(&mut session, &theirs).err(), refused);
        assert_eq!(generational_collect(&mut session, &theirs).err(), refused);
        assert_eq!(
            checkpoint_to_store(&mut session, &sig(), &mut theirs).err(),
            refused
        );
        assert_eq!(theirs.manifest().unwrap(), other);
        assert_eq!(
            checkpoint_to_store(&mut session, &sig(), &mut ours).unwrap(),
            2
        );
        let next = ours.manifest().unwrap().token;
        assert_eq!(session.token(), next);
        assert!(!next.is_zero() && next != mine.token);

        let dir = crate::test_dir::TempDir::new("ironhorse-token-pairing");
        let (path, copy) = (dir.join("a.ihstore"), dir.join("b.ihstore"));
        let mut store = crate::store_file::FileStore::open(&path).unwrap();
        let mut session = begin_store_session(ran_one(), &sig(), &mut store)
            .map_err(|(_, error)| error)
            .unwrap();
        std::fs::copy(&path, &copy).unwrap();
        let mut twin = crate::store_file::FileStore::open(&copy).unwrap();
        assert_eq!(
            checkpoint_to_store(&mut session, &sig(), &mut twin).unwrap(),
            2
        );
    }

    /// A session draws its later tokens from an injected source, and a
    /// draw that repeats the predecessor or is zero is drawn again.
    #[test]
    fn a_session_mints_tokens_from_its_source() {
        use crate::store::{CommitTokenSource, HeapStore, MemoryStore};
        struct Script(Vec<CommitToken>);
        impl CommitTokenSource for Script {
            fn next_token(&mut self) -> Result<CommitToken, StoreError> {
                Ok(self.0.remove(0))
            }
        }
        let mut store = MemoryStore::new();
        let mut session = begin_store_session(ran_one(), &sig(), &mut store)
            .map_err(|(_, error)| error)
            .unwrap();
        let first = session.token();
        let chosen = CommitToken([7; 16]);
        session.set_token_source(Box::new(Script(vec![CommitToken::ZERO, first, chosen])));
        checkpoint_to_store(&mut session, &sig(), &mut store).unwrap();
        assert_eq!(store.manifest().unwrap().token, chosen);
        assert_eq!(session.token(), chosen);
    }

    #[test]
    fn attachment_membership_caches_exact_answers_with_bounded_fallback() {
        use ironhorse_vm::PageSource;
        use std::cell::Cell;

        let memo = Rc::new(AttachmentMembership::default());
        let cap = ATTACHMENT_MEMBERSHIP_CAPACITY as u32;
        let queries = Cell::new(0);
        let read = |index| {
            memo.get(index, || {
                queries.set(queries.get() + 1);
                Ok(index % 2 == 0)
            })
            .unwrap()
        };
        assert!(matches!(
            memo.get(0, || Err(StoreError::Io("injected membership fault".into()))),
            Err(StoreError::Io(message)) if message == "injected membership fault"
        ));
        for index in 0..cap {
            assert_eq!(read(index), index % 2 == 0);
        }
        assert_eq!(queries.get(), cap);
        for index in 0..cap {
            assert_eq!(read(index), index % 2 == 0);
        }
        assert_eq!(queries.get(), cap);
        for _ in 0..2 {
            assert!(read(cap));
            assert!(!read(cap + 1));
        }
        assert_eq!(queries.get(), cap + 4);
        assert_eq!(memo.0.borrow().len(), ATTACHMENT_MEMBERSHIP_CAPACITY);

        let source = StorePageSource {
            empty_chunk_free_list: false,
            attachment_membership: Rc::downgrade(&memo),
            record_lease: None,
            indexed_chunk_len: None,
            store: Rc::new(RefCell::new(crate::store::MemoryStore::default())),
            unbound: Rc::new(Cell::new(None)),
            canonical_arrays: None,
            proof_arrays: false,
        };
        assert!(source.is_committed_slot_free(0));
        assert!(!source.is_committed_slot_free(1));
        // MemoryStore's default reports unsupported selective membership.
        // This miss must see that fault both when full and after attachment.
        let get = |index| catch_store_fault(|| Ok(source.is_committed_slot_free(index)));
        assert!(matches!(get(cap), Err(StoreError::Unsupported(_))));
        drop(memo);
        assert!(matches!(get(0), Err(StoreError::Unsupported(_))));
    }

    /// The free-list rows a checkpoint ships, across segment boundaries:
    /// none while the list is the stored one or has only shrunk to a
    /// boundary (the shorter `free_len` drops the rest), the rows from the
    /// mark's segment on once it dips into an earlier one, every row for an
    /// arena that does not honor the acknowledgement, and never fewer than
    /// the stored length requires, whatever the mark says.
    #[test]
    fn invalid_free_inventory_faults_keep_their_corruption_labels() {
        use ironhorse_vm::PageSource;
        let source = StorePageSource {
            empty_chunk_free_list: false,
            attachment_membership: Weak::new(),
            record_lease: None,
            indexed_chunk_len: None,
            store: std::rc::Rc::new(std::cell::RefCell::new(crate::store::MemoryStore::default())),
            unbound: std::rc::Rc::new(std::cell::Cell::new(None)),
            canonical_arrays: None,
            proof_arrays: false,
        };
        let fault =
            |reason| catch_store_fault::<()>(|| source.invalid_free_slot_segment(0, reason));
        assert!(matches!(
            fault("has the wrong number of entries"),
            Err(StoreError::Snapshot(SnapshotError::Corrupt(
                "has the wrong number of entries"
            )))
        ));
        assert!(matches!(
            fault("contains an out-of-arena index"),
            Err(StoreError::Snapshot(SnapshotError::Corrupt(
                "contains an out-of-arena index"
            )))
        ));
        assert!(matches!(
            fault("does not form a valid inventory"),
            Err(StoreError::Snapshot(SnapshotError::Corrupt(
                "does not form a valid inventory"
            )))
        ));
    }

    #[test]
    fn the_free_segment_diff_ships_from_the_marks_segment() {
        use ironhorse_vm::{FreeListAck, Slot, SlotArena};
        fn shipped(arena: &SlotArena, ack: &FreeListAck, stored: usize) -> Vec<u32> {
            changed_free_segs(arena, ack, stored as u32)
                .into_iter()
                .map(|(seg, rows)| {
                    let start = seg as usize * FREE_SEG_ENTRIES as usize;
                    let end = arena
                        .free_list()
                        .len()
                        .min(start + FREE_SEG_ENTRIES as usize);
                    assert_eq!(rows, encode_free_seg(&arena.free_list()[start..end]));
                    seg
                })
                .collect()
        }
        let per = FREE_SEG_ENTRIES as usize;
        let mut arena = SlotArena::new();
        let spare: Vec<_> = (0..20).map(|i| arena.alloc(Slot::integer(i))).collect();
        let listed: Vec<_> = (0..2 * per + 10)
            .map(|i| arena.alloc(Slot::integer(i as i32)))
            .collect();
        for &slot in &listed {
            arena.free(slot);
        }
        let stored = arena.free_list().len();
        let ack = arena.acknowledge_free_list();
        assert_eq!(shipped(&arena, &ack, stored), Vec::<u32>::new());

        for _ in 0..10 {
            arena.alloc(Slot::integer(0));
        }
        assert_eq!(arena.free_list().len(), 2 * per);
        assert_eq!(shipped(&arena, &ack, stored), Vec::<u32>::new());

        let taken: Vec<_> = (0..per + 5)
            .map(|_| arena.alloc(Slot::integer(0)))
            .collect();
        for &slot in taken.iter().chain(&spare) {
            arena.free(slot);
        }
        assert_eq!(arena.free_list().len(), 2 * per + 20);
        assert_eq!(shipped(&arena, &ack, stored), vec![0, 1, 2]);

        let twin = SlotArena::from_image(
            arena.records(),
            arena.free_list().to_vec(),
            arena.live_count(),
        );
        assert_eq!(shipped(&twin, &ack, stored), vec![0, 1, 2]);

        // A mark past the stored length (an acknowledgement taken while the
        // store held a shorter list) still ships from the stored tail on.
        let ahead = arena.acknowledge_free_list();
        assert_eq!(shipped(&arena, &ahead, per - 1), vec![0, 1, 2]);
        assert_eq!(shipped(&arena, &ahead, per + 1), vec![1, 2]);
    }

    #[test]
    fn checkpoint_batch_must_use_the_current_schema() {
        use crate::store::{HeapStore, HeapStoreCommit, MemoryStore};
        let (code, symbols) = ironhorse_compile::compile_atoms("1").unwrap();
        let mut machine = Interp::new();
        machine.link_intrinsics(&ironhorse_vm::parse_symbols(&symbols));
        assert!(machine.run(&code).completed);
        let image = machine.snapshot_image(&sig()).unwrap();
        let mut batch = image_to_batch(&image, 1, CommitToken::ZERO);
        batch.manifest.store_schema = STORE_SCHEMA_VERSION - 1;
        let mut store = MemoryStore::new();
        assert!(matches!(
            store.commit(&batch),
            Err(StoreError::Snapshot(SnapshotError::Corrupt(
                "checkpoint requires current store schema"
            )))
        ));
        assert!(matches!(store.manifest(), Err(StoreError::Empty)));
    }

    /// A store holding an out-of-arena reference (an engine bug, or a
    /// crafted store) is refused by eager resume's decoding bounds checks,
    /// exactly as the container path refuses the same bytes.
    #[test]
    fn a_committed_store_with_out_of_arena_refs_refuses_eager_resume() {
        use ironhorse_vm::{Kind, Payload, Slot, SlotIndex};
        let mut m = Interp::new();
        m.link_intrinsics(&["x".into()]);
        let mut image = m.snapshot_image_for_testing(&sig()).expect("gated image");
        let free: std::collections::HashSet<u32> = image.slot_free.iter().copied().collect();
        let k = (0..image.slots.len())
            .find(|i| !free.contains(&(*i as u32)))
            .expect("a live slot");
        let poison = image.slots.len() as u32 + 100;
        image.slots[k] = Slot::of(Kind::Reference, Payload::Reference(SlotIndex(poison)));
        // Sanity: the CONTAINER path refuses this exact content.
        assert!(
            crate::image::read_machine(&crate::image::write_machine_unchecked(&image), &sig())
                .is_err(),
            "the container gate refuses the poisoned image"
        );
        // Craft the store: the commit admits the poisoned rows, whose
        // geometry is right; it does not decode their records.
        let mut store = crate::store::MemoryStore::new();
        let batch = image_to_batch(&image, 1, CommitToken::ZERO);
        crate::store::HeapStoreCommit::commit(&mut store, &batch)
            .expect("the commit admits the crafted rows");
        assert!(
            matches!(
                resume_from_store(&store, &sig()),
                Err(StoreError::Snapshot(SnapshotError::Corrupt(
                    "slot index out of arena bounds"
                )))
            ),
            "the store path must refuse what the container path refuses"
        );
    }

    /// A live record referencing a free slot is refused by eager resume,
    /// by the full validator and, while the slot is still free, at the
    /// fault of its page. Once a crank reuses the slot, the stored
    /// reference names a live record again and nothing can tell: the
    /// store-seam design's trust model gives that case up, because an
    /// honest store never holds such a reference.
    #[test]
    fn a_live_record_referencing_a_free_slot_is_refused_while_the_slot_is_free() {
        use crate::store::validate_store_content;
        use ironhorse_vm::{Kind, Payload, Slot, SlotIndex};
        let mut m = Interp::new();
        m.link_intrinsics(&["x".into()]);
        let mut image = m.snapshot_image_for_testing(&sig()).expect("gated image");
        let page = ironhorse_vm::value::SLOTS_PER_PAGE;
        let edge = (image.slots.len() as u32).div_ceil(page) * page;
        let free = edge + page;
        image.slots.resize(free as usize, Slot::undefined());
        image.slots[edge as usize] = Slot::of(Kind::Reference, Payload::Reference(SlotIndex(free)));
        image.slots.push(Slot::of(
            Kind::Reference,
            Payload::Reference(SlotIndex(free + 900_000)),
        ));
        image.slot_free.push(free);
        image.slot_live = image.slots.len() as u32 - image.slot_free.len() as u32;
        assert_eq!(
            crate::image::read_machine(&crate::image::write_machine_unchecked(&image), &sig())
                .err(),
            Some(SnapshotError::Corrupt("slot index out of arena bounds"))
        );
        let mut store = crate::store::MemoryStore::new();
        let batch = image_to_batch(&image, 1, CommitToken::ZERO);
        crate::store::HeapStoreCommit::commit(&mut store, &batch).expect("commits");
        // The bounds gates name a reference to a free slot as out of
        // bounds; the free slot's own stale record is opaque to them.
        const REFUSED: StoreError =
            StoreError::Snapshot(SnapshotError::Corrupt("slot index out of arena bounds"));
        assert_eq!(resume_from_store(&store, &sig()).err(), Some(REFUSED));
        assert_eq!(validate_store_content(&store, &sig()).err(), Some(REFUSED));
        let shared = std::rc::Rc::new(std::cell::RefCell::new(store));
        let resumed = resume_from_store_lazy(shared.clone(), &sig()).expect("lazy attach");
        let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            resumed.machine().slots().ensure_all_resident();
        }))
        .expect_err("the live-to-free edge dies at its fault");
        let message = panic.downcast_ref::<String>().expect("named fault");
        assert!(message.contains("references a free slot"), "{message}");
    }

    /// The lazy twin: the poisoned page dies AT THE FAULT with a named
    /// corrupt-store refusal (the path's established channel), not
    /// later inside the collector as an anonymous index panic.
    #[test]
    #[should_panic(expected = "out-of-arena")]
    fn a_lazily_resumed_poisoned_store_dies_named_at_the_fault() {
        use ironhorse_vm::{Kind, Payload, Slot, SlotIndex};
        let mut m = Interp::new();
        m.link_intrinsics(&["x".into()]);
        let mut image = m.snapshot_image_for_testing(&sig()).expect("gated image");
        let free: std::collections::HashSet<u32> = image.slot_free.iter().copied().collect();
        let k = (0..image.slots.len())
            .find(|i| !free.contains(&(*i as u32)))
            .expect("a live slot");
        let poison = image.slots.len() as u32 + 100;
        image.slots[k] = Slot::of(Kind::Reference, Payload::Reference(SlotIndex(poison)));
        let mut store = crate::store::MemoryStore::new();
        let batch = image_to_batch(&image, 1, CommitToken::ZERO);
        crate::store::HeapStoreCommit::commit(&mut store, &batch)
            .expect("the commit admits the crafted rows");
        let mut resumed =
            resume_from_store_lazy(std::rc::Rc::new(std::cell::RefCell::new(store)), &sig())
                .expect("lazy attach");
        // Force every page resident - the poisoned one faults.
        resumed.machine_mut().collect_garbage().unwrap();
    }

    /// The chunk-offset half of the same class (the recorded lazy
    /// remainder, now closed): a faulted slot whose String payload
    /// names an offset outside the chunk arena must die AT THE FAULT
    /// with the named corrupt-store refusal — not later, anonymously,
    /// inside a chunk read or the compactor's asserts.
    #[test]
    #[should_panic(expected = "out-of-arena chunk offset")]
    fn a_lazily_resumed_store_with_a_poisoned_chunk_offset_dies_named_at_the_fault() {
        use ironhorse_vm::{ChunkOffset, Kind, Payload, Slot};
        let mut m = Interp::new();
        m.link_intrinsics(&["x".into()]);
        let mut image = m.snapshot_image_for_testing(&sig()).expect("gated image");
        let free: std::collections::HashSet<u32> = image.slot_free.iter().copied().collect();
        let k = (0..image.slots.len())
            .find(|i| !free.contains(&(*i as u32)))
            .expect("a live slot");
        let poison = image.chunks.len() as u32 + 100;
        image.slots[k] = Slot::of(Kind::String, Payload::String(ChunkOffset(poison)));
        // Sanity: the CONTAINER path refuses this exact content.
        assert!(
            crate::image::read_machine(&crate::image::write_machine_unchecked(&image), &sig())
                .is_err(),
            "the container gate refuses the poisoned chunk offset"
        );
        let mut store = crate::store::MemoryStore::new();
        let batch = image_to_batch(&image, 1, CommitToken::ZERO);
        crate::store::HeapStoreCommit::commit(&mut store, &batch)
            .expect("the commit admits the crafted rows");
        let mut resumed =
            resume_from_store_lazy(std::rc::Rc::new(std::cell::RefCell::new(store)), &sig())
                .expect("lazy attach");
        // Force every page resident - the poisoned one faults.
        resumed.machine_mut().collect_garbage().unwrap();
    }

    // The exact XS bytecode for `(function(x){return x+1})(5)` (captured
    // from the oracle in the engine's meter tests): completion "6", 30
    // computrons on a fresh machine.
    const PROG_A: [u8; 44] = [
        0x0b, 0x00, 0x4b, 0xe0, 0x38, 0x00, 0x00, 0x2e, 0x13, 0x0b, 0x01, 0x9e, 0x01, 0x86, 0x01,
        0x00, 0x02, 0x00, 0xe6, 0x01, 0x92, 0x5c, 0x01, 0x72, 0x01, 0x01, 0xbb, 0x44, 0x58, 0x92,
        0x42, 0xe0, 0x89, 0x02, 0x00, 0x72, 0x04, 0x28, 0x72, 0x05, 0xab, 0x01, 0xbb, 0xa9,
    ];
    // `(function(){return (function(){return 1})()})()`: completion "1".
    const PROG_B: [u8; 51] = [
        0x0b, 0x00, 0x4b, 0xe0, 0x38, 0x00, 0x00, 0x2e, 0x1c, 0x0b, 0x00, 0xe0, 0x38, 0x00, 0x00,
        0x2e, 0x06, 0x0b, 0x00, 0x72, 0x01, 0xbb, 0x44, 0x58, 0x92, 0x42, 0xe0, 0x89, 0x01, 0x00,
        0x72, 0x04, 0x28, 0xab, 0x00, 0xbb, 0x44, 0x58, 0x92, 0x42, 0xe0, 0x89, 0x01, 0x00, 0x72,
        0x04, 0x28, 0xab, 0x00, 0xbb, 0xa9,
    ];

    #[test]
    fn selective_free_inventory_streams_full_container_identically() {
        use ironhorse_vm::{BackingCommitAuthority, PageSource, Slot, FREE_SLOTS_PER_SEGMENT};
        use std::cell::RefCell;
        use std::rc::Rc;

        struct ImageSource {
            image: MachineImage,
            segment_reads: RefCell<Vec<u32>>,
        }

        impl PageSource for ImageSource {
            fn supports_slot_records(&self) -> bool {
                true
            }

            fn slot_page(&self, _: u32) -> Vec<Slot> {
                panic!("expected point reads")
            }

            fn slot_record(&self, index: u32) -> Slot {
                self.image.slots[index as usize]
            }

            fn chunk_extent(&self, extent: u32) -> Vec<u8> {
                let start = extent as usize * ironhorse_vm::CHUNK_EXTENT_BYTES as usize;
                let end = start
                    .saturating_add(ironhorse_vm::CHUNK_EXTENT_BYTES as usize)
                    .min(self.image.chunks.len());
                self.image.chunks[start..end].to_vec()
            }

            fn free_slot_segment(&self, segment: u32, entries: usize) -> Vec<u32> {
                self.segment_reads.borrow_mut().push(segment);
                let start = segment as usize * FREE_SLOTS_PER_SEGMENT;
                self.image.slot_free[start..start + entries].to_vec()
            }

            fn is_committed_slot_free(&self, index: u32) -> bool {
                self.image
                    .slot_free
                    .binary_search_by(|slot| index.cmp(slot))
                    .is_ok()
            }
        }

        let signature = sig();
        let mut image = Interp::new()
            .snapshot_image_for_testing(&signature)
            .unwrap();
        assert!(image.slot_free.is_empty());
        let start = image.slots.len();
        let end = start + FREE_SLOTS_PER_SEGMENT + 1;
        image.slots.resize(end, Slot::undefined());
        image.slot_free = (start as u32..end as u32).rev().collect();
        let source = Rc::new(ImageSource {
            image,
            segment_reads: RefCell::default(),
        });
        let image = &source.image;
        let fixture = crate::image::write_machine_unchecked(image);
        let mut eager = from_snapshot_bytes(&fixture, &signature).unwrap();
        let reference = eager.write_snapshot(&signature).unwrap();
        let (slots, chunks, _) = BackingCommitAuthority::lazy_arenas_with_ordered_free(
            end as u32,
            image.slot_free.len(),
            image.slot_live,
            image.chunks.len(),
            source.clone(),
        )
        .unwrap();
        let mut restore = Interp::begin_restore();
        restore
            .restore_snapshot_state(
                slots,
                chunks,
                image.stack.clone(),
                image.names.clone(),
                image.meter.to_state(),
            )
            .unwrap();
        if let Some(floor) = image.name_floor {
            restore.restore_installed_names_floor(floor).unwrap();
        }
        restore
            .restore_symbol_key_table(image.symbols.next_id, &image.symbols.pairs)
            .unwrap();
        let restore_image = image.clone();
        restore_side_tables(&mut restore, side_tables_from!(restore_image)).unwrap();
        let mut selective = finish_restore(restore).unwrap();
        assert!(source.segment_reads.borrow().is_empty());

        let mut streamed = Vec::new();
        selective
            .write_snapshot_to(&signature, &mut streamed)
            .unwrap();
        assert!(streamed == reference, "cold selective container differs");
        assert_eq!(*source.segment_reads.borrow(), [0, 1]);

        let (code, symbols) = ironhorse_compile::compile_atoms("globalThis.reused = {};").unwrap();
        for machine in [&mut eager, &mut selective] {
            let code = machine
                .relink_crank(&code, &ironhorse_vm::parse_symbols(&symbols))
                .unwrap();
            assert!(machine.run(&code).completed);
        }
        let free = selective.slots().free_list();
        assert!(free.len() < image.slot_free.len());
        assert_eq!(free, &image.slot_free[..free.len()]);
        assert!(
            selective.write_snapshot(&signature).unwrap()
                == eager.write_snapshot(&signature).unwrap(),
            "post-allocation container differs"
        );
    }

    /// Round-trip the bytes: a machine that ran a program serializes and
    /// deserializes to a byte-identical container, and the restored image
    /// carries the same meter.
    #[test]
    fn machine_snapshot_bytes_round_trip() {
        let mut m = Interp::new();
        let a = m.run(&PROG_A);
        assert!(a.completed);

        let bytes = m
            .write_snapshot(&sig())
            .expect("quiescent machine snapshots");
        let snapshot = read_validated_machine(&bytes, &sig()).expect("validates");
        assert_eq!(
            snapshot.image().meter.to_state(),
            m.meter_state(),
            "the proof wrapper exposes only an immutable validated image",
        );
        let m2 = image_to_interp(snapshot).expect("restores validated state");
        // The restored machine carries the same metering state.
        assert_eq!(m2.meter_state(), m.meter_state());
        // Re-serializing the restored machine is byte-identical.
        assert_eq!(
            m2.write_snapshot(&sig())
                .expect("quiescent machine snapshots"),
            bytes
        );
    }

    /// The row-6 bar: run-to-a-crank, suspend, resume, run-to-end equals
    /// the uninterrupted run in BOTH result and final computron count.
    #[test]
    fn suspend_resume_equals_uninterrupted() {
        // Uninterrupted: one machine runs crank A then crank B.
        let mut uninterrupted = Interp::new();
        let _ua = uninterrupted.run(&PROG_A);
        let ub = uninterrupted.run(&PROG_B);
        assert!(ub.completed);

        // Suspended: machine 1 runs A, snapshots; machine 2 restores and
        // runs B. The meter must continue exactly.
        let mut m1 = Interp::new();
        let a1 = m1.run(&PROG_A);
        assert!(a1.completed);
        let bytes = m1
            .write_snapshot(&sig())
            .expect("quiescent machine snapshots");
        let mut m2 = from_snapshot_bytes(&bytes, &sig()).expect("restores");
        let b2 = m2.run(&PROG_B);

        assert_eq!(b2.result, ub.result, "result equals the uninterrupted run");
        assert_eq!(
            b2.computrons, ub.computrons,
            "final computron count equals the uninterrupted run (meter continued)"
        );
        // And the resumed computrons strictly exceed crank A's alone — the
        // meter genuinely continued rather than resetting.
        assert!(b2.computrons > a1.computrons);
    }

    /// The same bar for an armed meter: the check interval/threshold ride
    /// the snapshot, so a resumed machine keeps consulting the host on the
    /// same cadence and the accumulated index is preserved.
    #[test]
    fn armed_meter_state_survives_suspend() {
        let mut m1 = Interp::new();
        // Arm a generous window so crank A completes without aborting.
        m1.arm_meter(1_000_000, Box::new(|_| true));
        let a = m1.run(&PROG_A);
        assert!(a.completed, "generous window: A completes");
        let armed_state = m1.meter_state();
        assert!(armed_state.interval > 0, "meter is armed");

        let bytes = m1
            .write_snapshot(&sig())
            .expect("quiescent machine snapshots");
        let m2 = from_snapshot_bytes(&bytes, &sig()).expect("restores");
        // The armed interval and the accumulated index both survive.
        assert_eq!(m2.meter_state(), armed_state);
    }

    /// A snapshot written under a different cost-table version fails closed
    /// on read — the metering analogue of the signature gate.
    #[test]
    fn cost_table_mismatch_fails_closed() {
        let mut m = Interp::new();
        m.run(&PROG_A);
        let mut image = m.snapshot_image_for_testing(&sig()).expect("gated image");
        image.meter.cost_table_version = "ironhorse-meter-999".to_string();
        let bytes = crate::image::write_machine_unchecked(&image);
        match from_snapshot_bytes(&bytes, &sig()) {
            Err(SnapshotError::CostTableMismatch { expected, found }) => {
                assert_eq!(expected, COST_TABLE_VERSION);
                assert_eq!(found, "ironhorse-meter-999");
            }
            Err(e) => panic!("expected cost-table mismatch, got {e:?}"),
            Ok(_) => panic!("expected cost-table mismatch, got a restored machine"),
        }
    }

    #[test]
    fn matching_version_with_different_weights_fails_closed() {
        let mut m = Interp::new();
        m.run(&PROG_A);
        let mut image = m.snapshot_image_for_testing(&sig()).unwrap();
        image.meter.cost_table_digest[0] ^= 1;
        assert!(matches!(
            from_snapshot_bytes(&crate::image::write_machine_unchecked(&image), &sig()),
            Err(SnapshotError::CostTableMismatch { .. })
        ));
    }

    /// A snapshot written under one host signature is refused by a machine
    /// on a different signature (the callback-table gate), at the machine
    /// surface.
    #[test]
    fn signature_mismatch_fails_closed_at_machine_surface() {
        let mut m = Interp::new();
        m.run(&PROG_A);
        let bytes = m.write_snapshot(&Signature::new("host-v1"));
        let bytes = bytes.expect("quiescent machine snapshots");
        match from_snapshot_bytes(&bytes, &Signature::new("host-v2")) {
            Err(SnapshotError::SignatureMismatch { .. }) => {}
            Err(e) => panic!("expected signature mismatch, got {e:?}"),
            Ok(_) => panic!("expected signature mismatch, got a restored machine"),
        }
    }

    /// The CAS verbs: `suspend_to_cas` writes `{cas_dir}/{sha256}` and the
    /// digest matches the streamed content; `resume_from_cas` restores a
    /// machine whose meter continues the crank exactly (the full
    /// suspend→CAS→resume path the supervisor drives).
    #[test]
    fn suspend_to_cas_and_resume_round_trips_through_the_store() {
        // Uninterrupted reference.
        let mut uninterrupted = Interp::new();
        uninterrupted.run(&PROG_A);
        let ub = uninterrupted.run(&PROG_B);

        // A fixed name scoped by the process temp dir; the guard
        // pre-cleans any prior run's leftover and removes the
        // directory on drop, success or panic.
        let dir = crate::test_dir::TempDir::new("ironhorse-cas-test-suspend-resume");

        let mut m1 = Interp::new();
        m1.run(&PROG_A);
        let hash = m1.suspend_to_cas(&sig(), &dir).expect("writes to cas");
        // The blob is stored under its own content hash.
        let stored = dir.join(&hash);
        assert!(stored.exists(), "snapshot stored at its content hash");
        // The hash addresses the exact bytes.
        let bytes = std::fs::read(&stored).unwrap();
        assert_eq!(crate::sha256::hex_sha256(&bytes), hash);

        let mut m2 = resume_from_cas(&dir, &hash, &sig()).expect("resumes from cas");
        let b2 = m2.run(&PROG_B);
        assert_eq!(b2.result, ub.result);
        assert_eq!(
            b2.computrons, ub.computrons,
            "meter continued through the CAS round-trip"
        );
    }
}

#[cfg(test)]
pub(crate) mod extraction_counts {
    use std::cell::Cell;
    thread_local! {
        static EXTRACT: Cell<[usize; crate::store_sections::SMALL_SECTION_COUNT]> =
            const { Cell::new([0; crate::store_sections::SMALL_SECTION_COUNT]) };
        static ENCODE: Cell<[usize; crate::store_sections::SMALL_SECTION_COUNT]> =
            const { Cell::new([0; crate::store_sections::SMALL_SECTION_COUNT]) };
    }
    pub(super) fn record(section: ironhorse_vm::SnapshotSection) {
        EXTRACT.with(|counts| {
            let mut n = counts.get();
            n[section as usize] += 1;
            counts.set(n);
        });
    }
    pub(crate) fn encode(section: crate::store_sections::SmallSection) {
        ENCODE.with(|counts| {
            let mut n = counts.get();
            n[section.id() as usize] += 1;
            counts.set(n);
        });
    }
    fn reset() {
        EXTRACT.set([0; crate::store_sections::SMALL_SECTION_COUNT]);
        ENCODE.set([0; crate::store_sections::SMALL_SECTION_COUNT]);
    }

    #[test]
    fn ordinary_array_dirty_skips_unrelated_arguments_even_with_conservative_dirt() {
        use super::*;
        use ironhorse_vm::SnapshotSection::{ArgumentsBrands, Arrays};
        let (code, names) =
            ironhorse_compile::compile_atoms("var kept = (function(a) { return arguments; })(7);")
                .unwrap();
        let mut vm = Interp::new();
        vm.link_intrinsics(&ironhorse_vm::parse_symbols(&names));
        assert!(vm.run(&code).completed);
        assert_eq!(vm.arguments_brands_snapshot().len(), 1);
        let baseline = vm.acknowledge_snapshot();
        let dirty = vm
            .snapshot_dirty_sections(&baseline)
            .with(Arrays)
            .with(ArgumentsBrands);
        let (small, physical) = proof_arguments_state(&vm, &baseline, dirty, false, None);
        assert!(small.arrays.is_empty() && small.arguments_brands.is_empty());
        assert!(!physical.contains(Arrays) && !physical.contains(ArgumentsBrands));
        let (small, physical) = proof_arguments_state(&vm, &baseline, dirty, true, None);
        assert_eq!(small.arrays.len(), 1);
        assert!(physical.contains(Arrays) && !physical.contains(ArgumentsBrands));
    }

    #[test]
    fn indexed_resume_reuses_admitted_array_section_length() {
        use super::*;
        use crate::store::MemoryStore;
        use crate::store_sections::{split_small_state, SmallSection};
        use std::{cell::RefCell, rc::Rc};

        let profile = [7; 32];
        let signature = crate::mutable_map::signature(&profile, crate::mutable_map::Mode::Point);
        let (code, names) = ironhorse_compile::compile_atoms(
            "var m = new Map([[1, 11]]); var a = []; for (var i = 0; i < 1024; i++) a[i] = i;",
        )
        .unwrap();
        let mut interp = Interp::new();
        let code = interp
            .relink_crank(&code, &ironhorse_vm::parse_symbols(&names))
            .unwrap();
        assert!(interp.run(&code).completed);
        let mut store = MemoryStore::new_mutable_publication();
        bootstrap_mutable_publication(interp, &signature, &mut store, profile, b"").unwrap();
        let bytes = store.read_small_state().unwrap();
        let lengths = split_small_state(&bytes).unwrap().map(<[u8]>::len);
        let arrays = SmallSection::Arrays.id() as usize;
        assert!(lengths[arrays] > 1024);

        let metadata = store.read_publication_metadata(profile).unwrap();
        let store = Rc::new(RefCell::new(store));
        reset();
        let resumed = resume_indexed_publication_at(store, &signature, &metadata).unwrap();
        assert_eq!(resumed.tracking.mutable_small_lengths, Some(lengths));
        assert_eq!(EXTRACT.get()[arrays], 0);
        assert_eq!(
            ENCODE.get()[arrays],
            1,
            "the Array payload should only be encoded for canonical validation"
        );
    }

    #[test]
    fn unchanged_bulk_sections_are_neither_extracted_nor_encoded() {
        use super::*;
        use crate::store::MemoryStore;
        use crate::store_sections::SmallSection;
        let signature = Signature::new("ironhorse-worker-v1");
        let mut source =
            String::from("var a=[]; var m=new Map(); for(var i=0;i<1000;i++){a[i]=i;m.set(i,i);}");
        for i in 0..1000 {
            source.push_str(&format!("var retained_name_{i}={i};"));
        }
        source.push_str("0");
        let (code, names) = ironhorse_compile::compile_atoms(&source).unwrap();
        let mut interp = Interp::new();
        interp.link_intrinsics(&ironhorse_vm::parse_symbols(&names));
        assert!(interp.run(&code).completed);
        let mut store = MemoryStore::new();
        let mut session = begin_store_session(interp, &signature, &mut store)
            .map_err(|(_, error)| error)
            .unwrap();
        let (hot, _) = ironhorse_compile::compile_atoms("1 + 1").unwrap();
        for resumed in [false, true] {
            if resumed {
                session = resume_from_store(&store, &signature).unwrap();
                checkpoint_to_store(&mut session, &signature, &mut store).unwrap();
            }
            reset();
            assert!(session.machine_mut().run(&hot).completed);
            checkpoint_to_store(&mut session, &signature, &mut store).unwrap();
            for section in [
                SmallSection::Arrays,
                SmallSection::Collections,
                SmallSection::Names,
            ] {
                assert_eq!(
                    EXTRACT.get()[section.id() as usize],
                    0,
                    "{section:?} extraction"
                );
                assert_eq!(
                    ENCODE.get()[section.id() as usize],
                    0,
                    "{section:?} encoding"
                );
            }
            let restored = resume_from_store(&store, &signature).unwrap();
            assert_eq!(
                restored.machine().snapshot_image(&signature).unwrap(),
                session.machine().snapshot_image(&signature).unwrap()
            );
        }
        let store = std::rc::Rc::new(std::cell::RefCell::new(store));
        let mut lazy = resume_from_store_lazy(store.clone(), &signature).unwrap();
        checkpoint_to_store(&mut lazy, &signature, &mut *store.borrow_mut()).unwrap();
        reset();
        assert!(lazy.machine_mut().run(&hot).completed);
        checkpoint_to_store(&mut lazy, &signature, &mut *store.borrow_mut()).unwrap();
        for section in [
            SmallSection::Arrays,
            SmallSection::Collections,
            SmallSection::Names,
        ] {
            assert_eq!(
                EXTRACT.get()[section.id() as usize],
                0,
                "lazy {section:?} extraction"
            );
            assert_eq!(
                ENCODE.get()[section.id() as usize],
                0,
                "lazy {section:?} encoding"
            );
        }
        let restored = resume_from_store(&*store.borrow(), &signature).unwrap();
        assert_eq!(
            restored.machine().snapshot_image(&signature).unwrap(),
            lazy.machine().snapshot_image(&signature).unwrap()
        );
        // Positive control: the counters observe real full materialization.
        reset();
        small_state_of(lazy.machine(), ironhorse_vm::SnapshotDirty::all()).encode_sections();
        for section in [
            SmallSection::Arrays,
            SmallSection::Collections,
            SmallSection::Names,
        ] {
            assert_eq!(EXTRACT.get()[section.id() as usize], 1);
            assert_eq!(ENCODE.get()[section.id() as usize], 1);
        }
    }
}

/// A paged-store session bound to the same shared Machine used by its live
/// compartments and rooted host values. Checkpoints never replace that core.
pub struct SharedStoreSession {
    machine: ironhorse_vm::Machine,
    tracking: StoreTracking,
}

fn shared_access_error(halt: ironhorse_vm::Halt) -> StoreError {
    match halt {
        ironhorse_vm::Halt::MachineBusy => StoreError::MachineNotQuiescent,
        // The VM reporting that its OWN state is wrong is a tear-down, not a
        // refusal: `Halt::EngineInvariant` is documented as never
        // skip-eligible, and a panic is not something a retry survives.
        // Separated here so the classifier can say so; every other halt is a
        // refusal the caller may be able to act on.
        other @ (ironhorse_vm::Halt::EngineInvariant(_) | ironhorse_vm::Halt::Panic(_)) => {
            StoreError::EngineInvariant(format!("{other:?}"))
        }
        other => StoreError::MachineOperation(format!("{other:?}")),
    }
}

impl SharedStoreSession {
    pub fn machine(&self) -> &ironhorse_vm::Machine {
        &self.machine
    }
    pub fn epoch(&self) -> u64 {
        self.tracking.epoch
    }
    pub fn cranks(&self) -> u64 {
        self.tracking.cranks
    }
    pub fn set_cranks(&mut self, cranks: u64) {
        self.tracking.cranks = cranks;
    }
    pub fn collect_every(&self) -> u32 {
        self.tracking.collect_every
    }
    pub fn collections(&self) -> u64 {
        self.tracking.collections
    }
    pub fn set_collections(&mut self, collections: u64) {
        self.tracking.collections = collections;
    }
    /// Draw this session's later commit tokens from `source`; see
    /// [`StoreSession::set_token_source`].
    pub fn set_token_source(&mut self, source: Box<dyn CommitTokenSource>) {
        self.tracking.tokens = source;
    }

    pub fn checkpoint(
        &mut self,
        signature: &Signature,
        store: &mut dyn HeapStore,
    ) -> Result<u64, StoreError> {
        self.machine
            .with_persistence(|interp| {
                checkpoint_to_store_core(interp, &mut self.tracking, signature, store, None)
            })
            .map_err(shared_access_error)?
    }
    pub fn full_collect(
        &mut self,
        store: &dyn HeapStore,
    ) -> Result<ironhorse_vm::gc::GcStats, StoreError> {
        self.machine
            .with_collection(|interp| full_collect_core(interp, &mut self.tracking, store))
            .map_err(shared_access_error)?
    }
    pub fn partial_collect(&mut self, store: &dyn HeapStore) -> Result<u32, StoreError> {
        self.machine
            .with_collection(|interp| partial_collect_core(interp, &mut self.tracking, store))
            .map_err(shared_access_error)?
    }
    pub fn generational_collect(&mut self, store: &dyn HeapStore) -> Result<u32, StoreError> {
        self.machine
            .with_collection(|interp| generational_collect_core(interp, &mut self.tracking, store))
            .map_err(shared_access_error)?
    }
}

pub fn begin_shared_store_session(
    machine: ironhorse_vm::Machine,
    signature: &Signature,
    store: &mut dyn HeapStore,
    collect_every: u32,
) -> Result<SharedStoreSession, (ironhorse_vm::Machine, StoreError)> {
    begin_shared_store_session_with_tokens(
        machine,
        signature,
        store,
        collect_every,
        Box::new(RandomTokens),
    )
}

/// [`begin_shared_store_session`] drawing the session's commit tokens from
/// `tokens`; see [`begin_store_session_with_tokens`].
pub fn begin_shared_store_session_with_tokens(
    machine: ironhorse_vm::Machine,
    signature: &Signature,
    store: &mut dyn HeapStore,
    collect_every: u32,
    tokens: Box<dyn CommitTokenSource>,
) -> Result<SharedStoreSession, (ironhorse_vm::Machine, StoreError)> {
    let result = machine
        .with_persistence(|interp| {
            begin_store_core(interp, signature, store, collect_every, tokens, None)
        })
        .map_err(shared_access_error)
        .and_then(|r| r);
    match result {
        Ok(tracking) => Ok(SharedStoreSession { machine, tracking }),
        Err(error) => Err((machine, error)),
    }
}

/// Eagerly restore a shared heap and reattach its exhaustive host policy.
pub fn resume_shared_from_store(
    store: &dyn HeapStore,
    signature: &Signature,
    policy: ironhorse_vm::MachineRestorePolicy,
) -> Result<SharedStoreSession, StoreError> {
    adopt_shared_session(resume_from_store(store, signature)?, policy)
}

/// Restore shared environments over the same lazy page source used by
/// standalone sessions, with identical commit authority and backing
/// advancement.
pub fn resume_shared_from_store_lazy<S: HeapStore + 'static>(
    store: std::rc::Rc<std::cell::RefCell<S>>,
    signature: &Signature,
    policy: ironhorse_vm::MachineRestorePolicy,
) -> Result<SharedStoreSession, StoreError> {
    adopt_shared_session(resume_from_store_lazy(store, signature)?, policy)
}

/// Adopt a resumed session's machine as a shared machine under `policy`.
/// Adoption can fault pages in on a lazily resumed machine; a failed row
/// read there comes back as the store's error (see [`StoreFault`]).
pub fn adopt_shared_session(
    session: StoreSession,
    policy: ironhorse_vm::MachineRestorePolicy,
) -> Result<SharedStoreSession, StoreError> {
    let StoreSession { interp, tracking } = session;
    let machine = catch_store_fault(|| {
        ironhorse_vm::Machine::from_restored_interpreter(interp, policy)
            .map_err(shared_access_error)
    })?;
    Ok(SharedStoreSession { machine, tracking })
}

impl MachineSnapshot for ironhorse_vm::Machine {
    fn persist_gate(&self) -> Result<(), MachineSnapshotError> {
        self.with_persistence(|interp| interp.persist_gate())
            .map_err(|_| MachineSnapshotError::NotQuiescent)?
    }
    fn snapshot_image(&self, signature: &Signature) -> Result<GatedImage, MachineSnapshotError> {
        self.with_persistence(|interp| interp.snapshot_image(signature))
            .map_err(|_| MachineSnapshotError::NotQuiescent)?
    }
    fn write_snapshot(&self, signature: &Signature) -> Result<Vec<u8>, MachineSnapshotError> {
        self.with_persistence(|interp| interp.write_snapshot(signature))
            .map_err(|_| MachineSnapshotError::NotQuiescent)?
    }
    fn write_snapshot_to(
        &self,
        signature: &Signature,
        out: &mut dyn Write,
    ) -> Result<u64, MachineSnapshotError> {
        self.with_persistence(|interp| interp.write_snapshot_to(signature, out))
            .map_err(|_| MachineSnapshotError::NotQuiescent)?
    }
}

pub fn shared_from_snapshot_bytes(
    bytes: &[u8],
    signature: &Signature,
    policy: ironhorse_vm::MachineRestorePolicy,
) -> Result<ironhorse_vm::Machine, StoreError> {
    ironhorse_vm::Machine::from_restored_interpreter(from_snapshot_bytes(bytes, signature)?, policy)
        .map_err(shared_access_error)
}

/// Inspect an inert lazy restore before supplying host policy. This entry point
/// never exposes the interpreter; the supplied policy must cover every environment.
pub fn resume_shared_from_store_lazy_with<S: HeapStore + 'static>(
    store: std::rc::Rc<std::cell::RefCell<S>>,
    signature: &Signature,
    policy: impl FnOnce(
        &[ironhorse_vm::EnvironmentId],
        ironhorse_vm::MeterState,
    ) -> Result<ironhorse_vm::MachineRestorePolicy, StoreError>,
) -> Result<SharedStoreSession, StoreError> {
    let session = resume_from_store_lazy(store, signature)?;
    // The caller's policy runs outside the catch, so a fault it raises
    // itself stays its own.
    let (ids, meter) = catch_store_fault(|| {
        let ids: Vec<_> = session
            .interp
            .shared_environment_ids()
            .into_iter()
            .map(ironhorse_vm::EnvironmentId)
            .collect();
        Ok((ids, session.interp.meter_state()))
    })?;
    let policy = policy(&ids, meter)?;
    adopt_shared_session(session, policy)
}
