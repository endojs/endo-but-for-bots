use super::*;

fn key(space: Space, bytes: &[u8]) -> PointKey {
    PointKey {
        space,
        key: bytes.to_vec(),
    }
}

fn assert_locator(
    scratch: &Scratch,
    key: &PointKey,
    max: u64,
    previous: Option<&PointKey>,
    width: u64,
) {
    let Lookup::Found(locator) = scratch.get(key, max).unwrap() else {
        panic!("expected a directory locator for {key:?}");
    };
    assert_eq!(locator.after.as_ref(), previous);
    assert_eq!(locator.value_bytes, width);
}

#[test]
fn strict_position_cas_and_namespace_qualified_exact_queries() {
    let mut scratch = Scratch::new().unwrap();
    let first = key(Space::Root, b"");
    let second = key(Space::Heap, b"");
    let third = key(Space::Heap, b"q");
    let bad = key(Space::Root, b"never written");
    scratch.install(None, Some((&first, 0))).unwrap();
    assert_eq!(
        scratch.install(None, Some((&bad, 1))).unwrap_err().kind,
        StoreErrorKind::Stale
    );
    assert_eq!(
        scratch.install(None, None).unwrap_err().kind,
        StoreErrorKind::Stale
    );
    scratch
        .install(Some(&first), Some((&second, u64::MAX)))
        .unwrap();
    assert_eq!(
        scratch
            .install(Some(&second), Some((&second, 1)))
            .unwrap_err()
            .kind,
        StoreErrorKind::Corrupt
    );
    scratch.install(Some(&second), Some((&third, 21))).unwrap();
    scratch.install(Some(&third), None).unwrap();
    assert_eq!(
        scratch.install(Some(&third), None).unwrap_err().kind,
        StoreErrorKind::Stale
    );

    assert_locator(&scratch, &first, 0, None, 0);
    assert_locator(&scratch, &second, 0, Some(&first), u64::MAX);
    assert_locator(&scratch, &third, 0, Some(&second), 21);
    assert!(matches!(scratch.get(&bad, 0).unwrap(), Lookup::Absent));
    assert!(matches!(
        scratch.get(&key(Space::Execution, b"q"), 0).unwrap(),
        Lookup::Absent
    ));

    let mut empty = Scratch::new().unwrap();
    empty.install(None, None).unwrap();
    assert!(matches!(empty.get(&first, 0).unwrap(), Lookup::Absent));
}

#[test]
fn width_preflight_is_inclusive_and_lookup_uses_the_composite_primary_key() {
    let mut scratch = Scratch::new().unwrap();
    let predecessor = key(Space::Code, &vec![0x82; 32_768]);
    let point = key(Space::Execution, b"selected");
    scratch.install(None, Some((&predecessor, 5))).unwrap();
    scratch
        .install(Some(&predecessor), Some((&point, 11)))
        .unwrap();
    scratch.install(Some(&point), None).unwrap();
    assert!(matches!(
        scratch.get(&point, 32_767).unwrap(),
        Lookup::Deferred
    ));
    assert_locator(&scratch, &point, 32_768, Some(&predecessor), 11);
    assert_locator(&scratch, &point, u64::MAX, Some(&predecessor), 11);

    let explain = format!("EXPLAIN QUERY PLAN {LOOKUP}");
    let plan: Vec<String> = scratch
        .connection
        .prepare(&explain)
        .unwrap()
        .query_map(params![point.space as u8, &point.key, 1], |row| row.get(3))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert!(
        plan.iter()
            .any(|step| step.contains("SEARCH point USING PRIMARY KEY (space=? AND key=?)")),
        "{plan:?}"
    );
    assert!(
        plan.iter().all(|step| !step.contains("SCAN point")),
        "{plan:?}"
    );
}

#[test]
fn failed_row_insertion_rolls_cursor_back_and_allows_same_retry() {
    let mut scratch = Scratch::new().unwrap();
    let first = key(Space::Allocation, b"a");
    let second = key(Space::Allocation, b"b");
    scratch.install(None, Some((&first, 1))).unwrap();
    scratch
        .connection
        .execute_batch(
            "CREATE TRIGGER reject_insert BEFORE INSERT ON point
         BEGIN SELECT RAISE(ABORT, 'injected point failure'); END;",
        )
        .unwrap();
    let error = scratch
        .install(Some(&first), Some((&second, 2)))
        .unwrap_err();
    assert!(
        error.diagnostic.contains("injected point failure"),
        "{error:?}"
    );
    scratch.available().unwrap();
    scratch
        .connection
        .execute_batch("DROP TRIGGER reject_insert")
        .unwrap();
    scratch.install(Some(&first), Some((&second, 2))).unwrap();
    scratch.install(Some(&second), None).unwrap();
    assert_locator(&scratch, &first, 0, None, 1);
    assert_locator(&scratch, &second, 1, Some(&first), 2);
}

#[test]
fn unconfirmed_commit_disables_installs_and_queries() {
    let mut scratch = Scratch::new().unwrap();
    let point = key(Space::Heap, b"first");
    scratch
        .connection
        .execute_batch(
            "PRAGMA foreign_keys = ON;
         CREATE TABLE valid (id INTEGER PRIMARY KEY);
         CREATE TABLE injected (ref INTEGER REFERENCES valid(id)
                                DEFERRABLE INITIALLY DEFERRED);
         CREATE TRIGGER reject_commit AFTER INSERT ON point
         BEGIN INSERT INTO injected VALUES (1); END;",
        )
        .unwrap();
    let error = scratch.install(None, Some((&point, 1))).unwrap_err();
    assert!(error.diagnostic.contains("FOREIGN KEY"), "{error:?}");
    assert!(scratch.uncertain);
    assert_eq!(
        scratch.available().unwrap_err().kind,
        StoreErrorKind::Storage
    );
    assert_eq!(
        scratch.install(None, None).unwrap_err().kind,
        StoreErrorKind::Storage
    );
    assert_eq!(
        scratch.get(&point, 0).err().unwrap().kind,
        StoreErrorKind::Storage
    );
}
