//! Opt-in, single-owner native delivery for trusted strict Script fixtures.
//! The owner retains its inputs until the corresponding frontier is durable.
//! Only verified code may be supplied in advance. Guest handles and host callbacks stay private.
#![forbid(unsafe_code)]

use ironhorse_compile::{compile_atoms_goal, Goal};
use ironhorse_snapshot::machine::{
    begin_publication_store_session, bootstrap_mutable_publication, catch_store_fault,
    checkpoint_publication_to_store, resume_paired_indexed_publication_at,
    resume_publication_at_with_small_state_len, StoreSession,
};
use ironhorse_snapshot::publication::{
    Effect, PublicationHead, PublicationId, PublicationMetadata, PublicationProfile,
    PublicationRequest, PublicationSnapshot, Reconciliation,
};
use ironhorse_snapshot::store::{
    indexed_publication_free_limit, HeapStore, StoreError,
    ALLOCATOR_PUBLICATION_FOREGROUND_MEMBERSHIPS, ALLOCATOR_PUBLICATION_MAX_FREE_ENTRIES,
    INDEXED_PUBLICATION_MAX_FREE_ENTRIES, INDEXED_PUBLICATION_MAX_MAP_HEADERS,
    INDEXED_PUBLICATION_MAX_OUTPUT_BYTES, INDEXED_PUBLICATION_MAX_OUTPUT_RECORDS,
    INDEXED_PUBLICATION_MAX_SMALL_BYTES, INDEXED_PUBLICATION_MAX_TRANSACTION_BYTES,
    STORE_SCHEMA_VERSION,
};
use ironhorse_snapshot::{Signature, Version};
use ironhorse_vm::aot::{
    NativeChildCatalog, OwnedAuthorizedCombinedScript, MAX_ARTIFACT_BYTES, MAX_CATALOG_ARTIFACTS,
};
use ironhorse_vm::{
    cost_table, parse_symbols, DeliveryCompletion, DeliveryControl, DeliveryError, DeliveryLimits,
    DeliveryOutcome, DeliveryQuota, DeliveryReceipt, Halt, Interp, NativeCollectionGeometry,
    MATH_PROVIDER,
};
use sha2::{Digest, Sha256};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

const SLOTS: u32 = 1_000_000;
const CHUNKS: usize = 256 * 1024 * 1024;
const INDEXED_SLOTS: u32 = 16_000_000;
const INDEXED_CHUNKS: usize = 512 * 1024 * 1024;
const INITIALIZER_DISPATCHES: u64 = 1 << 30;
const MAX_FUEL: u64 = u64::MAX >> 16;

/// Admission and retention limits for one unpublished group. Changing a limit
/// requires a fresh history because it can change the outcome of an input.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub max_inputs: u64,
    pub max_journal_bytes: u64,
    pub max_output_records: usize,
    pub max_output_bytes: usize,
    pub max_recovery_work: u128,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_inputs: 256,
            max_journal_bytes: 1024 * 1024,
            max_output_records: 4096,
            max_output_bytes: 128 * 1024 * 1024,
            max_recovery_work: 1 << 51,
        }
    }
}

#[derive(Debug)]
pub enum Error {
    Rejected(&'static str),
    Capacity(&'static str),
    Fuel {
        attempted_raw: Option<u64>,
        attempted_whole: Option<u64>,
        last_settled_raw: u64,
        remaining: u64,
    },
    Quota {
        resource: DeliveryQuota,
        limit: u64,
        receipt: DeliveryReceipt,
    },
    Cancelled,
    TimedOut,
    HostAllocation,
    Engine(&'static str),
    Store(StoreError),
    Recovery {
        cause: Box<Error>,
        restore: Box<Error>,
    },
    Unresolved,
}

impl From<StoreError> for Error {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

enum Entry {
    Compiled { code: Vec<u8>, symbols: Vec<u8> },
    AuthorizedChild(OwnedAuthorizedCombinedScript),
}

fn field(hash: &mut Sha256, bytes: &[u8]) {
    hash.update((bytes.len() as u64).to_be_bytes());
    hash.update(bytes);
}

impl Entry {
    fn compile(source: &str) -> Result<Self, Error> {
        let (code, symbols) = compile_atoms_goal(source, Goal::Script, true)
            .map_err(|_| Error::Rejected("invalid strict Script"))?;
        Ok(Self::Compiled { code, symbols })
    }

    fn bind(&self, hash: &mut Sha256) {
        match self {
            Self::Compiled { code, symbols } => {
                field(hash, code);
                field(hash, symbols);
            }
            Self::AuthorizedChild(script) => field(hash, script.artifact_id()),
        }
    }

    fn compiled(&self) -> (&[u8], &[u8]) {
        match self {
            Self::Compiled { code, symbols } => (code, symbols),
            Self::AuthorizedChild(_) => unreachable!("authorized entry on source-compiled path"),
        }
    }

    fn relink_work(&self) -> u128 {
        let symbol_search = 1 + u128::from(u16::MAX);
        match self {
            Self::Compiled { code, symbols } => {
                2 * code.len() as u128 + symbol_search * symbols.len() as u128
            }
            Self::AuthorizedChild(script) => symbol_search * script.linkage_bytes() as u128,
        }
    }
}

// All indexed modes use the same delivery and publication machinery. A
// mutable seed also selects the sparse Map codec and a distinct charge domain.
enum Initializer {
    Indexed(Entry),
    Mutable(Entry),
    Cursor(Entry),
    Reference(Entry),
    Collection(Entry),
    LargeCollection(Entry),
    AllocatorCollection(Entry),
    AuthorizedChildAllocatorCollection {
        seed: Entry,
        catalog: NativeChildCatalog,
    },
}

impl Initializer {
    fn entry(&self) -> &Entry {
        match self {
            Self::Indexed(entry)
            | Self::Mutable(entry)
            | Self::Cursor(entry)
            | Self::Reference(entry)
            | Self::Collection(entry)
            | Self::LargeCollection(entry)
            | Self::AllocatorCollection(entry) => entry,
            Self::AuthorizedChildAllocatorCollection { seed, .. } => seed,
        }
    }

    fn cursor(&self) -> bool {
        matches!(
            self,
            Self::Cursor(_)
                | Self::Reference(_)
                | Self::Collection(_)
                | Self::LargeCollection(_)
                | Self::AllocatorCollection(_)
                | Self::AuthorizedChildAllocatorCollection { .. }
        )
    }

    fn mutable(&self) -> bool {
        self.cursor() || matches!(self, Self::Mutable(_))
    }

    fn collection_geometry(&self) -> Option<NativeCollectionGeometry> {
        match self {
            Self::Collection(_) => Some(NativeCollectionGeometry::Trial),
            Self::LargeCollection(_)
            | Self::AllocatorCollection(_)
            | Self::AuthorizedChildAllocatorCollection { .. } => {
                Some(NativeCollectionGeometry::Large)
            }
            _ => None,
        }
    }

    fn storage_domain(&self) -> &'static str {
        match self {
            // M6G2 changes the catalog identity, using the M6G1 SQLite format.
            Self::LargeCollection(_) => "IH-M6G-1",
            Self::AuthorizedChildAllocatorCollection { .. } => "IH-M6A-1",
            _ => self.domain(),
        }
    }

    fn allocator_collection(&self) -> bool {
        matches!(
            self,
            Self::AllocatorCollection(_) | Self::AuthorizedChildAllocatorCollection { .. }
        )
    }

    fn domain(&self) -> &'static str {
        match self {
            Self::Indexed(_) => "IH-M4P-1",
            Self::Mutable(_) => "IH-M4P-2",
            Self::Cursor(_) => "IH-M4C-1",
            Self::Reference(_) => "IH-M4R-1",
            Self::Collection(_) => "IH-M6G-1",
            Self::LargeCollection(_) => "IH-M6G-2",
            Self::AllocatorCollection(_) => "IH-M6A-1",
            Self::AuthorizedChildAllocatorCollection { .. } => "IH-M6A-1/authorized-child",
        }
    }
}

// The model reserves private state once per group, and exports a bounded
// delta. Each replayed dispatch may additionally select a point record.
const MUTABLE_GROUP_WORK: u128 = 4 * 1024 * 1024 + 96 * 1024;
const MUTABLE_POINT_WORK: u128 = 512;

fn allocator_bootstrap_work() -> u128 {
    // A fresh store has no memberships to remove.
    u128::from(ALLOCATOR_PUBLICATION_MAX_FREE_ENTRIES) * (4 + MUTABLE_POINT_WORK)
}

fn allocator_recovery_work(collect: bool) -> u128 {
    let inventory = u128::from(ALLOCATOR_PUBLICATION_MAX_FREE_ENTRIES);
    let foreground = u128::from(ALLOCATOR_PUBLICATION_FOREGROUND_MEMBERSHIPS);
    let (packed_bytes, memberships) = if collect {
        (4 * inventory, 2 * inventory)
    } else {
        (4 * foreground, foreground)
    };
    // Separate packing from the logical work of updating the membership
    // projection. Use the existing point-work allowance per membership.
    packed_bytes + memberships * MUTABLE_POINT_WORK
}

fn collection_recovery_work(geometry: NativeCollectionGeometry) -> u128 {
    let limits = geometry.limits(0);
    let slots = u128::from(limits.max_slots);
    let rows = u128::from(limits.max_rows);
    let small = INDEXED_PUBLICATION_MAX_SMALL_BYTES as u128;
    let slot_bytes = u128::from(Version::current().slot_width);
    let scan = small + limits.max_chunk_bytes as u128 + slots * slot_bytes;
    let row_probe = 5 * MUTABLE_POINT_WORK;
    match geometry {
        NativeCollectionGeometry::Trial => (slots + 1) * (scan + rows * row_probe),
        NativeCollectionGeometry::Large => {
            // One productive ephemeron round adds at least one new mark.
            // Keep the old scan bound for weak tables, symbols and heap bytes.
            let repeated_scan = (slots + 1) * scan;

            // The indexed owner expands only on its first mark. Include the terminal
            // lookup or the first extra row of a corrupt ordering. Five point-work
            // units model the row and its key/value reference validation as before.
            let queried_rows = rows + 1;
            let indexed_reads = queried_rows * row_probe;

            // Cover two references per queried row and conservatively allow one
            // ordinary outgoing edge per allocated slot and per small-state byte.
            let owner_edges = 2 * (u64::from(limits.max_rows) + 1)
                + u64::from(limits.max_slots)
                + INDEXED_PUBLICATION_MAX_SMALL_BYTES as u64;
            repeated_scan
                + indexed_reads
                + NativeCollectionGeometry::large_indexed_order_work(owner_edges)
        }
    }
}

#[derive(Clone, Copy)]
enum StandaloneSchedule {
    Baseline,
    SortS1,
    TypedSortT1,
    CombinedDiscovery,
    CombinedLookup,
}

impl StandaloneSchedule {
    fn trial(self) -> Option<(&'static str, &'static [&'static [u8]])> {
        const ARRAY: &[u8] = include_bytes!("../../engine/spec/registries/native-sort-s1.md");
        const TYPED: &[u8] = include_bytes!("../../engine/spec/registries/native-typed-sort-t1.md");
        const DISCOVERY: &[u8] =
            include_bytes!("../../engine/spec/registries/native-combined-discovery-trial.md");
        const LOOKUP: &[u8] =
            include_bytes!("../../engine/spec/registries/native-iterator-lookup-trial.md");
        match self {
            Self::Baseline => None,
            Self::SortS1 => Some(("IH-M3-S1", &[ARRAY])),
            Self::TypedSortT1 => Some(("IH-M3-T1", &[TYPED])),
            Self::CombinedDiscovery => Some(("IH-M3-S1-T1-D1", &[ARRAY, TYPED, DISCOVERY])),
            Self::CombinedLookup => Some(("IH-M3-S1-T1-D2", &[ARRAY, TYPED, DISCOVERY, LOOKUP])),
        }
    }
}

/// An immutable catalog built by the trusted fixture owner before boot.
pub struct Program {
    boot: Option<Entry>,
    initializer: Option<Initializer>,
    entries: BTreeMap<String, Entry>,
    tag: u32,
    standalone: StandaloneSchedule,
    identity: PublicationProfile,
}

impl Program {
    pub fn compile(scripts: &[(&str, &str)], tag: u32) -> Result<Self, Error> {
        Self::compile_for_schedule(scripts, tag, env!("IH_M3_SCHEDULE"))
    }

    /// Compile an ordinary delivery catalog with the experimental S1 sort schedule.
    pub fn compile_sort(scripts: &[(&str, &str)], tag: u32) -> Result<Self, Error> {
        Self::compile_profile(
            scripts,
            tag,
            env!("IH_M3_SCHEDULE"),
            None,
            StandaloneSchedule::SortS1,
        )
    }

    /// Compile an ordinary delivery catalog with the experimental T1 TypedArray sort schedule.
    pub fn compile_typed_sort(scripts: &[(&str, &str)], tag: u32) -> Result<Self, Error> {
        Self::compile_profile(
            scripts,
            tag,
            env!("IH_M3_SCHEDULE"),
            None,
            StandaloneSchedule::TypedSortT1,
        )
    }

    /// Compile a native M3 catalog with S1 and T1 sorting and D1 Array source discovery.
    pub fn compile_combined(scripts: &[(&str, &str)], tag: u32) -> Result<Self, Error> {
        Self::compile_profile(
            scripts,
            tag,
            env!("IH_M3_SCHEDULE"),
            None,
            StandaloneSchedule::CombinedDiscovery,
        )
    }

    /// Compile the combined native catalog with checked ordinary iterator method lookup.
    pub fn compile_combined_lookup(scripts: &[(&str, &str)], tag: u32) -> Result<Self, Error> {
        Self::compile_profile(
            scripts,
            tag,
            env!("IH_M3_SCHEDULE"),
            None,
            StandaloneSchedule::CombinedLookup,
        )
    }

    /// Compile a separate M4P1 catalog and its private, one-time initializer.
    pub fn compile_indexed(
        scripts: &[(&str, &str)],
        tag: u32,
        initializer: &str,
    ) -> Result<Self, Error> {
        Self::compile_profile(
            scripts,
            tag,
            env!("IH_M3_SCHEDULE"),
            Some(Initializer::Indexed(Entry::compile(initializer)?)),
            StandaloneSchedule::Baseline,
        )
    }

    /// Compile an M4P2 point-edit catalog. The private initializer must leave
    /// exactly one nonempty strong Map with Number keys and primitive values.
    pub fn compile_mutable(
        scripts: &[(&str, &str)],
        tag: u32,
        initializer: &str,
    ) -> Result<Self, Error> {
        Self::compile_profile(
            scripts,
            tag,
            env!("IH_M3_SCHEDULE"),
            Some(Initializer::Mutable(Entry::compile(initializer)?)),
            StandaloneSchedule::Baseline,
        )
    }

    /// Compile an M4C1 catalog with the same seed limits and live Map iterators.
    pub fn compile_cursor(
        scripts: &[(&str, &str)],
        tag: u32,
        initializer: &str,
    ) -> Result<Self, Error> {
        Self::compile_profile(
            scripts,
            tag,
            env!("IH_M3_SCHEDULE"),
            Some(Initializer::Cursor(Entry::compile(initializer)?)),
            StandaloneSchedule::Baseline,
        )
    }

    /// Compile an M4R1 catalog with live Map iterators and stable object keys and values.
    /// This trial requires a fresh reference publication store and excludes collection.
    pub fn compile_reference(
        scripts: &[(&str, &str)],
        tag: u32,
        initializer: &str,
    ) -> Result<Self, Error> {
        Self::compile_profile(
            scripts,
            tag,
            env!("IH_M3_SCHEDULE"),
            Some(Initializer::Reference(Entry::compile(initializer)?)),
            StandaloneSchedule::Baseline,
        )
    }

    /// Compile a fresh M6G1 history with explicit logical collection and notification.
    pub fn compile_collection(
        scripts: &[(&str, &str)],
        tag: u32,
        initializer: &str,
    ) -> Result<Self, Error> {
        Self::compile_profile(
            scripts,
            tag,
            env!("IH_M3_SCHEDULE"),
            Some(Initializer::Collection(Entry::compile(initializer)?)),
            StandaloneSchedule::Baseline,
        )
    }

    /// Compile a fresh M6G2 history with million-row indexed collection.
    pub fn compile_large_collection(
        scripts: &[(&str, &str)],
        tag: u32,
        initializer: &str,
    ) -> Result<Self, Error> {
        Self::compile_profile(
            scripts,
            tag,
            env!("IH_M3_SCHEDULE"),
            Some(Initializer::LargeCollection(Entry::compile(initializer)?)),
            StandaloneSchedule::Baseline,
        )
    }

    /// Compile a fresh M6A1 catalog with bounded bulk allocator publication.
    pub fn compile_allocator_collection(
        scripts: &[(&str, &str)],
        tag: u32,
        initializer: &str,
    ) -> Result<Self, Error> {
        Self::compile_profile(
            scripts,
            tag,
            env!("IH_M3_SCHEDULE"),
            Some(Initializer::AllocatorCollection(Entry::compile(
                initializer,
            )?)),
            StandaloneSchedule::Baseline,
        )
    }

    /// Admit a trusted catalog and named root Scripts for indexed child delivery.
    ///
    /// The seed is executed once, during initialization, without output or
    /// runnable jobs. It must initialize the retained Map for the allocator
    /// publication store. Create and reopen with the indexed entry points.
    pub fn authorized_child_allocator_collection(
        entries: Vec<(&str, OwnedAuthorizedCombinedScript)>,
        tag: u32,
        catalog: NativeChildCatalog,
        seed: OwnedAuthorizedCombinedScript,
    ) -> Result<Self, Error> {
        if !catalog.has_combined_profile() {
            return Err(Error::Rejected("wrong child catalog verification profile"));
        }
        // Independently verified handles can come from different verification
        // budgets. Apply the packet's count and canonical-byte ceilings to the
        // combined program before copying any name into the adapter.
        if entries.len() >= MAX_CATALOG_ARTIFACTS - catalog.mapped_artifact_count() {
            return Err(Error::Capacity("authorized child entry count"));
        }
        let mut remaining = MAX_ARTIFACT_BYTES
            .checked_sub(catalog.admitted_wire_bytes())
            .and_then(|remaining| remaining.checked_sub(catalog.retained_source_bytes()))
            .and_then(|remaining| remaining.checked_sub(seed.wire_bytes()))
            .ok_or(Error::Capacity("authorized child artifact bytes"))?;
        for (name, entry) in &entries {
            remaining = remaining
                .checked_sub(entry.wire_bytes())
                .ok_or(Error::Capacity("authorized child artifact bytes"))?;
            remaining = remaining
                .checked_sub(name.len())
                .and_then(|remaining| remaining.checked_sub(size_of::<u64>()))
                .ok_or(Error::Capacity("authorized child entry name bytes"))?;
        }
        let mut named = BTreeMap::new();
        for (name, entry) in entries {
            Self::check_entry_name(&named, name)?;
            named.insert(name.to_owned(), Entry::AuthorizedChild(entry));
        }
        Ok(Self::from_entries(
            None,
            named,
            tag,
            env!("IH_M3_SCHEDULE"),
            Some(Initializer::AuthorizedChildAllocatorCollection {
                seed: Entry::AuthorizedChild(seed),
                catalog,
            }),
            StandaloneSchedule::Baseline,
        ))
    }

    fn child_catalog(&self) -> Option<&NativeChildCatalog> {
        match &self.initializer {
            Some(Initializer::AuthorizedChildAllocatorCollection { catalog, .. }) => Some(catalog),
            _ => None,
        }
    }

    fn is_allocator_collection(&self) -> bool {
        self.initializer
            .as_ref()
            .is_some_and(Initializer::allocator_collection)
    }

    fn collection_geometry(&self) -> Option<NativeCollectionGeometry> {
        self.initializer
            .as_ref()
            .and_then(Initializer::collection_geometry)
    }

    fn is_collection(&self) -> bool {
        self.collection_geometry().is_some()
    }

    fn is_reference(&self) -> bool {
        self.is_collection() || matches!(self.initializer, Some(Initializer::Reference(_)))
    }

    fn is_cursor(&self) -> bool {
        self.initializer.as_ref().is_some_and(Initializer::cursor)
    }

    fn is_mutable(&self) -> bool {
        self.initializer.as_ref().is_some_and(Initializer::mutable)
    }

    fn compile_for_schedule(
        scripts: &[(&str, &str)],
        tag: u32,
        schedule: &str,
    ) -> Result<Self, Error> {
        Self::compile_profile(scripts, tag, schedule, None, StandaloneSchedule::Baseline)
    }

    fn compile_profile(
        scripts: &[(&str, &str)],
        tag: u32,
        schedule: &str,
        initializer: Option<Initializer>,
        standalone: StandaloneSchedule,
    ) -> Result<Self, Error> {
        let boot = Entry::compile("lockdown();")?;
        let mut entries = BTreeMap::new();
        for &(name, source) in scripts {
            Self::check_entry_name(&entries, name)?;
            entries.insert(name.to_owned(), Entry::compile(source)?);
        }
        Ok(Self::from_entries(
            Some(boot),
            entries,
            tag,
            schedule,
            initializer,
            standalone,
        ))
    }

    fn check_entry_name(entries: &BTreeMap<String, Entry>, name: &str) -> Result<(), Error> {
        if name.is_empty() || !name.is_ascii() || entries.contains_key(name) {
            return Err(Error::Rejected("missing, duplicate or non-ASCII entry"));
        }
        Ok(())
    }

    fn from_entries(
        boot: Option<Entry>,
        entries: BTreeMap<String, Entry>,
        tag: u32,
        schedule: &str,
        initializer: Option<Initializer>,
        standalone: StandaloneSchedule,
    ) -> Self {
        let mut hash = Sha256::new();
        hash.update(b"IH-M3-1/strict-Script/lockdown/no-compiler/emit-u32/16.16-floor");
        if let Some((domain, definitions)) = standalone.trial() {
            field(&mut hash, domain.as_bytes());
            for definition in definitions {
                field(&mut hash, definition);
            }
        }
        if let Some(seed) = &initializer {
            hash.update(seed.domain().as_bytes());
            if let Some(geometry) = seed.collection_geometry() {
                field(
                    &mut hash,
                    include_bytes!("../../engine/spec/registries/native-collection-trial.md"),
                );
                field(
                    &mut hash,
                    include_bytes!("../../engine/spec/registries/native-collection-publication.md"),
                );
                if geometry == NativeCollectionGeometry::Large {
                    field(
                        &mut hash,
                        include_bytes!("../../engine/spec/registries/native-large-collection.md"),
                    );
                    let limits = geometry.limits(0);
                    hash.update(limits.max_slots.to_be_bytes());
                    hash.update(limits.max_rows.to_be_bytes());
                    hash.update((limits.max_chunk_bytes as u64).to_be_bytes());
                    hash.update(collection_recovery_work(geometry).to_be_bytes());
                }
            }
            if seed.allocator_collection() {
                field(
                    &mut hash,
                    include_bytes!(
                        "../../engine/spec/registries/native-allocator-publication-scale.md"
                    ),
                );
                field(
                    &mut hash,
                    include_bytes!(
                        "../../engine/spec/registries/native-allocator-collection-trial.md"
                    ),
                );
                hash.update(ALLOCATOR_PUBLICATION_MAX_FREE_ENTRIES.to_be_bytes());
                hash.update(ALLOCATOR_PUBLICATION_FOREGROUND_MEMBERSHIPS.to_be_bytes());
                hash.update(allocator_bootstrap_work().to_be_bytes());
                hash.update(allocator_recovery_work(false).to_be_bytes());
                hash.update(allocator_recovery_work(true).to_be_bytes());
            }
            if matches!(seed, Initializer::Reference(_)) || seed.collection_geometry().is_some() {
                field(
                    &mut hash,
                    include_bytes!(
                        "../../engine/spec/registries/native-map-reference-publication.md"
                    ),
                );
            }
            if seed.cursor() {
                field(
                    &mut hash,
                    include_bytes!("../../engine/spec/registries/native-map-cursor-publication.md"),
                );
            }
            if seed.mutable() {
                field(
                    &mut hash,
                    include_bytes!("../../engine/spec/registries/native-map-point-publication.md"),
                );
                field(
                    &mut hash,
                    include_bytes!("../../engine/spec/registries/native-map-overlay-harness.md"),
                );
                field(
                    &mut hash,
                    include_bytes!("../../engine/spec/decisions/native-map-mutation.md"),
                );
                hash.update(MUTABLE_GROUP_WORK.to_be_bytes());
                hash.update(MUTABLE_POINT_WORK.to_be_bytes());
            }
            hash.update((INDEXED_PUBLICATION_MAX_TRANSACTION_BYTES as u64).to_be_bytes());
            hash.update((INDEXED_PUBLICATION_MAX_OUTPUT_BYTES as u64).to_be_bytes());
            hash.update((INDEXED_PUBLICATION_MAX_OUTPUT_RECORDS as u64).to_be_bytes());
            hash.update(INDEXED_SLOTS.to_be_bytes());
            hash.update((INDEXED_CHUNKS as u64).to_be_bytes());
            hash.update(MAX_FUEL.to_be_bytes());
            hash.update(INITIALIZER_DISPATCHES.to_be_bytes());
            hash.update(INDEXED_PUBLICATION_MAX_FREE_ENTRIES.to_be_bytes());
            hash.update((INDEXED_PUBLICATION_MAX_SMALL_BYTES as u64).to_be_bytes());
            hash.update((INDEXED_PUBLICATION_MAX_MAP_HEADERS as u64).to_be_bytes());
            field(
                &mut hash,
                include_bytes!("../../engine/spec/nodes/native-durable-map.md"),
            );
            seed.entry().bind(&mut hash);
            if let Initializer::AuthorizedChildAllocatorCollection { catalog, .. } = seed {
                field(&mut hash, &catalog.digest());
                hash.update((MAX_ARTIFACT_BYTES as u64).to_be_bytes());
                hash.update((MAX_CATALOG_ARTIFACTS as u64).to_be_bytes());
                hash.update((catalog.max_linkage_bytes_per_lookup_raw() as u64).to_be_bytes());
            }
        }
        hash.update(tag.to_be_bytes());
        hash.update(SLOTS.to_be_bytes());
        hash.update((CHUNKS as u64).to_be_bytes());
        hash.update(Interp::boot_fingerprint());
        hash.update(Version::current().encode());
        hash.update(STORE_SCHEMA_VERSION.to_be_bytes());
        field(&mut hash, MATH_PROVIDER.as_bytes());
        field(&mut hash, cost_table::COST_TABLE_VERSION.as_bytes());
        hash.update(cost_table::digest());
        field(&mut hash, schedule.as_bytes());
        field(
            &mut hash,
            include_bytes!("../../engine/spec/nodes/native-delivery-accounting.md"),
        );
        field(
            &mut hash,
            include_bytes!("../../engine/spec/nodes/native-uint8array-harden.md"),
        );
        if let Some(boot) = &boot {
            boot.bind(&mut hash);
        }
        for (name, entry) in &entries {
            field(&mut hash, name.as_bytes());
            entry.bind(&mut hash);
        }
        Self {
            boot,
            initializer,
            entries,
            tag,
            standalone,
            identity: hash.finalize().into(),
        }
    }

    pub fn profile(&self) -> PublicationProfile {
        self.profile_for(Limits::default())
    }

    pub fn profile_for(&self, limits: Limits) -> PublicationProfile {
        let mut hash = Sha256::new();
        hash.update(self.identity);
        hash.update(limits.max_inputs.to_be_bytes());
        hash.update(limits.max_journal_bytes.to_be_bytes());
        hash.update((limits.max_output_records as u64).to_be_bytes());
        hash.update((limits.max_output_bytes as u64).to_be_bytes());
        hash.update(limits.max_recovery_work.to_be_bytes());
        hash.finalize().into()
    }

    fn arena(&self) -> (u32, usize) {
        if self.initializer.is_some() {
            (INDEXED_SLOTS, INDEXED_CHUNKS)
        } else {
            (SLOTS, CHUNKS)
        }
    }

    fn arena_units(&self) -> u128 {
        let (slots, chunks) = self.arena();
        u128::from(slots) * u128::from(Version::current().slot_width) + chunks as u128
    }

    fn signature(&self, profile: PublicationProfile) -> Signature {
        let domain = if let Some((domain, _)) = self.standalone.trial() {
            domain
        } else {
            self.initializer
                .as_ref()
                .map_or("IH-M3-1", Initializer::storage_domain)
        };
        Signature::new(format!("{domain}/{}", hex::encode(profile)))
    }

    fn apply_arena_ceilings(&self, vm: &mut Interp) -> Result<(), Error> {
        let (slots, chunks) = self.arena();
        if vm.slots().capacity() > slots || vm.chunks().byte_size() > chunks {
            return Err(Error::Rejected("history exceeds native delivery ceilings"));
        }
        vm.set_slot_ceiling(slots)
            .map_err(|_| Error::Engine("slot ceiling"))?;
        vm.set_chunk_ceiling(chunks)
            .map_err(|_| Error::Engine("chunk ceiling"))?;
        Ok(())
    }

    fn boot(&self) -> Result<Interp, Error> {
        if let Some(Initializer::AuthorizedChildAllocatorCollection {
            seed: Entry::AuthorizedChild(seed),
            catalog,
        }) = &self.initializer
        {
            let mut vm = Interp::new_native_child_delivery();
            self.apply_arena_ceilings(&mut vm)?;
            vm.install_native_child_delivery_emit(self.tag)
                .map_err(|_| Error::Engine("emit binding"))?;
            vm.initialize_native_child_history(catalog)
                .map_err(|_| Error::Rejected("child catalog initialization failed"))?;
            let outcome = seed
                .run_child_delivery_controlled(
                    &mut vm,
                    initializer_limits(),
                    initializer_control(),
                    Rc::new(catalog.clone()),
                )
                .map_err(|_| Error::Rejected("authorized child initializer failed"))?;
            check_initializer(&vm, &outcome)?;
            return Ok(vm);
        }

        let mut vm = Interp::new();
        self.apply_arena_ceilings(&mut vm)?;
        let (boot_code, boot_symbols) = self.boot.as_ref().expect("compiled boot").compiled();
        vm.link_intrinsics(&parse_symbols(boot_symbols));
        vm.install_native_delivery_emit(self.tag)
            .map_err(|_| Error::Engine("emit binding"))?;
        if !vm.run(boot_code).completed || !vm.is_quiescent() {
            return Err(Error::Engine("lockdown"));
        }
        if let Some(seed) = self.initializer.as_ref().map(Initializer::entry) {
            let (code, symbols) = seed.compiled();
            let code = vm
                .relink_native_delivery(code, &parse_symbols(symbols))
                .map_err(|_| Error::Rejected("indexed initializer relink failed"))?;
            let outcome = vm
                .run_native_delivery_controlled(
                    code.into(),
                    initializer_limits(),
                    initializer_control(),
                )
                .map_err(|_| Error::Rejected("indexed initializer failed"))?;
            check_initializer(&vm, &outcome)?;
        }
        Ok(vm)
    }
}

fn initializer_limits() -> DeliveryLimits {
    DeliveryLimits {
        fuel: MAX_FUEL,
        max_output_records: 0,
        max_output_bytes: 0,
    }
}

fn initializer_control() -> DeliveryControl {
    DeliveryControl {
        max_dispatches: Some(INITIALIZER_DISPATCHES),
        ..DeliveryControl::default()
    }
}

fn check_initializer(vm: &Interp, outcome: &DeliveryOutcome) -> Result<(), Error> {
    if outcome.completion != DeliveryCompletion::Return
        || !outcome.outputs.is_empty()
        || !vm.is_quiescent()
        || vm.has_pending_jobs()
    {
        return Err(Error::Rejected("indexed initializer must complete quietly"));
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, Default)]
pub struct GroupUsage {
    pub inputs: u64,
    pub journal_bytes: u64,
    pub output_records: usize,
    pub output_bytes: usize,
    pub recovery_reserve: u128,
    pub recovery_spent: u128,
    pub recovery_attempts: u64,
    pub replay_executions: u64,
    pub replay_raw: u128,
    pub replay_gross_raw: u128,
    pub replay_dispatches: u128,
    pub recovery_elapsed: Duration,
}

impl GroupUsage {
    fn mutable_metadata_fits(&self, transaction_bytes: usize) -> bool {
        // All three terms are bounded by the indexed profile limits.
        self.output_bytes + 8 * self.output_records + transaction_bytes
            <= ironhorse_snapshot::store::MUTABLE_PUBLICATION_MAX_METADATA_BYTES
    }
}

#[derive(Clone, Copy)]
enum Input<N> {
    Script(N),
    Collect,
    Notify,
}

impl<N: AsRef<str>> Input<N> {
    fn borrowed(&self) -> Input<&str> {
        match self {
            Self::Script(name) => Input::Script(name.as_ref()),
            Self::Collect => Input::Collect,
            Self::Notify => Input::Notify,
        }
    }
}

impl Input<&str> {
    fn owned(self) -> Input<String> {
        match self {
            Self::Script(name) => Input::Script(name.to_owned()),
            Self::Collect => Input::Collect,
            Self::Notify => Input::Notify,
        }
    }
}

struct Staged {
    input: Input<String>,
    limits: DeliveryLimits,
    outcome: DeliveryOutcome,
}

enum Submitted {
    Publish(PublicationRequest),
    Dispose(PublicationHead, Vec<u8>),
}

type Attach<S> =
    fn(Rc<RefCell<S>>, &Signature, &PublicationMetadata) -> Result<StoreSession, StoreError>;

pub struct DeliveryMachine<S> {
    store: Rc<RefCell<S>>,
    attach: Option<Attach<S>>,
    program: Program,
    child_catalog: Option<Rc<NativeChildCatalog>>,
    limits: Limits,
    profile: PublicationProfile,
    session: Option<StoreSession>,
    head: PublicationHead,
    frontier: u64,
    journal: Vec<Staged>,
    usage: GroupUsage,
    last_failed_recovery: Option<GroupUsage>,
    submitted: Option<Submitted>,
}

enum ExecuteError {
    UnchangedAdmission,
    Other(Error),
}

fn execute_script(
    session: &mut StoreSession,
    indexed: bool,
    standalone: StandaloneSchedule,
    entry: &Entry,
    limits: DeliveryLimits,
    control: DeliveryControl,
) -> Result<DeliveryOutcome, ExecuteError> {
    let (code, symbols) = entry.compiled();
    let names = parse_symbols(symbols);
    let execution = if indexed {
        session
            .run_indexed_delivery(code, &names, limits, control)
            .map_err(|error| ExecuteError::Other(error.into()))?
    } else {
        let vm = session.machine_mut();
        vm.relink_native_delivery(code, &names)
            .and_then(|code| match standalone {
                StandaloneSchedule::Baseline => {
                    vm.run_native_delivery_controlled(code.into(), limits, control)
                }
                StandaloneSchedule::SortS1 => {
                    vm.run_sort_delivery_controlled(code.into(), limits, control)
                }
                StandaloneSchedule::TypedSortT1 => {
                    vm.run_typed_sort_delivery_controlled(code.into(), limits, control)
                }
                StandaloneSchedule::CombinedDiscovery => {
                    vm.run_combined_delivery_controlled(code.into(), limits, control)
                }
                StandaloneSchedule::CombinedLookup => {
                    vm.run_combined_lookup_delivery_controlled(code.into(), limits, control)
                }
            })
    };
    finish_execution(execution)
}

fn finish_execution(
    execution: Result<DeliveryOutcome, DeliveryError>,
) -> Result<DeliveryOutcome, ExecuteError> {
    match execution {
        Err(DeliveryError::DispatchLimit { .. }) => Err(Error::Engine("dispatch bound exceeded")),
        Err(DeliveryError::Cancelled) => Err(Error::Cancelled),
        Err(DeliveryError::TimedOut) => Err(Error::TimedOut),
        Ok(outcome) => Ok(outcome),
        Err(DeliveryError::UnchangedAdmission(_)) => {
            return Err(ExecuteError::UnchangedAdmission);
        }
        Err(DeliveryError::Admission(_)) => Err(Error::Rejected("VM entry refused")),
        Err(DeliveryError::Fuel {
            attempted_raw,
            attempted_whole,
            last_settled_raw,
        }) => Err(Error::Fuel {
            attempted_raw,
            attempted_whole,
            last_settled_raw,
            remaining: 0,
        }),
        Err(DeliveryError::Quota {
            resource,
            limit,
            receipt,
        }) => Err(Error::Quota {
            resource,
            limit,
            receipt,
        }),
        Err(DeliveryError::Operational(Halt::HostAllocationFailed)) => Err(Error::HostAllocation),
        Err(DeliveryError::Operational(
            Halt::EngineInvariant(label) | Halt::NotImplemented(label),
        )) => Err(Error::Engine(label)),
        Err(DeliveryError::Operational(_)) => Err(Error::Engine("native delivery failed")),
    }
    .map_err(ExecuteError::Other)
}

impl<S: HeapStore + 'static> DeliveryMachine<S> {
    /// Bootstrap an indexed history on either the resident oracle or an indexed store.
    pub fn create_indexed(
        store: S,
        program: Program,
        limits: Limits,
        transaction: &[u8],
    ) -> Result<Self, Error> {
        Self::create_with(
            store,
            program,
            limits,
            transaction,
            Some(resume_paired_indexed_publication_at::<S>),
        )
    }

    /// Reopen an existing indexed history with its exact catalog and limits.
    pub fn resume_indexed(store: S, program: Program, limits: Limits) -> Result<Self, Error> {
        Self::resume_with(
            store,
            program,
            limits,
            Some(resume_paired_indexed_publication_at::<S>),
        )
    }
}

impl<S: HeapStore> DeliveryMachine<S> {
    pub fn create(
        store: S,
        program: Program,
        limits: Limits,
        transaction: &[u8],
    ) -> Result<Self, Error> {
        Self::create_with(store, program, limits, transaction, None)
    }

    pub fn resume(store: S, program: Program, limits: Limits) -> Result<Self, Error> {
        Self::resume_with(store, program, limits, None)
    }

    fn indexed_attachment_work(program: &Program, transaction_len: usize) -> u128 {
        let sections = INDEXED_PUBLICATION_MAX_SMALL_BYTES as u128
            + u128::from(indexed_publication_free_limit(
                program.is_allocator_collection(),
            )) * 4
            + INDEXED_PUBLICATION_MAX_MAP_HEADERS as u128 * 512;
        let edits = if program.is_mutable() {
            MUTABLE_GROUP_WORK
        } else {
            0
        };
        3 * program.arena_units() + 2 * sections + 2 * (transaction_len as u128 + 512) + edits
    }

    fn check_allocator_attachment(
        program: &Program,
        limits: Limits,
        transaction_len: usize,
    ) -> Result<(), Error> {
        if program.is_allocator_collection()
            && Self::indexed_attachment_work(program, transaction_len) > limits.max_recovery_work
        {
            return Err(Error::Capacity("allocator attachment work"));
        }
        Ok(())
    }

    fn check_trial_limits(
        program: &Program,
        limits: Limits,
        transaction: &[u8],
    ) -> Result<(), Error> {
        if program.initializer.is_some() {
            if limits.max_output_records > INDEXED_PUBLICATION_MAX_OUTPUT_RECORDS
                || limits.max_output_bytes > INDEXED_PUBLICATION_MAX_OUTPUT_BYTES
            {
                return Err(Error::Rejected("indexed outbox capacity"));
            }
            if transaction.len() > INDEXED_PUBLICATION_MAX_TRANSACTION_BYTES {
                return Err(Error::Capacity("indexed transaction bytes"));
            }
        }
        Self::check_allocator_attachment(program, limits, transaction.len())
    }

    fn select_attachment(
        store: &S,
        program: &Program,
        indexed: Option<Attach<S>>,
    ) -> Result<Option<Attach<S>>, Error> {
        if program.initializer.is_some() != indexed.is_some() {
            return Err(Error::Rejected(
                "wrong native delivery entry point for program",
            ));
        }
        if program.is_allocator_collection() != store.supports_allocator_publication()
            || program.is_collection() != store.supports_collection_publication()
            || program.is_reference() != store.supports_reference_publication()
            || program.is_cursor() != store.supports_cursor_publication()
            || program.is_mutable() != store.supports_mutable_publication()
            || (program.is_mutable() && !store.supports_slot_records())
        {
            return Err(Error::Rejected("wrong Map publication mode"));
        }
        match (indexed, store.supports_slot_records()) {
            (None, false) => Ok(None),
            (Some(_), false) if store.supports_resident_publication_oracle() => Ok(None),
            // A fresh memory oracle acquires its publication metadata at bootstrap.
            (Some(attach), true)
                if store.is_publication_store()?
                    || (program.is_mutable() && store.supports_resident_publication_oracle()) =>
            {
                Ok(Some(attach))
            }
            _ => Err(Error::Rejected("incompatible native delivery store mode")),
        }
    }

    fn create_with(
        mut store: S,
        program: Program,
        limits: Limits,
        transaction: &[u8],
        indexed: Option<Attach<S>>,
    ) -> Result<Self, Error> {
        Self::check_trial_limits(&program, limits, transaction)?;
        let attach = Self::select_attachment(&store, &program, indexed)?;
        if program.is_allocator_collection()
            && Self::indexed_attachment_work(&program, transaction.len())
                + allocator_bootstrap_work()
                > limits.max_recovery_work
        {
            return Err(Error::Capacity("allocator bootstrap work"));
        }
        let profile = program.profile_for(limits);
        if program.is_mutable() {
            bootstrap_mutable_publication(
                program.boot()?,
                &program.signature(profile),
                &mut store,
                profile,
                transaction,
            )?;
            return Self::open(store, program, limits, attach, None);
        }
        let session = begin_publication_store_session(
            program.boot()?,
            &program.signature(profile),
            &mut store,
            profile,
            transaction,
        )
        .map_err(|(_, error)| Error::Store(error))?;
        let bootstrap = if attach.is_some() {
            drop(session);
            None
        } else {
            Some(session)
        };
        Self::open(store, program, limits, attach, bootstrap)
    }

    fn resume_with(
        store: S,
        program: Program,
        limits: Limits,
        indexed: Option<Attach<S>>,
    ) -> Result<Self, Error> {
        Self::check_trial_limits(&program, limits, &[])?;
        let attach = Self::select_attachment(&store, &program, indexed)?;
        Self::open(store, program, limits, attach, None)
    }

    fn open(
        store: S,
        program: Program,
        limits: Limits,
        attach: Option<Attach<S>>,
        bootstrap: Option<StoreSession>,
    ) -> Result<Self, Error> {
        let profile = program.profile_for(limits);
        let snapshot = store.read_publication_metadata(profile)?;
        let mut machine = Self {
            store: Rc::new(RefCell::new(store)),
            attach,
            child_catalog: program.child_catalog().cloned().map(Rc::new),
            program,
            limits,
            profile,
            session: None,
            head: snapshot.head,
            frontier: snapshot.frontier,
            journal: Vec::new(),
            usage: GroupUsage::default(),
            last_failed_recovery: None,
            submitted: None,
        };
        let (session, small_state_len) = match bootstrap {
            Some(session) => (session, None),
            None => machine.attach_at(&snapshot)?,
        };
        machine.adopt(session, &snapshot, small_state_len)?;
        Ok(machine)
    }

    fn attach_at(
        &self,
        snapshot: &PublicationMetadata,
    ) -> Result<(StoreSession, Option<usize>), Error> {
        Self::check_allocator_attachment(&self.program, self.limits, snapshot.transaction.len())?;
        let signature = self.program.signature(self.profile);
        let (mut session, small_state_len) = match self.attach {
            Some(attach) => (attach(Rc::clone(&self.store), &signature, snapshot)?, None),
            None => {
                let (session, small_state_len) = resume_publication_at_with_small_state_len(
                    &*self.store.borrow(),
                    &signature,
                    snapshot,
                )?;
                (session, Some(small_state_len))
            }
        };
        if self.program.initializer.is_some() {
            self.program.apply_arena_ceilings(session.machine_mut())?;
        }
        if let Some(catalog) = &self.child_catalog {
            session
                .machine()
                .validate_native_child_history(catalog)
                .map_err(|_| Error::Rejected("child history catalog mismatch"))?;
        }
        Ok((session, small_state_len))
    }

    fn check_session(
        &self,
        session: &StoreSession,
        snapshot: &PublicationMetadata,
    ) -> Result<(), Error> {
        snapshot.check_profile(self.profile)?;
        snapshot.check_checkpoint(session.token(), session.cranks())?;
        if session.machine().native_delivery_emit_tag() != Some(self.program.tag) {
            return Err(Error::Rejected("mismatched emit binding"));
        }
        Ok(())
    }

    fn adopt(
        &mut self,
        session: StoreSession,
        snapshot: &PublicationMetadata,
        small_state_len: Option<usize>,
    ) -> Result<(), Error> {
        self.check_session(&session, snapshot)?;
        self.usage = self.baseline(snapshot, small_state_len)?;
        self.head = snapshot.head;
        self.frontier = snapshot.frontier;
        self.session = Some(session);
        Ok(())
    }

    // Price reconstruction separately from guest execution. The resident
    // route charges the encoded baseline. Indexed attachment instead reserves
    // from the admitted geometry without loading an inventory from the store.
    fn baseline(
        &self,
        snapshot: &PublicationMetadata,
        small_state_len: Option<usize>,
    ) -> Result<GroupUsage, Error> {
        let arenas = self.program.arena_units();
        let control = 2 * (snapshot.transaction.len() as u128 + 512);
        let units = if self.attach.is_some() {
            Self::indexed_attachment_work(&self.program, snapshot.transaction.len())
        } else {
            let store = self.store.borrow();
            let manifest = store.manifest()?;
            snapshot.check_heap(manifest.token)?;
            let small_state_len = match small_state_len {
                Some(len) => len,
                None => store.read_small_state()?.len(),
            };
            let encoded = 1
                + u128::from(manifest.chunk_len)
                + u128::from(manifest.slot_count) * u128::from(manifest.version.slot_width)
                + u128::from(manifest.free_len) * 4
                + small_state_len as u128;
            2 * encoded + arenas + control
        };
        Ok(GroupUsage {
            recovery_reserve: units,
            ..GroupUsage::default()
        })
    }

    pub fn usage(&self) -> GroupUsage {
        self.usage
    }

    /// Usage of the most recent group discarded after private replay failed.
    pub fn last_failed_recovery(&self) -> Option<GroupUsage> {
        self.last_failed_recovery
    }

    /// Dropping a group, including by extracting its store, never publishes it.
    pub fn into_store(mut self) -> S {
        self.session = None;
        Rc::try_unwrap(self.store)
            .unwrap_or_else(|_| panic!("store still attached after dropping delivery session"))
            .into_inner()
    }

    fn ready(&self) -> Result<(), Error> {
        if self.submitted.is_some() {
            return Err(Error::Unresolved);
        }
        if self.session.is_none() {
            return Err(Error::Engine("resume required"));
        }
        Ok(())
    }

    pub fn committed(&self) -> Result<PublicationSnapshot, Error> {
        self.ready()?;
        Ok(self.store.borrow().read_publication(self.profile)?)
    }

    /// Read the durable control envelope without enumerating pending output.
    pub fn committed_metadata(&self) -> Result<PublicationMetadata, Error> {
        self.ready()?;
        Ok(self
            .store
            .borrow()
            .read_publication_metadata(self.profile)?)
    }

    fn reset(&mut self) -> Result<(), Error> {
        self.session = None;
        self.journal.clear();
        self.usage = GroupUsage::default();
        let snapshot = self
            .store
            .borrow()
            .read_publication_metadata(self.profile)?;
        let (session, small_state_len) = self.attach_at(&snapshot)?;
        self.adopt(session, &snapshot, small_state_len)
    }

    fn reset_after_error(&mut self, cause: Error) -> Error {
        match self.reset() {
            Ok(()) => cause,
            Err(restore) => Error::Recovery {
                cause: Box::new(cause),
                restore: Box::new(restore),
            },
        }
    }

    pub fn abort(&mut self) -> Result<(), Error> {
        self.ready()?;
        self.reset()
    }

    fn reconstruct(&mut self) -> Result<(), Error> {
        self.session = None;
        self.usage.recovery_spent += self.usage.recovery_reserve;
        self.usage.recovery_attempts += 1;
        let start = Instant::now();
        let result = self.replay();
        self.usage.recovery_elapsed += start.elapsed();
        match result {
            Ok(session) => {
                self.session = Some(session);
                Ok(())
            }
            Err(cause) => {
                self.last_failed_recovery = Some(self.usage);
                Err(self.reset_after_error(cause))
            }
        }
    }

    fn execute(
        &self,
        session: &mut StoreSession,
        input: Input<&str>,
        limits: DeliveryLimits,
        control: DeliveryControl,
    ) -> Result<DeliveryOutcome, ExecuteError> {
        let catalog = self.child_catalog.as_ref();
        let result = match input {
            Input::Script(name) => {
                let entry = self
                    .program
                    .entries
                    .get(name)
                    .ok_or(ExecuteError::UnchangedAdmission)?;
                if let Entry::AuthorizedChild(script) = entry {
                    let catalog = catalog.expect("authorized child entry catalog");
                    session.run_indexed_owned_child_delivery(
                        script,
                        limits,
                        control,
                        Rc::clone(catalog),
                    )
                } else {
                    return execute_script(
                        session,
                        self.attach.is_some(),
                        self.program.standalone,
                        entry,
                        limits,
                        control,
                    );
                }
            }
            Input::Collect => {
                let geometry = self
                    .program
                    .collection_geometry()
                    .ok_or(ExecuteError::UnchangedAdmission)?;
                let store = self.store.borrow();
                if let Some(catalog) = catalog {
                    session.run_indexed_child_collection_with_geometry(
                        &*store, self.head, limits, geometry, catalog,
                    )
                } else {
                    session
                        .run_indexed_collection_with_geometry(&*store, self.head, limits, geometry)
                }
            }
            Input::Notify => {
                if let Some(catalog) = catalog {
                    session.run_indexed_child_notification(limits, control, Rc::clone(catalog))
                } else {
                    session.run_indexed_notification(limits, control)
                }
            }
        };
        finish_execution(result.map_err(|error| ExecuteError::Other(error.into()))?)
    }

    fn replay(&mut self) -> Result<StoreSession, Error> {
        // Check the head before decoding *any* heap body. The new history
        // might be much larger than the one covered by this reservation.
        let snapshot = self
            .store
            .borrow()
            .read_publication_metadata(self.profile)?;
        snapshot.check_head(self.head)?;
        let (mut session, _) = self.attach_at(&snapshot)?;
        self.check_session(&session, &snapshot)?;
        if snapshot.frontier != self.frontier {
            return Err(Error::Engine("displaced frontier"));
        }
        for step in &self.journal {
            self.usage.replay_executions += 1;
            let replay = self
                .execute(
                    &mut session,
                    step.input.borrowed(),
                    step.limits,
                    DeliveryControl {
                        max_dispatches: Some(step.outcome.dispatched),
                        ..DeliveryControl::default()
                    },
                )
                .map_err(|error| match error {
                    ExecuteError::UnchangedAdmission
                    | ExecuteError::Other(
                        Error::Rejected(_) | Error::Fuel { .. } | Error::Quota { .. },
                    ) => Error::Engine("prefix replay failed"),
                    ExecuteError::Other(error) => error,
                })?;
            self.usage.replay_raw += u128::from(replay.receipt.raw);
            self.usage.replay_gross_raw += replay.gross_raw;
            self.usage.replay_dispatches += u128::from(replay.dispatched);
            if replay != step.outcome {
                return Err(Error::Engine("prefix replay diverged"));
            }
        }
        Ok(session)
    }

    pub fn deliver(
        &mut self,
        ordinal: u64,
        name: &str,
        fuel: u64,
    ) -> Result<DeliveryReceipt, Error> {
        self.deliver_controlled(ordinal, name, fuel, DeliveryControl::default())
    }

    /// Cancellation and timeout invalidate the entire unpublished group.
    pub fn deliver_controlled(
        &mut self,
        ordinal: u64,
        name: &str,
        fuel: u64,
        control: DeliveryControl,
    ) -> Result<DeliveryReceipt, Error> {
        self.stage(ordinal, Input::Script(name), fuel, control)
    }

    /// Stage a complete logical collection at the committed head.
    pub fn collect(&mut self, ordinal: u64, fuel: u64) -> Result<DeliveryReceipt, Error> {
        self.stage(ordinal, Input::Collect, fuel, DeliveryControl::default())
    }

    /// Run pending registry callbacks and drain their jobs as a separate input.
    pub fn notify_finalizations(
        &mut self,
        ordinal: u64,
        fuel: u64,
    ) -> Result<DeliveryReceipt, Error> {
        self.stage(ordinal, Input::Notify, fuel, DeliveryControl::default())
    }

    fn stage(
        &mut self,
        ordinal: u64,
        input: Input<&str>,
        fuel: u64,
        control: DeliveryControl,
    ) -> Result<DeliveryReceipt, Error> {
        self.ready()?;
        if self
            .frontier
            .checked_add(self.usage.inputs)
            .and_then(|n| n.checked_add(1))
            != Some(ordinal)
        {
            return Err(Error::Rejected("wrong input position"));
        }
        let (name_bytes, relink_work) = match input {
            Input::Script(name) => {
                let entry = self
                    .program
                    .entries
                    .get(name)
                    .ok_or(Error::Rejected("unknown entry"))?;
                (name.len() as u64, entry.relink_work())
            }
            Input::Collect | Input::Notify if !self.program.is_collection() => {
                return Err(Error::Rejected("collection profile required"))
            }
            Input::Collect if !self.journal.is_empty() => {
                return Err(Error::Rejected("collection requires a committed boundary"))
            }
            _ => (0, 0),
        };
        if fuel > MAX_FUEL {
            return Err(Error::Rejected("unrepresentable fuel"));
        }
        let mut next = self.usage;
        if next.inputs >= self.limits.max_inputs {
            return Err(Error::Capacity("input count"));
        }
        // Logical journal encoding: name length, name, fuel, two quota remainders,
        // completion byte, raw/whole/remaining, record count, dispatch count
        // and gross raw work. Payloads live once in the outbox quota.
        let journal = 89 + name_bytes + u64::from(self.program.is_collection());
        if journal > self.limits.max_journal_bytes - next.journal_bytes {
            return Err(Error::Capacity("journal bytes"));
        }
        if next.recovery_reserve > self.limits.max_recovery_work - next.recovery_spent {
            return Err(Error::Capacity("recovery work"));
        }
        if matches!(input, Input::Collect) {
            let geometry = self
                .program
                .collection_geometry()
                .expect("admitted collection catalog");
            next.recovery_reserve += collection_recovery_work(geometry);
            if next.recovery_reserve > self.limits.max_recovery_work - next.recovery_spent {
                return Err(Error::Capacity("collection replay work"));
            }
        }
        if self.program.is_allocator_collection() {
            next.recovery_reserve += allocator_recovery_work(matches!(input, Input::Collect));
            if next.recovery_reserve > self.limits.max_recovery_work - next.recovery_spent {
                return Err(Error::Capacity("allocator replay work"));
            }
        }
        let limits = DeliveryLimits {
            fuel,
            max_output_records: self.limits.max_output_records - next.output_records,
            max_output_bytes: self.limits.max_output_bytes - next.output_bytes,
        };
        let mut session = self.session.take().expect("ready session");
        let result = self.execute(&mut session, input, limits, control);
        self.session = Some(session);
        let outcome = match result {
            Ok(outcome) => outcome,
            Err(ExecuteError::UnchangedAdmission) => {
                return Err(Error::Rejected("VM entry refused"))
            }
            Err(ExecuteError::Other(
                error @ (Error::Fuel { .. } | Error::Quota { .. } | Error::Rejected(_)),
            )) => {
                self.reconstruct()?;
                return Err(error);
            }
            Err(ExecuteError::Other(error)) => {
                return Err(self.reset_after_error(error));
            }
        };
        next.inputs += 1;
        next.journal_bytes += journal;
        next.output_records += outcome.outputs.len();
        let payload: usize = outcome.outputs.iter().map(|e| e.bytes.len()).sum();
        next.output_bytes += payload;
        if self.program.is_mutable() {
            if !next.mutable_metadata_fits(0) {
                self.reconstruct()?;
                return Err(Error::Capacity("mutable publication effects"));
            }
            // A single native Set operation can invoke Map.has for many keys.
            // Each admitted lookup cost at least 16,384 raw before refunds.
            let probes = u128::from(outcome.dispatched).max(outcome.gross_raw.div_ceil(16_384));
            // Cursor-mode deletes can also read two neighboring ordinals.
            // An object key and value each require a thin kind/free check.
            let projections = if self.program.is_reference() {
                5
            } else if self.program.is_cursor() {
                3
            } else {
                1
            };
            next.recovery_reserve += projections * MUTABLE_POINT_WORK * probes;
        }
        // Gross work includes temporary charges that net guest fuel
        // omits. Independently bound the dispatch loop, the arena scan and
        // scratch footprint, the 16-bit symbol-table relink search, and
        // copying plus comparison of the entire permitted output.
        next.recovery_reserve += outcome.gross_raw.div_ceil(65536)
            + u128::from(outcome.dispatched)
            + self.program.arena_units()
            + u128::from(journal)
            + relink_work
            + 2 * (12 * limits.max_output_records as u128 + limits.max_output_bytes as u128);
        if let Some(catalog) = self
            .child_catalog
            .as_ref()
            .filter(|_| !matches!(input, Input::Collect))
        {
            // Mapped evaluation debits for the exact source before entering its
            // relinker. Bound host relinking from those charges independently
            // of net guest fuel, including temporary charges later refunded.
            let per_raw =
                (1 + u128::from(u16::MAX)) * catalog.max_linkage_bytes_per_lookup_raw() as u128;
            let Some(reserve) = outcome
                .gross_raw
                .checked_mul(per_raw)
                .and_then(|work| next.recovery_reserve.checked_add(work))
            else {
                self.reconstruct()?;
                return Err(Error::Capacity("mapped relink work"));
            };
            next.recovery_reserve = reserve;
        }
        if next.recovery_reserve > self.limits.max_recovery_work - next.recovery_spent {
            self.reconstruct()?;
            return Err(Error::Capacity("extended recovery work"));
        }
        let receipt = outcome.receipt;
        self.journal.push(Staged {
            input: input.owned(),
            limits,
            outcome,
        });
        self.usage = next;
        Ok(receipt)
    }

    /// Submit a nonempty prefix once. The consumer binds its source cursor in
    /// transaction and supplies a fresh ID for every new attempt.
    pub fn publish(&mut self, id: PublicationId, transaction: &[u8]) -> Result<(), Error> {
        self.ready()?;
        Self::check_trial_limits(&self.program, self.limits, transaction)?;
        if self.program.is_mutable() && !self.usage.mutable_metadata_fits(transaction.len()) {
            return Err(Error::Capacity("mutable publication metadata"));
        }
        if self.journal.is_empty() {
            return Err(Error::Rejected("empty group"));
        }
        let mut hash = Sha256::new();
        hash.update(self.profile);
        hash.update(self.frontier.to_be_bytes());
        let mut effects = Vec::with_capacity(self.usage.output_records);
        for step in self.journal.drain(..) {
            match step.input {
                Input::Script(name) => {
                    if self.program.is_collection() {
                        hash.update([0]);
                    }
                    field(&mut hash, name.as_bytes());
                }
                Input::Collect => hash.update([1]),
                Input::Notify => hash.update([2]),
            }
            hash.update(step.limits.fuel.to_be_bytes());
            hash.update(step.outcome.receipt.raw.to_be_bytes());
            hash.update([step.outcome.completion as u8]);
            hash.update((step.outcome.outputs.len() as u64).to_be_bytes());
            effects.extend(step.outcome.outputs.into_iter().map(|e| Effect {
                tag: e.tag,
                bytes: e.bytes,
            }));
        }
        let request = PublicationRequest {
            expected: self.head,
            profile: self.profile,
            id,
            input_count: self.usage.inputs,
            input_digest: hash.finalize().into(),
            effects,
            transaction: transaction.to_vec(),
        };
        let session = self.session.as_mut().unwrap();
        session.set_cranks(self.frontier + self.usage.inputs);
        let result = catch_store_fault(|| {
            checkpoint_publication_to_store(
                session,
                &self.program.signature(self.profile),
                &mut *self.store.borrow_mut(),
                &request,
            )
        });
        self.finish(result, Submitted::Publish(request))
    }

    pub fn dispose(&mut self, batch: PublicationHead, transaction: &[u8]) -> Result<(), Error> {
        self.ready()?;
        Self::check_trial_limits(&self.program, self.limits, transaction)?;
        if !self.journal.is_empty() {
            return Err(Error::Rejected("resolve live group first"));
        }
        let result = self.store.borrow_mut().dispose_publication(
            self.profile,
            self.head,
            batch,
            transaction,
        );
        self.finish(result, Submitted::Dispose(batch, transaction.to_vec()))
    }

    fn finish(&mut self, result: Result<(), StoreError>, attempt: Submitted) -> Result<(), Error> {
        match result {
            Err(StoreError::PublicationUncertain(_)) => {
                self.submitted = Some(attempt);
                Err(Error::Unresolved)
            }
            Err(error) => Err(self.reset_after_error(Error::Store(error))),
            Ok(()) => {
                self.submitted = Some(attempt);
                match self.reconcile(true) {
                    Ok(Reconciliation::Committed) => Ok(()),
                    _ => Err(Error::Unresolved),
                }
            }
        }
    }

    /// Only assert settlement after rollback, writer termination, or an
    /// equivalent guarantee that the original write can no longer take effect.
    pub fn reconcile(&mut self, writer_settled: bool) -> Result<Reconciliation, Error> {
        let attempt = self
            .submitted
            .as_ref()
            .ok_or(Error::Rejected("no submission"))?;
        let indexed = self.program.initializer.is_some();
        let snapshot = if indexed {
            // The exclusive indexed owner can read just the selected row.
            // Never infer absence from an empty placeholder pending list.
            let store = self.store.borrow();
            let metadata = store.read_publication_metadata(self.profile)?;
            let mut pending = Vec::new();
            if self.head.revision.checked_add(1) == Some(metadata.head.revision) {
                let selected = match attempt {
                    Submitted::Publish(_) => metadata.head,
                    Submitted::Dispose(batch, _) => *batch,
                };
                if let Some(row) = store.read_publication_batch(self.profile, selected)? {
                    if row.proof.committed != selected {
                        return Ok(Reconciliation::Unresolved);
                    }
                    pending.push(row);
                }
            } else if metadata.head != self.head {
                return Ok(Reconciliation::Unresolved);
            }
            PublicationSnapshot { metadata, pending }
        } else {
            self.store.borrow().read_publication(self.profile)?
        };
        let decision = match attempt {
            Submitted::Publish(request) => snapshot.reconcile(request, writer_settled),
            Submitted::Dispose(batch, data) => {
                snapshot.reconcile_disposition(self.head, *batch, data, writer_settled)
            }
        };
        // Only this adapter has the starting frontier for the submitted group.
        if decision == Reconciliation::Committed
            && self.head.revision.checked_add(1) == Some(snapshot.head.revision)
        {
            let added = match attempt {
                Submitted::Publish(request) => request.input_count,
                Submitted::Dispose(..) => 0,
            };
            if self.frontier.checked_add(added) != Some(snapshot.frontier) {
                return Ok(Reconciliation::Unresolved);
            }
        }
        if decision != Reconciliation::Unresolved {
            // An acknowledged commit advances the existing session in place.
            // If its reply went missing, only the durable machine is authoritative.
            if decision == Reconciliation::Committed
                && self.session.as_ref().is_some_and(|session| {
                    session.token() == snapshot.head.heap && session.cranks() == snapshot.frontier
                })
            {
                self.usage = self.baseline(&snapshot, None)?;
                self.head = snapshot.head;
                self.frontier = snapshot.frontier;
            } else {
                self.reset()?;
            }
            self.submitted = None;
        }
        Ok(decision)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ironhorse_snapshot::store::MemoryStore;

    #[test]
    fn allocator_recovery_quotes_match_catalog_geometry() {
        assert_eq!(allocator_bootstrap_work(), 2_164_260_864);
        assert_eq!(allocator_recovery_work(false), 8_454_144);
        assert_eq!(allocator_recovery_work(true), 4_311_744_512);
    }

    #[test]
    fn allocator_attachment_admits_exactly_before_bootstrap() {
        let scripts = [("read", "0;")];
        let program =
            |initializer| Program::compile_allocator_collection(&scripts, 7, initializer).unwrap();
        let initializer = "globalThis.map = new Map([[1, 2]]); 0;";
        let work =
            DeliveryMachine::<MemoryStore>::indexed_attachment_work(&program(initializer), 0);
        let exact = Limits {
            max_recovery_work: work + allocator_bootstrap_work(),
            ..Limits::default()
        };
        let low_bootstrap = Limits {
            max_recovery_work: exact.max_recovery_work - 1,
            ..exact
        };
        let low = Limits {
            max_recovery_work: work - 1,
            ..Limits::default()
        };
        assert!(matches!(
            DeliveryMachine::create_indexed(
                MemoryStore::new_allocator_collection_publication(),
                program("throw 1;"),
                low,
                b"",
            ),
            Err(Error::Capacity("allocator attachment work"))
        ));
        assert!(matches!(
            DeliveryMachine::create_indexed(
                MemoryStore::new_allocator_collection_publication(),
                program("throw 1;"),
                low_bootstrap,
                b"",
            ),
            Err(Error::Capacity("allocator bootstrap work"))
        ));
        let machine = DeliveryMachine::create_indexed(
            MemoryStore::new_allocator_collection_publication(),
            program(initializer),
            exact,
            b"",
        )
        .unwrap();
        assert_eq!(machine.usage().recovery_reserve, work);
        let reopened =
            DeliveryMachine::resume_indexed(machine.into_store(), program(initializer), exact)
                .unwrap();
        assert_eq!(reopened.usage().recovery_reserve, work);
        assert_eq!(reopened.committed().unwrap().frontier, 0);
    }

    #[test]
    fn collection_recovery_reserves_match_catalog_geometry() {
        assert_eq!(
            collection_recovery_work(NativeCollectionGeometry::Trial),
            1_116_708_536_320,
        );
        let large = collection_recovery_work(NativeCollectionGeometry::Large);
        assert_eq!(large, 373_837_906_318_696);
        assert!(large < Limits::default().max_recovery_work);
    }

    #[test]
    fn changed_charging_points_refuse_restore_with_identical_weights() {
        let scripts = [("a", "0;")];
        let p = Program::compile(&scripts, 7).unwrap();
        let profile = p.profile();
        let m = DeliveryMachine::create(MemoryStore::new(), p, Limits::default(), b"").unwrap();
        // Only the digest of the charging implementation changes. Same
        // weight table, bytecode, symbols, bindings, limits and formats.
        let changed = Program::compile_for_schedule(&scripts, 7, "different-check-point").unwrap();
        assert_ne!(profile, changed.profile());
        assert!(DeliveryMachine::resume(m.into_store(), changed, Limits::default()).is_err());
    }

    #[test]
    fn replay_detects_a_changed_receipt_or_effect() {
        enum Corruption {
            Receipt,
            Effect,
            Allowance,
        }
        for change in [
            Corruption::Receipt,
            Corruption::Effect,
            Corruption::Allowance,
        ] {
            let p = Program::compile(
                &[
                    ("a", "emit(new Uint8Array([41]));"),
                    ("b", "for (;;) {}"),
                    ("fresh", "emit(new Uint8Array([99]));"),
                ],
                7,
            )
            .unwrap();
            let mut m =
                DeliveryMachine::create(MemoryStore::new(), p, Limits::default(), b"").unwrap();
            let original = m.committed().unwrap();
            let original_reserve = m.usage().recovery_reserve;
            assert!(m.last_failed_recovery().is_none());
            m.deliver(1, "a", 100_000).unwrap();
            let expected = match change {
                Corruption::Receipt => {
                    m.journal[0].outcome.receipt.raw ^= 1;
                    "prefix replay diverged"
                }
                Corruption::Effect => {
                    m.journal[0].outcome.outputs[0].bytes[0] ^= 1;
                    "prefix replay diverged"
                }
                Corruption::Allowance => {
                    m.journal[0].limits.fuel = 0;
                    "prefix replay failed"
                }
            };
            assert!(matches!(
                m.deliver(2, "b", 20),
                Err(Error::Engine(reason)) if reason == expected
            ));
            let failed = m.last_failed_recovery().unwrap();
            assert_eq!(failed.recovery_attempts, 1);
            assert!(failed.recovery_spent > 0);
            assert_eq!(failed.replay_executions, 1);
            assert_eq!(failed.inputs, 1);
            assert_eq!(failed.output_records, 1);
            let live = m.usage();
            assert_eq!(live.inputs, 0);
            assert_eq!(live.journal_bytes, 0);
            assert_eq!(live.output_records, 0);
            assert_eq!(live.output_bytes, 0);
            assert_eq!(live.recovery_reserve, original_reserve);
            assert_eq!(live.recovery_attempts, 0);
            assert_eq!(live.recovery_spent, 0);
            assert!(matches!(
                m.publish([1; 16], b"invalid"),
                Err(Error::Rejected("empty group"))
            ));
            assert_eq!(m.committed().unwrap(), original);
            assert!(original.pending.is_empty());

            m.deliver(original.frontier + 1, "fresh", 100_000).unwrap();
            m.publish([2; 16], b"fresh cursor").unwrap();
            let fresh = m.committed().unwrap();
            assert_eq!(fresh.frontier, original.frontier + 1);
            assert_eq!(fresh.pending.len(), 1);
            assert_eq!(fresh.pending[0].effects.len(), 1);
            assert_eq!(fresh.pending[0].effects[0].bytes, [99]);
            assert_eq!(
                m.last_failed_recovery().unwrap().recovery_spent,
                failed.recovery_spent
            );
        }
    }

    #[test]
    fn failed_authoritative_restore_blocks_work() {
        let p = Program::compile(&[("a", "0;")], 7).unwrap();
        let mut m = DeliveryMachine::create(MemoryStore::new(), p, Limits::default(), b"").unwrap();
        let original = m.committed().unwrap();
        m.deliver(1, "a", 100_000).unwrap();
        m.head.revision += 1;
        m.attach = Some(|_, _, _| Err(StoreError::Io("restore attachment failed".into())));

        let result = m.reconstruct();
        let Err(Error::Recovery { cause, restore }) = result else {
            panic!("expected both recovery errors, got {result:?}");
        };
        assert!(matches!(
            *cause,
            Error::Store(StoreError::BaselineMismatch { .. })
        ));
        assert!(matches!(
            *restore,
            Error::Store(StoreError::Io(message)) if message == "restore attachment failed"
        ));
        let failed = m.last_failed_recovery().unwrap();
        assert_eq!(failed.recovery_attempts, 1);
        assert_eq!(failed.replay_executions, 0);
        assert_eq!(m.usage().inputs, 0);
        assert!(matches!(
            m.deliver(1, "a", 100_000),
            Err(Error::Engine("resume required"))
        ));
        assert!(matches!(
            m.publish([1; 16], b"invalid"),
            Err(Error::Engine("resume required"))
        ));
        assert_eq!(
            m.into_store().read_publication(original.profile).unwrap(),
            original
        );
    }
}
