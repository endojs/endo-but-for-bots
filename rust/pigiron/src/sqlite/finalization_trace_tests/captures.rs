use super::*;
use crate::store::{Change, PointKey, Space, StoreErrorKind};

const CREATE: &str = r#"
    const registry = new FinalizationRegistry(() => {});
    const retain = (() => {
        const captured = {};
        registry.register(captured, undefined);
        return () => captured;
    })();
"#;

fn captures(source: impl InventoryReader) -> Vec<(PointKey, Vec<u8>)> {
    let mut result = Vec::new();
    let mut after = None;
    loop {
        match source
            .next_point(after.as_ref(), read_grant())
            .outcome
            .unwrap()
        {
            InventoryResult::Point { cursor, value } => {
                let key = cursor.key();
                if key.space == Space::Execution
                    && key
                        .key
                        .strip_prefix(b"script-scope/")
                        .is_some_and(|suffix| suffix.get(8..) == Some(b"captured"))
                {
                    result.push((key.clone(), value));
                }
                after = Some(cursor);
            }
            InventoryResult::Exhausted => return result,
            InventoryResult::Deferred => panic!("fixture exceeded read allowance"),
        }
    }
}

fn check_pair(
    script: &str,
    witnesses: &[bool],
    edits: impl FnOnce(&[(PointKey, Vec<u8>)]) -> Vec<Vec<Change>>,
) {
    let fixture = layout_tests::Fixture::new();
    let memory = MemoryStore::new();
    let sqlite = SqliteStore::open_finalization_cells(fixture.database()).unwrap();
    let mut a = memory.begin(None).unwrap();
    let mut b = sqlite.begin(None).unwrap();
    seed(&mut a, script, "void 0;");
    seed(&mut b, script, "void 0;");
    assert_eq!(
        witness_membership(a.finalization_inventory().unwrap()),
        witnesses
    );
    assert_eq!(
        witness_membership(b.finalization_inventory().unwrap()),
        witnesses
    );
    let scoped = captures(a.finalization_inventory().unwrap());
    assert_eq!(captures(b.finalization_inventory().unwrap()), scoped);
    let edits = edits(&scoped);
    publish(a, "valid");
    publish(b, "valid");

    for changes in edits {
        let mut a = memory.begin(Some("valid")).unwrap();
        let mut b = sqlite.begin(Some("valid")).unwrap();
        a.stage_group(&changes).unwrap();
        b.stage_group(&changes).unwrap();
        for result in [
            trace::witnesses(&a.finalization_inventory().unwrap(), directory_grant()),
            trace::witnesses(&b.finalization_inventory().unwrap(), directory_grant()),
        ] {
            assert_eq!(
                result.expect_err("inconsistent lexical declaration").kind,
                StoreErrorKind::Corrupt
            );
        }
        a.discard().unwrap();
        b.discard().unwrap();
    }
    let a = memory.begin(Some("valid")).unwrap();
    let b = sqlite.begin(Some("valid")).unwrap();
    assert_eq!(
        witness_membership(a.finalization_inventory().unwrap()),
        witnesses
    );
    assert_eq!(
        witness_membership(b.finalization_inventory().unwrap()),
        witnesses
    );
}

#[test]
fn a_captured_const_cell_cannot_disappear() {
    check_pair(CREATE, &[true], |cells| {
        let [(point, _)] = cells else {
            panic!("expected exactly one captured declaration");
        };
        vec![vec![Change::Delete(point.clone())]]
    });
}

#[test]
fn a_same_width_name_cannot_replace_a_captured_const() {
    check_pair(CREATE, &[true], |cells| {
        let [(point, value)] = cells else {
            panic!("expected exactly one captured declaration");
        };
        let mut renamed = point.clone();
        let start = renamed.key.len() - b"captured".len();
        renamed.key[start..].copy_from_slice(b"replaced");
        vec![vec![
            Change::Delete(point.clone()),
            Change::Put(renamed, value.clone()),
        ]]
    });
}

#[test]
fn a_captured_const_cell_cannot_be_made_mutable() {
    check_pair(CREATE, &[true], |cells| {
        let [(point, value)] = cells else {
            panic!("expected exactly one captured declaration");
        };
        let mut changed = value.clone();
        assert_eq!(changed[0], 2);
        changed[0] |= 1;
        vec![vec![Change::Put(point.clone(), changed)]]
    });
}

#[test]
fn nested_shadowing_requires_each_captured_declaration_in_its_own_scope() {
    const SHADOW: &str = r#"
        const registry = new FinalizationRegistry(() => {});
        const retained = (() => {
            const captured = {};
            registry.register(captured, undefined);
            const outer = () => captured;
            {
                let captured = {};
                registry.register(captured, undefined);
                return [outer, () => captured];
            }
        })();
    "#;
    check_pair(SHADOW, &[true, true], |cells| {
        let [(outer, outer_value), (inner, inner_value)] = cells else {
            panic!("expected two materialized shadowing declarations");
        };
        assert_eq!(outer_value[0], 2);
        assert_eq!(inner_value[0], 3);
        vec![
            vec![Change::Delete(outer.clone())],
            vec![Change::Delete(inner.clone())],
        ]
    });
}

#[test]
fn a_free_global_and_an_escaped_tdz_capture_are_valid() {
    const SCOPES: &str = r#"
        const registry = new FinalizationRegistry(() => {});
        const freeGlobal = {};
        registry.register(freeGlobal, undefined);
        const retainGlobal = (() => () => freeGlobal)();
        let retainTdz;
        try {
            (() => {
                retainTdz = () => captured;
                throw 1;
                const captured = {};
            })();
        } catch (_) {}
    "#;
    check_pair(SCOPES, &[true], |cells| {
        let [(_, value)] = cells else {
            panic!("expected one TDZ declaration");
        };
        assert_eq!(value, &[0]);
        Vec::new()
    });
}
