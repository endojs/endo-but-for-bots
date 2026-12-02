use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, NextHead, Publication, Store, StoreGroup, ASYNC_FORMAT},
    vm::{create_async_compartment, run_delivery, DeliveryProgress, Endowment, FuelAccounting},
};

const COMPARTMENT: u64 = 1;
const TAG: u32 = 7;
const BUDGET: u64 = 10_000;
const SCHEDULE: &str = "pigiron-script-work-3";
const OUT: &str = "function out(x) { emit(new Uint8Array([x])); }";

fn provision(group: &mut impl StoreGroup, sources: &[&str]) {
    create_async_compartment(
        group,
        COMPARTMENT,
        &[Endowment {
            name: "emit".into(),
            tag: TAG,
        }],
    )
    .unwrap();
    for source in std::iter::once(OUT).chain(sources.iter().copied()) {
        let artifact = compile_artifact_for_profile(source, ScriptProfile::Async)
            .unwrap_or_else(|error| panic!("compile {source}: {error:?}"));
        install_for_profile(group, COMPARTMENT, &artifact, ScriptProfile::Async)
            .unwrap_or_else(|error| panic!("install {source}: {error:?}"));
    }
    execute(group, OUT, BUDGET);
}

fn execute(group: &mut impl StoreGroup, source: &str, budget: u64) -> FuelAccounting {
    let progress = run_delivery(group, COMPARTMENT, source, budget).unwrap();
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("run {source}: {progress:?}");
    };
    assert_eq!(fuel.schedule, SCHEDULE);
    assert_eq!(fuel.initial, budget);
    assert_eq!(fuel.consumed + fuel.remaining, budget);
    fuel
}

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
            format_version: ASYNC_FORMAT.into(),
            consumer: Vec::new(),
        },
        &[],
    );
    assert!(matches!(result, Publication::Committed(_)), "{result:?}");
}

fn assert_outputs(store: &impl Store, revision: &str, expected: &[u8]) {
    let head = store.snapshot().unwrap().unwrap();
    assert_eq!(head.format_version, "3");
    let batch = store.batch(&head, revision).unwrap().unwrap();
    assert_eq!(batch.len(), expected.len(), "{batch:?}");
    for (output, byte) in batch.iter().zip(expected) {
        assert_eq!(output.tag, TAG);
        assert_eq!(output.payload, [*byte]);
    }
}

#[test]
fn thenable_adoption_and_a_second_await_obey_fifo_order() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    let setup = "
        globalThis.thenable = {};
        globalThis.thenGetter = function () {
            out(this === thenable ? 1 : 99);
            return function (resolve, reject) {
                out(this === thenable && resolve !== reject ? 3 : 99);
                resolve(6);
                reject(99);
            };
        };
    ";
    let source = "
        async function body() {
            out(await thenable);
            out(await 7);
            return { then: function (resolve) { out(8); resolve(9); } };
        }
        body().then(out, function () { out(99); });
        (new Promise(function (resolve) { resolve(4); })).then(out);
        (async function () { throw 5; })().then(function () { out(99); }, out);
        out(2);
    ";
    provision(&mut group, &[setup, source]);
    execute(&mut group, setup, BUDGET);
    define_test_getter(&mut group, "thenable", "then", "thenGetter");
    execute(&mut group, source, BUDGET);
    publish(group, "jobs");
    assert_outputs(&store, "jobs", &[1, 2, 3, 4, 5, 6, 7, 8, 9]);
}

#[test]
fn branded_await_reads_constructor_once_without_accessing_public_then() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    let setup = "
        let intrinsic = Promise;
        let marker = {};
        globalThis.awaited = new intrinsic(function (resolve) { resolve(3); });
        globalThis.throwing = new intrinsic(function (resolve) { resolve(99); });
        globalThis.constructorGetter = function () {
            out(this === awaited ? 1 : 99);
            return intrinsic;
        };
        globalThis.throwingGetter = function () { throw marker; };
        globalThis.thenGetter = function () { out(99); };
    ";
    let source = "
        let Promise = function () { out(99); };
        async function read(promise) { return await promise; }
        read(awaited).then(out);
        read(throwing).then(function () { out(99); }, function (reason) {
            out(reason === marker ? 4 : 99);
        });
        out(2);
    ";
    provision(&mut group, &[setup, source]);
    execute(&mut group, setup, BUDGET);
    define_test_getter(&mut group, "awaited", "constructor", "constructorGetter");
    define_test_getter(&mut group, "awaited", "then", "thenGetter");
    define_test_getter(&mut group, "throwing", "constructor", "throwingGetter");
    execute(&mut group, source, BUDGET);
    publish(group, "intrinsic");
    // The throwing constructor rejects before the first function's Resume settles its result.
    assert_outputs(&store, "intrinsic", &[1, 2, 4, 3]);
}

#[test]
fn throwing_then_getter_rejects_through_resume_with_original_reason() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    let setup = "
        let marker = {};
        globalThis.awaited = new Promise(function (resolve) { resolve(99); });
        globalThis.otherConstructor = function () {
            out(this === awaited ? 1 : 99);
            return function () { out(99); };
        };
        globalThis.throwingThen = function () {
            out(this === awaited ? 2 : 99);
            throw marker;
        };
    ";
    let source = "
        async function read() { return await awaited; }
        read().then(function () { out(99); }, function (reason) {
            out(reason === marker ? 5 : 99);
        });
        (new Promise(function (resolve) { resolve(4); })).then(out);
        out(3);
    ";
    provision(&mut group, &[setup, source]);
    execute(&mut group, setup, BUDGET);
    define_test_getter(&mut group, "awaited", "constructor", "otherConstructor");
    define_test_getter(&mut group, "awaited", "then", "throwingThen");
    execute(&mut group, source, BUDGET);
    publish(group, "reject");
    assert_outputs(&store, "reject", &[1, 2, 3, 4, 5]);
}

#[test]
fn returning_the_original_async_result_rejects_with_type_error() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    let source = "
        let original;
        async function returnOriginal() {
            await 0;
            return original;
        }
        original = returnOriginal();
        original.then(function () { out(99); }, function (reason) {
            out(reason.constructor === TypeError ? 2 : 99);
        });
        out(1);
    ";
    provision(&mut group, &[source]);
    execute(&mut group, source, BUDGET);
    publish(group, "self");
    assert_outputs(&store, "self", &[1, 2]);
}

// Accessor descriptors are installed by the fixture because the Script slice
// does not supply guest syntax for defining these getters.
fn define_test_getter(group: &mut impl StoreGroup, target: &str, name: &str, getter: &str) {
    use pigiron::{
        heap::{encode_value, Heap, Value},
        store::{Change, PointKey, Space},
        vm::compartment_global,
    };

    let global = compartment_global(group, COMPARTMENT).unwrap().unwrap();
    let mut heap = Heap::for_initialization(group);
    let object = heap
        .get_property(global, &target.encode_utf16().collect::<Vec<_>>())
        .unwrap();
    let Value::Object(object) = object else {
        panic!("expected a fixture object, got {object:?}");
    };
    let getter = heap
        .get_property(global, &getter.encode_utf16().collect::<Vec<_>>())
        .unwrap();
    let getter = encode_value(&getter);
    let mut key = vec![0x02];
    key.extend(object.to_bytes());
    key.extend(name.encode_utf16().flat_map(u16::to_be_bytes));
    let mut accessor = vec![0x08, 0x02, u8::try_from(getter.len()).unwrap()];
    accessor.extend(getter);
    group
        .stage_group(&[Change::Put(
            PointKey {
                space: Space::Heap,
                key,
            },
            accessor,
        )])
        .unwrap();
}

#[test]
fn async_functions_are_nonconstructible_and_resume_without_ambient_authority() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    let source = "
        async function first(one, two) {
            return await (globalThis.Date === undefined &&
                globalThis.process === undefined && globalThis.fetch === undefined &&
                globalThis.setTimeout === undefined ? 2 : 99);
        }
        out(first.name === 'first' && first.length === 2 &&
            first.prototype === undefined ? 1 : 99);
        first().then(out);
        (async function () { return new first(); })().then(
            function () { out(99); },
            function (reason) { out(reason.constructor === TypeError ? 3 : 99); }
        );
        (async function () { return first.constructor('return globalThis'); })().then(
            function () { out(99); },
            function (reason) { out(reason.constructor === TypeError ? 4 : 99); }
        );
    ";
    provision(&mut group, &[source]);
    execute(&mut group, source, BUDGET);
    publish(group, "authority");
    assert_outputs(&store, "authority", &[1, 3, 4, 2]);
}

#[test]
fn async_function_expression_name_and_length_are_guest_visible() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    let source = "
        let named = async function (one) {};
        out(named.name === 'named' && named.length === 1 ? 1 : 99);
        let holder = { method: async function (one, two) {} };
        out(holder.method.name === 'method' && holder.method.length === 2 ? 2 : 99);
        out((async function () {}).name === '' &&
            (async function (one, two, three) {}).length === 3 ? 3 : 99);
    ";
    provision(&mut group, &[source]);
    execute(&mut group, source, BUDGET);
    publish(group, "function-metadata");
    assert_outputs(&store, "function-metadata", &[1, 2, 3]);
}

#[test]
fn await_reaction_limit_is_a_resource_failure_and_rolls_back_prefix() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    let setup = "
        let release;
        let gate = new Promise(function (resolve) { release = resolve; });
        for (let index = 0; index < 1024; index = index + 1) {
            gate.then(undefined, undefined);
        }
        out(1);
    ";
    let suspend = "
        async function task() { out(2); out(await gate); }
        task();
    ";
    let release = "release(4); out(3);";
    provision(&mut group, &[setup, suspend, release]);
    execute(&mut group, setup, 1_000_000);
    let progress = run_delivery(&mut group, COMPARTMENT, suspend, BUDGET).unwrap();
    let DeliveryProgress::ResourceExhausted {
        resource: "promise-reactions",
        fuel,
    } = progress
    else {
        panic!("expected reaction limit, got {progress:?}");
    };
    assert_eq!(fuel.schedule, SCHEDULE);
    let short = fuel.consumed - 1;
    assert_eq!(
        run_delivery(&mut group, COMPARTMENT, suspend, short).unwrap(),
        exhausted(short)
    );
    execute(&mut group, release, 1_000_000);
    publish(group, "quota");
    assert_outputs(&store, "quota", &[1, 3]);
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

    const SETUP: &str = "
        let release;
        let gate = new Promise(function (resolve) { release = resolve; });
        let owner = { base: 20 };
        let bytes = new Uint8Array([0, 5, 0]);
        let left = bytes.subarray(0, 2);
        let right = bytes.subarray(1, 3);
        let change;
        let inspect;
        let start = function () {
            let captured = 30;
            change = function (n) { captured = n; };
            async function retained(value) {
                let argumentObject = arguments;
                value = 99;
                {
                    let local = this;
                    let before = left;
                    let alias = right;
                    let answer = (out(1), local.base) + await gate;
                    out(2);
                    before[1] = captured;
                    out(local === owner && this === owner && arguments === argumentObject &&
                        arguments[0] === 7 && value === 99 && before === left &&
                        alias === right && alias[0] === captured ? answer : 99);
                    return alias;
                }
            }
            owner.run = retained;
            inspect = function () { return captured; };
            return owner.run(7);
        };
        let result = start();
        result.then(function (view) { out(view === right ? view[0] : 99); });
    ";

    const SETTLE: &str = "change(40); release(3); out(9);";
    const EARLIER: &str = "out(8);";
    const VERIFY: &str = "
        release(99);
        out(inspect() === 40 && left[1] === 40 && owner.run.name === 'retained' &&
            owner.run.length === 1 ? 5 : 99);
        result.then(function (view) { out(view === right ? 6 : 99); });
    ";

    const SWITCH: &str = "
        let release;
        let gate = new Promise(function (resolve) { release = resolve; });
        async function choose() {
            switch (3) {
                case (out(1), 1):
                    out(99);
                    break;
                case await gate:
                    let selected = 2;
                    out(selected);
                    break;
                default:
                    out(99);
            }
            return 4;
        }
        choose().then(out);
        let update;
        async function clause() {
            switch (1) {
                case 1:
                    let retained = 10;
                    update = function () { retained = 20; };
                    out(5);
                    let value = await gate;
                    out(retained + value);
                    break;
                default:
                    out(99);
            }
            return 6;
        }
        clause().then(out);
    ";
    const SELECT: &str = "update(); release(3); out(3);";

    struct ObservedGroup<G> {
        inner: G,
        output_bytes: Vec<u8>,
        frame: Option<PointKey>,
        restored_slots: usize,
    }

    impl<G> ObservedGroup<G> {
        fn new(inner: G) -> Self {
            Self {
                inner,
                output_bytes: Vec::new(),
                frame: None,
                restored_slots: 0,
            }
        }
    }

    impl<G: StoreGroup> StoreGroup for ObservedGroup<G> {
        fn checkpoint_format(&self) -> &str {
            self.inner.checkpoint_format()
        }

        fn fail_group(&mut self) {
            self.inner.fail_group();
        }

        fn enable_async_format(&mut self) -> Result<(), StoreError> {
            self.inner.enable_async_format()
        }

        fn stage_group(&mut self, changes: &[Change]) -> Result<(), StoreError> {
            self.inner.stage_group(changes)
        }

        fn begin_delivery(&mut self) -> Result<(), StoreError> {
            self.output_bytes.clear();
            self.restored_slots = 0;
            self.inner.begin_delivery()
        }

        fn stage(&mut self, changes: &[Change], outputs: &[Output]) -> Result<(), StoreError> {
            self.inner.stage(changes, outputs)?;
            for output in outputs {
                self.output_bytes.extend(&output.payload);
            }
            for change in changes {
                if let Change::Put(key, _) = change {
                    if key.space == Space::Execution && key.key.starts_with(b"script-async-frame/")
                    {
                        self.frame = Some(key.clone());
                    }
                }
            }
            Ok(())
        }

        fn read(&mut self, keys: &[PointKey]) -> Result<Vec<Option<Vec<u8>>>, StoreError> {
            self.restored_slots += keys
                .iter()
                .filter(|key| {
                    key.space == Space::Execution && key.key.starts_with(b"script-async-scope/")
                })
                .count();
            self.inner.read(keys)
        }

        fn read_bounded(
            &mut self,
            key: &PointKey,
            max_bytes: usize,
        ) -> Result<Option<Vec<u8>>, StoreError> {
            if key.space == Space::Execution && key.key.starts_with(b"script-async-scope/") {
                self.restored_slots += 1;
            }
            self.inner.read_bounded(key, max_bytes)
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

        fn commit(self, next: NextHead, retire: &[String]) -> Publication {
            self.inner.commit(next, retire)
        }
    }

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            static SERIAL: AtomicUsize = AtomicUsize::new(0);
            loop {
                let directory = std::env::temp_dir().join(format!(
                    "pigiron-async-{}-{}",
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

    fn suspend(store: &SqliteStore, setup: &str, later: &[&str]) -> FuelAccounting {
        let mut group = store.begin(None).unwrap();
        let mut sources = vec![setup];
        sources.extend_from_slice(later);
        provision(&mut group, &sources);
        let fuel = execute(&mut group, setup, BUDGET);
        publish(group, "pending");
        fuel
    }

    fn verify(store: &SqliteStore) -> FuelAccounting {
        let mut group = store.begin(Some("settled")).unwrap();
        let fuel = execute(&mut group, VERIFY, BUDGET);
        publish(group, "verified");
        assert_outputs(store, "verified", &[5, 6]);
        fuel
    }

    #[test]
    fn cold_resume_preserves_activation_and_exact_fuel_after_replay() {
        let warm_directory = Fixture::new();
        let warm = warm_directory.open();
        let setup_fuel = suspend(&warm, SETUP, &[SETTLE, VERIFY, EARLIER]);
        assert_outputs(&warm, "pending", &[1]);
        let mut group = warm.begin(Some("pending")).unwrap();
        let earlier_fuel = execute(&mut group, EARLIER, BUDGET);
        let fuel = execute(&mut group, SETTLE, BUDGET);
        publish(group, "settled");
        assert_outputs(&warm, "settled", &[8, 9, 2, 23, 40]);
        let verify_fuel = verify(&warm);

        let cold_directory = Fixture::new();
        assert_eq!(
            suspend(&cold_directory.open(), SETUP, &[SETTLE, VERIFY, EARLIER]),
            setup_fuel
        );
        let cold = cold_directory.open();
        assert_outputs(&cold, "pending", &[1]);
        let before = cold.snapshot().unwrap().unwrap();
        // Find the first budget that reaches scope restoration using the
        // logical storage interface rather than implementation-specific fuel totals.
        let mut low = 0;
        let mut high = fuel.consumed - 1;
        while high - low > 1 {
            let middle = low + (high - low) / 2;
            let mut probe = ObservedGroup::new(cold.begin(Some("pending")).unwrap());
            assert!(matches!(
                run_delivery(&mut probe, COMPARTMENT, SETTLE, middle).unwrap(),
                DeliveryProgress::FuelExhausted { .. }
            ));
            if probe.restored_slots == 0 {
                low = middle;
            } else {
                high = middle;
            }
        }
        for (budget, restored) in [(low, false), (high, true)] {
            let mut probe = ObservedGroup::new(cold.begin(Some("pending")).unwrap());
            assert_eq!(
                run_delivery(&mut probe, COMPARTMENT, SETTLE, budget).unwrap(),
                exhausted(budget)
            );
            assert_eq!(probe.restored_slots > 0, restored);
            assert_eq!(probe.output_bytes, [9]);
        }
        assert_eq!(cold.snapshot().unwrap().unwrap(), before);
        let mut group = ObservedGroup::new(cold.begin(Some("pending")).unwrap());
        assert_eq!(execute(&mut group, EARLIER, BUDGET), earlier_fuel);
        let short = fuel.consumed - 1;
        assert_eq!(
            run_delivery(&mut group, COMPARTMENT, SETTLE, short).unwrap(),
            exhausted(short)
        );
        assert!(
            group.output_bytes.starts_with(&[9, 2]),
            "{:?}",
            group.output_bytes
        );
        assert_eq!(cold.snapshot().unwrap().unwrap(), before);
        assert!(cold.batch(&before, "settled").unwrap().is_none());

        assert_eq!(execute(&mut group, SETTLE, BUDGET), fuel);
        publish(group, "settled");
        assert_outputs(&cold, "settled", &[8, 9, 2, 23, 40]);
        assert_eq!(verify(&cold), verify_fuel);
        assert_eq!(cold.snapshot().unwrap(), warm.snapshot().unwrap());
    }

    #[test]
    fn malformed_frame_is_a_storage_failure_before_resumed_guest_effects() {
        let fixture = Fixture::new();
        let store = fixture.open();
        let mut group = ObservedGroup::new(store.begin(None).unwrap());
        provision(&mut group, &[SETUP, SETTLE]);
        execute(&mut group, SETUP, BUDGET);
        let frame_key = group.frame.take().expect("guest suspended a frame");
        publish(group, "pending");
        drop(store);

        let reopened = fixture.open();
        let head = reopened.snapshot().unwrap().unwrap();
        let [Some(header)]: [Option<Vec<u8>>; 1] = reopened
            .read(&head, std::slice::from_ref(&frame_key))
            .unwrap()
            .try_into()
            .unwrap()
        else {
            panic!("missing frame");
        };
        assert_eq!(header.len(), 101);
        for (field, range) in [
            ("Await offset", 36..40),
            ("home compartment", 48..56),
            ("result capability", 64..72),
            ("owner index", 81..89),
            ("operand count", 93..97),
        ] {
            let mut group = ObservedGroup::new(reopened.begin(Some("pending")).unwrap());
            let mut damaged = header.clone();
            damaged[range].fill(0xff);
            group
                .stage_group(&[Change::Put(frame_key.clone(), damaged)])
                .unwrap();
            let error = run_delivery(&mut group, COMPARTMENT, SETTLE, BUDGET).unwrap_err();
            assert_eq!(error.kind, StoreErrorKind::Corrupt, "{field}: {error}");
            assert!(
                !group.output_bytes.contains(&2),
                "{field}: {:?}",
                group.output_bytes
            );
        }
        let mut group = ObservedGroup::new(reopened.begin(Some("pending")).unwrap());
        group
            .stage_group(&[Change::Put(frame_key, vec![0; 4 * 1024 * 1024])])
            .unwrap();
        let before = reopened.work();
        let error = run_delivery(&mut group, COMPARTMENT, SETTLE, BUDGET).unwrap_err();
        assert_eq!(error.kind, StoreErrorKind::Corrupt);
        assert!(!group.output_bytes.contains(&2));
        let restored_bytes = reopened.work().read_bytes - before.read_bytes;
        assert!(restored_bytes < 16_384, "{restored_bytes} bytes read");
        assert_eq!(reopened.snapshot().unwrap().unwrap(), head);
        assert!(reopened.batch(&head, "settled").unwrap().is_none());
    }

    #[test]
    fn cold_resume_continues_switch_selection_without_repeating_case_effects() {
        let directory = Fixture::new();
        suspend(&directory.open(), SWITCH, &[SELECT]);
        let store = directory.open();
        let mut group = store.begin(Some("pending")).unwrap();
        execute(&mut group, SELECT, BUDGET);
        publish(group, "settled");
        assert_outputs(&store, "pending", &[1, 5]);
        assert_outputs(&store, "settled", &[3, 2, 23, 4, 6]);
    }
}
