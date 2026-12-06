#![forbid(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use ironhorse_snapshot::machine::{
    begin_store_session, catch_store_fault, checkpoint_to_store, full_collect,
    resume_from_store_lazy,
};
use ironhorse_snapshot::store::{CommitVerifier, StoreManifest};
use ironhorse_snapshot::store_sections::{split_small_state_at, SmallSection};
use ironhorse_snapshot::{HeapStore, Signature, StoreError, STORE_SCHEMA_VERSION};
use ironhorse_store_sqlite::trial_map::trial_signature;
use ironhorse_store_sqlite::SqliteHeapStore;
use ironhorse_vm::trial_map::{TrialMapHeader, TrialMapKey, TrialMapRow};
use ironhorse_vm::{parse_symbols, Interp, RunOutcome, SymbolName};

#[derive(Clone, Copy, Default)]
struct Counts {
    slot_rows: u64,
    slot_bytes: usize,
    chunk_rows: u64,
    chunk_bytes: usize,
    free_rows: u64,
    free_bytes: usize,
    small_bytes: usize,
    coll_read: usize,
    coll_write: usize,
    slot_writes: usize,
    chunk_writes: usize,
    free_writes: usize,
    small_writes: usize,
    indexed_writes: usize,
    retired_maps: usize,
    instance_slots: usize,
}

struct Store {
    inner: SqliteHeapStore,
    counts: Cell<Counts>,
}

impl Store {
    fn open(path: &Path) -> Self {
        Self {
            inner: SqliteHeapStore::open(path).unwrap(),
            counts: Cell::default(),
        }
    }

    fn change(&self, change: impl FnOnce(&mut Counts)) {
        let mut counts = self.counts.get();
        change(&mut counts);
        self.counts.set(counts);
    }
}

impl HeapStore for Store {
    fn manifest(&self) -> Result<StoreManifest, StoreError> {
        self.inner.manifest()
    }

    fn read_small_state(&self) -> Result<Vec<u8>, StoreError> {
        let result = self.inner.read_small_state()?;
        let parts = split_small_state_at(&result, STORE_SCHEMA_VERSION)?;
        self.change(|c| {
            c.small_bytes += result.len();
            c.coll_read += parts[SmallSection::Collections.id() as usize].len();
        });
        Ok(result)
    }

    fn small_section_hashes(
        &self,
    ) -> Result<[[u8; 32]; ironhorse_snapshot::store_sections::SMALL_SECTION_COUNT], StoreError>
    {
        self.inner.small_section_hashes()
    }

    fn trial_map_headers(&self) -> Result<Vec<TrialMapHeader>, StoreError> {
        self.inner.trial_map_headers()
    }

    fn trial_map_by_key(
        &self,
        owner: u32,
        key: TrialMapKey,
    ) -> Result<Option<TrialMapRow>, StoreError> {
        self.inner.trial_map_by_key(owner, key)
    }

    fn trial_map_order_block(
        &self,
        owner: u32,
        first: u32,
        count: u32,
    ) -> Result<Vec<TrialMapRow>, StoreError> {
        self.inner.trial_map_order_block(owner, first, count)
    }
    fn visit_trial_map_order(
        &self,
        owner: u32,
        visit: &mut dyn FnMut(TrialMapRow),
    ) -> Result<(), StoreError> {
        self.inner.visit_trial_map_order(owner, visit)
    }

    fn trial_map_by_ordinal(&self, owner: u32, ordinal: u32) -> Result<TrialMapRow, StoreError> {
        self.inner.trial_map_by_ordinal(owner, ordinal)
    }

    fn read_slot_page(&self, page: u32) -> Result<Vec<u8>, StoreError> {
        let bytes = self.inner.read_slot_page(page)?;
        self.change(|c| {
            if c.slot_rows > 0 {
                c.instance_slots += bytes
                    .chunks_exact(ironhorse_snapshot::SLOT_RECORD_BYTES)
                    .filter(|record| record[0] == ironhorse_vm::Kind::Instance as u8)
                    .count();
            }
            c.slot_rows += 1;
            c.slot_bytes += bytes.len();
        });
        Ok(bytes)
    }

    fn read_chunk_extent(&self, ext: u32) -> Result<Vec<u8>, StoreError> {
        let bytes = self.inner.read_chunk_extent(ext)?;
        self.change(|c| {
            c.chunk_rows += 1;
            c.chunk_bytes += bytes.len();
        });
        Ok(bytes)
    }

    fn read_free_seg(&self, seg: u32) -> Result<Vec<u8>, StoreError> {
        let bytes = self.inner.read_free_seg(seg)?;
        self.change(|c| {
            c.free_rows += 1;
            c.free_bytes += bytes.len();
        });
        Ok(bytes)
    }

    fn inventory(&self) -> Result<(Vec<usize>, Vec<usize>), StoreError> {
        self.inner.inventory()
    }

    fn page_edges(&self) -> Result<Vec<Vec<u32>>, StoreError> {
        self.inner.page_edges()
    }

    fn commit_verified(&mut self, verify: &mut CommitVerifier<'_>) -> Result<(), StoreError> {
        let mut counts = self.counts.get();
        let result = self.inner.commit_verified(&mut |before| {
            let admitted = verify(before)?;
            let batch = admitted.batch();
            counts.retired_maps += batch.retired_trial_maps.len();
            counts.indexed_writes += batch
                .trial_map_updates
                .iter()
                .map(|u| u.rows.len())
                .sum::<usize>();
            counts.slot_writes += batch
                .slot_pages
                .iter()
                .map(|(_, bytes)| bytes.len())
                .sum::<usize>();
            counts.chunk_writes += batch
                .chunk_extents
                .iter()
                .map(|(_, bytes)| bytes.len())
                .sum::<usize>();
            counts.free_writes += batch
                .free_segs
                .iter()
                .map(|(_, bytes)| bytes.len())
                .sum::<usize>();
            if let Some(sections) = &batch.small_updates {
                for section in sections {
                    counts.small_writes += section.bytes.len();
                    if section.section == SmallSection::Collections {
                        counts.coll_write += section.bytes.len();
                    }
                }
            }
            Ok(admitted)
        });
        self.counts.set(counts);
        result
    }
}

fn sig() -> Signature {
    Signature::new("ironhorse-worker-v1")
}

fn compile(source: &str) -> (Vec<u8>, Vec<SymbolName>) {
    let (bytecode, symbols) = ironhorse_compile::compile_atoms(source).expect("compile");
    (bytecode, parse_symbols(&symbols))
}

fn set_limits(machine: &mut Interp) {
    machine.set_slot_ceiling(16_000_000).unwrap();
    machine.set_chunk_ceiling(512 * 1024 * 1024).unwrap();
}

fn seed(path: &Path, size: u32, key_mode: &str, ballast: u32) {
    let key = match key_mode {
        "number" => "i",
        "object" => "({id: i})",
        _ => panic!("unrecognized key mode"),
    };
    let source = format!(
        "'use strict'; var m = new Map(), middle, tail, ballast = null;
         for (let i = 0; i < {size}; ++i) {{
           const k = {key};
           m.set(k, {{marker: i}});
           if (i === {mid}) middle = k;
           if (i === {last}) tail = k;
         }}
         for (let i = 0; i < {ballast}; ++i) ballast = {{previous: ballast}};
         void (m.get(middle).marker + m.has(middle) + m.size);
         void (m.keys().next().value);",
        mid = size / 2,
        last = size - 1
    );
    let (program, symbols) = compile(&source);
    let mut machine = Interp::new();
    set_limits(&mut machine);
    machine.link_intrinsics(&symbols);
    let time = Instant::now();
    let result = machine.run(&program);
    assert!(result.completed, "{:?}", result.halt);
    let execution = time.elapsed();
    let time = Instant::now();
    let mut store = Store::open(path);
    drop(
        begin_store_session(machine, &sig(), &mut store)
            .map_err(|(_, error)| error)
            .unwrap(),
    );
    let manifest = store.manifest().unwrap();
    store.inner.close().unwrap();
    println!(
        "seed size={size} keys={key_mode} ballast={ballast} slots={} chunks={} free={} run_ms={:.3} publish_close_ms={:.3}",
        manifest.slot_count, manifest.chunk_len, manifest.free_len, ms(execution), ms(time.elapsed())
    );
}

fn ms(time: Duration) -> f64 {
    1000.0 * time.as_secs_f64()
}

fn run(machine: &mut Interp, program: &[u8], symbols: &[SymbolName], expect: &str) -> RunOutcome {
    let linked = machine.relink_crank(program, symbols).expect("relink");
    let outcome = machine.run(&linked);
    assert!(outcome.completed, "{:?}", outcome.halt);
    assert_eq!(outcome.result, expect);
    outcome
}

fn probe(path: &Path, operation: &str, size: u32, key_mode: &str, indexed: bool) {
    let expected_signature = if indexed { trial_signature() } else { sig() };
    let new_key = if key_mode == "object" {
        format!("({{id: {size}}})")
    } else {
        size.to_string()
    };
    let middle = size / 2;
    let (source, expected) = match operation {
        "get" | "warm" => ("m.get(middle).marker".into(), middle.to_string()),
        "miss" => (
            if key_mode == "object" { format!("m.has({{id: {middle}}})") } else { format!("m.has({size})") },
            "false".into(),
        ),
        "replace" | "fail-publish" | "fail-retry" => ("m.set(middle, {marker: -7}); -7".into(), "-7".into()),
        "insert" => (
            format!("var inserted = {new_key}; m.set(inserted, {{marker: -9}}); m.size"),
            (size + 1).to_string(),
        ),
        "verify-replace" => ("m.get(middle).marker".into(), "-7".into()),
        "verify-insert" => ("m.get(inserted).marker".into(), "-9".into()),
        "prefix" => (
            "(() => { let it = m.values(), sum = 0;
                       for (let i = 0; i < 8; ++i) sum += it.next().value.marker;
                       return sum; })()".into(),
            "28".into(),
        ),
        "order" => (
            "(() => { let it = m.values(), sum = 0, count = 0;
                       for (let r; !(r = it.next()).done; ) {
                         if (r.value.marker !== count) return -1;
                         sum += r.value.marker; ++count;
                       }
                       return sum; })()".into(),
            (u64::from(size) * u64::from(size - 1) / 2).to_string(),
        ),
        "prepare-gc" => (
            "var weak; (() => { const cycle = {}; cycle.edge = cycle; weak = new WeakRef(cycle); })();
             weak.deref() !== undefined".into(),
            "true".into(),
        ),
        "gc" | "verify-gc" => (
            format!("var weak; weak.deref() === undefined && m.get(middle).marker === {middle}"),
            "true".into(),
        ),
        "drop-map" => ("m = null; 1".into(), "1".into()),
        "gc-drop" => ("m === null".into(), "true".into()),
        "start-iterator" => (
            "var cursor = m.values(); cursor.next().value.marker".into(),
            "0".into(),
        ),
        "continue-iterator" => (
            "var cursor; cursor.next().value.marker".into(),
            "1".into(),
        ),
        "replace-pending" => (
            "var cursor; m.set(middle, {marker: -7}); cursor.next().value.marker".into(),
            "1".into(),
        ),
        "plain" => ("41 + 1".into(), "42".into()),
        _ => panic!("unrecognized operation"),
    };
    let (program, symbols) = compile(&format!("'use strict'; var m, middle; {source}"));
    let time = Instant::now();
    let shared = Rc::new(RefCell::new(Store::open(path)));
    let open = time.elapsed();
    let mut session = resume_from_store_lazy(shared.clone(), &expected_signature).unwrap();
    let attach = time.elapsed() - open;
    set_limits(session.machine_mut());
    let on_attach = shared.borrow().counts.get();
    if std::env::var_os("IRONHORSE_MAP_TRIAL_PHASES").is_some() {
        let slots = session.machine().slots();
        println!(
            "attach_slot_arena_bytes={} resident_pages={}",
            slots.resident_byte_size(),
            slots.resident_page_count()
        );
    }
    let manifest = shared.borrow().manifest().unwrap();
    let arena_slots = manifest.slot_count;
    let arena_pages = ironhorse_snapshot::slot_page_count(arena_slots);
    let chunk_extents = ironhorse_snapshot::chunk_extent_count(manifest.chunk_len);
    let free = manifest.free_len;
    let gc = if matches!(operation, "gc" | "gc-drop") {
        let start = Instant::now();
        let stats = catch_store_fault(|| full_collect(&mut session, &*shared.borrow())).unwrap();
        assert!(stats.slots_reclaimed > 0);
        println!(
            "gc_ms={:.3} slots_freed={} chunk_before={} chunk_after={}",
            ms(start.elapsed()),
            stats.slots_reclaimed,
            stats.chunk_bytes_before,
            stats.chunk_bytes_after
        );
        Some(shared.borrow().counts.get())
    } else {
        None
    };

    let time = Instant::now();
    let result = run(session.machine_mut(), &program, &symbols, &expected);
    let execute = time.elapsed();
    let warm = if operation == "warm" {
        let start = Instant::now();
        run(session.machine_mut(), &program, &symbols, &expected);
        start.elapsed()
    } else {
        Duration::ZERO
    };
    let on_run = shared.borrow().counts.get();

    let time = Instant::now();
    if matches!(operation, "fail-publish" | "fail-retry") {
        assert!(indexed);
        shared.borrow().inner.arm_trial_commit_failure().unwrap();
        let error =
            checkpoint_to_store(&mut session, &expected_signature, &mut *shared.borrow_mut())
                .unwrap_err();
        assert!(format!("{error:?}").contains("trial forced failure before commit"));
        let staged = shared.borrow();
        assert_eq!(staged.manifest().unwrap(), manifest);
        assert!(session
            .machine()
            .trial_map_updates()
            .iter()
            .any(|u| u.rows.len() == 1));
        staged.inner.disarm_trial_commit_failure().unwrap();
        println!("rejected commit preserved the durable manifest and the session's indexed edit");
    }
    let epoch = if operation == "fail-publish" {
        session.epoch()
    } else {
        checkpoint_to_store(&mut session, &expected_signature, &mut *shared.borrow_mut()).unwrap()
    };
    let publish = time.elapsed();
    let committed = shared.borrow().counts.get();
    let time = Instant::now();
    let indexed_reads = shared.borrow().inner.trial_read_counts();
    if operation == "gc-drop" {
        assert!(shared.borrow().trial_map_headers().unwrap().is_empty());
    }
    let wal = std::fs::metadata(format!("{}-wal", path.display())).map_or(0, |meta| meta.len());
    drop(session);
    Rc::try_unwrap(shared)
        .ok()
        .unwrap()
        .into_inner()
        .inner
        .close()
        .unwrap();
    let close = time.elapsed();

    println!(
        "op={operation} size={size} keys={key_mode} epoch={epoch} result={} run_raw={} computrons={} open_ms={:.3} attach_ms={:.3} execute_ms={:.3} warm_ms={:.3} publish_ms={:.3} close_ms={:.3}",
        result.result, result.meter_raw_this_run, result.computrons_this_run, ms(open), ms(attach), ms(execute), ms(warm), ms(publish), ms(close)
    );
    println!(
        "read attach slot={}/{} chunk={}/{} free={}/{} small={} coll={} run_slot={}/{} run_chunk={}/{} publish_slot={} publish_chunk={}",
        on_attach.slot_rows, on_attach.slot_bytes, on_attach.chunk_rows, on_attach.chunk_bytes,
        on_attach.free_rows, on_attach.free_bytes, on_attach.small_bytes, on_attach.coll_read,
        on_run.slot_rows - on_attach.slot_rows, on_run.slot_bytes - on_attach.slot_bytes,
        on_run.chunk_rows - on_attach.chunk_rows, on_run.chunk_bytes - on_attach.chunk_bytes,
        committed.slot_rows - on_run.slot_rows, committed.chunk_rows - on_run.chunk_rows,
    );
    println!(
        "write slot={} chunk={} free={} small={} coll={} indexed_writes={} retired_maps={} wal_bytes={wal}",
        committed.slot_writes, committed.chunk_writes, committed.free_writes, committed.small_writes,
        committed.coll_write, committed.indexed_writes, committed.retired_maps,
    );
    println!("indexed key_reads={} order_reads={} rows={} sql_vm_steps={} sql_full_scan_steps={} gc_trace_rows={}",
        indexed_reads.key_reads, indexed_reads.order_reads, indexed_reads.rows,
        indexed_reads.vm_steps, indexed_reads.full_scan_steps, indexed_reads.trace_rows);
    println!("arena slots={arena_slots} pages={arena_pages} chunks_bytes={} chunks_extents={chunk_extents} free_slots={free} attach_instance_records={} run_instance_records={}",
        manifest.chunk_len, on_attach.instance_slots, on_run.instance_slots - on_attach.instance_slots);
    if let Some(after_gc) = gc {
        println!(
            "gc_read slot={}/{} chunk={}/{} instance_records={}",
            after_gc.slot_rows - on_attach.slot_rows,
            after_gc.slot_bytes - on_attach.slot_bytes,
            after_gc.chunk_rows - on_attach.chunk_rows,
            after_gc.chunk_bytes - on_attach.chunk_bytes,
            after_gc.instance_slots - on_attach.instance_slots
        );
    }
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let path = Path::new(&args[2]);
    let size = args[3].parse::<u32>().unwrap();
    assert!(size >= 8);
    if args[1] == "seed" {
        seed(
            path,
            size,
            &args[4],
            args.get(5).map(|n| n.parse().unwrap()).unwrap_or(0),
        );
    } else if args[1] == "convert" {
        let time = Instant::now();
        let mut store = SqliteHeapStore::open(path).unwrap();
        let count = store.convert_trial_maps(&sig()).unwrap();
        store.close().unwrap();
        assert_eq!(count, size as usize);
        println!(
            "indexed conversion count={count} elapsed_ms={:.3}",
            ms(time.elapsed())
        );
    } else if let Some(op) = args[1].strip_prefix("indexed-") {
        probe(path, op, size, &args[4], true);
    } else {
        probe(path, &args[1], size, &args[4], false);
    }
}
