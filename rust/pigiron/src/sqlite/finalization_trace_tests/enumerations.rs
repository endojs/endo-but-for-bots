use super::*;
use crate::store::{Change, Space, StoreErrorKind};

const ASYNC_CREATE: &str = r#"
    const registry = new FinalizationRegistry(() => {});
    let wake;
    const waiting = new Promise(resolve => { wake = resolve; });
    function receiver() {
        const target = { first: 1 };
        registry.register(target, undefined);
        return target;
    }
    async function walk() {
        for (const name in receiver()) {
            await waiting;
        }
    }
    walk();
"#;
const ASYNC_FINISH: &str = "wake(undefined);";

#[test]
fn suspended_async_for_in_cursor_keeps_temporary_receiver_until_resume() {
    paired_lifetimes(ASYNC_CREATE, ASYNC_FINISH, &[true], &[false]);
}

#[test]
fn suspended_generator_for_in_cursor_keeps_temporary_receiver_until_resume() {
    const CREATE: &str = r#"
        const registry = new FinalizationRegistry(() => {});
        function receiver() {
            const target = { first: 1 };
            registry.register(target, undefined);
            return target;
        }
        function* walk() {
            for (const name in receiver()) {
                yield name;
            }
        }
        const suspended = walk();
        suspended.next();
    "#;
    paired_lifetimes(CREATE, "suspended.next();", &[true], &[false]);
}

fn wrong_acquisition_offset(source: impl InventoryReader) -> Vec<Change> {
    let mut changes = Vec::new();
    let mut after = None;
    loop {
        match source
            .next_point(after.as_ref(), read_grant())
            .outcome
            .unwrap()
        {
            InventoryResult::Point { cursor, mut value } => {
                let key = cursor.key();
                if key.space == Space::Execution
                    && (key.key.starts_with(b"script-for-in-cursor/")
                        || key.key.starts_with(b"script-async-for-in/"))
                {
                    // Both codecs begin with the acquisition byte offset.
                    // The marker must catch a matching but incorrect offset
                    // via the verified Code site, not the reverse join alone.
                    value[3] ^= 1;
                    changes.push(Change::Put(key.clone(), value));
                }
                after = Some(cursor);
            }
            InventoryResult::Exhausted => break,
            InventoryResult::Deferred => panic!("fixture exceeded grant"),
        }
    }
    assert_eq!(changes.len(), 2);
    changes
}

#[test]
fn paired_for_in_cursor_and_slot_with_same_wrong_offset_fail_site_verification() {
    let fixture = layout_tests::Fixture::new();
    let mem = MemoryStore::new();
    let sql = SqliteStore::open_finalization_cells(fixture.database()).unwrap();
    let mut a = mem.begin(None).unwrap();
    let mut b = sql.begin(None).unwrap();
    seed(&mut a, ASYNC_CREATE, ASYNC_FINISH);
    seed(&mut b, ASYNC_CREATE, ASYNC_FINISH);
    publish(a, "valid");
    publish(b, "valid");
    let mut a = mem.begin(Some("valid")).unwrap();
    let mut b = sql.begin(Some("valid")).unwrap();
    assert_eq!(
        witness_membership(a.finalization_inventory().unwrap()),
        [true]
    );
    assert_eq!(
        witness_membership(b.finalization_inventory().unwrap()),
        [true]
    );

    let changes_a = wrong_acquisition_offset(a.finalization_inventory().unwrap());
    let changes_b = wrong_acquisition_offset(b.finalization_inventory().unwrap());
    a.stage_group(&changes_a).unwrap();
    b.stage_group(&changes_b).unwrap();
    for error in [
        trace::witnesses(&a.finalization_inventory().unwrap(), directory_grant()).unwrap_err(),
        trace::witnesses(&b.finalization_inventory().unwrap(), directory_grant()).unwrap_err(),
    ] {
        assert_eq!(error.kind, StoreErrorKind::Corrupt);
        assert!(
            error.diagnostic.contains("verified continuation site"),
            "{error}"
        );
    }
    a.discard().unwrap();
    b.discard().unwrap();
}
