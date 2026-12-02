use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, NextHead, Publication, Store, StoreGroup, EXCEPTION_FORMAT},
    vm::{create_exception_compartment, run_delivery, DeliveryProgress, Endowment, FuelAccounting},
};

const COMPARTMENT: u64 = 1;
const TAG: u32 = 7;
const BUDGET: u64 = 10_000;
const SCHEDULE: &str = "pigiron-script-work-4";
const OUT: &str = "function out(x) { emit(new Uint8Array([x])); }";

fn provision(group: &mut impl StoreGroup, sources: &[&str]) {
    create_exception_compartment(
        group,
        COMPARTMENT,
        &[Endowment {
            name: "emit".into(),
            tag: TAG,
        }],
    )
    .unwrap();
    for source in std::iter::once(OUT).chain(sources.iter().copied()) {
        let artifact = compile_artifact_for_profile(source, ScriptProfile::Exception)
            .unwrap_or_else(|error| panic!("compile {source}: {error:?}"));
        install_for_profile(group, COMPARTMENT, &artifact, ScriptProfile::Exception)
            .unwrap_or_else(|error| panic!("install {source}: {error:?}"));
    }
    execute(group, OUT);
}

fn execute(group: &mut impl StoreGroup, source: &str) -> FuelAccounting {
    let progress = run_delivery(group, COMPARTMENT, source, BUDGET).unwrap();
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("run {source}: {progress:?}");
    };
    assert_eq!(fuel.schedule, SCHEDULE);
    assert_eq!(fuel.initial, BUDGET);
    assert_eq!(fuel.consumed + fuel.remaining, BUDGET);
    fuel
}

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
fn exhausted(budget: u64) -> DeliveryProgress {
    DeliveryProgress::FuelExhausted {
        fuel: FuelAccounting {
            schedule: SCHEDULE,
            initial: budget,
            consumed: budget,
            remaining: 0,
        },
    }
}

fn publish(group: impl StoreGroup, revision: &str) {
    let result = group.commit(
        NextHead {
            revision: revision.into(),
            format_version: EXCEPTION_FORMAT.into(),
            consumer: Vec::new(),
        },
        &[],
    );
    assert!(matches!(result, Publication::Committed(_)), "{result:?}");
}

fn assert_outputs(store: &impl Store, revision: &str, expected: &[u8]) {
    let head = store.snapshot().unwrap().unwrap();
    assert_eq!(head.format_version, EXCEPTION_FORMAT);
    let batch = store.batch(&head, revision).unwrap().unwrap_or_default();
    assert_eq!(batch.len(), expected.len(), "{batch:?}");
    for (output, byte) in batch.iter().zip(expected) {
        assert_eq!(output.tag, TAG);
        assert_eq!(output.payload, [*byte]);
    }
}

#[test]
fn routes_guest_completions_and_retains_catch_cells() {
    let source = "
        let marker = {};
        try { out(1); throw marker; }
        catch (error) { out(error === marker ? 2 : 99); error = 0; }
        finally { out(3); }

        let error = 4;
        let saved;
        try {
            try { throw 0; }
            catch (error) {
                saved = function () { return error; };
                error = 5;
                throw 6;
            } finally { out(error); }
        } catch (value) { out(saved()); out(value); }

        function returning() {
            try { return 8; }
            finally { while (true) { out(7); break; } 99; }
        }
        out(returning());

        function replacing() {
            while (true) { try { return 99; } finally { break; } }
            return 9;
        }
        out(replacing());

        for (let i = 0; i < 3; i = i + 1) {
            try {
                switch (i) { case 0: continue; }
                if (i === 1) break;
                out(99);
            } finally { out(i + 10); }
        }
        function throwing() { try { null.x; } finally { out(12); } }
        try { throwing(); } catch { out(13); }
    ";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group, &[source]);
    execute(&mut group, source);
    publish(group, "complete");
    assert_outputs(
        &store,
        "complete",
        &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13],
    );
}

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
mod native {
    use super::*;
    use pigiron::{
        sqlite::SqliteStore,
        store::{Change, Output, PointKey, Space, StoreError, StoreErrorKind},
    };
    use std::{
        fs,
        path::PathBuf,
        sync::atomic::{AtomicUsize, Ordering},
    };

    const GATES: &str = "
        let fulfill;
        let reject;
        let finish;
        let gate = new Promise(function (resolve, fail) { fulfill = resolve; reject = fail; });
        let second = new Promise(function (resolve) { finish = resolve; });
    ";
    const FULFILL: &str = "fulfill(7); out(9);";
    const REJECT: &str = "reject(7); out(9);";
    const FINISH: &str = "finish(7); out(10);";
    const RETURN: &str = "
        let marker = {};
        async function task() {
            try { return marker; }
            finally { out(1); await gate; out(2); }
        }
        task().then(function (value) { out(value === marker ? 4 : 99); }, out);
        out(3);
    ";
    const THROW: &str = "
        let marker = {};
        async function task() {
            try { throw marker; }
            finally { try { await gate; } catch (e) { out(e); } out(2); }
        }
        task().then(function () { out(99); }, function (reason) {
            out(reason === marker ? 5 : 99);
        });
    ";
    const TRANSFERS: &str = "
        async function task() {
            for (let i = 0; i < 2; i = i + 1) {
                try { if (i === 0) continue; break; }
                finally { await (i === 0 ? gate : second); out(i + 1); }
            }
            return 3;
        }
        task().then(out, out);
    ";

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            static SERIAL: AtomicUsize = AtomicUsize::new(0);
            loop {
                let directory = std::env::temp_dir().join(format!(
                    "pigiron-protected-{}-{}",
                    std::process::id(),
                    SERIAL.fetch_add(1, Ordering::Relaxed)
                ));
                match fs::create_dir(&directory) {
                    Ok(()) => return Self(directory),
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(error) => panic!("create fixture: {error}"),
                }
            }
        }

        fn open(&self) -> SqliteStore {
            SqliteStore::open(self.0.join("fixture.sqlite")).unwrap()
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn suspend(group: &mut impl StoreGroup, source: &str, later: &[&str]) -> FuelAccounting {
        let mut sources = vec![GATES, source];
        sources.extend_from_slice(later);
        provision(group, &sources);
        execute(group, GATES);
        execute(group, source)
    }

    struct ResumeStep<'a> {
        source: &'a str,
        bytes: &'a [u8],
        next_pending_kind: Option<u8>,
    }

    fn compare_reopen(
        source: &str,
        initial: &[u8],
        initial_pending_kind: u8,
        steps: &[ResumeStep<'_>],
    ) {
        let sources: Vec<_> = steps.iter().map(|step| step.source).collect();
        let control = MemoryStore::new();
        let mut uninterrupted = control.begin(None).unwrap();
        let suspend_fuel = suspend(&mut uninterrupted, source, &sources);
        let expected_fuel: Vec<_> = steps
            .iter()
            .map(|step| execute(&mut uninterrupted, step.source))
            .collect();
        publish(uninterrupted, "uninterrupted");
        let expected_bytes: Vec<_> = initial
            .iter()
            .copied()
            .chain(steps.iter().flat_map(|step| step.bytes.iter().copied()))
            .collect();
        assert_outputs(&control, "uninterrupted", &expected_bytes);

        let database = Fixture::new();
        {
            let store = database.open();
            let mut group = ObservedGroup::new(store.begin(None).unwrap());
            assert_eq!(suspend(&mut group, source, &sources), suspend_fuel);
            let pending = group.pending.take();
            publish(group, "0");
            assert_outputs(&store, "0", initial);
            assert_pending_kind(&store, pending, Some(initial_pending_kind));
        }
        for (index, (step, fuel)) in steps.iter().zip(expected_fuel).enumerate() {
            let store = database.open();
            let mut group = ObservedGroup::new(store.begin(Some(&index.to_string())).unwrap());
            assert_eq!(execute(&mut group, step.source), fuel);
            let pending = group.pending.take();
            let revision = (index + 1).to_string();
            publish(group, &revision);
            assert_outputs(&store, &revision, step.bytes);
            assert_pending_kind(&store, pending, step.next_pending_kind);
        }
    }

    fn assert_pending_kind(store: &SqliteStore, key: Option<PointKey>, kind: Option<u8>) {
        let actual = key.map(|key| {
            let head = store.snapshot().unwrap().unwrap();
            store.read(&head, &[key]).unwrap()[0].as_ref().unwrap()[4]
        });
        assert_eq!(actual, kind);
    }

    fn finish<'a>(source: &'a str, bytes: &'a [u8]) -> ResumeStep<'a> {
        ResumeStep {
            source,
            bytes,
            next_pending_kind: None,
        }
    }

    #[test]
    fn reopens_pending_return_and_preserves_the_original_value_identity() {
        compare_reopen(RETURN, &[1, 3], 1, &[finish(FULFILL, &[9, 2, 4])]);
        compare_reopen(RETURN, &[1, 3], 1, &[finish(REJECT, &[9, 7])]);
    }

    #[test]
    fn reopens_pending_throw_and_handles_await_rejection_inside_finally() {
        compare_reopen(THROW, &[], 2, &[finish(REJECT, &[9, 7, 2, 5])]);
        compare_reopen(THROW, &[], 2, &[finish(FULFILL, &[9, 2, 5])]);
    }

    #[test]
    fn reopens_pending_continue_and_break_at_two_separate_checkpoints() {
        compare_reopen(
            TRANSFERS,
            &[],
            4,
            &[
                ResumeStep {
                    source: FULFILL,
                    bytes: &[9, 1],
                    next_pending_kind: Some(3),
                },
                finish(FINISH, &[10, 2, 3]),
            ],
        );
        compare_reopen(TRANSFERS, &[], 4, &[finish(REJECT, &[9, 7])]);
    }

    struct ObservedGroup<G> {
        group: G,
        frame: Option<PointKey>,
        pending: Option<PointKey>,
        read_pending: bool,
        deleted_pending: bool,
        output_bytes: Vec<u8>,
    }

    impl<G> ObservedGroup<G> {
        fn new(group: G) -> Self {
            Self {
                group,
                frame: None,
                pending: None,
                read_pending: false,
                deleted_pending: false,
                output_bytes: Vec::new(),
            }
        }
    }

    fn pending_key(key: &PointKey) -> bool {
        key.space == Space::Execution && key.key.starts_with(b"script-async-pending/")
    }

    impl<G: StoreGroup> StoreGroup for ObservedGroup<G> {
        fn checkpoint_format(&self) -> &str {
            self.group.checkpoint_format()
        }

        fn fail_group(&mut self) {
            self.group.fail_group();
        }

        fn enable_async_format(&mut self) -> Result<(), StoreError> {
            self.group.enable_async_format()
        }

        fn enable_exception_format(&mut self) -> Result<(), StoreError> {
            self.group.enable_exception_format()
        }

        fn stage_group(&mut self, changes: &[Change]) -> Result<(), StoreError> {
            self.group.stage_group(changes)
        }

        fn begin_delivery(&mut self) -> Result<(), StoreError> {
            self.read_pending = false;
            self.deleted_pending = false;
            self.output_bytes.clear();
            self.group.begin_delivery()
        }

        fn stage(&mut self, changes: &[Change], outputs: &[Output]) -> Result<(), StoreError> {
            self.group.stage(changes, outputs)?;
            for change in changes {
                match change {
                    Change::Put(key, _) if pending_key(key) => self.pending = Some(key.clone()),
                    Change::Delete(key) if pending_key(key) => self.deleted_pending = true,
                    Change::Put(key, _)
                        if key.space == Space::Execution
                            && key.key.starts_with(b"script-async-frame/") =>
                    {
                        self.frame = Some(key.clone());
                    }
                    _ => {}
                }
            }
            for output in outputs {
                self.output_bytes.extend(&output.payload);
            }
            Ok(())
        }

        fn read(&mut self, keys: &[PointKey]) -> Result<Vec<Option<Vec<u8>>>, StoreError> {
            self.read_pending |= keys.iter().any(pending_key);
            self.group.read(keys)
        }

        fn read_bounded(
            &mut self,
            key: &PointKey,
            max_bytes: usize,
        ) -> Result<Option<Vec<u8>>, StoreError> {
            self.read_pending |= pending_key(key);
            self.group.read_bounded(key, max_bytes)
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

    fn suspend_observed(database: &Fixture, source: &str) -> (PointKey, PointKey) {
        let store = database.open();
        let mut group = ObservedGroup::new(store.begin(None).unwrap());
        suspend(&mut group, source, &[FULFILL]);
        let frame = group.frame.take().expect("guest suspended a frame");
        let pending = group
            .pending
            .take()
            .expect("guest suspended a finally slot");
        publish(group, "pending");
        (frame, pending)
    }

    #[test]
    fn rejects_impossible_pending_kind_and_malformed_frame_encoding() {
        let database = Fixture::new();
        let source = "
            async function task() {
                try { return 4; }
                finally { out(1); await gate; out(2); }
            }
            task().then(out, out);
        ";
        let (frame, pending) = suspend_observed(&database, source);
        let store = database.open();
        let head = store.snapshot().unwrap().unwrap();
        let records = store
            .read(&head, &[frame.clone(), pending.clone()])
            .unwrap();
        let header = records[0].as_ref().unwrap();
        let record = records[1].as_ref().unwrap();
        assert_eq!(header.len(), 105);
        assert_eq!(&header[101..], &1u32.to_be_bytes());
        assert_eq!(record[4], 1);
        let mut wrong_count = header.clone();
        wrong_count[101..].copy_from_slice(&0u32.to_be_bytes());
        let mut wrong_kind = record.clone();
        // A Throw would have the same wire shape and value as the actual Return.
        wrong_kind[4] = 2;
        let mut wrong_region = record.clone();
        wrong_region[..4].copy_from_slice(&1u32.to_be_bytes());
        let mut wrong_target = record.clone();
        wrong_target[5..9].copy_from_slice(&0u32.to_be_bytes());
        let mut wrong_value = record.clone();
        wrong_value[9] = 0xff;
        for (key, damaged) in [
            (&frame, wrong_count),
            (&pending, wrong_kind),
            (&pending, wrong_region),
            (&pending, wrong_target),
            (&pending, wrong_value),
        ] {
            let mut group = ObservedGroup::new(store.begin(Some("pending")).unwrap());
            group
                .stage_group(&[Change::Put(key.clone(), damaged)])
                .unwrap();
            let error = run_delivery(&mut group, COMPARTMENT, FULFILL, BUDGET).unwrap_err();
            assert_eq!(error.kind, StoreErrorKind::Corrupt, "{error}");
            assert!(!group.output_bytes.contains(&2), "{:?}", group.output_bytes);
            assert_eq!(store.snapshot().unwrap().unwrap(), head);
            assert!(store.batch(&head, "settled").unwrap().is_none());
        }
        let mut group = store.begin(Some("pending")).unwrap();
        execute(&mut group, FULFILL);
        publish(group, "settled");
        assert_outputs(&store, "settled", &[9, 2, 4]);
    }

    fn first_failed_budget_at(
        store: &SqliteStore,
        revision: &str,
        source: &str,
        fuel: FuelAccounting,
        observed: impl Fn(&ObservedGroup<pigiron::sqlite::SqliteGroup<'_>>) -> bool,
    ) -> u64 {
        let mut low = 0;
        let mut high = fuel.consumed - 1;
        while high - low > 1 {
            let midpoint = low + (high - low) / 2;
            let mut probe = ObservedGroup::new(store.begin(Some(revision)).unwrap());
            assert_eq!(
                run_delivery(&mut probe, COMPARTMENT, source, midpoint).unwrap(),
                exhausted(midpoint)
            );
            if observed(&probe) {
                high = midpoint;
            } else {
                low = midpoint;
            }
        }
        high
    }

    #[test]
    fn exhaustion_during_restore_and_after_finally_output_preserves_checkpoint() {
        let database = Fixture::new();
        let (_, pending) = suspend_observed(&database, RETURN);
        let store = database.open();
        let head = store.snapshot().unwrap().unwrap();
        let original_slot = store.read(&head, std::slice::from_ref(&pending)).unwrap();
        assert!(original_slot[0].is_some());

        let mut control = ObservedGroup::new(store.begin(Some("pending")).unwrap());
        let fuel = execute(&mut control, FULFILL);
        assert!(control.read_pending && control.deleted_pending);
        control.discard().unwrap();

        let restore =
            first_failed_budget_at(&store, "pending", FULFILL, fuel, |probe| probe.read_pending);
        let after_output = first_failed_budget_at(&store, "pending", FULFILL, fuel, |probe| {
            probe.output_bytes.contains(&2)
        });
        let mut group = ObservedGroup::new(store.begin(Some("pending")).unwrap());
        for (budget, read_pending) in [(restore - 1, false), (restore, true)] {
            assert_eq!(
                run_delivery(&mut group, COMPARTMENT, FULFILL, budget).unwrap(),
                exhausted(budget)
            );
            assert_eq!(group.read_pending, read_pending);
            assert_eq!(group.output_bytes, [9]);
        }
        assert_eq!(
            run_delivery(&mut group, COMPARTMENT, FULFILL, after_output).unwrap(),
            exhausted(after_output)
        );
        assert_eq!(group.output_bytes, [9, 2]);
        assert_eq!(store.snapshot().unwrap().unwrap(), head);
        assert_eq!(
            store.read(&head, std::slice::from_ref(&pending)).unwrap(),
            original_slot
        );
        assert!(store.batch(&head, "settled").unwrap().is_none());

        assert_eq!(execute(&mut group, FULFILL), fuel);
        publish(group, "settled");
        assert_outputs(&store, "pending", &[1, 3]);
        assert_outputs(&store, "settled", &[9, 2, 4]);
        let settled = store.snapshot().unwrap().unwrap();
        assert_eq!(store.read(&settled, &[pending]).unwrap(), [None]);
    }

    #[test]
    fn synchronous_fuel_exhaustion_never_enters_guest_handlers() {
        let source = "
            try {
                out(1);
                for (let i = 0; i < 12; i = i + 1) {}
                out(2);
            } catch { out(99); }
            finally { out(3); }
        ";
        let database = Fixture::new();
        {
            let store = database.open();
            let mut group = store.begin(None).unwrap();
            provision(&mut group, &[source]);
            publish(group, "ready");
        }
        let store = database.open();
        let head = store.snapshot().unwrap().unwrap();
        let mut control = ObservedGroup::new(store.begin(Some("ready")).unwrap());
        let fuel = execute(&mut control, source);
        assert_eq!(control.output_bytes, [1, 2, 3]);
        control.discard().unwrap();

        let budget = first_failed_budget_at(&store, "ready", source, fuel, |probe| {
            !probe.output_bytes.is_empty()
        });
        let mut group = ObservedGroup::new(store.begin(Some("ready")).unwrap());
        assert_eq!(
            run_delivery(&mut group, COMPARTMENT, source, budget).unwrap(),
            exhausted(budget)
        );
        assert_eq!(group.output_bytes, [1]);
        assert_eq!(store.snapshot().unwrap().unwrap(), head);
        assert!(store.batch(&head, "complete").unwrap().is_none());

        assert_eq!(execute(&mut group, source), fuel);
        publish(group, "complete");
        assert_outputs(&store, "complete", &[1, 2, 3]);
    }
}
