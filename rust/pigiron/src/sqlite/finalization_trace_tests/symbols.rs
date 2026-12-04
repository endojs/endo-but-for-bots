use super::*;
use crate::{
    heap::{symbol, DynamicSymbolId},
    store::{
        finalization_inventory::{local_references, LocalFact},
        Change, PointKey, StoreErrorKind,
    },
};

#[test]
fn symbol_wrapper_and_symbol_key_keep_distinct_symbols_live_until_edit() {
    const CREATE: &str = r#"
        const observer = new FinalizationRegistry(() => {});
        let wrapped = Symbol("same");
        let keyed = Symbol("same");
        const registered = Symbol.for("same");
        observer.register(wrapped, undefined);
        observer.register(keyed, undefined);
        observer.register(Symbol("same"), undefined);

        let box = Object(wrapped);
        let table = { [keyed]: registered };
        wrapped = keyed = undefined;
    "#;
    const DROP: &str = "box = table = undefined;";
    let fixture = layout_tests::Fixture::new();
    let mem = MemoryStore::new();
    let sql = SqliteStore::open_finalization_cells(fixture.database()).unwrap();
    let mut a = mem.begin(None).unwrap();
    let mut b = sql.begin(None).unwrap();
    seed(&mut a, CREATE, DROP);
    seed(&mut b, CREATE, DROP);

    let before = [true, true, false];
    assert_eq!(
        witness_membership(a.finalization_inventory().unwrap()),
        before
    );
    assert_eq!(
        witness_membership(b.finalization_inventory().unwrap()),
        before
    );
    publish(a, "base");
    publish(b, "base");

    let mut a = mem.begin(Some("base")).unwrap();
    let mut b = sql.begin(Some("base")).unwrap();
    run(&mut a, DROP);
    run(&mut b, DROP);
    let after = [false; 3];
    assert_eq!(
        witness_membership(a.finalization_inventory().unwrap()),
        after
    );
    assert_eq!(
        witness_membership(b.finalization_inventory().unwrap()),
        after
    );

    a.discard().unwrap();
    b.discard().unwrap();
    drop(sql);
    let sql = SqliteStore::open_finalization_cells(fixture.database()).unwrap();
    let a = mem.begin(Some("base")).unwrap();
    let b = sql.begin(Some("base")).unwrap();
    assert_eq!(
        witness_membership(a.finalization_inventory().unwrap()),
        before
    );
    assert_eq!(
        witness_membership(b.finalization_inventory().unwrap()),
        before
    );
}

fn symbol_record(source: impl InventoryReader, registered: bool) -> (PointKey, DynamicSymbolId) {
    let mut previous = None;
    loop {
        let step = source.next_point(previous.as_ref(), read_grant());
        let InventoryResult::Point { cursor, value } = step.outcome.unwrap() else {
            panic!("fixture must contain the selected Symbol metadata");
        };
        if let Some(id) = local_references(cursor.key(), &value)
            .unwrap()
            .unwrap_or_default()
            .iter()
            .find_map(|fact| match fact {
                LocalFact::SymbolMetadata {
                    id,
                    registered: kind,
                    ..
                } if *kind == registered => Some(*id),
                _ => None,
            })
        {
            return (cursor.key().clone(), id);
        }
        previous = Some(cursor);
    }
}

#[test]
fn trace_rejects_dangling_symbol_reference_and_same_width_registry_spelling_change() {
    const CREATE: &str = r#"
        const observer = new FinalizationRegistry(() => {});
        let symbol = Symbol();
        observer.register(symbol, undefined);
        symbol = undefined;
        Symbol.for("a");
    "#;
    let fixture = layout_tests::Fixture::new();
    let mem = MemoryStore::new();
    let sql = SqliteStore::open_finalization_cells(fixture.database()).unwrap();
    let mut a = mem.begin(None).unwrap();
    let mut b = sql.begin(None).unwrap();
    seed(&mut a, CREATE, "void 0;");
    seed(&mut b, CREATE, "void 0;");
    let fresh = symbol_record(a.finalization_inventory().unwrap(), false);
    let registered = symbol_record(a.finalization_inventory().unwrap(), true);
    assert_eq!(
        symbol_record(b.finalization_inventory().unwrap(), false),
        fresh
    );
    assert_eq!(
        symbol_record(b.finalization_inventory().unwrap(), true),
        registered
    );
    assert_eq!(
        witness_membership(a.finalization_inventory().unwrap()),
        [false]
    );
    assert_eq!(
        witness_membership(b.finalization_inventory().unwrap()),
        [false]
    );
    publish(a, "intact");
    publish(b, "intact");

    for change in [
        Change::Delete(fresh.0),
        Change::Put(symbol::symbol_text_key(registered.1), vec![0, b'b']),
    ] {
        let mut a = mem.begin(Some("intact")).unwrap();
        let mut b = sql.begin(Some("intact")).unwrap();
        a.stage_group(std::slice::from_ref(&change)).unwrap();
        b.stage_group(&[change]).unwrap();
        for err in [
            trace::witnesses(&a.finalization_inventory().unwrap(), directory_grant()).unwrap_err(),
            trace::witnesses(&b.finalization_inventory().unwrap(), directory_grant()).unwrap_err(),
        ] {
            assert_eq!(err.kind, StoreErrorKind::Corrupt);
            assert!(err.diagnostic.contains("Symbol"), "{err}");
        }
        a.discard().unwrap();
        b.discard().unwrap();
    }
}
