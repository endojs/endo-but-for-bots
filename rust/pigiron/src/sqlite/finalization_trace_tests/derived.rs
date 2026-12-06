//! Guest differential checks for completed classes and derived receiver captures.

use super::*;
use std::collections::BTreeMap;

use crate::{
    heap::{
        derived::{derived_binding_key, DerivedBinding, DERIVED_ARROW_PREFIX},
        ObjectId, Value,
    },
    store::{Change, PointKey, Space, StoreErrorKind},
};

const ESCAPED: &str = r#"
    const registry = new FinalizationRegistry(() => {});
    let left;
    let right;
    class Base { constructor() { this.payload = {}; } }
    class Derived extends Base {
        constructor(first) {
            const makeReader = () => () => this;
            const read = makeReader();
            if (first) left = read;
            else right = read;
            super();
            registry.register(this, undefined);
            registry.register(this.payload, undefined);
            return {};
        }
    }
    new Derived(true);
    new Derived(false);
"#;

fn paths(source: &impl InventoryReader, expected: &[bool]) {
    let rows = trace::witnesses(source, directory_grant()).unwrap();
    assert!(rows.iter().all(|&(owner, _)| owner));
    let observed: Vec<_> = rows.into_iter().map(|(_, target)| target).collect();
    assert_eq!(observed, expected);
}

fn paired(create: &str, edit: &str, before: &[bool], after: &[bool]) {
    let fixture = layout_tests::Fixture::new();
    let memory = MemoryStore::new();
    let path = fixture.database();
    let sqlite = SqliteStore::open_finalization_cells(&path).unwrap();
    let mut a = memory.begin(None).unwrap();
    let mut b = sqlite.begin(None).unwrap();
    seed(&mut a, create, edit);
    seed(&mut b, create, edit);
    publish(a, "derived");
    publish(b, "derived");

    drop(sqlite);
    let sqlite = SqliteStore::open_finalization_cells(&path).unwrap();
    let mut a = memory.begin(Some("derived")).unwrap();
    let mut b = sqlite.begin(Some("derived")).unwrap();
    paths(&a.finalization_inventory().unwrap(), before);
    paths(&b.finalization_inventory().unwrap(), before);
    run(&mut a, edit);
    run(&mut b, edit);
    paths(&a.finalization_inventory().unwrap(), after);
    paths(&b.finalization_inventory().unwrap(), after);
    a.discard().unwrap();
    b.discard().unwrap();

    let a = memory.begin(Some("derived")).unwrap();
    let b = sqlite.begin(Some("derived")).unwrap();
    paths(&a.finalization_inventory().unwrap(), before);
    paths(&b.finalization_inventory().unwrap(), before);
}

#[test]
fn nested_arrows_captured_before_super_keep_their_own_initialized_receivers() {
    // Constructors return replacements. Only each escaped arrow retains its
    // invocation's initialized receiver and the corresponding payload.
    paired(
        ESCAPED,
        "left = undefined;",
        &[true; 4],
        &[false, false, true, true],
    );
}

#[test]
fn escaped_super_initializes_the_binding_shared_with_an_earlier_receiver_arrow() {
    const CREATE: &str = r#"
        const registry = new FinalizationRegistry(() => {});
        let read;
        let bind;
        class Base {
            constructor() { registry.register(this, undefined); }
        }
        class Derived extends Base {
            constructor() {
                read = () => this;
                bind = () => super();
                return {};
            }
        }
        registry.register(Derived, undefined);
        new Derived();
    "#;
    paired(CREATE, "bind(); bind = undefined;", &[true], &[true, true]);
}

#[test]
fn completed_default_derived_class_retains_class_elements_without_retaining_every_instance() {
    const CREATE: &str = r#"
        const registry = new FinalizationRegistry(() => {});
        const field = Symbol();
        class Base { base = {}; }
        class Derived extends Base {
            [field] = {};
            static fixed = {};
            read() { return this[field]; }
        }
        function record(instance) {
            registry.register(instance, undefined);
            registry.register(instance.base, undefined);
            registry.register(instance.read(), undefined);
        }
        let live = new Derived();
        record(live);
        record(new Derived());
        registry.register(Derived, undefined);
        registry.register(Derived.prototype, undefined);
        registry.register(Derived.prototype.read, undefined);
        registry.register(Derived.fixed, undefined);
        class NullParent extends null { constructor() { return {}; } }
        new NullParent();
        registry.register(NullParent.prototype, undefined);
    "#;
    paired(
        CREATE,
        "live = undefined;",
        &[
            true, true, true, false, false, false, true, true, true, true, true,
        ],
        &[
            false, false, false, false, false, false, true, true, true, true, true,
        ],
    );
}

fn captures(source: &impl InventoryReader) -> BTreeMap<ObjectId, PointKey> {
    let mut after = None;
    let mut captures = BTreeMap::new();
    loop {
        let step = source.next_point(after.as_ref(), read_grant());
        match step.outcome.unwrap() {
            InventoryResult::Point { cursor, value } => {
                if cursor.key().space == Space::Execution
                    && cursor.key().key.starts_with(DERIVED_ARROW_PREFIX)
                {
                    captures
                        .entry(ObjectId::read(&value).unwrap())
                        .or_insert_with(|| cursor.key().clone());
                }
                after = Some(cursor);
            }
            InventoryResult::Exhausted => return captures,
            InventoryResult::Deferred => panic!("fixture inventory exceeded its grant"),
        }
    }
}

#[test]
fn rejects_crossed_derived_capture_private_receiver_and_nonconstructor_target() {
    let fixture = layout_tests::Fixture::new();
    let memory = MemoryStore::new();
    let sqlite = SqliteStore::open_finalization_cells(fixture.database()).unwrap();
    let mut a = memory.begin(None).unwrap();
    let mut b = sqlite.begin(None).unwrap();
    seed(&mut a, ESCAPED, "void 0;");
    seed(&mut b, ESCAPED, "void 0;");
    paths(&a.finalization_inventory().unwrap(), &[true; 4]);
    paths(&b.finalization_inventory().unwrap(), &[true; 4]);
    let recorded = captures(&a.finalization_inventory().unwrap());
    assert_eq!(captures(&b.finalization_inventory().unwrap()), recorded);
    assert_eq!(recorded.len(), 2);
    let (&earlier, _) = recorded.first_key_value().unwrap();
    let (&later, arrow) = recorded.last_key_value().unwrap();
    let key = derived_binding_key(later);
    let rows = a.read(std::slice::from_ref(&key)).unwrap();
    assert_eq!(b.read(std::slice::from_ref(&key)).unwrap(), rows);
    let mut binding = DerivedBinding::decode(rows[0].as_deref().unwrap(), PROFILE).unwrap();
    let Some(Value::Object(receiver)) = binding.receiver else {
        panic!("expected initialized guest receiver");
    };
    publish(a, "derived");
    publish(b, "derived");

    // All mutations are well shaped. Both activations have the same class
    // authority, but an arrow must preserve the exact invocation's scope.
    // The alternate mutation stores the hidden activation itself as this.
    let wrong_capture = Change::Put(arrow.clone(), earlier.to_bytes().to_vec());
    let mut wrong_target = binding.clone();
    wrong_target.target = Value::Object(receiver);
    let wrong_target = Change::Put(key.clone(), wrong_target.encode());
    binding.receiver = Some(Value::Object(later));
    let wrong_receiver = Change::Put(key, binding.encode());
    for mutation in [wrong_capture, wrong_receiver, wrong_target] {
        let mut a = memory.begin(Some("derived")).unwrap();
        let mut b = sqlite.begin(Some("derived")).unwrap();
        a.stage_group(std::slice::from_ref(&mutation)).unwrap();
        b.stage_group(&[mutation]).unwrap();
        for error in [
            trace::witnesses(&a.finalization_inventory().unwrap(), directory_grant()).unwrap_err(),
            trace::witnesses(&b.finalization_inventory().unwrap(), directory_grant()).unwrap_err(),
        ] {
            assert_eq!(error.kind, StoreErrorKind::Corrupt, "{error}");
        }
        a.discard().unwrap();
        b.discard().unwrap();
    }
}

#[test]
fn cleanup_collection_rejects_a_derived_scope_in_a_guest_root_value() {
    use crate::{
        heap::{encode_value, Heap},
        program_wire::CompiledArtifact,
        store::finalization_eligibility::history::History,
        vm::{lexical_key, provision_cleanup_trial, Cell},
    };

    const CLEANUP: ScriptProfile = ScriptProfile::FinalizationRegistry69;
    fn seed_cleanup(writer: &mut impl StoreGroup, code: &CompiledArtifact, source: &str) {
        provision_cleanup_trial(writer, COMPARTMENT, &[]).unwrap();
        install_for_profile(writer, COMPARTMENT, code, CLEANUP).unwrap();
        run(writer, source);
    }
    fn prepare(
        source: &impl InventoryReader,
        history: &History,
    ) -> Result<DeliveryProgress, crate::store::StoreError> {
        trace::prepare_collection(source, history, FUEL).map(|(progress, _)| progress)
    }

    let source = format!("{ESCAPED}\nlet probe = {{}};");
    let code = compile_artifact_for_profile(&source, CLEANUP).unwrap();
    let fixture = layout_tests::Fixture::new();
    let memory = MemoryStore::new();
    let sqlite = SqliteStore::open_cleanup_trial(fixture.database()).unwrap();

    for named in [false, true] {
        let mut a = memory.begin(None).unwrap();
        let mut b = sqlite.begin(None).unwrap();
        a.select_cleanup_trial().unwrap();
        b.select_cleanup_trial().unwrap();
        seed_cleanup(&mut a, &code, &source);
        seed_cleanup(&mut b, &code, &source);
        let lexical = lexical_key(COMPARTMENT, "probe");
        let initial = a.read_bounded(&lexical, 10).unwrap().unwrap();
        let Some(ordinary @ Value::Object(_)) = Cell::decode(&initial, CLEANUP).unwrap().value
        else {
            panic!("expected an ordinary object in probe");
        };
        if named {
            Heap::for_initialization(&mut a)
                .set_root("probe", &ordinary)
                .unwrap();
            Heap::for_initialization(&mut b)
                .set_root("probe", &ordinary)
                .unwrap();
        }
        let history = History::default();
        let progress_a = prepare(&a.registration_inventory().unwrap(), &history).unwrap();
        let progress_b = prepare(&b.registration_inventory().unwrap(), &history).unwrap();
        assert_eq!(progress_a, progress_b);
        assert!(matches!(progress_a, DeliveryProgress::Quiescent { .. }));

        let recorded = captures(&a.registration_inventory().unwrap());
        assert_eq!(captures(&b.registration_inventory().unwrap()), recorded);
        let (&scope, _) = recorded.first_key_value().unwrap();
        let value = Value::Object(scope);
        if named {
            Heap::for_initialization(&mut a)
                .set_root("probe", &value)
                .unwrap();
            Heap::for_initialization(&mut b)
                .set_root("probe", &value)
                .unwrap();
        } else {
            let mut record = vec![initial[0]];
            record.extend(encode_value(&value));
            let mutation = Change::Put(lexical, record);
            a.stage_group(std::slice::from_ref(&mutation)).unwrap();
            b.stage_group(&[mutation]).unwrap();
        }
        for error in [
            prepare(&a.registration_inventory().unwrap(), &history).unwrap_err(),
            prepare(&b.registration_inventory().unwrap(), &history).unwrap_err(),
        ] {
            assert_eq!(error.kind, StoreErrorKind::Corrupt, "{error}");
            assert!(error.diagnostic.contains("derived scope"), "{error}");
        }
        a.discard().unwrap();
        b.discard().unwrap();
    }
}
