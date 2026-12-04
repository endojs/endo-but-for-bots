use super::*;
use crate::{
    heap::{method_home::METHOD_FUNCTION_TAG, object_key, symbol::SymbolKind, Heap},
    program_wire::{compile_artifact_for_profile, install_for_profile},
    store::{
        finalization_inventory::{Budget, FinalizationInventorySource, InventoryResult},
        memory::MemoryGroup,
        MemoryStore, Store, StoreErrorKind,
    },
    vm::{
        compartment_global, create_finalization_cells_compartment, run_delivery, DeliveryProgress,
    },
};

const COMPARTMENT: u64 = 1;

fn execute(group: &mut MemoryGroup<'_>, source: &str) {
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    install_for_profile(group, COMPARTMENT, &artifact, PROFILE).unwrap();
    let progress = run_delivery(group, COMPARTMENT, source, 300_000).unwrap();
    assert!(
        matches!(progress, DeliveryProgress::Quiescent { .. }),
        "{progress:?}"
    );
}

fn guest_value(group: &mut MemoryGroup<'_>, global: ObjectId, name: &str) -> Value {
    Heap::new(group)
        .get_property(global, &name.encode_utf16().collect::<Vec<_>>())
        .unwrap()
}

fn guest_object(group: &mut MemoryGroup<'_>, global: ObjectId, name: &str) -> ObjectId {
    let Value::Object(id) = guest_value(group, global, name) else {
        panic!("expected object at {name}");
    };
    id
}

fn guest_symbol(group: &mut MemoryGroup<'_>, global: ObjectId, name: &str) -> DynamicSymbolId {
    let Value::DynamicSymbol(id) = guest_value(group, global, name) else {
        panic!("expected dynamic symbol at {name}");
    };
    id
}

fn inventory(group: &MemoryGroup<'_>) -> Vec<Role> {
    let source = group.finalization_inventory().unwrap();
    let grant = Budget {
        record_operations: 64,
        logical_bytes: 1 << 20,
    };
    let mut cursor = None;
    let mut roles = Vec::new();
    loop {
        match source.next_point(cursor.as_ref(), grant).outcome.unwrap() {
            InventoryResult::Point {
                cursor: next,
                value,
            } => {
                roles.extend(decode_point(next.key(), &value).unwrap());
                cursor = Some(next);
            }
            InventoryResult::Exhausted => return roles,
            InventoryResult::Deferred => panic!("guest inventory budget exhausted"),
        }
    }
}

fn header(roles: &[Role], wanted: ObjectId) -> (Object, Links) {
    roles
        .iter()
        .find_map(|role| match role {
            Role::Header {
                owner,
                brand,
                links,
            } if *owner == wanted => Some((*brand, *links)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing header for {wanted:?}"))
}

#[test]
fn guest_specialized_headers_keep_their_durable_brands() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_finalization_cells_compartment(&mut group, COMPARTMENT, &[]).unwrap();
    execute(
        &mut group,
        r#"
            globalThis.ordinary = {};
            globalThis.ctor = function () {};
            globalThis.arrow = () => 0;
            globalThis.method = ({ f() {} }).f;
            globalThis.boundCtor = ctor.bind(null);
            globalThis.boundMethod = method.bind(null);
            globalThis.generator = (function* () { yield 1; })();
            globalThis.asyncGenerator = (async function* () { yield 1; })();
            globalThis.argumentsObject = (function () { return arguments; })(5);
            globalThis.regexp = /a/;
            globalThis.map = new Map();
            globalThis.set = new Set();
        "#,
    );
    let global = compartment_global(&mut group, COMPARTMENT)
        .unwrap()
        .unwrap();
    let roles = inventory(&group);
    let mut brand = |name| {
        let (brand, links) = header(&roles, guest_object(&mut group, global, name));
        assert_eq!(links, Links::None, "{name}");
        brand
    };
    assert!(matches!(brand("ordinary"), Object::Ordinary));
    assert!(matches!(brand("ctor"), Object::ConstructibleClosure));
    assert!(matches!(brand("arrow"), Object::Function));
    assert!(matches!(brand("method"), Object::MethodFunction));
    assert!(matches!(
        brand("boundCtor"),
        Object::BoundFunction {
            constructible: true
        }
    ));
    assert!(matches!(
        brand("boundMethod"),
        Object::BoundFunction {
            constructible: false
        }
    ));
    assert!(matches!(brand("generator"), Object::Generator(_)));
    assert!(matches!(brand("asyncGenerator"), Object::AsyncGenerator));
    assert!(matches!(brand("argumentsObject"), Object::Arguments));
    assert!(matches!(brand("regexp"), Object::RegExp));
    assert!(matches!(brand("map"), Object::IndexedMap(_)));
    assert!(matches!(brand("set"), Object::Set(_)));
}

#[test]
fn guest_proxy_revocation_removes_all_outgoing_header_links() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_finalization_cells_compartment(&mut group, COMPARTMENT, &[]).unwrap();
    execute(
        &mut group,
        r#"
            globalThis.target = () => 5;
            globalThis.handler = {};
            globalThis.pair = Proxy.revocable(target, handler);
            globalThis.proxy = pair.proxy;
            globalThis.revokeProxy = pair.revoke;
        "#,
    );
    let global = compartment_global(&mut group, COMPARTMENT)
        .unwrap()
        .unwrap();
    let target = guest_object(&mut group, global, "target");
    let handler = guest_object(&mut group, global, "handler");
    let proxy = guest_object(&mut group, global, "proxy");
    let revoke = guest_object(&mut group, global, "revokeProxy");

    let roles = inventory(&group);
    let (brand, links) = header(&roles, proxy);
    let Object::Proxy(kind) = brand else {
        panic!("expected live Proxy brand");
    };
    assert_eq!(kind, pigiron_proxy_slots::ProxyKind::Callable);
    assert_eq!(
        links,
        Links::LiveProxy {
            target: Identity::Object(target),
            handler: Identity::Object(handler)
        }
    );
    let (brand, links) = header(&roles, revoke);
    assert!(matches!(brand, Object::ProxyRevoker));
    assert_eq!(links, Links::ActiveRevoker(proxy));

    execute(&mut group, "revokeProxy();");
    let roles = inventory(&group);
    let (brand, links) = header(&roles, proxy);
    assert!(matches!(brand, Object::Proxy(revoked_kind) if revoked_kind == kind));
    assert_eq!(links, Links::None);
    let (brand, links) = header(&roles, revoke);
    assert!(matches!(brand, Object::ProxyRevoker));
    assert_eq!(links, Links::None);
}

#[test]
fn guest_symbol_kinds_and_sparse_pages_stay_distinct() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_finalization_cells_compartment(&mut group, COMPARTMENT, &[]).unwrap();
    execute(
        &mut group,
        r#"
            globalThis.absent = Symbol();
            globalThis.empty = Symbol('');
            globalThis.registered = Symbol.for('r😀');
            globalThis.wrapper = Object(registered);
            globalThis.integer = Object(7n);
            globalThis.buffer = new ArrayBuffer(8196);
            globalThis.view = new Uint8Array(buffer, 1, 8195);
            view[0] = 42;
            view[8193] = 43;
        "#,
    );
    let global = compartment_global(&mut group, COMPARTMENT)
        .unwrap()
        .unwrap();
    let absent = guest_symbol(&mut group, global, "absent");
    let empty = guest_symbol(&mut group, global, "empty");
    let registered = guest_symbol(&mut group, global, "registered");
    let wrapper = guest_object(&mut group, global, "wrapper");
    let integer = guest_object(&mut group, global, "integer");
    let buffer = guest_object(&mut group, global, "buffer");
    let view = guest_object(&mut group, global, "view");
    let roles = inventory(&group);

    for (id, kind, code_units) in [
        (absent, SymbolKind::FreshAbsent, 0),
        (empty, SymbolKind::FreshPresent, 0),
        (registered, SymbolKind::Registered, 3),
    ] {
        assert!(roles.iter().any(|role| matches!(
            role,
            Role::SymbolMetadata(actual, meta)
                if *actual == id && *meta == symbol::SymbolMeta { kind, code_units }
        )));
    }
    assert!(!roles
        .iter()
        .any(|role| matches!(role, Role::SymbolText(id, _) if *id == absent)));
    assert!(roles
        .iter()
        .any(|role| matches!(role, Role::SymbolText(id, 0) if *id == empty)));
    assert!(roles
        .iter()
        .any(|role| matches!(role, Role::SymbolText(id, 6) if *id == registered)));
    let registry: Vec<_> = roles
        .iter()
        .filter_map(|role| match role {
            Role::RegisteredSymbol(id) => Some(*id),
            _ => None,
        })
        .collect();
    assert_eq!(registry, [registered]);
    assert!(roles.iter().any(|role| matches!(
        role,
        Role::SymbolWrapper(owner, Identity::DynamicSymbol(id)) if *owner == wrapper && *id == registered
    )));
    assert!(roles
        .iter()
        .any(|role| matches!(role, Role::BigIntWrapper(owner) if *owner == integer)));
    assert!(roles.iter().any(|role| matches!(role, Role::Allocation(Allocator::Symbol, floor) if *floor == registered.get())));

    let (brand, links) = header(&roles, view);
    assert!(matches!(brand, Object::Uint8Array(view) if view.offset == 1 && view.length == 8195));
    assert_eq!(links, Links::View(buffer));
    let (brand, links) = header(&roles, buffer);
    assert!(matches!(brand, Object::ArrayBuffer(8196)));
    assert_eq!(links, Links::None);
    let pages: Vec<_> = roles
        .iter()
        .filter_map(|role| match role {
            Role::BinaryPage {
                buffer: owner,
                number,
            } if *owner == buffer => Some(*number),
            _ => None,
        })
        .collect();
    assert_eq!(pages, [0, 2]);
}

#[test]
fn malformed_headers_pages_and_symbol_frames_do_not_yield_roles() {
    let id = ObjectId::read(&1u64.to_be_bytes()).unwrap();
    let symbol_id = DynamicSymbolId::new(1).unwrap();
    let mut page = object_key(id, bytes::PAGE_TAG);
    page.key.extend(0u32.to_be_bytes());
    let mut overflow_page = object_key(id, bytes::PAGE_TAG);
    overflow_page
        .key
        .extend((u32::MAX / bytes::PAGE_BYTES + 1).to_be_bytes());
    let mut bad_page_key = page.clone();
    bad_page_key.key.pop();
    let registry = PointKey {
        space: Space::Execution,
        key: [symbol::REGISTRY, &[0]].concat(),
    };
    let bad_range = [
        &[5][..],
        &id.to_bytes(),
        &u32::MAX.to_be_bytes(),
        &1u32.to_be_bytes(),
    ]
    .concat();
    for (key, value) in [
        (object_key(id, 1), vec![METHOD_FUNCTION_TAG, 0]),
        (object_key(id, 1), bad_range),
        (
            object_key(id, 1),
            vec![pigiron_proxy_record::PROXY_TAG, 0xff],
        ),
        (
            object_key(id, 1),
            vec![pigiron_proxy_record::REVOKER_TAG, 0xff],
        ),
        (overflow_page, vec![0; bytes::PAGE_BYTES as usize]),
        (page, vec![0; 4095]),
        (bad_page_key, vec![0; 4096]),
        (symbol::symbol_metadata_key(symbol_id), vec![0, 0, 0, 0, 1]),
        (symbol::symbol_metadata_key(symbol_id), vec![3, 0, 0, 0, 0]),
        (symbol::symbol_text_key(symbol_id), vec![0]),
        (registry, symbol_id.to_bytes().to_vec()),
        (symbol::counter_key(), vec![0; 8]),
    ] {
        let error = decode_point(&key, &value)
            .err()
            .expect("malformed object point");
        assert_eq!(error.kind, StoreErrorKind::Corrupt, "{key:?}");
    }
}
