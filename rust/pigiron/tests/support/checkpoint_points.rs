//! Independent digests for native SQLite compatibility fixtures.

use std::path::Path;
#[path = "../../src/artifact/sha256.rs"]
mod sha256;

pub(super) fn digest(bytes: &[u8]) -> String {
    sha256::sha256(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub(super) type Point = (u8, Vec<u8>, Vec<u8>);

pub(super) fn points(path: &Path) -> Vec<Point> {
    let db = rusqlite::Connection::open(path).unwrap();
    let mut query = db
        .prepare(
            "SELECT space, key, value FROM pigiron_record
             UNION ALL SELECT 1, key, value FROM pigiron_collection
             UNION ALL SELECT 5, key, value FROM pigiron_set_mask_pack ORDER BY 1, 2",
        )
        .unwrap();
    query
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

pub(super) fn point_digest(points: &[Point]) -> String {
    let mut bytes = Vec::new();
    for (space, key, value) in points {
        bytes.push(*space);
        for field in [key, value] {
            bytes.extend((field.len() as u64).to_be_bytes());
            bytes.extend(field);
        }
    }
    digest(&bytes)
}
