//! Native Proxy 62 debits and point-read boundaries.
// check: PROXY-WORK-1, PROXY-DISPATCH-1
#![forbid(unsafe_code)]
#![cfg(feature = "conformance-cli")]

use pigiron::{
    heap::{Heap, ObjectId, Value},
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{
        Change, MemoryStore, NextHead, Output, PointKey, PrecopyPoint, PrecopyRead, Publication,
        Space, Store, StoreError, StoreGroup,
    },
    vm::{create_proxy_compartment, evaluate, DeliveryProgress, Evaluation, GuestError},
};

const PROFILE: ScriptProfile = ScriptProfile::Proxy62;
const SCRIPT: &str = "subject.x;";
const PLENTY: u64 = 100_000;

#[derive(Debug, PartialEq, Eq)]
enum Access {
    Copy(Option<usize>),
    Probe {
        bound: usize,
        bytes: Vec<usize>,
        copied: bool,
    },
}

#[derive(Default)]
struct Trace {
    reads: Vec<(PointKey, Access)>,
    discard: usize,
    finishes: usize,
}

struct Observed<'a, G> {
    inner: &'a mut G,
    trace: &'a mut Trace,
}

struct Bytes<'a> {
    inner: &'a mut dyn PrecopyPoint,
    offsets: &'a mut Vec<usize>,
}

impl PrecopyPoint for Bytes<'_> {
    fn len(&self) -> usize {
        self.inner.len()
    }

    fn byte(&mut self, offset: usize) -> Result<Option<u8>, StoreError> {
        self.offsets.push(offset);
        self.inner.byte(offset)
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
        self.inner.stage(changes, outputs)
    }

    fn read(&mut self, keys: &[PointKey]) -> Result<Vec<Option<Vec<u8>>>, StoreError> {
        self.trace
            .reads
            .extend(keys.iter().cloned().map(|key| (key, Access::Copy(None))));
        self.inner.read(keys)
    }

    fn read_bounded(
        &mut self,
        key: &PointKey,
        bound: usize,
    ) -> Result<Option<Vec<u8>>, StoreError> {
        self.trace
            .reads
            .push((key.clone(), Access::Copy(Some(bound))));
        self.inner.read_bounded(key, bound)
    }

    fn read_bounded_with_probe(
        &mut self,
        key: &PointKey,
        bound: usize,
        approve: &mut dyn FnMut(&mut dyn PrecopyPoint) -> Result<bool, StoreError>,
    ) -> Result<PrecopyRead, StoreError> {
        let mut bytes = Vec::new();
        let result = self
            .inner
            .read_bounded_with_probe(key, bound, &mut |point| {
                approve(&mut Bytes {
                    inner: point,
                    offsets: &mut bytes,
                })
            })?;
        self.trace.reads.push((
            key.clone(),
            Access::Probe {
                bound,
                bytes,
                copied: matches!(result, PrecopyRead::Present(_)),
            },
        ));
        Ok(result)
    }

    fn read_artifact_len(
        &mut self,
        key: &PointKey,
        bound: usize,
    ) -> Result<Option<usize>, StoreError> {
        self.inner.read_artifact_len(key, bound)
    }

    fn finish_delivery(&mut self) -> Result<(), StoreError> {
        self.trace.finishes += 1;
        self.inner.finish_delivery()
    }

    fn discard_delivery(&mut self) -> Result<(), StoreError> {
        self.trace.discard += 1;
        self.inner.discard_delivery()
    }

    fn discard(self) -> Result<(), StoreError> {
        unreachable!("the fixture owns publication")
    }

    fn commit(self, _next: NextHead, _retire: &[String]) -> Publication {
        unreachable!("the fixture owns publication")
    }
}

fn key(id: ObjectId, name: Option<&str>) -> PointKey {
    let mut bytes = vec![if name.is_some() { 2 } else { 1 }];
    bytes.extend(id.to_bytes());
    if let Some(name) = name {
        bytes.extend(name.encode_utf16().flat_map(u16::to_be_bytes));
    }
    PointKey {
        space: Space::Heap,
        key: bytes,
    }
}

fn install(group: &mut impl StoreGroup, source: &str) {
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    install_for_profile(group, 1, &artifact, PROFILE).unwrap();
}

fn run(
    group: &mut impl StoreGroup,
    source: &str,
    budget: u64,
) -> (DeliveryProgress, Option<Evaluation>, Trace) {
    let mut trace = Trace::default();
    let (progress, value) = evaluate(
        &mut Observed {
            inner: group,
            trace: &mut trace,
        },
        1,
        source,
        budget,
    )
    .unwrap();
    (progress, value, trace)
}

enum Expected {
    Value(Value),
    TypeError,
}

fn exact(group: &mut impl StoreGroup, source: &str, budget: u64, expected: Expected) -> Trace {
    let (progress, value, trace) = run(group, source, budget);
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("{progress:?} at budget {budget}: {source}");
    };
    assert_eq!(
        (fuel.initial, fuel.consumed, fuel.remaining),
        (budget, budget, 0)
    );
    assert_eq!(fuel.schedule, "pigiron-script-work-62");
    match (value, expected) {
        (Some(Evaluation::Completed(value)), Expected::Value(expected)) => {
            assert_eq!(value, expected)
        }
        (Some(Evaluation::Abrupt(GuestError::TypeError)), Expected::TypeError) => {}
        (observed, _) => panic!("unexpected completion {observed:?}: {source}"),
    }
    assert_eq!((trace.discard, trace.finishes), (0, 1));
    trace
}

fn short(group: &mut impl StoreGroup, source: &str, budget: u64) -> Trace {
    short_with_remainder(group, source, budget, 0)
}

fn short_with_remainder(
    group: &mut impl StoreGroup,
    source: &str,
    budget: u64,
    remaining: u64,
) -> Trace {
    let (progress, value, trace) = run(group, source, budget);
    let DeliveryProgress::FuelExhausted { fuel } = progress else {
        panic!("{progress:?} at budget {budget}: {source}");
    };
    assert_eq!(fuel.schedule, "pigiron-script-work-62");
    assert_eq!(fuel.initial, fuel.consumed + fuel.remaining);
    assert_eq!((fuel.initial, fuel.remaining), (budget, remaining));
    assert!(value.is_none());
    assert_eq!((trace.discard, trace.finishes), (1, 0));
    trace
}

fn setup(group: &mut impl StoreGroup, seed: &str, sources: &[&str]) -> Vec<ObjectId> {
    create_proxy_compartment(group, 1, &[]).unwrap();
    for source in std::iter::once(&seed).chain(sources) {
        install(group, source);
    }
    let (progress, result) = evaluate(group, 1, seed, PLENTY).unwrap();
    assert!(matches!(progress, DeliveryProgress::Quiescent { .. }));
    let Some(Evaluation::Completed(Value::Object(array))) = result else {
        panic!("{result:?}");
    };
    let mut heap = Heap::new(group);
    let mut read = |name: &str| {
        heap.get_property(array, &name.encode_utf16().collect::<Vec<_>>())
            .unwrap()
    };
    let Value::Number(length) = read("length") else {
        panic!("expected an array of identities");
    };
    (0..length as usize)
        .map(|index| match read(&index.to_string()) {
            Value::Object(id) => id,
            value => panic!("expected identity, got {value:?}"),
        })
        .collect()
}

fn tag() -> Access {
    Access::Probe {
        bound: 265,
        bytes: vec![0],
        copied: false,
    }
}

fn for_key<'a>(trace: &'a Trace, point: &PointKey) -> Vec<&'a Access> {
    trace
        .reads
        .iter()
        .filter(|(key, _)| key == point)
        .map(|(_, access)| access)
        .collect()
}

#[test]
fn trapless_get_debits_before_entry_lookup_and_forwarding_at_every_level() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    let ids = setup(
        &mut group,
        "var t = {x: 42}; var h = {get: null}; var inner = new Proxy(t, h); \
         var outer = new Proxy(inner, h); var subject = t; [t,h,inner,outer];",
        &[SCRIPT, "subject = outer;"],
    );
    let [target, handler, inner, outer]: [ObjectId; 4] = ids.try_into().unwrap();
    // The inherited Script costs six credits through Get, then two to return
    // its completion. The proxy route adds entry/lookup/forward for each hop.
    let result = Expected::Value(Value::Number(42.0));
    exact(&mut group, SCRIPT, 8, result);
    evaluate(&mut group, 1, "subject = outer;", PLENTY).unwrap();

    let outer_lookup = key(handler, Some("get"));
    let target_value = key(target, Some("x"));
    let selected = short(&mut group, SCRIPT, 6);
    assert_eq!(for_key(&selected, &key(outer, None)), vec![&tag()]);
    for id in [handler, inner, target] {
        assert!(for_key(&selected, &key(id, None)).is_empty());
    }

    let entered = short(&mut group, SCRIPT, 7);
    assert_eq!(
        for_key(&entered, &key(outer, None)),
        vec![&tag(), &Access::Copy(Some(265))]
    );
    assert_eq!(
        for_key(&entered, &key(inner, None)),
        vec![&Access::Copy(Some(265))]
    );
    assert_eq!(
        for_key(&entered, &key(handler, None)),
        vec![&Access::Copy(Some(265))]
    );
    assert!(for_key(&entered, &outer_lookup).is_empty());
    assert!(for_key(&entered, &key(target, None)).is_empty());

    let looked_up = short(&mut group, SCRIPT, 8);
    assert_eq!(for_key(&looked_up, &outer_lookup).len(), 1);
    assert_eq!(
        for_key(&looked_up, &key(inner, None)),
        vec![&Access::Copy(Some(265))]
    );
    let forwarded = short(&mut group, SCRIPT, 9);
    assert_eq!(
        for_key(&forwarded, &key(inner, None)),
        vec![&Access::Copy(Some(265)), &tag()]
    );
    assert!(for_key(&forwarded, &key(target, None)).is_empty());

    let inner_entered = short(&mut group, SCRIPT, 10);
    assert_eq!(for_key(&inner_entered, &outer_lookup).len(), 1);
    assert_eq!(
        for_key(&inner_entered, &key(target, None)),
        vec![&Access::Copy(Some(265))]
    );
    let inner_lookup = short(&mut group, SCRIPT, 11);
    assert_eq!(for_key(&inner_lookup, &outer_lookup).len(), 2);
    assert!(for_key(&inner_lookup, &target_value).is_empty());
    let inner_forwarded = short(&mut group, SCRIPT, 12);
    assert_eq!(for_key(&inner_forwarded, &target_value).len(), 1);
    short(&mut group, SCRIPT, 13);
    exact(&mut group, SCRIPT, 14, Expected::Value(Value::Number(42.0)));
}

#[test]
fn reentrant_get_debits_before_dispatch_and_post_trap_invariant() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    const CHECK_WRITE: &str = "capture.value;";
    let ids = setup(
        &mut group,
        r#"
        var target = {x: 42};
        var handler = {get: null};
        var nested = new Proxy(target, handler);
        var capture = {value: 0};
        var fixed = Object.defineProperty({}, "x", {value:42});
        var subject = new Proxy(fixed, {
            get() { capture.value = 1; return nested.x; }
        });
        [target,handler,nested,fixed];
        "#,
        &[SCRIPT, CHECK_WRITE, "nested = target;"],
    );
    let [target, handler, nested, fixed]: [ObjectId; 4] = ids.try_into().unwrap();

    // Six Script credits to select the outer Get, then its entry, lookup
    // and invocation. Inherited call setup and the trap prefix (including
    // the write) take 27 more before the nested Get. The nested path adds
    // three, trap return takes three, then the invariant, scalar SameValue
    // and two credits to finish the Script.
    let reentry = 6 + 3 + 27;
    let before_entry = short(&mut group, SCRIPT, reentry);
    assert_eq!(for_key(&before_entry, &key(nested, None)), vec![&tag()]);
    assert!(for_key(&before_entry, &key(target, None)).is_empty());
    let before_lookup = short(&mut group, SCRIPT, reentry + 1);
    assert_eq!(
        for_key(&before_lookup, &key(handler, None)),
        vec![&Access::Copy(Some(265))]
    );
    assert!(for_key(&before_lookup, &key(handler, Some("get"))).is_empty());

    let invariant = key(fixed, Some("x"));
    let trap_return = reentry + 3 + 3;
    let before_invariant = short(&mut group, SCRIPT, trap_return);
    assert_eq!(for_key(&before_invariant, &key(target, Some("x"))).len(), 1);
    assert!(for_key(&before_invariant, &invariant).is_empty());
    let after_invariant = short(&mut group, SCRIPT, trap_return + 1);
    assert!(matches!(
        for_key(&after_invariant, &invariant).as_slice(),
        [Access::Probe { copied: true, .. }]
    ));

    let finish = trap_return + 1 + 1 + 2;
    short(&mut group, SCRIPT, finish - 1);
    exact(
        &mut group,
        CHECK_WRITE,
        8,
        Expected::Value(Value::Number(0.0)),
    );
    exact(
        &mut group,
        SCRIPT,
        finish,
        Expected::Value(Value::Number(42.0)),
    );
    exact(
        &mut group,
        CHECK_WRITE,
        8,
        Expected::Value(Value::Number(1.0)),
    );
    evaluate(&mut group, 1, "nested = target;", PLENTY).unwrap();
    exact(
        &mut group,
        SCRIPT,
        finish - 3,
        Expected::Value(Value::Number(42.0)),
    );
}

#[test]
fn own_keys_meters_list_reads_and_retention_before_membership() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    const KEYS: &str = "Reflect.ownKeys(keys);";
    const NONEMPTY: &str = "list[0] = list[1] = 'a';";
    let ids = setup(
        &mut group,
        r#"
        var list = {length: 2, 0: "", 1: ""};
        var target = {};
        var keys = new Proxy(target, {ownKeys() { return list; }});
        [list,target];
        "#,
        &[KEYS, NONEMPTY],
    );
    let [list, target]: [ObjectId; 2] = ids.try_into().unwrap();

    // Ten inherited credits to Reflect dispatch, three for Proxy entry,
    // lookup and invocation, then fifteen to run and return from the trap.
    // The next debit starts length acquisition. Each element costs an index
    // Get debit and a retention debit, plus its stored String copy cost.
    const BEFORE_LENGTH: u64 = 10 + 3 + 15;
    let length = key(list, Some("length"));
    let first = key(list, Some("0"));
    let second = key(list, Some("1"));
    let trace = short(&mut group, KEYS, BEFORE_LENGTH);
    assert!(for_key(&trace, &length).is_empty());
    let trace = short(&mut group, KEYS, BEFORE_LENGTH + 1);
    assert_eq!(for_key(&trace, &length).len(), 1);
    assert!(for_key(&trace, &first).is_empty());
    // The next index is still unread both immediately before and after
    // retaining the first key.
    for accepted in [2, 3] {
        let trace = short(&mut group, KEYS, BEFORE_LENGTH + accepted);
        assert!(matches!(
            for_key(&trace, &first).as_slice(),
            [Access::Probe { copied: true, .. }]
        ));
        assert!(for_key(&trace, &second).is_empty());
    }
    let trace = short(&mut group, KEYS, BEFORE_LENGTH + 4);
    assert_eq!(for_key(&trace, &second).len(), 1);

    // Empty Strings contribute zero stored-copy units and zero canonical
    // key bytes. Both membership insertions must pay before the duplicate
    // TypeError, with no target operation after the admission edge read.
    let empty_duplicate = BEFORE_LENGTH + 1 + 2 * (1 + 1) + 2 * (1 + 0) + 1;
    short(&mut group, KEYS, empty_duplicate - 1);
    let trace = exact(&mut group, KEYS, empty_duplicate, Expected::TypeError);
    assert_eq!(
        for_key(&trace, &key(target, None)),
        vec![&Access::Copy(Some(265))]
    );
    evaluate(&mut group, 1, NONEMPTY, PLENTY).unwrap();

    let trace = short(&mut group, KEYS, BEFORE_LENGTH + 2);
    assert!(matches!(
        for_key(&trace, &first).as_slice(),
        [Access::Probe { copied: false, .. }]
    ));
    let trace = short(&mut group, KEYS, BEFORE_LENGTH + 3);
    assert!(matches!(
        for_key(&trace, &first).as_slice(),
        [Access::Probe { copied: true, .. }]
    ));
    // Two one-unit Strings each add one stored data read credit and two
    // canonical membership byte credits.
    let nonempty_duplicate = empty_duplicate + 2 * (1 + 2);
    short(&mut group, KEYS, nonempty_duplicate - 1);
    let trace = exact(&mut group, KEYS, nonempty_duplicate, Expected::TypeError);
    assert_eq!(
        for_key(&trace, &key(target, None)),
        vec![&Access::Copy(Some(265))]
    );
}

#[test]
fn descriptor_observations_precede_conversion_and_meter_each_string_operand() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    const DESCRIBE: &str = "Reflect.getOwnPropertyDescriptor(subject, 'x').value;";
    let text = "x".repeat(65);
    let seed = format!(
        r#"
        var val = '{text}';
        var target = Object.defineProperty({{}}, 'x', {{value:val}});
        var patch = Object.create(null);
        patch.value = val;
        var subject = new Proxy(target, {{getOwnPropertyDescriptor() {{ return patch; }}}});
        [target,patch];
        "#
    );
    let ids = setup(&mut group, &seed, &[DESCRIBE]);
    let [target, patch]: [ObjectId; 2] = ids.try_into().unwrap();
    let fixed = key(target, Some("x"));
    let extensibility = PointKey {
        space: Space::Heap,
        key: [vec![9], target.to_bytes().to_vec()].concat(),
    };
    let attribute = |field| {
        let mut point = key(patch, Some(field));
        point.key[0] = 22;
        point
    };
    let field = key(patch, Some("value"));

    // The inherited call and trap execution, object and key checks, and
    // three Proxy dispatch debits leave the first invariant debit at 35.
    const BEFORE_INVARIANT: u64 = 34;
    let trace = short(&mut group, DESCRIBE, BEFORE_INVARIANT);
    assert!(for_key(&trace, &fixed).is_empty());
    let trace = short(&mut group, DESCRIBE, BEFORE_INVARIANT + 1);
    assert!(matches!(
        for_key(&trace, &fixed).as_slice(),
        [Access::Probe { copied: true, .. }]
    ));
    assert!(for_key(&trace, &extensibility).is_empty());
    let trace = short(&mut group, DESCRIBE, BEFORE_INVARIANT + 2);
    assert_eq!(
        for_key(&trace, &extensibility),
        vec![&Access::Copy(Some(1))]
    );
    assert!(for_key(&trace, &attribute("enumerable")).is_empty());
    let trace = short(&mut group, DESCRIBE, BEFORE_INVARIANT + 3);
    assert_eq!(
        for_key(&trace, &attribute("enumerable")),
        vec![&Access::Copy(Some(1))]
    );
    assert!(for_key(&trace, &key(patch, Some("enumerable"))).is_empty());

    // An absent field probes the object's null prototype before continuing.
    // Acquire the first present field with HasProperty, then debit its Get.
    const BEFORE_VALUE_GET: u64 = BEFORE_INVARIANT + 2 + 2 * (1 + 1) + 1;
    let trace = short(&mut group, DESCRIBE, BEFORE_VALUE_GET);
    assert_eq!(
        for_key(&trace, &attribute("value")),
        vec![&Access::Copy(Some(1))]
    );
    assert!(for_key(&trace, &field).is_empty());
    let trace = short(&mut group, DESCRIBE, BEFORE_VALUE_GET + 1);
    assert!(matches!(
        for_key(&trace, &field).as_slice(),
        [Access::Probe { copied: true, .. }]
    ));

    // After the other three absent fields, SameValue debits one scalar
    // credit and separately charges two 64-unit groups for each operand.
    let scalar_paid = BEFORE_VALUE_GET + 1 + 3 * (1 + 1) + 1;
    short_with_remainder(&mut group, DESCRIBE, scalar_paid + 1, 1);
    short_with_remainder(&mut group, DESCRIBE, scalar_paid + 2 + 1, 1);
    // The result object takes one allocation and four field definitions.
    // The inherited Get and Script completion take another six credits.
    let finish = scalar_paid + 2 + 2 + 1 + 4 + 6;
    short(&mut group, DESCRIBE, finish - 1);
    exact(
        &mut group,
        DESCRIBE,
        finish,
        Expected::Value(Value::from(text.as_str())),
    );
}

#[test]
fn reflect_apply_preserves_list_order_and_meters_role_queries_separately() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    const APPLY: &str = "Reflect.apply(callee, null, args);";
    const ORDINARY: &str = "callee = target;";
    let ids = setup(
        &mut group,
        r#"
        function target(a) { return a; }
        var handler = {apply: null};
        var callee = new Proxy(target, handler);
        var args = {length: 1, 0: 42};
        [target,handler,callee,args];
        "#,
        &[APPLY, ORDINARY],
    );
    let [target, handler, callee, args]: [ObjectId; 4] = ids.try_into().unwrap();
    let header = key(callee, None);
    let target_header = key(target, None);
    let handler_header = key(handler, None);
    let length = key(args, Some("length"));
    let element = key(args, Some("0"));

    // Thirteen inherited credits precede the first IsCallable role debit.
    // Three more inherited credits buy list admission, index Get and
    // retention, in order. Call then checks IsCallable again before entry.
    const BEFORE_FIRST_ROLE: u64 = 13;
    let trace = short(&mut group, APPLY, BEFORE_FIRST_ROLE);
    assert_eq!(for_key(&trace, &header), vec![&tag()]);
    let trace = short(&mut group, APPLY, BEFORE_FIRST_ROLE + 1);
    assert_eq!(
        for_key(&trace, &header),
        vec![&tag(), &Access::Copy(Some(265))]
    );
    assert!(for_key(&trace, &length).is_empty());
    assert!(for_key(&trace, &target_header).is_empty());
    assert!(for_key(&trace, &handler_header).is_empty());

    let before_call_role = BEFORE_FIRST_ROLE + 1 + 3;
    let trace = short(&mut group, APPLY, before_call_role);
    assert_eq!(for_key(&trace, &length).len(), 1);
    assert_eq!(for_key(&trace, &element).len(), 1);
    assert!(for_key(&trace, &target_header).is_empty());
    let trace = short(&mut group, APPLY, before_call_role + 1);
    assert_eq!(
        for_key(&trace, &header),
        vec![
            &tag(),
            &Access::Copy(Some(265)),
            &tag(),
            &tag(),
            &Access::Copy(Some(265))
        ]
    );
    assert!(for_key(&trace, &target_header).is_empty());
    assert!(for_key(&trace, &handler_header).is_empty());
    let trace = short(&mut group, APPLY, before_call_role + 2);
    assert_eq!(
        for_key(&trace, &target_header),
        vec![&Access::Copy(Some(265))]
    );
    assert_eq!(
        for_key(&trace, &handler_header),
        vec![&Access::Copy(Some(265))]
    );
    assert!(for_key(&trace, &key(handler, Some("apply"))).is_empty());

    // Two roles and entry, lookup and forwarding add five to the inherited
    // ordinary Reflect.apply delivery.
    const ORDINARY_FUEL: u64 = 34;
    const PROXY_FUEL: u64 = ORDINARY_FUEL + 2 + 3;
    short(&mut group, APPLY, PROXY_FUEL - 1);
    exact(
        &mut group,
        APPLY,
        PROXY_FUEL,
        Expected::Value(Value::Number(42.0)),
    );
    evaluate(&mut group, 1, ORDINARY, PLENTY).unwrap();
    exact(
        &mut group,
        APPLY,
        ORDINARY_FUEL,
        Expected::Value(Value::Number(42.0)),
    );
}
