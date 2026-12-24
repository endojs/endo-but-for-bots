/* Test executable only. Delegate every operation to SQLite's native VFS,
 * replacing methods only on handles for the explicitly named heap. */
#include "sqlite3.h"
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

enum { WAL_HEADER = 32, FRAME_HEADER = 24 };

typedef struct {
    sqlite3_int64 offset;
    unsigned page_size;
    unsigned database_pages;
} CommitFrame;

typedef struct {
    sqlite3_io_methods methods;
    const sqlite3_io_methods *native;
    int wal;
    unsigned wal_page_size;
    unsigned char salts[8];
    CommitFrame writing, complete;
    unsigned payload_written;
    int folding;
} ProbeFile;

static int (*native_open)(sqlite3_vfs *, const char *, sqlite3_file *, int, int *);
static size_t extra_offset;
static const char *heap, *trace, *mode;
static enum { NO_CUT, BEFORE_SYNC, PENDING_SYNC, AFTER_SYNC, FOLD } cut;
static char *wal_name, *arm_name;
static int observe_reads, commit_pending, commit_synced, fired;
static unsigned page_size;
static CommitFrame synced_commit;
static int fold_sync_flags = -1, fold_started, partial_fold;

static int same_file(const char *name, const char *target_name) {
    struct stat opened, target;
    return name && target_name && !stat(name, &opened) &&
        !stat(target_name, &target) && opened.st_dev == target.st_dev &&
        opened.st_ino == target.st_ino;
}

static int select_probe(unsigned event, void *context, void *statement, void *detail) {
    (void)event;
    (void)context;
    (void)detail;
    sqlite3_stmt *stmt = statement;
    const char *sql = sqlite3_sql(stmt);
    if (!sql) return 0;

    const char *table = NULL;
    if (!strcmp(sql, "SELECT bytes FROM slot_pages WHERE page = ?1"))
        table = "slot_pages";
    else if (!strcmp(sql, "SELECT bytes FROM chunk_exts WHERE ext = ?1"))
        table = "chunk_exts";
    else if (!strcmp(sql, "SELECT bytes FROM free_segs WHERE seg = ?1"))
        table = "free_segs";
    else if (!strcmp(sql, "SELECT value FROM meta WHERE key = ?1")) {
        char *expanded = sqlite3_expanded_sql(stmt);
        if (!expanded) abort();
        if (!strcmp(expanded, "SELECT value FROM meta WHERE key = 'manifest'"))
            table = "manifest";
        sqlite3_free(expanded);
    }
    if (table) {
        FILE *out = fopen(trace, "a");
        if (!out || fprintf(out, "{\"op\":\"select\",\"table\":\"%s\"}\n", table) < 0 ||
            fclose(out)) abort();
    }
    return 0;
}

static int install_select_probe(sqlite3 *db, char **error,
                                const sqlite3_api_routines *api) {
    (void)error;
    (void)api;
    if (!same_file(sqlite3_db_filename(db, "main"), heap)) return SQLITE_OK;
    return sqlite3_trace_v2(db, SQLITE_TRACE_STMT, select_probe, NULL);
}

static ProbeFile *probe(sqlite3_file *file) {
    return (ProbeFile *)((char *)file + extra_offset);
}

static void record(int wal, const char *op, sqlite3_int64 offset, int length,
                   int commit, int armed, int rc, int flags) {
    FILE *out = fopen(trace, "a");
    if (!out || fprintf(out,
        "{\"role\":\"%s\",\"op\":\"%s\",\"offset\":%lld,\"length\":%d,"
        "\"commit\":%s,\"armed\":%s,\"rc\":%d",
        wal ? "wal" : "main", op, (long long)offset, length,
        commit ? "true" : "false", armed ? "true" : "false", rc) < 0 ||
        (flags >= 0 && fprintf(out, ",\"flags\":%d", flags) < 0) ||
        fputs("}\n", out) == EOF || fclose(out)) abort();
}

static void stop_for_vm(int wal, sqlite3_int64 offset, int length,
                        CommitFrame frame, int flags) {
    FILE *out = fopen(trace, "a");
    if (!out || fprintf(out,
        "{\"role\":\"%s\",\"op\":\"cut\",\"boundary\":\"%s\",\"offset\":%lld,"
        "\"length\":%d,\"commit\":%s,\"armed\":true,\"rc\":0,\"pid\":%ld,"
        "\"frameOffset\":%lld,\"pageSize\":%u,\"databasePages\":%u,\"syncFlags\":%d}\n",
        wal ? "wal" : "main", mode, (long long)offset, length,
        wal ? "true" : "false", (long)getpid(), (long long)frame.offset,
        frame.page_size, frame.database_pages, flags) < 0 ||
        fclose(out)) abort();
    /* Only the pending-flush experiment may enter the native sync after
     * SIGCONT. No cut permits returning a result to SQLite. */
    if (raise(SIGSTOP)) abort();
    if (cut != PENDING_SYNC) {
        for (;;) pause();
    }
}

static unsigned be32(const unsigned char *b) {
    return ((unsigned)b[0] << 24) | ((unsigned)b[1] << 16) |
           ((unsigned)b[2] << 8) | b[3];
}

static void seed_wal_header(ProbeFile *p, const unsigned char *bytes, int len) {
    if (len < WAL_HEADER || (be32(bytes) & ~1U) != 0x377f0682 ||
        be32(bytes + 4) != 3007000) return;
    unsigned size = be32(bytes + 8);
    if (size < 512 || size > 65536 || (size & (size - 1))) return;
    p->wal_page_size = size;
    memcpy(p->salts, bytes + 16, sizeof(p->salts));
    p->writing = p->complete = (CommitFrame){0};
}

static int read_probe(sqlite3_file *file, void *data, int len, sqlite3_int64 at) {
    ProbeFile *p = probe(file);
    int rc = p->native->xRead(file, data, len, at);
    /* SQLite reads the existing header on WAL recovery. Reuse that read. */
    if (cut && p->wal && !p->wal_page_size && at == 0 && rc == SQLITE_OK)
        seed_wal_header(p, data, len);
    if (observe_reads) record(p->wal, "read", at, len, 0, 0, rc, -1);
    return rc;
}

static int track_commit_write(ProbeFile *p, const unsigned char *bytes, int len,
                              sqlite3_int64 at, int armed, int rc) {
    if (at == 0 && rc == SQLITE_OK) seed_wal_header(p, bytes, len);
    if (!armed) p->writing = p->complete = (CommitFrame){0};
    /* A failed write can still have replaced part of the frame. */
    if (p->complete.database_pages && len > 0 &&
        at < p->complete.offset + FRAME_HEADER + p->complete.page_size &&
        at + len > p->complete.offset)
        p->complete = (CommitFrame){0};
    if (!armed || rc != SQLITE_OK || !p->wal_page_size) return 0;

    if (at >= WAL_HEADER && len == FRAME_HEADER &&
        (at - WAL_HEADER) % (FRAME_HEADER + p->wal_page_size) == 0) {
        unsigned database_pages = be32(bytes + 4);
        int commit = be32(bytes) != 0 && database_pages != 0 &&
            !memcmp(p->salts, bytes + 8, sizeof(p->salts));
        p->writing = commit ? (CommitFrame){at, p->wal_page_size, database_pages}
                            : (CommitFrame){0};
        p->payload_written = 0;
        return commit;
    }
    /* The page is written separately from its header. A padding frame
     * may straddle a sync boundary, so keep the preceding complete frame. */
    if (p->writing.database_pages && len > 0 &&
        at == p->writing.offset + FRAME_HEADER + p->payload_written &&
        (unsigned)len <= p->writing.page_size - p->payload_written) {
        p->payload_written += (unsigned)len;
        if (p->payload_written == p->writing.page_size) {
            p->complete = p->writing;
            p->writing = (CommitFrame){0};
        }
    }
    return 0;
}

static void maybe_stop_on_partial_fold(sqlite3_file *file, const unsigned char *data,
                                       int len, sqlite3_int64 at) {
    ProbeFile *p = probe(file);
    if (len <= 0 || len != (int)synced_commit.page_size || at <= 0 ||
        at % len || at / len >= synced_commit.database_pages) return;

    unsigned char old[65536];
    int rc = p->native->xRead(file, old, len, at);
    if (rc == SQLITE_IOERR_SHORT_READ) return;
    if (rc != SQLITE_OK) abort();

    int first = 0;
    while (first < len && old[first] == data[first]) first++;
    if (first == len) return;
    /* Model a prefix of whole 512-byte sectors on a non-header page. */
    int split = (first / 512 + 1) * 512;
    if (split >= len || !memcmp(old + split, data + split, len - split)) return;

    /* Leave a changed byte in each half of the interrupted page write. */
    rc = p->native->xWrite(file, data, split, at);
    record(0, "write", at, split, 0, 1, rc, -1);
    if (rc != SQLITE_OK) abort();

    /* Persist the injected prefix without returning to SQLite's checkpoint. */
    rc = p->native->xSync(file, SQLITE_SYNC_FULL);
    record(0, "prefix-sync", 0, 0, 0, 1, rc, SQLITE_SYNC_FULL);
    if (rc != SQLITE_OK) abort();
    stop_for_vm(0, at, split, synced_commit, fold_sync_flags);
}

static int write_probe(sqlite3_file *file, const void *data, int len,
                       sqlite3_int64 at) {
    ProbeFile *p = probe(file);
    int armed = access(arm_name, F_OK) == 0;
    /* Leave the synced WAL intact by refusing the first main-file write. */
    if (armed && !p->wal && commit_synced && !fired &&
        !strcmp(mode, "fold-write")) {
        fired = 1;
        record(0, "write", at, len, 0, 1, SQLITE_IOERR_WRITE, -1);
        return SQLITE_IOERR_WRITE;
    }
    if (partial_fold && armed && p->folding)
        maybe_stop_on_partial_fold(file, data, len, at);
    int rc = p->native->xWrite(file, data, len, at);
    const unsigned char *bytes = data;
    if (cut) {
        int commit = p->wal && track_commit_write(p, bytes, len, at, armed, rc);
        record(p->wal, "write", at, len, commit, armed, rc, -1);
        if (p->folding && !partial_fold) {
            p->folding = 0;
            if (armed && rc == SQLITE_OK && len == (int)synced_commit.page_size &&
                at >= 0 && at % len == 0)
                stop_for_vm(0, at, len, synced_commit, fold_sync_flags);
        }
        return rc;
    }
    if (p->wal && at == 0 && len >= 12) page_size = be32(bytes + 8);
    /* A resumed WAL may have an existing header. Its first 24-byte write
     * is a frame header in the native Unix VFS. */
    int frame = p->wal && at >= 32 && len == 24 &&
                (!page_size || (at - 32) % (24 + page_size) == 0);
    int commit = frame && be32(bytes + 4) != 0;
    if (armed && commit && rc == SQLITE_OK) commit_pending = 1;
    record(p->wal, "write", at, len, commit, armed, rc, -1);
    return rc;
}

static int sync_for_power_cut(sqlite3_file *file, int flags, int armed) {
    ProbeFile *p = probe(file);
    CommitFrame frame = p->complete;
    int commit = armed && p->wal && frame.database_pages && !synced_commit.database_pages;
    if (!armed) p->complete = p->writing = (CommitFrame){0};
    if (commit && (cut == BEFORE_SYNC || cut == PENDING_SYNC))
        stop_for_vm(1, frame.offset, (int)frame.page_size + FRAME_HEADER, frame, flags);
    int rc = p->native->xSync(file, flags);
    record(p->wal, "sync", 0, 0, commit, armed, rc, flags);
    if (commit && cut == PENDING_SYNC) {
        /* The control observes this stop after releasing the device. */
        if (raise(SIGSTOP)) abort();
        for (;;) pause();
    }
    if (commit && cut == AFTER_SYNC && rc == SQLITE_OK)
        stop_for_vm(1, frame.offset, (int)frame.page_size + FRAME_HEADER, frame, flags);
    if (armed && p->wal && cut == FOLD && rc == SQLITE_OK) {
        if (commit) synced_commit = frame;
        else if (synced_commit.database_pages) fold_sync_flags = flags;
    }
    p->folding = 0;
    return rc;
}

static int sync_probe(sqlite3_file *file, int flags) {
    ProbeFile *p = probe(file);
    int armed = access(arm_name, F_OK) == 0;
    if (cut) return sync_for_power_cut(file, flags, armed);
    if (armed && p->wal && commit_pending && !strcmp(mode, "wal-stop")) {
        record(1, "stop", 0, 0, 0, 1, SQLITE_OK, -1);
        _exit(73);
    }
    int inject = armed && !fired &&
        ((p->wal && commit_pending && !strcmp(mode, "wal-sync")) ||
         (!p->wal && commit_synced && !strcmp(mode, "fold-sync")));
    int rc = inject ? SQLITE_IOERR_FSYNC : p->native->xSync(file, flags);
    if (inject) fired = 1;
    if (armed && p->wal && commit_pending && rc == SQLITE_OK) {
        commit_synced = 1;
        commit_pending = 0;
    }
    record(p->wal, "sync", 0, 0, 0, armed, rc, -1);
    return rc;
}

static int file_control_probe(sqlite3_file *file, int op, void *arg) {
    ProbeFile *p = probe(file);
    int rc = p->native->xFileControl(file, op, arg);
    /* SQLite sends START after its fold WAL sync and before copying pages.
     * The native VFS need not implement this notification. */
    if (op == SQLITE_FCNTL_CKPT_START && !fold_started && fold_sync_flags >= 0 &&
        access(arm_name, F_OK) == 0) {
        fold_started = p->folding = 1;
        record(0, "fold-start", 0, 0, 0, 1, SQLITE_OK, -1);
    }
    if (op == SQLITE_FCNTL_CKPT_DONE) p->folding = 0;
    return rc;
}

static int open_probe(sqlite3_vfs *vfs, const char *name, sqlite3_file *file,
                      int flags, int *used_flags) {
    int rc = native_open(vfs, name, file, flags, used_flags);
    int wal = (flags & SQLITE_OPEN_WAL) != 0;
    if (rc || !name || !(wal || (flags & SQLITE_OPEN_MAIN_DB))) return rc;
    /* Compare the opened name after creation so path aliases work on macOS. */
    if (!same_file(name, wal ? wal_name : heap)) return rc;
    ProbeFile *p = probe(file);
    *p = (ProbeFile){0};
    p->wal = wal;
    p->native = file->pMethods;
    p->methods = *p->native;
    if (observe_reads || (cut && wal)) p->methods.xRead = read_probe;
    p->methods.xWrite = write_probe;
    p->methods.xSync = sync_probe;
    if (cut == FOLD && !wal) p->methods.xFileControl = file_control_probe;
    file->pMethods = &p->methods;
    return rc;
}

__attribute__((constructor)) static void sqlite_fault_install(void) {
    heap = getenv("IH_SQLITE_HEAP");
    trace = getenv("IH_SQLITE_TRACE");
    mode = getenv("IH_SQLITE_FAULT");
    if (!heap || !trace) return;
    const char *reads = getenv("IH_SQLITE_READS");
    observe_reads = reads && !strcmp(reads, "1");
    if (!mode) mode = "";
    if (!strcmp(mode, "wal-before-sync")) cut = BEFORE_SYNC;
    else if (!strcmp(mode, "wal-after-sync")) cut = AFTER_SYNC;
    else if (!strcmp(mode, "wal-inflight") || !strcmp(mode, "wal-released")) cut = PENDING_SYNC;
    else if (!strcmp(mode, "first-fold") || !strcmp(mode, "published-fold")) cut = FOLD;
    else if (!strcmp(mode, "published-partial-fold")) {
        cut = FOLD;
        partial_fold = 1;
    }
    wal_name = sqlite3_mprintf("%s-wal", heap);
    arm_name = sqlite3_mprintf("%s.armed", trace);
    sqlite3_vfs *vfs = sqlite3_vfs_find(NULL);
    if (!vfs || !wal_name || !arm_name) abort();
    size_t align = _Alignof(ProbeFile);
    extra_offset = (vfs->szOsFile + align - 1) / align * align;
    native_open = vfs->xOpen;
    vfs->szOsFile = (int)(extra_offset + sizeof(ProbeFile));
    vfs->xOpen = open_probe;
    /* The macOS SDK deprecates this API for system SQLite. The worker
     * links the bundled SQLite, which supports automatic extensions. */
#ifdef __APPLE__
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
#endif
    if (observe_reads &&
        sqlite3_auto_extension((void (*)(void))install_select_probe) != SQLITE_OK)
        abort();
#ifdef __APPLE__
#pragma clang diagnostic pop
#endif
}
