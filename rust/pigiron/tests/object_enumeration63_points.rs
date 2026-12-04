//! Native point reads through the public Object enumeration entry points.
// check: OBJENUM-WORK-1
#![forbid(unsafe_code)]
#![cfg(all(
    feature = "conformance-cli",
    feature = "native-sqlite",
    not(target_arch = "wasm32")
))]

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

use pigiron::{
    heap::{Heap, ObjectId, Value},
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{
        Change, NextHead, Output, PointKey, PrecopyPoint, PrecopyRead, Publication, Space,
        StoreError, StoreGroup,
    },
    vm::{create_object_enumeration_compartment, evaluate, DeliveryProgress, Evaluation},
};

const PROFILE: ScriptProfile = ScriptProfile::ObjectEnumeration63;
const BUDGET: u64 = 1_000_000;
const PROPERTY: u8 = 2;
const ENUMERABLE: u8 = 22;
const BUFFER_PAGE: u8 = 5;
const PAGE_BYTES: usize = 4096;

#[derive(Debug, PartialEq, Eq)]
struct Read {
    key: PointKey,
    copied: Option<usize>,
}

struct Observed<'a, G> {
    inner: &'a mut G,
    reads: Vec<Read>,
    writes: Vec<PointKey>,
    discarded: bool,
}

impl<'a, G> Observed<'a, G> {
    fn new(inner: &'a mut G) -> Self {
        Self {
            inner,
            reads: vec![],
            writes: vec![],
            discarded: false,
        }
    }

    fn record(&mut self, key: &PointKey, copied: Option<usize>) {
        self.reads.push(Read {
            key: key.clone(),
            copied,
        });
    }

    fn record_precopy(&mut self, key: &PointKey, read: &PrecopyRead) {
        self.record(
            key,
            match read {
                PrecopyRead::Present(bytes) => Some(bytes.len()),
                PrecopyRead::Missing | PrecopyRead::Refused => None,
            },
        );
    }
}

impl<G: StoreGroup> StoreGroup for Observed<'_, G> {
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
        self.writes
            .extend(changes.iter().map(|change| match change {
                Change::Put(key, _) | Change::Delete(key) => key.clone(),
            }));
        Ok(())
    }

    fn read(&mut self, keys: &[PointKey]) -> Result<Vec<Option<Vec<u8>>>, StoreError> {
        let values = self.inner.read(keys)?;
        for (key, value) in keys.iter().zip(&values) {
            self.record(key, value.as_ref().map(Vec::len));
        }
        Ok(values)
    }

    fn read_bounded(
        &mut self,
        key: &PointKey,
        bound: usize,
    ) -> Result<Option<Vec<u8>>, StoreError> {
        let value = self.inner.read_bounded(key, bound)?;
        self.record(key, value.as_ref().map(Vec::len));
        Ok(value)
    }

    fn read_bounded_with(
        &mut self,
        key: &PointKey,
        bound: usize,
        approve: &mut dyn FnMut(&[u8]) -> bool,
    ) -> Result<PrecopyRead, StoreError> {
        let read = self.inner.read_bounded_with(key, bound, approve)?;
        self.record_precopy(key, &read);
        Ok(read)
    }

    fn read_bounded_with_probe(
        &mut self,
        key: &PointKey,
        bound: usize,
        approve: &mut dyn FnMut(&mut dyn PrecopyPoint) -> Result<bool, StoreError>,
    ) -> Result<PrecopyRead, StoreError> {
        let read = self.inner.read_bounded_with_probe(key, bound, approve)?;
        self.record_precopy(key, &read);
        Ok(read)
    }

    fn read_artifact_len(
        &mut self,
        key: &PointKey,
        bound: usize,
    ) -> Result<Option<usize>, StoreError> {
        self.inner.read_artifact_len(key, bound)
    }

    fn finish_delivery(&mut self) -> Result<(), StoreError> {
        self.inner.finish_delivery()
    }

    fn discard_delivery(&mut self) -> Result<(), StoreError> {
        self.inner.discard_delivery()?;
        self.discarded = true;
        Ok(())
    }

    fn discard(self) -> Result<(), StoreError> {
        unreachable!("fixture owns publication")
    }

    fn commit(self, _next: NextHead, _retire: &[String]) -> Publication {
        unreachable!("fixture owns publication")
    }
}

fn execute(group: &mut impl StoreGroup, source: &str) -> Value {
    match evaluate(group, 1, source, BUDGET).unwrap() {
        (DeliveryProgress::Quiescent { fuel }, Some(Evaluation::Completed(value))) => {
            assert_eq!(fuel.schedule, "pigiron-script-work-63");
            value
        }
        other => panic!("unexpected result for {source}: {other:?}"),
    }
}

fn install(group: &mut impl StoreGroup, sources: impl IntoIterator<Item = impl AsRef<str>>) {
    for source in sources {
        let artifact = compile_artifact_for_profile(source.as_ref(), PROFILE).unwrap();
        install_for_profile(group, 1, &artifact, PROFILE).unwrap();
    }
}

fn publish(group: impl StoreGroup, revision: &str) {
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version: "63".into(),
                consumer: vec![],
            },
            &[],
        ),
        Publication::Committed(_)
    ));
}

fn observe(group: &mut impl StoreGroup, source: &str) -> Vec<Read> {
    let mut observed = Observed::new(group);
    assert_eq!(
        execute(&mut observed, source),
        Value::Bool(true),
        "{source}"
    );
    observed.reads
}

fn target(value: Value) -> ObjectId {
    let Value::Object(id) = value else {
        panic!("expected object identity, got {value:?}");
    };
    id
}

fn point(tag: u8, id: ObjectId, suffix: &[u8]) -> PointKey {
    PointKey {
        space: Space::Heap,
        key: cold::heap_key(tag, id, suffix),
    }
}

fn property(tag: u8, id: ObjectId, name: &str) -> PointKey {
    let suffix: Vec<u8> = name.encode_utf16().flat_map(u16::to_be_bytes).collect();
    point(tag, id, &suffix)
}

fn copies(trace: &[Read], point: &PointKey) -> Vec<Option<usize>> {
    trace
        .iter()
        .filter(|read| &read.key == point)
        .map(|read| read.copied)
        .collect()
}

#[test]
fn hidden_string_metadata_is_read_without_touching_its_payload() {
    const VALUES: &str =
        "((items) => items.length === 1 && items[0] === 7)(Object.values(subject));";
    const ENTRIES: &str = "((items) => items.length === 1 && items[0][0] === 'visible' \
        && items[0][1] === 7)(Object.entries(subject));";
    const GET: &str = "subject.hidden.length === 8192;";
    let setup = format!(
        "const subject = {{ visible: 7 }}; \
         Object.defineProperty(subject, 'hidden', {{ value: '{}' }}); subject;",
        "x".repeat(8192)
    );

    let fixture = cold::Fixture::new();
    let path = fixture.path();
    let store = SqliteStore::open(&path).unwrap();
    let mut group = store.begin(None).unwrap();
    create_object_enumeration_compartment(&mut group, 1, &[]).unwrap();
    install(&mut group, [setup.as_str(), VALUES, ENTRIES, GET]);
    let id = target(execute(&mut group, &setup));
    let meta = property(ENUMERABLE, id, "hidden");
    let hidden = property(PROPERTY, id, "hidden");
    let visible = property(PROPERTY, id, "visible");

    let check = |traces: [Vec<Read>; 3]| {
        let [values, entries, get] = traces;
        for trace in [values, entries] {
            assert_eq!(copies(&trace, &meta), [Some(1)]);
            assert!(copies(&trace, &hidden).is_empty());
            assert!(copies(&trace, &visible).iter().any(Option::is_some));
        }
        assert!(copies(&get, &hidden)
            .iter()
            .flatten()
            .any(|&width| width >= 2 * 8192));
    };

    check([VALUES, ENTRIES, GET].map(|source| observe(&mut group, source)));
    publish(group, "strings");
    drop(store);
    let reopened = SqliteStore::open(&path).unwrap();
    let mut group = reopened.begin(Some("strings")).unwrap();
    check([VALUES, ENTRIES, GET].map(|source| observe(&mut group, source)));
}

#[test]
fn sparse_array_reads_the_same_points_after_length_growth() {
    const SETUP: &str = "const subject = []; subject[3] = 9; subject.z = 12; subject;";
    const GROW: &str = "subject.length = 4294967295; subject.length === 4294967295;";
    const VALUES: &str = r#"
        (() => {
            const vals = Object.values(subject);
            return vals.length === 2 && vals[0] === 9 && vals[1] === 12;
        })();
    "#;
    const ENTRIES: &str = r#"
        (() => {
            const pairs = Object.entries(subject);
            return pairs.length === 2 && pairs[0][0] === '3' && pairs[0][1] === 9
                && pairs[1][0] === 'z' && pairs[1][1] === 12;
        })();
    "#;

    let fixture = cold::Fixture::new();
    let path = fixture.path();
    let store = SqliteStore::open(&path).unwrap();
    let mut group = store.begin(None).unwrap();
    create_object_enumeration_compartment(&mut group, 1, &[]).unwrap();
    install(&mut group, [SETUP, GROW, VALUES, ENTRIES]);
    let id = target(execute(&mut group, SETUP));
    let id_bytes = id.to_bytes();
    let check = |trace: Vec<Read>| {
        for name in ["3", "z"] {
            assert_eq!(copies(&trace, &property(ENUMERABLE, id, name)), [Some(1)]);
            assert!(copies(&trace, &property(PROPERTY, id, name))
                .iter()
                .any(Option::is_some));
        }
        trace
            .into_iter()
            .filter(|read| {
                read.key.space == Space::Heap && read.key.key.get(1..9) == Some(&id_bytes)
            })
            .collect::<Vec<_>>()
    };
    let short = [VALUES, ENTRIES].map(|source| check(observe(&mut group, source)));
    assert_eq!(execute(&mut group, GROW), Value::Bool(true));
    assert_eq!(
        short,
        [VALUES, ENTRIES].map(|source| check(observe(&mut group, source)))
    );
    publish(group, "sparse");
    drop(store);

    let reopened = SqliteStore::open(&path).unwrap();
    let mut group = reopened.begin(Some("sparse")).unwrap();
    assert_eq!(
        short,
        [VALUES, ENTRIES].map(|source| check(observe(&mut group, source)))
    );
}

#[test]
fn uint8_subview_reads_only_its_current_backing_pages() {
    const SETUP: &str = r#"
        const bytes = new Uint8Array(16384);
        bytes[0] = 13;
        bytes[8191] = 17;
        bytes[8192] = 19;
        bytes[12288] = 23;
        const subject = bytes.subarray(8191, 8193);
        subject;
    "#;
    const CHANGE: &str = "bytes[8191] = 29; bytes[8192] = 31; true;";
    const VALUES: &str = "((items) => items.length === 2 && items[0] === 17 \
        && items[1] === 19)(Object.values(subject));";
    const ENTRIES: &str = r#"
        (() => {
            const pair = Object.entries(subject);
            return pair.length === 2 && pair[0][0] === '0' && pair[0][1] === 29
                && pair[1][0] === '1' && pair[1][1] === 31;
        })();
    "#;
    const OUTSIDE: &str = "bytes[0] === 13 && bytes[12288] === 23;";

    let fixture = cold::Fixture::new();
    let path = fixture.path();
    let store = SqliteStore::open(&path).unwrap();
    let mut group = store.begin(None).unwrap();
    create_object_enumeration_compartment(&mut group, 1, &[]).unwrap();
    install(&mut group, [SETUP, CHANGE, VALUES, ENTRIES, OUTSIDE]);
    let id = target(execute(&mut group, SETUP));
    let view = Heap::new(&mut group).uint8_view(id).unwrap();
    assert_eq!((view.offset, view.length), (8191, 2));

    let page_reads = |trace: Vec<Read>| {
        trace
            .into_iter()
            .filter(|read| {
                read.key.space == Space::Heap && read.key.key.first() == Some(&BUFFER_PAGE)
            })
            .collect::<Vec<_>>()
    };
    let pages = |numbers: [u32; 2]| {
        numbers.map(|number| Read {
            key: point(BUFFER_PAGE, view.buffer, &number.to_be_bytes()),
            copied: Some(PAGE_BYTES),
        })
    };
    assert_eq!(page_reads(observe(&mut group, VALUES)), pages([1, 2]));
    assert_eq!(execute(&mut group, CHANGE), Value::Bool(true));
    assert_eq!(page_reads(observe(&mut group, ENTRIES)), pages([1, 2]));
    publish(group, "view");
    drop(store);

    let reopened = SqliteStore::open(&path).unwrap();
    let mut group = reopened.begin(Some("view")).unwrap();
    assert_eq!(page_reads(observe(&mut group, ENTRIES)), pages([1, 2]));
    assert_eq!(page_reads(observe(&mut group, OUTSIDE)), pages([0, 3]));
}

#[test]
fn oversized_uint8_enumeration_spends_the_virtual_key_debit_and_rolls_back() {
    const BYTE_LENGTH: u32 = 100 * 1024 * 1024;
    const ENTRIES: &str = "marker = 1; Object.entries(bytes);";
    const VALUES: &str = "marker = 2; Object.values(bytes);";
    const CONTROL: &str = "marker === 0 && subview[0] === 71;";
    let last = BYTE_LENGTH - 1;
    let setup = format!(
        "let marker = 0; const bytes = new Uint8Array({BYTE_LENGTH}); \
         bytes[{last}] = 71; const subview = bytes.subarray({last}); bytes;"
    );
    let budget = u64::from(BYTE_LENGTH) + BUDGET;

    let fixture = cold::Fixture::new();
    let path = fixture.path();
    let store = SqliteStore::open(&path).unwrap();
    let mut group = store.begin(None).unwrap();
    create_object_enumeration_compartment(&mut group, 1, &[]).unwrap();
    install(&mut group, [setup.as_str(), ENTRIES, VALUES, CONTROL]);
    let (progress, value) = evaluate(&mut group, 1, &setup, budget).unwrap();
    assert!(matches!(progress, DeliveryProgress::Quiescent { .. }));
    let Some(Evaluation::Completed(value)) = value else {
        panic!("unexpected setup result: {value:?}");
    };
    let id = target(value);
    let view = Heap::new(&mut group).uint8_view(id).unwrap();
    assert_eq!((view.offset, view.length), (0, BYTE_LENGTH));
    let buffer_header = point(1, view.buffer, &[]);
    publish(group, "oversized");
    drop(store);

    let reopened = SqliteStore::open(&path).unwrap();
    for source in [ENTRIES, VALUES] {
        let mut group = reopened.begin(Some("oversized")).unwrap();
        let reject = |group: &mut _, budget| {
            let mut observed = Observed::new(group);
            let (progress, value) = evaluate(&mut observed, 1, source, budget).unwrap();
            assert!(value.is_none());
            assert!(observed.discarded);
            assert!(copies(&observed.reads, &buffer_header)
                .iter()
                .any(Option::is_some));
            assert!(observed.reads.iter().all(|read| {
                read.key.space != Space::Heap || read.key.key.first() != Some(&BUFFER_PAGE)
            }));
            assert!(
                !observed.writes.is_empty(),
                "the marker write must be staged"
            );
            assert!(observed
                .writes
                .iter()
                .all(|key| key.space != Space::Allocation));
            (progress, observed.reads, observed.writes)
        };

        let (progress, reads, writes) = reject(&mut group, budget);
        let DeliveryProgress::ResourceExhausted {
            resource: "proxy-own-keys-entries",
            fuel,
        } = progress
        else {
            panic!("unexpected result for {source}: {progress:?}");
        };
        assert_eq!(fuel.schedule, "pigiron-script-work-63");
        assert_eq!(fuel.consumed + fuel.remaining, budget);
        let needed = fuel.consumed;
        let (exact, exact_reads, exact_writes) = reject(&mut group, needed);
        assert!(matches!(
            exact,
            DeliveryProgress::ResourceExhausted { resource: "proxy-own-keys-entries", fuel }
                if fuel.consumed == needed && fuel.remaining == 0
        ));
        assert_eq!((&exact_reads, &exact_writes), (&reads, &writes));

        // One credit short leaves the bulk virtual-key debit unpaid. The
        // backing header was already checked, and neither path reaches Get.
        let (short, short_reads, short_writes) = reject(&mut group, needed - 1);
        assert!(matches!(
            short,
            DeliveryProgress::FuelExhausted { fuel }
                if needed - fuel.consumed == u64::from(view.length)
                    && fuel.consumed + fuel.remaining == needed - 1
        ));
        assert_eq!((&short_reads, &short_writes), (&reads, &writes));

        let trace = observe(&mut group, CONTROL);
        let page = last / PAGE_BYTES as u32;
        let backing_reads: Vec<_> = trace
            .iter()
            .filter(|read| {
                read.key.space == Space::Heap && read.key.key.first() == Some(&BUFFER_PAGE)
            })
            .collect();
        assert_eq!(
            backing_reads,
            [&Read {
                key: point(BUFFER_PAGE, view.buffer, &page.to_be_bytes()),
                copied: Some(PAGE_BYTES),
            }]
        );
    }
}
