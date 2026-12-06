/* Measure the production deletion statement and its WAL transaction. */
#include <sqlite3.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>

static void check(sqlite3 *db, int actual, int expected) {
    if (actual != expected) {
        fprintf(stderr, "SQLite result %d, expected %d: %s\n",
                actual, expected, sqlite3_errmsg(db));
        exit(1);
    }
}

static void execute(sqlite3 *db, const char *sql) {
    check(db, sqlite3_exec(db, sql, NULL, NULL, NULL), SQLITE_OK);
}

static void expect_pragma(sqlite3 *db, const char *sql, const char *value) {
    sqlite3_stmt *statement;
    check(db, sqlite3_prepare_v2(db, sql, -1, &statement, NULL), SQLITE_OK);
    check(db, sqlite3_step(statement), SQLITE_ROW);
    if (strcmp((const char *)sqlite3_column_text(statement, 0), value) != 0) {
        fprintf(stderr, "%s returned an unexpected mode\n", sql);
        exit(1);
    }
    check(db, sqlite3_finalize(statement), SQLITE_OK);
}

static sqlite3_stmt *prepare(sqlite3 *db, const char *sql, int argc, char **argv) {
    sqlite3_stmt *statement;
    check(db, sqlite3_prepare_v2(db, sql, -1, &statement, NULL), SQLITE_OK);
    for (int i = 0; i < argc; i++) {
        check(db, sqlite3_bind_int(statement, i + 1, atoi(argv[i])), SQLITE_OK);
    }
    return statement;
}

static void reset_status(sqlite3 *db, int operation) {
    int current, highwater;
    check(db, sqlite3_db_status(db, operation, &current, &highwater, 1), SQLITE_OK);
}

static int status(sqlite3 *db, int operation) {
    int current, highwater;
    check(db, sqlite3_db_status(db, operation, &current, &highwater, 0), SQLITE_OK);
    return current;
}

int main(int argc, char **argv) {
    if (argc != 5 && argc != 6) {
        return 1;
    }

    sqlite3 *db;
    check(NULL, sqlite3_open_v2(argv[1], &db, SQLITE_OPEN_READWRITE, NULL), SQLITE_OK);
    expect_pragma(db, "PRAGMA locking_mode=EXCLUSIVE", "exclusive");
    expect_pragma(db, "PRAGMA journal_mode", "wal");
    execute(db, "PRAGMA synchronous=FULL; PRAGMA wal_autocheckpoint=1000;"
                "PRAGMA foreign_keys=ON; BEGIN IMMEDIATE; COMMIT;");
    int log, checkpointed;
    check(db, sqlite3_wal_checkpoint_v2(db, "main", SQLITE_CHECKPOINT_TRUNCATE,
                                       &log, &checkpointed), SQLITE_OK);

    const char *sql = argv[2];
    char *explain = sqlite3_mprintf("EXPLAIN QUERY PLAN %s", sql);
    sqlite3_stmt *plan = prepare(db, explain, argc - 3, argv + 3);
    sqlite3_free(explain);
    printf("%s\n", sqlite3_libversion());
    int result;
    while ((result = sqlite3_step(plan)) == SQLITE_ROW) {
        printf("%s\n", sqlite3_column_text(plan, 3));
    }
    check(db, result, SQLITE_DONE);
    check(db, sqlite3_finalize(plan), SQLITE_OK);

    reset_status(db, SQLITE_DBSTATUS_CACHE_HIT);
    reset_status(db, SQLITE_DBSTATUS_CACHE_MISS);
    reset_status(db, SQLITE_DBSTATUS_CACHE_WRITE);
    reset_status(db, SQLITE_DBSTATUS_CACHE_SPILL);
    execute(db, "BEGIN IMMEDIATE");
    sqlite3_stmt *statement = prepare(db, sql, argc - 3, argv + 3);
    check(db, sqlite3_step(statement), SQLITE_DONE);
    int removed = sqlite3_changes(db);
    int steps = sqlite3_stmt_status(statement, SQLITE_STMTSTATUS_VM_STEP, 0);
    int scans = sqlite3_stmt_status(statement, SQLITE_STMTSTATUS_FULLSCAN_STEP, 0);
    check(db, sqlite3_finalize(statement), SQLITE_OK);
    execute(db, "COMMIT");

    struct stat wal;
    char *wal_path = sqlite3_mprintf("%s-wal", argv[1]);
    if (stat(wal_path, &wal) != 0) {
        perror(wal_path);
        return 1;
    }
    sqlite3_free(wal_path);
    printf("%d %d %d %lld %d %d %d %d\n", removed, steps, scans,
           (long long)wal.st_size,
           status(db, SQLITE_DBSTATUS_CACHE_HIT), status(db, SQLITE_DBSTATUS_CACHE_MISS),
           status(db, SQLITE_DBSTATUS_CACHE_WRITE), status(db, SQLITE_DBSTATUS_CACHE_SPILL));
    check(db, sqlite3_close(db), SQLITE_OK);
    return 0;
}
