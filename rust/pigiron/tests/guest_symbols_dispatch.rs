//! Guest-observable profile 19 Symbol semantics.

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{
        Change, MemoryStore, NextHead, Output, PointKey, Publication, Store, StoreError,
        StoreGroup, GUEST_SYMBOLS_FORMAT,
    },
    vm::{create_guest_symbols_compartment, run_delivery, DeliveryProgress, Endowment},
};

fn check(source: &str, count: usize) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_guest_symbols_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: 19,
        }],
    )
    .unwrap();
    let profile = ScriptProfile::GuestSymbols;
    let artifact = compile_artifact_for_profile(source, profile).unwrap();
    install_for_profile(&mut group, 1, &artifact, profile).unwrap();
    let progress = run_delivery(&mut group, 1, source, 1_000_000).unwrap();
    assert!(
        matches!(progress, DeliveryProgress::Quiescent { fuel } if fuel.schedule == "pigiron-script-work-19"),
        "{progress:?}"
    );
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "checked".into(),
                format_version: GUEST_SYMBOLS_FORMAT.into(),
                consumer: Vec::new(),
            },
            &[],
        ),
        Publication::Committed(_)
    ));
    let head = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&head, "checked").unwrap().unwrap_or_default();
    assert_eq!(batch.len(), 1, "{batch:?}");
    assert_eq!(batch[0].tag, 19);
    assert_eq!(batch[0].payload, vec![1; count]);
}

#[test]
fn creation_registry_and_extraction_distinguish_the_three_identity_domains() {
    check(
        r#"
        const no = Symbol(), empty = Symbol(''), a = Symbol('x'), b = Symbol('x');
        const spelling = '\uD800\u0000X';
        let calls = 0, reentrant;
        const registered = Symbol.for({
            [Symbol.toPrimitive](hint) {
                if (hint !== 'string') throw 1;
                calls++;
                reentrant = Symbol.for(spelling);
                return spelling;
            }
        });
        const wellKnown = Symbol.iterator;
        const wrapper = new Object(registered);
        const get = Object.getOwnPropertyDescriptor(Symbol.prototype, 'description').get;
        const valueOf = Symbol.prototype.valueOf;
        const asString = Symbol.prototype.toString;
        const unbox = Symbol.prototype[Symbol.toPrimitive];
        const initial = Object.getPrototypeOf(wrapper) === Symbol.prototype
            && Object.getOwnPropertyNames(wrapper).length === 0
            && Object.isExtensible(wrapper)
            && Object.prototype.toString.call(wrapper) === '[object Symbol]';
        Object.setPrototypeOf(wrapper, null);
        let errors = 0;
        try { Symbol.keyFor(wrapper); } catch (e) { if (e instanceof TypeError) errors++; }
        try { get.call(Symbol.prototype); } catch (e) { if (e instanceof TypeError) errors++; }
        try { valueOf.call(Object.create(Symbol.prototype)); } catch (e) { if (e instanceof TypeError) errors++; }
        try { Symbol(wellKnown); } catch (e) { if (e instanceof TypeError) errors++; }
        try { new String(a); } catch (e) { if (e instanceof TypeError) errors++; }
        try { String(Object(a)); } catch (e) { if (e instanceof TypeError) errors++; }
        let evaluated = 0;
        try {
            new Symbol((evaluated++, { toString() { throw 1; } }));
        } catch (e) { if (e instanceof TypeError) errors++; }
        emit(new Uint8Array([
            typeof a === 'symbol' && !!a && a !== b && a === a && no !== Symbol(undefined),
            no.description === undefined && empty.description === '' && String(no) === 'Symbol()',
            Symbol.keyFor(empty) === undefined && Symbol.keyFor(wellKnown) === undefined,
            wellKnown.description === 'Symbol.iterator' && String(wellKnown) === 'Symbol(Symbol.iterator)',
            registered === reentrant && registered === Symbol.for(spelling) && calls === 1,
            registered !== Symbol(spelling) && Symbol.for('Symbol.iterator') !== wellKnown,
            Symbol.keyFor.call(null, registered) === spelling && Symbol.keyFor(Symbol.for('')) === '',
            Symbol.keyFor(Symbol.for()) === 'undefined',
            initial && get.call(wrapper) === spelling && valueOf.call(wrapper) === registered,
            unbox.call(wrapper, {}) === registered && asString.call(wrapper) === 'Symbol(' + spelling + ')',
            Object.prototype.toString.call(wrapper) === '[object Object]' && Object(registered) !== wrapper,
            errors === 7 && evaluated === 1,
            Object.prototype.valueOf.call(registered).valueOf() === registered
                && Object.prototype.valueOf.call(wellKnown).valueOf() === wellKnown
                && Object.prototype.valueOf.call(registered) !== Object.prototype.valueOf.call(registered),
            Object.prototype.isPrototypeOf.call(registered, {}) === false
                && Object.prototype.isPrototypeOf.call(wellKnown, 1) === false
        ]));
        "#,
        14,
    );
}

#[test]
fn conversion_hints_identity_scopes_and_computed_names_are_observable() {
    check(
        r#"
        const a = Symbol('a'), b = Symbol('a'), no = Symbol(), empty = Symbol('');
        let log = '', comparisons = true;
        const coercer = {
            [Symbol.toPrimitive](hint) {
                log += hint + '/';
                comparisons = comparisons && a === a && a !== b;
                return a;
            }
        };
        const both = a == coercer && coercer == a && !(a === coercer);
        let errors = 0;
        try { coercer + 1; } catch (e) { if (e instanceof TypeError) errors++; }
        try { +coercer; } catch (e) { if (e instanceof TypeError) errors++; }
        try { Symbol(coercer); } catch (e) { if (e instanceof TypeError) errors++; }
        try { Symbol.for(coercer); } catch (e) { if (e instanceof TypeError) errors++; }
        const property = { [a]: 3 };
        const read = property[coercer];
        const obj = { [no]() {}, [empty]: function () {}, get [a]() {} };
        const getter = Object.getOwnPropertyDescriptor(obj, a).get;
        emit(new Uint8Array([
            both && comparisons && errors === 4 && read === 3,
            log === 'default/default/default/number/string/string/string/',
            obj[no].name === '' && obj[empty].name === '[]' && getter.name === 'get [a]',
            getter.bind(null).name === 'bound get [a]',
            property[Object(a)] === 3
        ]));
        "#,
        5,
    );
}

#[test]
fn array_like_callbacks_observe_one_genuine_wrapper_with_normal_mutations() {
    check(
        r#"
        const first = Symbol('first');
        let skipped = 0;
        Array.prototype.forEach.call(first, () => skipped++);
        const wrapper = Object(first);
        wrapper[0] = 41;
        wrapper[1] = 42;
        wrapper.length = 2;
        let saved, visits = 0, valid = true;
        Array.prototype.forEach.call(wrapper, (value, index, boxed) => {
            if (index === 0) {
                saved = boxed;
                boxed.marker = 13;
            }
            valid = valid && boxed === saved && boxed.marker === 13
                && boxed.valueOf() === first && value === 41 + index;
            visits++;
        });
        const mapped = Array.prototype.map.call(wrapper, (value, index, boxed) => {
            valid = valid && boxed === wrapper && boxed.marker === 13 && index === value - 41;
            return value + 1;
        });
        const empty = Array.prototype.map.call(first, () => skipped++);
        let separatorCalls = 0;
        const joined = Array.prototype.join.call(first, {
            toString() { separatorCalls++; return '-'; }
        });
        emit(new Uint8Array([
            valid && visits === 2 && skipped === 0,
            saved === wrapper && saved !== Object(first),
            empty.length === 0 && joined === '' && separatorCalls === 1,
            mapped.length === 2 && mapped[0] === 42 && mapped[1] === 43
        ]));
        "#,
        4,
    );
}

#[test]
fn equality_probes_are_ordered_local_and_independent_of_publication() {
    const SETUP: &str = r#"
        const s = Symbol('same'), t = Symbol('same');
        const object = { [Symbol.toPrimitive]() {
            if (t === t && s !== t) return t;
            throw 1;
        } };
    "#;
    const SOURCE: &str = "s === s; s === t; s !== null; s != object;";
    let store = MemoryStore::new();
    let profile = ScriptProfile::GuestSymbols;
    let mut inner = store.begin(None).unwrap();
    create_guest_symbols_compartment(&mut inner, 1, &[]).unwrap();
    let mut group = SymbolTrace {
        inner,
        probes: Vec::new(),
        work: SymbolWork::default(),
    };
    for source in [SETUP, SOURCE] {
        let artifact = compile_artifact_for_profile(source, profile).unwrap();
        install_for_profile(&mut group, 1, &artifact, profile).unwrap();
    }
    assert!(matches!(
        run_delivery(&mut group, 1, SETUP, 100_000).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));

    group.probes.clear();
    let warm = run_delivery(&mut group, 1, SOURCE, 100_000).unwrap();
    // Three strict comparisons, then the outer loose comparison left operand,
    // the callback's two strict comparisons, and the coerced right operand.
    assert_eq!(group.probes, [1, 1, 2, 1, 1, 2, 1, 2, 2]);
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "symbols".into(),
                format_version: GUEST_SYMBOLS_FORMAT.into(),
                consumer: Vec::new(),
            },
            &[],
        ),
        Publication::Committed(_)
    ));
    let head = store.snapshot().unwrap().unwrap();
    let mut reopened = SymbolTrace {
        inner: store.begin(Some(&head.revision)).unwrap(),
        probes: Vec::new(),
        work: SymbolWork::default(),
    };
    let cold = run_delivery(&mut reopened, 1, SOURCE, 100_000).unwrap();
    assert_eq!(cold, warm);
    assert_eq!(reopened.probes, [1, 1, 2, 1, 1, 2, 1, 2, 2]);
}

#[test]
fn primitive_get_v_charges_elided_boxing_and_checks_metadata_on_a_miss() {
    use pigiron::store::{Space, StoreErrorKind};

    const SETUP: &str = "const s = Symbol(), t = Symbol.iterator;";
    const DYNAMIC: &str = "s.missing;";
    const WELL_KNOWN: &str = "t.missing;";
    const EARLY_RETURN: &str = "Object.prototype.isPrototypeOf.call(s, 1);";
    const PROTOTYPE_CHECK: &str = "Object.prototype.isPrototypeOf.call(s, {});";
    const MAP_JOIN: &str = "Array.prototype.map.call(s, x => x); Array.prototype.join.call(s);";
    const DELETE: &str = "delete s.missing;";
    let store = MemoryStore::new();
    let mut inner = store.begin(None).unwrap();
    create_guest_symbols_compartment(&mut inner, 1, &[]).unwrap();
    for source in [
        SETUP,
        DYNAMIC,
        WELL_KNOWN,
        EARLY_RETURN,
        PROTOTYPE_CHECK,
        MAP_JOIN,
        DELETE,
    ] {
        let profile = ScriptProfile::GuestSymbols;
        let artifact = compile_artifact_for_profile(source, profile).unwrap();
        install_for_profile(&mut inner, 1, &artifact, profile).unwrap();
    }
    run_delivery(&mut inner, 1, SETUP, 100_000).unwrap();
    let mut group = SymbolTrace {
        inner,
        probes: Vec::new(),
        work: SymbolWork::default(),
    };
    let DeliveryProgress::Quiescent { fuel: dynamic } =
        run_delivery(&mut group, 1, DYNAMIC, 100_000).unwrap()
    else {
        panic!("dynamic miss did not finish")
    };
    assert_eq!(group.probes, [1]);
    let DeliveryProgress::Quiescent { fuel: well_known } =
        run_delivery(&mut group, 1, WELL_KNOWN, 100_000).unwrap()
    else {
        panic!("well-known miss did not finish")
    };
    assert_eq!(group.probes, [1]);
    assert_eq!(dynamic.consumed, well_known.consumed + 1);
    assert!(matches!(
        run_delivery(&mut group, 1, DYNAMIC, dynamic.consumed - 1).unwrap(),
        DeliveryProgress::FuelExhausted { .. }
    ));
    assert!(matches!(
        run_delivery(&mut group, 1, DYNAMIC, dynamic.consumed).unwrap(),
        DeliveryProgress::Quiescent { fuel } if fuel.remaining == 0
    ));

    group.probes.clear();
    assert!(matches!(
        run_delivery(&mut group, 1, MAP_JOIN, 100_000).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    assert_eq!(group.probes, [1, 1]);
    assert_eq!(group.work.wrapper_writes, 2);
    group.probes.clear();
    assert!(matches!(
        run_delivery(&mut group, 1, DELETE, 100_000).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    assert_eq!(group.probes, [1]);
    assert_eq!(group.work.wrapper_writes, 2);
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "ready".into(),
                format_version: GUEST_SYMBOLS_FORMAT.into(),
                consumer: vec![],
            },
            &[]
        ),
        Publication::Committed(_)
    ));
    let mut key = b"script-symbol-meta/".to_vec();
    key.extend(1_u64.to_be_bytes());
    let key = PointKey {
        space: Space::Execution,
        key,
    };
    for source in [DYNAMIC, PROTOTYPE_CHECK, DELETE] {
        let mut group = store.begin(Some("ready")).unwrap();
        group.stage_group(&[Change::Delete(key.clone())]).unwrap();
        assert!(matches!(
            run_delivery(&mut group, 1, EARLY_RETURN, 100_000).unwrap(),
            DeliveryProgress::Quiescent { .. }
        ));
        let error = run_delivery(&mut group, 1, source, 100_000).unwrap_err();
        assert_eq!(error.kind, StoreErrorKind::Corrupt);
        assert!(error.diagnostic.contains("missing Symbol metadata"));
    }
}

#[test]
fn gas_stops_before_counter_probe_and_before_the_atomic_spelling_write() {
    const SETUP: &str = "function out(x) { emit(new Uint8Array([x])); }";
    let source = format!(
        "out(1); const symbol = Symbol.for({{ toString() {{ out(2); return {:?}; }} }}); out(3);",
        "x".repeat(65)
    );
    let store = MemoryStore::new();
    let mut inner = store.begin(None).unwrap();
    create_guest_symbols_compartment(
        &mut inner,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: 19,
        }],
    )
    .unwrap();
    for source in [SETUP, &source] {
        let artifact = compile_artifact_for_profile(source, ScriptProfile::GuestSymbols).unwrap();
        install_for_profile(&mut inner, 1, &artifact, ScriptProfile::GuestSymbols).unwrap();
    }
    run_delivery(&mut inner, 1, SETUP, 100_000).unwrap();
    assert!(matches!(
        inner.commit(
            NextHead {
                revision: "ready".into(),
                format_version: GUEST_SYMBOLS_FORMAT.into(),
                consumer: vec![],
            },
            &[]
        ),
        Publication::Committed(_)
    ));

    let mut group = SymbolTrace {
        inner: store.begin(Some("ready")).unwrap(),
        probes: Vec::new(),
        work: SymbolWork::default(),
    };
    let mut previous_work = SymbolWork::default();
    let mut in_callback = None;
    let mut before_counter = None;
    let mut before_write = None;
    for budget in 1..512 {
        group.work = SymbolWork::default();
        let progress = run_delivery(&mut group, 1, &source, budget).unwrap();
        if previous_work.output == [1] && group.work.output == [1, 2] {
            in_callback = Some((budget - 1, previous_work.clone()));
        }
        if previous_work.counters == 0 && group.work.counters == 1 {
            before_counter = Some((budget - 1, previous_work.clone()));
        }
        if previous_work.writes == 0 && group.work.writes == 4 {
            before_write = Some((budget - 1, previous_work.clone()));
        }
        if matches!(progress, DeliveryProgress::Quiescent { .. }) {
            break;
        }
        assert!(matches!(progress, DeliveryProgress::FuelExhausted { .. }));
        previous_work = group.work.clone();
    }
    let (callback_budget, callback) = in_callback.unwrap();
    let (counter_budget, counter) = before_counter.unwrap();
    let (write_budget, write) = before_write.unwrap();
    assert!(callback_budget < counter_budget && counter_budget < write_budget);
    assert_eq!(callback.forward_reads, 0);
    assert_eq!(callback.output, [1]);
    assert_eq!(counter.forward_reads, 1);
    assert_eq!(counter.candidate_reads, 0);
    assert_eq!(counter.output, [1, 2]);
    assert_eq!(write.counters, 1);
    assert_eq!(write.candidate_reads, 2);
    assert_eq!(write.writes, 0);
    assert_eq!(write.output, [1, 2]);
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "done".into(),
                format_version: GUEST_SYMBOLS_FORMAT.into(),
                consumer: vec![],
            },
            &[]
        ),
        Publication::Committed(_)
    ));
    let head = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&head, "done").unwrap().unwrap();
    let delivery = batch
        .iter()
        .flat_map(|output| output.payload.iter().copied())
        .collect::<Vec<_>>();
    assert_eq!(delivery, [1, 2, 3]);
    let mut group = store.begin(Some("done")).unwrap();
    assert_eq!(
        group
            .read_bounded(
                &PointKey {
                    space: pigiron::store::Space::Allocation,
                    key: b"script-symbol".to_vec()
                },
                8
            )
            .unwrap(),
        Some(1_u64.to_be_bytes().to_vec())
    );
}

#[derive(Clone, Default)]
struct SymbolWork {
    counters: usize,
    candidate_reads: usize,
    forward_reads: usize,
    writes: usize,
    wrapper_writes: usize,
    output: Vec<u8>,
}

struct SymbolTrace<G> {
    inner: G,
    probes: Vec<u64>,
    work: SymbolWork,
}

impl<G: StoreGroup> StoreGroup for SymbolTrace<G> {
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
        self.work.writes += changes
            .iter()
            .filter(|change| {
                if let Change::Put(key, _) = change {
                    key.key == b"script-symbol" || key.key.starts_with(b"script-symbol-")
                } else {
                    false
                }
            })
            .count();
        self.work.wrapper_writes += changes.iter().filter(|change| {
            matches!(change, Change::Put(key, _) if key.key.starts_with(b"script-symbol-wrapper/"))
        }).count();
        self.work.output.extend(
            outputs
                .iter()
                .flat_map(|output| output.payload.iter().copied()),
        );
        Ok(())
    }
    fn read(&mut self, keys: &[PointKey]) -> Result<Vec<Option<Vec<u8>>>, StoreError> {
        assert!(keys
            .iter()
            .all(|key| !key.key.starts_with(b"script-symbol-")));
        self.inner.read(keys)
    }
    fn read_bounded(
        &mut self,
        key: &PointKey,
        width: usize,
    ) -> Result<Option<Vec<u8>>, StoreError> {
        let value = self.inner.read_bounded(key, width)?;
        if key.key == b"script-symbol" {
            assert_eq!(width, 8);
            self.work.counters += 1;
        } else if key.key.starts_with(b"script-symbol-registry/") {
            assert_eq!(width, 8);
            self.work.forward_reads += 1;
        }
        if let Some(suffix) = key.key.strip_prefix(b"script-symbol-meta/") {
            if value.is_some() {
                assert_eq!(width, 5);
                assert_eq!(value.as_ref().map(Vec::len), Some(5));
                self.probes
                    .push(u64::from_be_bytes(suffix.try_into().unwrap()));
            } else {
                assert_eq!(width, 0);
                self.work.candidate_reads += 1;
            }
        }
        if key.key.starts_with(b"script-symbol-text/") {
            assert_eq!(width, 0);
            assert_eq!(value, None);
            self.work.candidate_reads += 1;
        }
        Ok(value)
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
