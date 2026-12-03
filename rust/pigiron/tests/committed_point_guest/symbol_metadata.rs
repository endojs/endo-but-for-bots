use super::*;
use pigiron::{
    heap::projection::targets::{
        ProjectionObligation, ProjectionObligationRole as Role,
        ProjectionObligationStatus as Status,
    },
    heap::projection::ProjectionEdge,
    sqlite::projection::{verify_point, ProjectionVerificationProgress},
    store::StoreErrorKind,
};

const SOURCE: &str = "Symbol('metadata fixture')";
const ROOT: &str = "metadata-fixture";
const GRANT: InventoryBudget = InventoryBudget {
    record_operations: 32,
    logical_bytes: 64 * 1024,
};

fn fixture(metadata: Option<&[u8]>) -> (cold::Fixture, SqliteStore, Head, ProjectionObligation) {
    let fixture = cold::Fixture::new();
    let path = fixture.path();
    let store = SqliteStore::open(&path).unwrap();
    let mut group = store.begin(None).unwrap();
    create_string_from_code_point_compartment(&mut group, 1, &[]).unwrap();
    let code = compile_artifact_for_profile(SOURCE, PROFILE).unwrap();
    install_for_profile(&mut group, 1, &code, PROFILE).unwrap();
    let value = guest(&mut group, SOURCE);
    let Value::DynamicSymbol(id) = value else {
        panic!("expected a guest Symbol");
    };
    Heap::for_initialization(&mut group)
        .set_root(ROOT, &value)
        .unwrap();
    let head = publish(&store, group, "symbol");
    drop(store);

    let obligation = ProjectionObligation {
        role: Role::RootValue,
        target: ProjectionEdge::DynamicSymbol(id),
    };
    let key = obligation.guest_symbol_metadata_key().unwrap();
    let connection = Connection::open(&path).unwrap();
    let changes = match metadata {
        None => connection.execute(
            "DELETE FROM pigiron_record WHERE space = ?1 AND key = ?2",
            params![key.space as u8, key.key],
        ),
        Some(bytes) => connection.execute(
            "UPDATE pigiron_record SET value = ?3 WHERE space = ?1 AND key = ?2",
            params![key.space as u8, key.key, bytes],
        ),
    };
    assert_eq!(changes.unwrap(), 1);
    drop(connection);

    let store = SqliteStore::open(&path).unwrap();
    (fixture, store, head, obligation)
}

#[test]
fn committed_symbol_metadata_probe_distinguishes_missing_and_malformed_storage() {
    let root = named_root(ROOT);
    let (_fixture, store, head, obligation) = fixture(None);
    let missing = verify_point(&store, &head, &root, GRANT);
    let work = missing.work;
    let progress = missing.progress.unwrap();
    let ProjectionVerificationProgress::Point { outcomes, .. } = progress else {
        panic!("expected root and missing target metadata, got {progress:?} with {work:?}");
    };
    assert_eq!(
        outcomes,
        vec![(obligation, Status::MissingGuestSymbolMetadata)]
    );
    assert_eq!(work.fullscan_steps, 0);
    let short = verify_point(
        &store,
        &head,
        &root,
        InventoryBudget {
            record_operations: work.record_operations,
            logical_bytes: work.logical_bytes - 1,
        },
    );
    assert_eq!(
        short.progress.unwrap(),
        ProjectionVerificationProgress::Deferred
    );
    assert!(short.work.record_operations < work.record_operations);

    for malformed in [[3, 0, 0, 0, 0], [0, 0, 0, 0, 1]] {
        let (_fixture, store, head, _) = fixture(Some(&malformed));
        let step = verify_point(&store, &head, &root, GRANT);
        assert_eq!(step.progress.unwrap_err().kind, StoreErrorKind::Corrupt);
        assert_eq!(step.work.record_operations, work.record_operations + 1);
        assert_eq!(step.work.fullscan_steps, 0);
    }

    let (_fixture, store, head, _) = fixture(Some(&vec![0; 1024 * 1024]));
    for grant in [4, 5] {
        let step = verify_point(
            &store,
            &head,
            &root,
            InventoryBudget {
                record_operations: work.record_operations,
                logical_bytes: work.logical_bytes + grant,
            },
        );
        if grant == 4 {
            assert_eq!(
                step.progress.unwrap(),
                ProjectionVerificationProgress::Deferred
            );
        } else {
            assert_eq!(step.progress.unwrap_err().kind, StoreErrorKind::Corrupt);
        }
        assert_eq!(step.work.record_operations, work.record_operations);
        assert_eq!(step.work.logical_bytes, work.logical_bytes);
        assert_eq!(step.work.fullscan_steps, 0);
    }
}
