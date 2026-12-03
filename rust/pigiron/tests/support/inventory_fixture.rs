/// Historical shared schema or its private rowid counterpart. The outbox uses
/// its historical layout in both fixtures.
pub fn schema(rowid: bool) -> String {
    let shared = include_str!("sqlite-shared.sql");
    if rowid {
        shared
            .replacen(
                "CREATE TABLE pigiron_record (",
                "CREATE TABLE pigiron_record (\n    inventory_id INTEGER PRIMARY KEY,",
                1,
            )
            .replacen(
                "PRIMARY KEY (space, key)\n) STRICT, WITHOUT ROWID;",
                "UNIQUE (space, key)\n) STRICT;",
                1,
            )
    } else {
        shared.to_owned()
    }
}
