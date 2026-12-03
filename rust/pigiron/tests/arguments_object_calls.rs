//! Strict arguments creation on ordinary, reflective and suspended call paths.
#![cfg(feature = "conformance-cli")]

#[allow(dead_code)]
#[path = "support/script_oracle.rs"]
mod script_oracle;

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, Store, StoreGroup},
    vm::{create_arguments_object_compartment, evaluate, DeliveryProgress, Evaluation},
};

use script_oracle::Outcome;

const PROFILE: ScriptProfile = ScriptProfile::ArgumentsObject;
const BUDGET: u64 = 1_000_000;

fn check(source: &str) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_arguments_object_compartment(&mut group, 1, &[]).unwrap();
    script_oracle::check(
        &mut group,
        PROFILE,
        source,
        Outcome::Value(pigiron::heap::Value::Bool(true)),
    );
}

#[test]
fn effective_arguments_follow_guest_calls_and_not_arrows() {
    check(
        r#"
        function f(x = (arguments[1] = 10), y = 20, ...r) {
            x = 11;
            r[0] = 12;
            return [x, y, arguments, r, () => arguments];
        }
        const a = f(undefined, 7, 8);
        const m = {f, method(x) { return arguments; }};
        const b = Reflect.apply(m.f.bind(null, undefined), m, [7, 8]);
        const c = m.f(...[undefined, 7, 8]);
        globalThis.arguments = "global";
        function pair({x}, ...tail) { return [x, tail, arguments]; }
        const d = pair({x: 9}, "extra");
        function F() { this.args = arguments; }
        const e = Reflect.construct(F.bind(null, -0), [Symbol.iterator]);
        a[0] === 11 && a[1] === 7 && a[2][0] === undefined &&
        a[2][1] === 10 && a[2][2] === 8 && a[2].length === 3 &&
        a[3][0] === 12 && a[4]() === a[2] &&
        b[1] === 7 && b[2][1] === 10 && b[2] !== a[2] &&
        c[2][2] === 8 && c[2] !== b[2] &&
        d[0] === 9 && d[2][0].x === 9 && d[2][1] === "extra" &&
        1 / e.args[0] === -Infinity && e.args[1] === Symbol.iterator &&
        m.method(4, 5)[1] === 5 && (() => arguments)() === "global" &&
        (() => (function () { return arguments[0]; })(9))() === 9;
        "#,
    );
}

#[test]
fn constructor_entry_builds_each_explicit_arguments_object() {
    check(
        r#"
        class Base {
            constructor(x) { this.base = arguments; }
        }
        class Explicit extends Base {
            constructor(x = arguments[1]) {
                const own = arguments;
                super(x, ...[11]);
                this.derived = own;
            }
        }
        class Synthesized extends Base {}
        const a = new Explicit(undefined, 7);
        const b = new Synthesized(8, 9);
        const tag = Object.prototype.toString;
        a.base !== a.derived && a.base.length === 2 && a.derived.length === 2 &&
        a.base[0] === 7 && a.base[1] === 11 &&
        a.derived[0] === undefined && a.derived[1] === 7 &&
        b.base[0] === 8 && b.base[1] === 9 &&
        tag.call(a.base) === "[object Arguments]" &&
        tag.call(a.derived) === "[object Arguments]" &&
        tag.call(b.base) === "[object Arguments]";
        "#,
    );
}

#[test]
fn arguments_exists_during_throwing_parameter_initializers() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_arguments_object_compartment(&mut group, 1, &[]).unwrap();
    let setup = r#"
        let gSaved;
        let aSaved;
        let gError;
        let aError;
        const sentinel = {};
        function fail() { throw sentinel; }
        function* gen(x = (gSaved = arguments, fail())) { throw 99; }
        async function asyncFn(x = (aSaved = arguments, fail())) { throw 99; }
        try { gen(undefined, 6); } catch (error) { gError = error; }
        asyncFn(undefined, 7).catch(error => { aError = error; });
        gError === sentinel && gSaved[1] === 6 && aSaved[1] === 7 &&
        gSaved !== aSaved && aError === undefined;
    "#;
    let verify =
        "aError === sentinel && Object.prototype.toString.call(aSaved) === '[object Arguments]';";
    for source in [setup, verify] {
        install(&mut group, source);
        assert!(matches!(
            evaluate_with(&mut group, source, BUDGET).1,
            Evaluation::Completed(pigiron::heap::Value::Bool(true))
        ));
    }
}

fn install(group: &mut impl StoreGroup, source: &str) {
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    install_for_profile(group, 1, &artifact, PROFILE).unwrap();
}

fn evaluate_with(group: &mut impl StoreGroup, source: &str, budget: u64) -> (u64, Evaluation) {
    let (progress, evaluation) = evaluate(group, 1, source, budget).unwrap();
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("unexpected delivery progress: {progress:?}");
    };
    let evaluation = evaluation.unwrap();
    assert!(
        matches!(evaluation, Evaluation::Completed(_)),
        "{evaluation:?}: {source}"
    );
    (fuel.consumed, evaluation)
}

#[test]
fn string_tariff_is_charged_for_each_occurrence_even_without_an_arguments_read() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_arguments_object_compartment(&mut group, 1, &[]).unwrap();
    let setup = r#"
        function only() {}
        let argument;
        const list = [];
        const one = "\ud800";
        const two = one + one;
        const four = two + two;
        const eight = four + four;
        const sixteen = eight + eight;
        const thirtyTwo = sixteen + sixteen;
        const sixtyFour = thirtyTwo + thirtyTwo;
        const sixtyFive = sixtyFour + one;
    "#;
    let assignments = [
        "argument = \"\";",
        "argument = one;",
        "argument = sixtyFour;",
        "argument = sixtyFive;",
    ];
    let direct = "only(argument, argument);";
    let fill = "list[0] = argument; list[1] = argument;";
    let reflect = "Reflect.apply(only, null, list);";
    for source in [setup, direct, fill, reflect]
        .into_iter()
        .chain(assignments)
    {
        install(&mut group, source);
    }
    evaluate_with(&mut group, setup, BUDGET);
    let [empty, one, sixty_four, sixty_five] = assignments.map(|assignment| {
        evaluate_with(&mut group, assignment, BUDGET);
        evaluate_with(&mut group, fill, BUDGET);
        [
            evaluate_with(&mut group, direct, BUDGET).0,
            evaluate_with(&mut group, reflect, BUDGET).0,
        ]
    });
    // Reflect charges each String during acquisition and handoff. The target
    // pays the same per-occurrence materialization credit in both call paths.
    assert_eq!(one, [empty[0] + 2, empty[1] + 6]);
    assert_eq!(sixty_four, one);
    assert_eq!(sixty_five, [empty[0] + 4, empty[1] + 12]);
}

#[test]
fn each_dynamic_producer_passes_its_full_count_and_string_record_to_the_target() {
    use pigiron::heap::Value;

    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_arguments_object_compartment(&mut group, 1, &[]).unwrap();
    let setup = r#"
        function collect() { return arguments; }
        let fullString = "\ud800";
        for (let i = 0; i < 16; i++) fullString = fullString + fullString;
    "#;
    let calls = [
        r#"
            const incoming = {length: 65536, 0: fullString, 65535: Symbol.iterator};
            var collected = Reflect.apply(collect, null, incoming);
        "#,
        r#"
            const spreadSource = [];
            spreadSource.length = 65536;
            spreadSource[0] = fullString;
            spreadSource[65535] = Symbol.iterator;
            collected = collect(...spreadSource);
        "#,
        r#"
            const bound = Reflect.apply(collect.bind, collect, {length: 65536, 1: fullString});
            collected = bound(Symbol.iterator);
        "#,
    ];
    let verify = r#"
        collected.length === 65536 && collected[0] === fullString &&
        collected[0].length === 65536 && collected[1] === undefined &&
        collected.hasOwnProperty("1") && collected[65535] === Symbol.iterator &&
        !collected.hasOwnProperty("65536");
    "#;
    let above = [
        (
            "Reflect.apply(collect, null, {length: 65537});",
            "reflect-list-elements",
        ),
        (
            "spreadSource.length = 65537; collect(...spreadSource);",
            "spread-entries",
        ),
        ("bound(Symbol.iterator, 1);", "bound-arguments"),
    ];
    for source in [setup, verify]
        .into_iter()
        .chain(calls)
        .chain(above.map(|(source, _)| source))
    {
        install(&mut group, source);
    }
    evaluate_with(&mut group, setup, BUDGET);
    for (call, (above_limit, expected)) in calls.into_iter().zip(above) {
        evaluate_with(&mut group, call, 5 * BUDGET);
        assert!(matches!(
            evaluate_with(&mut group, verify, BUDGET).1,
            Evaluation::Completed(Value::Bool(true))
        ));
        assert!(matches!(
            evaluate(&mut group, 1, above_limit, 5 * BUDGET).unwrap().0,
            DeliveryProgress::ResourceExhausted { resource, .. } if resource == expected
        ));
    }
}

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
mod sqlite {
    use super::{cold, evaluate_with, install, BUDGET};

    use pigiron::{
        heap::{encode_value, ObjectId, Value},
        sqlite::SqliteStore,
        store::{
            Change, NextHead, Output, PointKey, Publication, Space, StoreError, StoreErrorKind,
            StoreGroup,
        },
        vm::{create_arguments_object_compartment, evaluate, DeliveryProgress, Evaluation},
    };

    // An adapter-facing recorder that can fail immediately after the nth own
    // descriptor of a newly staged Arguments object has reached SQLite.
    #[derive(Default)]
    struct Trace {
        objects: Vec<[u8; 8]>,
        descriptors: Vec<PointKey>,
        bindings: Vec<PointKey>,
        outputs: Vec<u8>,
        fault_after: Option<usize>,
        proof_key: Option<PointKey>,
        read_proof: bool,
    }

    struct Observed<G> {
        inner: G,
        trace: Trace,
    }

    impl<G> Observed<G> {
        fn new(inner: G) -> Self {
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
            self.trace.outputs.extend(
                outputs
                    .iter()
                    .flat_map(|output| output.payload.iter().copied()),
            );
            for change in changes {
                let Change::Put(key, bytes) = change else {
                    continue;
                };
                if key.space == Space::Execution
                    && key.key.starts_with(b"script-scope/")
                    && key.key.ends_with(b"arguments")
                {
                    assert_eq!(bytes[0], 2, "initialized immutable cell");
                    self.trace.bindings.push(key.clone());
                }
                if key.space != Space::Heap || key.key.len() < 9 {
                    continue;
                }
                let id = key.key[1..9].try_into().unwrap();
                match (key.key[0], key.key.len(), bytes.as_slice()) {
                    (1, 9, [0x1d]) => self.trace.objects.push(id),
                    (2 | 8, _, _) if self.trace.objects.contains(&id) => {
                        self.trace.descriptors.push(key.clone());
                        if self.trace.fault_after == Some(self.trace.descriptors.len()) {
                            return Err(StoreError {
                                kind: StoreErrorKind::Storage,
                                diagnostic: "injected arguments descriptor failure".into(),
                            });
                        }
                    }
                    _ => {}
                }
            }
            Ok(())
        }

        fn read(&mut self, keys: &[PointKey]) -> Result<Vec<Option<Vec<u8>>>, StoreError> {
            if let Some(key) = &self.trace.proof_key {
                self.trace.read_proof |= keys.contains(key);
            }
            self.inner.read(keys)
        }

        fn read_bounded(
            &mut self,
            key: &PointKey,
            limit: usize,
        ) -> Result<Option<Vec<u8>>, StoreError> {
            self.trace.read_proof |= self.trace.proof_key.as_ref() == Some(key);
            self.inner.read_bounded(key, limit)
        }

        fn read_artifact_len(
            &mut self,
            key: &PointKey,
            limit: usize,
        ) -> Result<Option<usize>, StoreError> {
            self.inner.read_artifact_len(key, limit)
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

    fn publish(group: impl StoreGroup, revision: &str) {
        assert!(matches!(
            group.commit(
                NextHead {
                    revision: revision.into(),
                    format_version: "36".into(),
                    consumer: vec![],
                },
                &[],
            ),
            Publication::Committed(_)
        ));
    }

    #[test]
    fn cold_simple_and_non_simple_suspensions_authenticate_and_reuse_arguments_cell() {
        let fixture = cold::Fixture::new();
        let setup = r#"
            var release;
            const gate = new Promise(resolve => { release = resolve; });
            let results = 0;
            async function simple(x) {
                const first = arguments;
                const get = async () => { await gate; return arguments; };
                if (await get() === first && first[0] === x) results++;
            }
            async function patterned(x = arguments[1]) {
                const first = arguments;
                await gate;
                if (arguments === first && first[1] === x) results++;
            }
            function* plain(x) {
                const first = arguments;
                yield first;
                return arguments === first && first[0] === x;
            }
            function* defaulted(x = arguments[1]) {
                const first = arguments;
                yield first;
                return arguments === first && first[1] === x;
            }
            simple(3);
            patterned(undefined, 4);
            const a = plain(5);
            const b = defaulted(undefined, 6);
            const ga = a.next().value;
            const gb = b.next().value;
            const lookalike = {};
            Object.defineProperty(lookalike, "callee", Object.getOwnPropertyDescriptor(ga, "callee"));
            lookalike;
        "#;
        let resumes = ["release(0);", "a.next().value;", "b.next().value;"];
        let verify = "results === 2 && ga[0] === 5 && gb[1] === 6;";
        let store = SqliteStore::open(fixture.path()).unwrap();
        let mut group = store.begin(None).unwrap();
        create_arguments_object_compartment(&mut group, 1, &[]).unwrap();
        for source in [setup, verify].into_iter().chain(resumes) {
            install(&mut group, source);
        }
        let mut group = Observed::new(group);
        let (_, Evaluation::Completed(lookalike @ Value::Object(_))) =
            evaluate_with(&mut group, setup, BUDGET)
        else {
            panic!("missing ordinary lookalike");
        };
        let bindings = group.trace.bindings.clone();
        let objects = group.trace.objects.clone();
        assert_eq!(bindings.len(), 4);
        assert_eq!(objects.len(), 4);
        publish(group, "parked");
        drop(store);

        let store = SqliteStore::open(fixture.path()).unwrap();
        let head = store.snapshot().unwrap().unwrap();
        let records = store.read(&head, &bindings).unwrap();
        let callee_name: Vec<_> = "callee".encode_utf16().flat_map(u16::to_be_bytes).collect();
        for (((binding, record), &id), resume) in bindings
            .iter()
            .zip(records)
            .zip(&objects)
            .zip([resumes[0], resumes[0], resumes[1], resumes[2]])
        {
            let record = record.unwrap();
            assert_eq!(record[0], 2);
            let callee = PointKey {
                space: Space::Heap,
                key: cold::heap_key(2, ObjectId::from_bytes(id), &callee_name),
            };
            let reject = |change, diagnostic: Option<&str>| {
                let mut damaged = store.begin(Some("parked")).unwrap();
                damaged.stage_group(&[change]).unwrap();
                let error = evaluate(&mut damaged, 1, resume, BUDGET).unwrap_err();
                assert_eq!(error.kind, StoreErrorKind::Corrupt);
                if let Some(diagnostic) = diagnostic {
                    assert!(error.diagnostic.contains(diagnostic), "{error}");
                }
                assert_eq!(store.snapshot().unwrap().unwrap(), head);
            };
            let mut mutable = record;
            mutable[0] = 3;
            reject(
                Change::Put(binding.clone(), mutable),
                Some("invalid continuation scope binding"),
            );
            let cell = |value: &Value| [&[2][..], encode_value(value).as_slice()].concat();
            reject(
                Change::Put(binding.clone(), cell(&Value::Undefined)),
                Some("invalid continuation arguments reference"),
            );
            reject(Change::Put(binding.clone(), cell(&lookalike)), None);
            reject(Change::Delete(callee.clone()), None);
            let mut callee_record = store
                .read(&head, std::slice::from_ref(&callee))
                .unwrap()
                .pop()
                .flatten()
                .unwrap();
            let mut configurable = callee_record.clone();
            configurable[1] = 2;
            reject(Change::Put(callee.clone(), configurable), None);
            reject(
                Change::Put(callee.clone(), vec![8; 65_536]),
                Some("point record exceeds encoded length bound"),
            );
            callee_record.truncate(3 + usize::from(callee_record[2]));
            reject(Change::Put(callee, callee_record), None);
        }

        let callee = PointKey {
            space: Space::Heap,
            key: cold::heap_key(2, ObjectId::from_bytes(objects[2]), &callee_name),
        };
        let mut observed = Observed::new(store.begin(Some("parked")).unwrap());
        let mut low = 0;
        let mut high = evaluate_with(&mut observed, resumes[1], BUDGET).0;
        observed.discard().unwrap();
        let reads_callee = |budget| {
            let mut probe = Observed::new(store.begin(Some("parked")).unwrap());
            probe.trace.proof_key = Some(callee.clone());
            let (progress, _) = evaluate(&mut probe, 1, resumes[1], budget).unwrap();
            let reads = probe.trace.read_proof;
            probe.discard().unwrap();
            (progress, reads)
        };
        while high - low > 1 {
            let middle = low + (high - low) / 2;
            if reads_callee(middle).1 {
                high = middle;
            } else {
                low = middle;
            }
        }
        let (progress, reads) = reads_callee(low);
        assert!(matches!(progress, DeliveryProgress::FuelExhausted { .. }));
        assert!(!reads);
        assert!(reads_callee(high).1);
        assert_eq!(store.snapshot().unwrap().unwrap(), head);

        let mut group = Observed::new(store.begin(Some("parked")).unwrap());
        evaluate_with(&mut group, resumes[0], BUDGET);
        for source in [resumes[1], resumes[2], verify] {
            assert!(matches!(
                evaluate_with(&mut group, source, BUDGET).1,
                Evaluation::Completed(Value::Bool(true))
            ));
        }
        assert!(group.trace.objects.is_empty());
        assert!(group.trace.bindings.is_empty());
    }

    #[test]
    fn each_construction_boundary_precedes_writes_and_aborts_the_delivery() {
        let fixture = cold::Fixture::new();
        let setup = r#"
            var writes = 0;
            var jobs = 0;
            function target() { return arguments; }
            const long = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789abc";
        "#;
        let invoke = r#"
            writes++;
            Promise.resolve(0).then(() => { jobs++; out(new Uint8Array([7])); });
            out(new Uint8Array([3]));
            try { target(long, 9); } catch (error) { writes = 100; }
        "#;
        let verify = "writes === 0 && jobs === 0;";
        let settled = "writes === 1 && jobs === 1;";
        let store = SqliteStore::open(fixture.path()).unwrap();
        let mut group = store.begin(None).unwrap();
        create_arguments_object_compartment(
            &mut group,
            1,
            &[pigiron::vm::Endowment {
                name: "out".into(),
                tag: 36,
            }],
        )
        .unwrap();
        for source in [setup, invoke, verify, settled] {
            install(&mut group, source);
        }
        evaluate_with(&mut group, setup, BUDGET);
        publish(group, "before");
        let head = store.snapshot().unwrap().unwrap();

        let mut baseline = Observed::new(store.begin(Some("before")).unwrap());
        let exact = evaluate_with(&mut baseline, invoke, BUDGET).0;
        let expected_id = baseline.trace.objects[0];
        let expected_descriptors = baseline.trace.descriptors.clone();
        assert_eq!(expected_descriptors.len(), 5);
        assert_eq!(baseline.trace.outputs, [3, 7]);
        baseline.discard().unwrap();

        let mut boundaries = Vec::new();
        for phase in 1..=expected_descriptors.len() {
            let mut low = 0;
            let mut high = exact;
            while high - low > 1 {
                let middle = low + (high - low) / 2;
                let mut probe = Observed::new(store.begin(Some("before")).unwrap());
                evaluate(&mut probe, 1, invoke, middle).unwrap();
                if probe.trace.descriptors.len() < phase {
                    low = middle;
                } else {
                    high = middle;
                }
                probe.discard().unwrap();
            }

            for (budget, completed_phases) in [(low, phase - 1), (high, phase)] {
                let mut probe = Observed::new(store.begin(Some("before")).unwrap());
                let (progress, _) = evaluate(&mut probe, 1, invoke, budget).unwrap();
                let DeliveryProgress::FuelExhausted { fuel } = progress else {
                    panic!("unexpected delivery progress: {progress:?}");
                };
                if budget == low {
                    assert_eq!(fuel.remaining, if phase == 2 { 2 } else { 0 });
                }
                assert_eq!(
                    probe.trace.descriptors,
                    expected_descriptors[..completed_phases]
                );
                assert_eq!(
                    probe.trace.objects.len(),
                    usize::from(completed_phases != 0)
                );
                assert_eq!(probe.trace.outputs, [3]);
                assert!(matches!(
                    evaluate_with(&mut probe, verify, BUDGET).1,
                    Evaluation::Completed(Value::Bool(true))
                ));
                probe.discard().unwrap();
            }
            boundaries.push(high);
        }
        assert_eq!(
            boundaries
                .windows(2)
                .map(|pair| pair[1] - pair[0])
                .collect::<Vec<_>>(),
            [3, 1, 1, 1]
        );

        let mut failure = Observed::new(store.begin(Some("before")).unwrap());
        failure.trace.fault_after = Some(2);
        let error = evaluate(&mut failure, 1, invoke, BUDGET).unwrap_err();
        assert_eq!(error.kind, StoreErrorKind::Storage);
        assert_eq!(error.diagnostic, "injected arguments descriptor failure");
        assert_eq!(failure.trace.descriptors, expected_descriptors[..2]);
        assert_eq!(failure.trace.outputs, [3]);
        failure.discard().unwrap();
        assert_eq!(store.snapshot().unwrap().unwrap(), head);
        assert!(store.batch(&head, "retried").unwrap().is_none());

        let mut retry = Observed::new(store.begin(Some("before")).unwrap());
        assert_eq!(evaluate_with(&mut retry, invoke, exact).0, exact);
        assert_eq!(retry.trace.objects, [expected_id]);
        assert_eq!(retry.trace.descriptors, expected_descriptors);
        assert_eq!(retry.trace.outputs, [3, 7]);
        assert!(matches!(
            evaluate_with(&mut retry, settled, BUDGET).1,
            Evaluation::Completed(Value::Bool(true))
        ));
        publish(retry, "retried");
    }
}
