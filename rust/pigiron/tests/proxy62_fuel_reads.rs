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

#[derive(Debug, Default, PartialEq, Eq)]
struct Trace {
    reads: Vec<(PointKey, Access)>,
    stages: Vec<Vec<PointKey>>,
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
        self.trace.stages.push(
            changes
                .iter()
                .map(|change| match change {
                    Change::Put(key, _) | Change::Delete(key) => key.clone(),
                })
                .collect(),
        );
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

#[test]
fn mutations_and_predicates_debit_post_trap_observations_in_order() {
    #[derive(Clone, Copy)]
    enum Observation {
        Descriptor,
        Extensible,
        Prototype,
    }

    use Observation::*;
    const TRUE: Value = Value::Bool(true);
    const FALSE: Value = Value::Bool(false);
    let cases = [
        (
            "Reflect.has(subject, '');",
            "has",
            2,
            1,
            &[Descriptor, Extensible][..],
            "answer = false;",
            Expected::TypeError,
        ),
        (
            "Reflect.deleteProperty(subject, '');",
            "deleteProperty",
            2,
            1,
            &[Descriptor, Extensible][..],
            "answer = true;",
            Expected::TypeError,
        ),
        (
            "Reflect.defineProperty(subject, '', patch);",
            "defineProperty",
            3,
            2,
            &[Descriptor, Extensible][..],
            "answer = true;",
            Expected::Value(TRUE),
        ),
        (
            "Reflect.getPrototypeOf(subject);",
            "getPrototypeOf",
            1,
            1,
            &[Extensible, Prototype][..],
            "answer = null;",
            Expected::Value(Value::Null),
        ),
        (
            "Reflect.setPrototypeOf(subject, null);",
            "setPrototypeOf",
            2,
            2,
            &[Extensible, Prototype][..],
            "answer = true;",
            Expected::Value(TRUE),
        ),
        (
            "Reflect.isExtensible(subject);",
            "isExtensible",
            1,
            1,
            &[Extensible][..],
            "answer = false;",
            Expected::Value(FALSE),
        ),
        (
            "Reflect.preventExtensions(subject);",
            "preventExtensions",
            1,
            1,
            &[Extensible][..],
            "answer = true;",
            Expected::Value(TRUE),
        ),
        (
            "Reflect.set(subject, '', 42);",
            "set",
            3,
            1,
            &[Descriptor][..],
            "answer = true;",
            Expected::Value(TRUE),
        ),
    ];
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    const FREEZE_DESCRIBED_KEY: &str =
        "Object.defineProperty(target, '', {writable: false, configurable: false});";
    let invalid_arguments = [
        ("Reflect.has(null, '');", 2, 1),
        ("Reflect.deleteProperty(null, '');", 2, 1),
        ("Reflect.defineProperty(null, '', patch);", 3, 1),
        ("Reflect.defineProperty(subject, '', null);", 3, 2),
        ("Reflect.getPrototypeOf(null);", 1, 1),
        ("Reflect.setPrototypeOf(null, null);", 2, 1),
        ("Reflect.setPrototypeOf(subject, 42);", 2, 2),
        ("Reflect.isExtensible(null);", 1, 1),
        ("Reflect.preventExtensions(null);", 1, 1),
        ("Reflect.set(null, '', 42);", 3, 1),
    ];
    let sources: Vec<_> = cases
        .iter()
        .map(|case| case.0)
        .chain(invalid_arguments.iter().map(|case| case.0))
        .chain([
            "answer = false;",
            "answer = true;",
            "answer = null;",
            FREEZE_DESCRIBED_KEY,
        ])
        .collect();
    let ids = setup(
        &mut group,
        r#"
        var target = Object.create(null);
        target[""] = 42;
        Object.preventExtensions(target);
        var patch = Object.create(null);
        patch.value = 42;
        var answer;
        var handler = {
            has() { return answer; },
            deleteProperty() { return answer; },
            defineProperty() { return answer; },
            getPrototypeOf() { return answer; },
            setPrototypeOf() { return answer; },
            isExtensible() { return answer; },
            preventExtensions() { return answer; },
            set() { return answer; }
        };
        var subject = new Proxy(target, handler);
        [target, handler, subject, patch];
        "#,
        &sources,
    );
    let [target, handler, subject, patch]: [ObjectId; 4] = ids.try_into().unwrap();
    let slot = |prefix, id: ObjectId| PointKey {
        space: Space::Heap,
        key: [vec![prefix], id.to_bytes().to_vec()].concat(),
    };
    let point = |observation| match observation {
        Descriptor => key(target, Some("")),
        Extensible => slot(9, target),
        Prototype => slot(7, target),
    };
    let header = key(subject, None);
    for (source, arity, checks) in invalid_arguments {
        let before_check = 9 + arity + checks - 1;
        let trace = short(&mut group, source, before_check);
        assert!(for_key(&trace, &header).is_empty());
        let trace = exact(
            &mut group,
            source,
            before_check + 1 + 1,
            Expected::TypeError,
        );
        assert!(for_key(&trace, &header).is_empty());
    }

    for (source, trap, arity, checks, observations, answer, expected) in cases {
        let trap_name = trap.encode_utf16().collect::<Vec<_>>();
        let Value::Object(function) = Heap::new(&mut group)
            .get_property(handler, &trap_name)
            .unwrap()
        else {
            panic!("expected the trap function for {trap}");
        };
        let function_header = key(function, None);
        if trap == "set" {
            evaluate(&mut group, 1, FREEZE_DESCRIBED_KEY, PLENTY).unwrap();
        }
        evaluate(&mut group, 1, answer, PLENTY).unwrap();

        // Nine fixed Script/native entry credits, one per Reflect argument,
        // and one per object or prototype check. Empty keys add no units.
        // Define converts a null-prototype input with five absent fields
        // (one Has and one prototype step each) and one present field
        // (one Has then one Get).
        let conversion = if trap == "defineProperty" {
            5 * (1 + 1) + 1 + 1
        } else {
            0
        };
        let before_entry = 9 + arity + checks + conversion;
        if trap == "defineProperty" {
            let value_get = key(patch, Some("value"));
            let mut value_has = value_get.clone();
            value_has.key[0] = 22;
            // "value" follows "enumerable" and "configurable".
            let before_get = 9 + arity + checks + 2 * (1 + 1) + 1;
            let trace = short(&mut group, source, before_get);
            assert_eq!(for_key(&trace, &value_has), vec![&Access::Copy(Some(1))]);
            assert!(for_key(&trace, &value_get).is_empty());
            let trace = short(&mut group, source, before_get + 1);
            assert!(matches!(
                for_key(&trace, &value_get).as_slice(),
                [Access::Probe { copied: true, .. }]
            ));
        }

        let handler_property = key(handler, Some(trap));
        let trace = short(&mut group, source, before_entry);
        assert_eq!(for_key(&trace, &header), vec![&tag()]);
        for edge in [target, handler] {
            assert!(for_key(&trace, &key(edge, None)).is_empty());
        }
        let trace = short(&mut group, source, before_entry + 1);
        assert_eq!(
            for_key(&trace, &header),
            vec![&tag(), &Access::Copy(Some(265))]
        );
        for edge in [target, handler] {
            assert_eq!(
                for_key(&trace, &key(edge, None)),
                vec![&Access::Copy(Some(265))]
            );
        }
        assert!(for_key(&trace, &handler_property).is_empty());
        let trace = short(&mut group, source, before_entry + 2);
        assert!(matches!(
            for_key(&trace, &handler_property).as_slice(),
            [Access::Probe { copied: true, .. }]
        ));

        // Define constructs the trap descriptor before the invocation
        // debit, paying once for allocation and once for its one data field.
        // Guest call setup, loading the global answer and returning cost
        // fourteen fixed credits plus one per argument passed to the trap.
        let descriptor_object = if trap == "defineProperty" {
            let frontier = object_frontier(&mut group);
            let descriptor = object_id(frontier + 1);
            let header = key(descriptor, None);
            let value = key(descriptor, Some("value"));
            let before_allocation = before_entry + 2;
            let trace = short(&mut group, source, before_allocation);
            assert!(!staged(&trace, &header));
            let trace = short(&mut group, source, before_allocation + 1);
            assert!(staged(&trace, &header));
            assert!(!staged(&trace, &value));
            let trace = short(&mut group, source, before_allocation + 2);
            assert!(staged(&trace, &value));
            assert_eq!(object_frontier(&mut group), frontier);
            1 + 1
        } else {
            0
        };
        let trap_arity = if trap == "set" { 4 } else { arity };
        let before_dispatch = before_entry + 2 + descriptor_object;
        let stop = short(&mut group, source, before_dispatch);
        let entered = short(&mut group, source, before_dispatch + 1);
        assert!(
            for_key(&entered, &function_header).len() > for_key(&stop, &function_header).len(),
            "{trap}: {before_dispatch}"
        );
        let before_invariant = before_dispatch + 1 + 14 + trap_arity;

        for (index, &observation) in observations.iter().enumerate() {
            let budget = before_invariant + index as u64;
            let before = short(&mut group, source, budget);
            for &later in &observations[index..] {
                assert!(
                    for_key(&before, &point(later)).is_empty(),
                    "{trap} at {budget}"
                );
            }
            let after = short(&mut group, source, budget + 1);
            let reached = for_key(&after, &point(observation));
            match observation {
                Descriptor => assert!(matches!(
                    reached.as_slice(),
                    [Access::Probe { copied: true, .. }]
                )),
                Extensible => assert_eq!(reached, vec![&Access::Copy(Some(1))]),
                Prototype => assert_eq!(reached, vec![&Access::Copy(Some(130))]),
            }
        }

        // Abrupt TypeError takes one credit to finish, a returned value two.
        let completion = if matches!(expected, Expected::TypeError) {
            1
        } else {
            2
        };
        // Set sees the frozen number and pays scalar SameValue after
        // the descriptor read.
        let same_value = u64::from(trap == "set");
        if same_value != 0 {
            short(
                &mut group,
                source,
                before_invariant + observations.len() as u64,
            );
        }
        let finish = before_invariant + observations.len() as u64 + same_value + completion;
        short(&mut group, source, finish - 1);
        exact(&mut group, source, finish, expected);

        let skipped = match trap {
            "has" => Some(("answer = true;", TRUE)),
            "deleteProperty" | "defineProperty" | "setPrototypeOf" | "preventExtensions"
            | "set" => Some(("answer = false;", FALSE)),
            _ => None,
        };
        if let Some((answer, expected)) = skipped {
            evaluate(&mut group, 1, answer, PLENTY).unwrap();
            let finish = before_invariant + 2;
            short(&mut group, source, finish - 1);
            let trace = exact(&mut group, source, finish, Expected::Value(expected));
            for &observation in observations {
                assert!(for_key(&trace, &point(observation)).is_empty());
            }
        }
    }
}

fn staged(trace: &Trace, point: &PointKey) -> bool {
    trace.stages.iter().any(|batch| batch.contains(point))
}

fn object_frontier(group: &mut impl StoreGroup) -> u64 {
    let counter = PointKey {
        space: Space::Allocation,
        key: b"object".to_vec(),
    };
    let bytes = group.read_bounded(&counter, 8).unwrap().unwrap();
    u64::from_be_bytes(bytes.try_into().unwrap())
}

fn object_id(index: u64) -> ObjectId {
    ObjectId::from_bytes(index.to_be_bytes())
}

#[test]
fn creation_and_revocation_debit_each_staged_step() {
    const NEW: &str = "new Proxy(target, handler);";
    const REVOCABLE: &str = "Proxy.revocable(target, handler);";
    const REVOKE: &str = "revoker();";
    const BAD_TARGET: &str = "new Proxy(null, handler);";
    const BAD_HANDLER: &str = "new Proxy(target, null);";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    let ids = setup(
        &mut group,
        r#"
        var target = {x:42};
        var handler = {get: null};
        var pair = Proxy.revocable(target, handler);
        var subject = pair.proxy;
        var revoker = pair.revoke;
        [target, handler, subject, revoker];
        "#,
        &[NEW, REVOCABLE, REVOKE, SCRIPT, BAD_TARGET, BAD_HANDLER],
    );
    let [target, handler, subject, revoker]: [ObjectId; 4] = ids.try_into().unwrap();

    // Six inherited credits enter the constructor. The target and handler
    // checks are separately charged, before role selection or allocation.
    const NEW_ENTRY: u64 = 6;
    for (source, checks) in [(BAD_TARGET, 1), (BAD_HANDLER, 2)] {
        let trace = short(&mut group, source, NEW_ENTRY + checks - 1);
        assert!(trace.stages.is_empty());
        let trace = exact(
            &mut group,
            source,
            NEW_ENTRY + checks + 1,
            Expected::TypeError,
        );
        for id in [target, handler] {
            assert!(for_key(&trace, &key(id, None)).is_empty());
        }
        assert!(trace.stages.is_empty());
    }
    let frontier = object_frontier(&mut group);
    let next = object_id(frontier + 1);
    let before_alloc = NEW_ENTRY + 2;
    let trace = short(&mut group, NEW, before_alloc);
    assert_eq!(
        for_key(&trace, &key(target, None)),
        vec![&tag(), &Access::Copy(Some(265))]
    );
    assert!(for_key(&trace, &key(handler, None)).is_empty());
    assert!(trace.stages.is_empty());
    let trace = short(&mut group, NEW, before_alloc + 1);
    assert_eq!(
        for_key(&trace, &key(handler, None)),
        vec![&Access::Copy(Some(265))]
    );
    assert!(staged(&trace, &key(next, None)));
    let finish = before_alloc + 1 + 2;
    short(&mut group, NEW, finish - 1);
    assert_eq!(object_frontier(&mut group), frontier);
    exact(
        &mut group,
        NEW,
        finish,
        Expected::Value(Value::Object(next)),
    );

    // Eleven inherited credits enter the native method. With the two
    // checks paid, allocate the Proxy, revoker and result in that order.
    // Revoker descriptors are built one debit at a time, then staged in
    // a single batch together with the revoker header.
    const REVOCABLE_ENTRY: u64 = 11;
    let before_alloc = REVOCABLE_ENTRY + 2;
    let proxy = key(object_id(frontier + 2), None);
    let new_revoker = object_id(frontier + 3);
    let revoker_header = key(new_revoker, None);
    let length = key(new_revoker, Some("length"));
    let name = key(new_revoker, Some("name"));
    let result = object_id(frontier + 4);
    let result_header = key(result, None);
    let proxy_field = key(result, Some("proxy"));
    let revoke_field = key(result, Some("revoke"));

    let trace = short(&mut group, REVOCABLE, before_alloc);
    assert!(trace.stages.is_empty());
    assert!(for_key(&trace, &key(handler, None)).is_empty());
    let trace = short(&mut group, REVOCABLE, before_alloc + 1);
    assert!(staged(&trace, &proxy));
    assert!(for_key(&trace, &proxy).is_empty());
    for paid in [2, 3] {
        let trace = short(&mut group, REVOCABLE, before_alloc + paid);
        assert_eq!(for_key(&trace, &proxy), vec![&Access::Copy(Some(265))]);
        for point in [&revoker_header, &length, &name] {
            assert!(!staged(&trace, point));
        }
    }
    let trace = short(&mut group, REVOCABLE, before_alloc + 4);
    assert!(trace
        .stages
        .iter()
        .any(|batch| [&revoker_header, &length, &name]
            .into_iter()
            .all(|point| batch.contains(point))));
    assert!(!staged(&trace, &result_header));
    let trace = short(&mut group, REVOCABLE, before_alloc + 5);
    assert!(staged(&trace, &result_header));
    assert!(!staged(&trace, &proxy_field));
    let trace = short(&mut group, REVOCABLE, before_alloc + 6);
    assert!(staged(&trace, &proxy_field));
    assert!(!staged(&trace, &revoke_field));
    let finish = before_alloc + 7 + 2;
    let trace = short(&mut group, REVOCABLE, finish - 1);
    assert!(staged(&trace, &revoke_field));
    assert_eq!(object_frontier(&mut group), frontier + 1);
    exact(
        &mut group,
        REVOCABLE,
        finish,
        Expected::Value(Value::Object(result)),
    );

    // Four inherited Script credits select the revoker. One native
    // entry debit and one link debit precede the bounded read, after
    // which one active-pair debit guards reading and clearing the Proxy.
    const REVOKE_ENTRY: u64 = 4;
    let subject_header = key(subject, None);
    let revoker_header = key(revoker, None);
    for paid in [0, 1] {
        let trace = short(&mut group, REVOKE, REVOKE_ENTRY + paid);
        assert_eq!(for_key(&trace, &revoker_header), vec![&tag()]);
        assert!(for_key(&trace, &subject_header).is_empty());
        assert!(trace.stages.is_empty());
    }
    let trace = short(&mut group, REVOKE, REVOKE_ENTRY + 2);
    assert_eq!(
        for_key(&trace, &revoker_header),
        vec![&tag(), &Access::Copy(Some(10))]
    );
    assert!(for_key(&trace, &subject_header).is_empty());
    assert!(trace.stages.is_empty());
    let trace = short(&mut group, REVOKE, REVOKE_ENTRY + 3);
    assert_eq!(
        for_key(&trace, &subject_header),
        vec![&Access::Copy(Some(265))]
    );
    assert_eq!(
        trace.stages,
        vec![vec![subject_header.clone(), revoker_header]]
    );
    let active_finish = REVOKE_ENTRY + 3 + 2;
    short(&mut group, REVOKE, active_finish - 1);
    exact(
        &mut group,
        SCRIPT,
        8 + 3,
        Expected::Value(Value::Number(42.0)),
    );
    exact(
        &mut group,
        REVOKE,
        active_finish,
        Expected::Value(Value::Undefined),
    );
    exact(&mut group, SCRIPT, 6 + 1 + 1, Expected::TypeError);
    let inactive_finish = active_finish - 1;
    short(&mut group, REVOKE, inactive_finish - 1);
    let trace = exact(
        &mut group,
        REVOKE,
        inactive_finish,
        Expected::Value(Value::Undefined),
    );
    assert!(trace.stages.is_empty());
    assert!(for_key(&trace, &subject_header).is_empty());
}

#[test]
fn mixed_proxy_and_reflect_scratch_is_shared_and_released_across_guest_completions() {
    const SEED: &str = r#"
        var sentinel = {};
        var state = { entered: 0, caught: 3, returned: 5, after: 7 };
        var outer = { length: 64 };
        var inner = { length: 65 };
        var word = 'x';
        for (var i = 0; i < 16; i++) word += word;
        var wide = word.slice(0, 65535);
        for (var j = 0; j < 64; j++) {
            outer[j] = wide;
            if (j < 63) inner[j] = wide;
        }
        inner[63] = word.slice(0, 65330);
        inner[64] = undefined;

        var proxy = new Proxy({}, {
            ownKeys() {
                return Reflect.apply(function () {
                    if (state.entered === 1) throw sentinel;
                    return [];
                }, null, inner);
            }
        });
        [inner, state];
    "#;
    const RUN: &str = r#"
        Reflect.apply(function () {
            state.entered += 1;
            var result = 0;
            try { Reflect.ownKeys(proxy); }
            catch (e) {
                if (e !== sentinel) throw e;
                result += state.caught;
            }
            state.entered += 1;
            if (Reflect.ownKeys(proxy).length === 0) result += state.returned;
            if (Reflect.ownKeys(proxy).length === 0) result += state.after;
            return result;
        }, null, outer);
    "#;
    const FIT: &str = "inner[63] = word.slice(0, 65329);";
    const BUDGET: u64 = 5_000_000;

    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_proxy_compartment(&mut group, 1, &[]).unwrap();
    for source in [SEED, RUN, FIT] {
        install(&mut group, source);
    }
    let (progress, result, _) = run(&mut group, SEED, BUDGET);
    let Some(Evaluation::Completed(Value::Object(ids))) = result else {
        panic!("{progress:?}: {result:?}");
    };
    let mut heap = Heap::new(&mut group);
    let Value::Object(inner) = heap.get_property(ids, &[b'0'.into()]).unwrap() else {
        panic!("expected the inner list");
    };
    let Value::Object(state) = heap.get_property(ids, &[b'1'.into()]).unwrap() else {
        panic!("expected the state object");
    };
    let publish = |group: _, revision: &str| {
        assert!(matches!(
            StoreGroup::commit(
                group,
                NextHead {
                    revision: revision.into(),
                    format_version: "62".into(),
                    consumer: vec![],
                },
                &[]
            ),
            Publication::Committed(_)
        ));
    };
    publish(group, "wide");

    let mut group = store.begin(Some("wide")).unwrap();
    let guard = key(inner, Some("63"));
    let next = key(inner, Some("64"));
    let entered = key(state, Some("entered"));
    let caught = key(state, Some("caught"));
    let returned = key(state, Some("returned"));
    let after = key(state, Some("after"));
    let frontier = object_frontier(&mut group);

    // At inner[63], the outer 64 and inner 63 strings retain 127 × 131,071
    // bytes. Two Reflect.apply calls, Reflect.ownKeys and the Proxy activation
    // retain four 128-byte frames. Three 9-byte references keep the Proxy's
    // target, handler and trap live. This leaves 130,660 bytes.
    // 65,330 units need 130,661 bytes. 65,329 units need 130,659 and leave
    // one byte for the following undefined. Both lists fit their own limit.
    let mut stopped = None;
    for _ in 0..2 {
        let (progress, value, trace) = run(&mut group, RUN, BUDGET);
        let DeliveryProgress::ResourceExhausted {
            resource: "proxy-scratch-bytes",
            fuel,
        } = progress
        else {
            panic!("{progress:?}: {value:?}");
        };
        assert!(value.is_none());
        assert_eq!((trace.discard, trace.finishes), (1, 0));
        assert!(staged(&trace, &entered));
        assert!(matches!(
            for_key(&trace, &guard).as_slice(),
            [Access::Probe { bytes, copied: false, .. }]
                if bytes.len() == 2 && bytes[0] == 0 && bytes[1] <= 2
        ));
        for later in [&next, &caught, &returned, &after] {
            assert!(for_key(&trace, later).is_empty());
        }
        assert_eq!(object_frontier(&mut group), frontier);
        assert_eq!(
            Heap::new(&mut group)
                .get_property(state, &"entered".encode_utf16().collect::<Vec<_>>())
                .unwrap(),
            Value::Number(0.0)
        );
        if let Some((first_fuel, first_trace)) = &stopped {
            assert_eq!(&fuel, first_fuel);
            assert_eq!(&trace, first_trace);
        }
        stopped = Some((fuel, trace));
    }
    let (progress, value, _) = run(&mut group, FIT, BUDGET);
    assert!(matches!(progress, DeliveryProgress::Quiescent { .. }));
    assert!(matches!(value, Some(Evaluation::Completed(_))));
    publish(group, "fit");

    let mut reference = store.begin(Some("fit")).unwrap();
    let (progress, value, reference_trace) = run(&mut reference, RUN, BUDGET);
    reference.discard().unwrap();
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("{progress:?}: {value:?}");
    };
    assert!(matches!(
        value,
        Some(Evaluation::Completed(Value::Number(15.0)))
    ));
    let mut group = store.begin(Some("fit")).unwrap();
    let frontier = object_frontier(&mut group);
    short(&mut group, RUN, fuel.consumed - 1);
    assert_eq!(object_frontier(&mut group), frontier);
    let trace = exact(
        &mut group,
        RUN,
        fuel.consumed,
        Expected::Value(Value::Number(15.0)),
    );
    assert_eq!(trace, reference_trace);
    for index in [&guard, &next] {
        let reads = for_key(&trace, index);
        assert_eq!(reads.len(), 3);
        assert!(reads
            .iter()
            .all(|read| matches!(read, Access::Probe { copied: true, .. })));
    }
    for point in [&caught, &returned, &after] {
        assert_eq!(for_key(&trace, point).len(), 1);
    }
}
