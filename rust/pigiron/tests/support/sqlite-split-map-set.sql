PRAGMA user_version = 2;
PRAGMA application_id = 0x50494749;
CREATE TABLE pigiron_meta (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    version TEXT NOT NULL,
    revision TEXT CHECK (revision IS NULL OR revision <> ''),
    frontier TEXT NOT NULL,
    consumer BLOB NOT NULL
) STRICT;
CREATE TABLE pigiron_record (
    space INTEGER NOT NULL CHECK (space BETWEEN 0 AND 4),
    key BLOB NOT NULL,
    value BLOB NOT NULL,
    CHECK (space <> 1 OR substr(key, 1, 1) NOT IN (X'03', X'04', X'12', X'18', X'19', X'1A')),
    PRIMARY KEY (space, key)
) STRICT, WITHOUT ROWID;
CREATE TABLE pigiron_collection (
    space INTEGER NOT NULL CHECK (space BETWEEN 0 AND 4),
    key BLOB NOT NULL,
    value BLOB NOT NULL,
    CHECK (space = 1 AND substr(key, 1, 1) IN (X'03', X'04', X'12', X'18', X'19', X'1A')),
    PRIMARY KEY (space, key)
) STRICT, WITHOUT ROWID;
CREATE TABLE pigiron_outbox (
    revision TEXT NOT NULL CHECK (revision <> ''),
    ordinal INTEGER NOT NULL CHECK (ordinal >= 0),
    tag INTEGER NOT NULL CHECK (tag BETWEEN 0 AND 4294967295),
    payload BLOB NOT NULL,
    PRIMARY KEY (revision, ordinal)
) STRICT, WITHOUT ROWID;
INSERT INTO pigiron_meta VALUES (1, '1', NULL, '0', X'');
