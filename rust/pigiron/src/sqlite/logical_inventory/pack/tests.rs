use super::*;
use crate::sqlite::Connection;

#[test]
fn representative_successors_and_duplicate_checks_seek_the_primary_index() {
    let connection = Connection::open_in_memory().unwrap();
    connection.execute_batch(mask_pack::SCHEMA).unwrap();
    connection
        .execute_batch(
            "CREATE TABLE pigiron_collection (
                space INTEGER NOT NULL, key BLOB NOT NULL, value BLOB NOT NULL,
                PRIMARY KEY (space, key)
            ) STRICT, WITHOUT ROWID",
        )
        .unwrap();
    let representative = [0_u8; 26];
    let statements = [
        (FIRST, params![100, i64::MIN], "1"),
        (AFTER, params![100, Space::Heap as u8, representative], "2"),
        (SPILL_WIDTH, params![Space::Heap as u8, representative], "2"),
    ];
    for (query, bindings, width) in statements {
        let mut statement = connection.prepare(&format!("EXPLAIN {query}")).unwrap();
        let opcodes = statement
            .query_map(bindings, |row| {
                Ok((row.get::<_, String>(1)?, row.get::<_, Option<String>>(5)?))
            })
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        assert!(
            opcodes.iter().any(|(opcode, seek_width)| {
                matches!(opcode.as_str(), "SeekGE" | "SeekGT")
                    && seek_width.as_deref() == Some(width)
            }),
            "{opcodes:?}"
        );
        assert!(
            opcodes.iter().all(|(opcode, _)| !matches!(
                opcode.as_str(),
                "Rewind" | "Sort" | "SorterOpen" | "OpenAutoindex"
            )),
            "{opcodes:?}"
        );
    }
}

#[test]
fn one_short_pack_result_does_not_materialize_a_large_selected_spill() {
    use crate::sqlite::{InventoryBudget, SqliteStore};

    struct Fixture(std::path::PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).unwrap();
        }
    }
    let fixture = Fixture(
        std::env::temp_dir().join(format!("pigiron-pack-spill-grant-{}", std::process::id())),
    );
    std::fs::create_dir(&fixture.0).unwrap();
    let path = fixture.0.join("checkpoint.sqlite");
    let store = SqliteStore::open(&path).unwrap();
    let connection = Connection::open(path).unwrap();
    connection
        .execute_batch("UPDATE pigiron_meta SET version = '16', revision = 'r1'")
        .unwrap();
    let head = store.snapshot().unwrap().unwrap();

    let mut representative = [0_u8; 26];
    representative[0] = 0x1a;
    representative[8] = 1;
    let mut body = [0_u8; WIDTH];
    body[3] = 2; // Escaped bit at zero-prefix depth 1.
    connection
        .execute(
            "INSERT INTO pigiron_set_mask_pack VALUES (1, ?1, ?2)",
            params![representative, body],
        )
        .unwrap();
    let spill = mask_pack::logical_key(representative, 1);
    let size = 1024 * 1024_u64;
    connection
        .execute(
            "INSERT INTO pigiron_collection VALUES (1, ?1, zeroblob(?2))",
            params![spill.key, size],
        )
        .unwrap();

    let attempt =
        |budget| store.with_committed_read(&head, budget, |read| next(read, &Position::Start));
    let (result, complete) = attempt(InventoryBudget {
        record_operations: 5,
        logical_bytes: u64::MAX,
    });
    let Some(PackStep::Point {
        key,
        value,
        position: Position::AfterRow(key_bound),
    }) = result.unwrap()
    else {
        panic!("the admitted spill must emit its final slot");
    };
    assert_eq!(key_bound, representative);
    assert_eq!(key, spill);
    assert_eq!(value.len() as u64, size);

    let (result, short) = attempt(InventoryBudget {
        record_operations: complete.record_operations,
        logical_bytes: complete.logical_bytes - 1,
    });
    assert!(matches!(result.unwrap(), Some(PackStep::Deferred)));
    assert_eq!(short.record_operations, complete.record_operations);
    assert_eq!(short.logical_bytes, complete.logical_bytes - size);
    assert_eq!(short.fullscan_steps, 0);
}
