/* Test executable only. Delegate every operation to SQLite's native VFS,
 * replacing methods only on handles for the explicitly named heap. */
#include "sqlite3.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

typedef struct {
    sqlite3_io_methods methods;
    const sqlite3_io_methods *native;
    int wal;
} ProbeFile;

static int (*native_open)(sqlite3_vfs *, const char *, sqlite3_file *, int, int *);
static size_t extra_offset;
static const char *heap, *trace, *mode;
static char *wal_name, *arm_name;
static int observe_reads, commit_pending, commit_synced, fired;
static unsigned page_size;

static ProbeFile *probe(sqlite3_file *file) {
    return (ProbeFile *)((char *)file + extra_offset);
}

static void record(int wal, const char *op, sqlite3_int64 offset, int length,
                   int commit, int armed, int rc) {
    FILE *out = fopen(trace, "a");
    if (!out || fprintf(out,
        "{\"role\":\"%s\",\"op\":\"%s\",\"offset\":%lld,\"length\":%d,"
        "\"commit\":%s,\"armed\":%s,\"rc\":%d}\n",
        wal ? "wal" : "main", op, (long long)offset, length,
        commit ? "true" : "false", armed ? "true" : "false", rc) < 0 ||
        fclose(out)) abort();
}

static int read_probe(sqlite3_file *file, void *data, int len, sqlite3_int64 at) {
    ProbeFile *p = probe(file);
    int rc = p->native->xRead(file, data, len, at);
    record(p->wal, "read", at, len, 0, 0, rc);
    return rc;
}

static unsigned be32(const unsigned char *b) {
    return ((unsigned)b[0] << 24) | ((unsigned)b[1] << 16) |
           ((unsigned)b[2] << 8) | b[3];
}

static int write_probe(sqlite3_file *file, const void *data, int len,
                       sqlite3_int64 at) {
    ProbeFile *p = probe(file);
    int armed = access(arm_name, F_OK) == 0;
    int rc = p->native->xWrite(file, data, len, at);
    const unsigned char *bytes = data;
    if (p->wal && at == 0 && len >= 12) page_size = be32(bytes + 8);
    /* A resumed WAL may have an existing header. Its first 24-byte write
     * is a frame header in the native Unix VFS. */
    int frame = p->wal && at >= 32 && len == 24 &&
                (!page_size || (at - 32) % (24 + page_size) == 0);
    int commit = frame && be32(bytes + 4) != 0;
    if (armed && commit && rc == SQLITE_OK) commit_pending = 1;
    record(p->wal, "write", at, len, commit, armed, rc);
    return rc;
}

static int sync_probe(sqlite3_file *file, int flags) {
    ProbeFile *p = probe(file);
    int armed = access(arm_name, F_OK) == 0;
    if (armed && p->wal && commit_pending && !strcmp(mode, "wal-stop")) {
        record(1, "stop", 0, 0, 0, 1, SQLITE_OK);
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
    record(p->wal, "sync", 0, 0, 0, armed, rc);
    return rc;
}

static int open_probe(sqlite3_vfs *vfs, const char *name, sqlite3_file *file,
                      int flags, int *used_flags) {
    int rc = native_open(vfs, name, file, flags, used_flags);
    int wal = (flags & SQLITE_OPEN_WAL) != 0;
    if (rc || !name || !(wal || (flags & SQLITE_OPEN_MAIN_DB))) return rc;
    /* Compare the opened name after creation so path aliases work on macOS. */
    struct stat opened, target;
    if (stat(name, &opened) || stat(wal ? wal_name : heap, &target) ||
        opened.st_dev != target.st_dev || opened.st_ino != target.st_ino) return rc;
    ProbeFile *p = probe(file);
    p->wal = wal;
    p->native = file->pMethods;
    p->methods = *p->native;
    if (observe_reads) p->methods.xRead = read_probe;
    p->methods.xWrite = write_probe;
    p->methods.xSync = sync_probe;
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
    wal_name = sqlite3_mprintf("%s-wal", heap);
    arm_name = sqlite3_mprintf("%s.armed", trace);
    sqlite3_vfs *vfs = sqlite3_vfs_find(NULL);
    if (!vfs || !wal_name || !arm_name) abort();
    size_t align = _Alignof(ProbeFile);
    extra_offset = (vfs->szOsFile + align - 1) / align * align;
    native_open = vfs->xOpen;
    vfs->szOsFile = (int)(extra_offset + sizeof(ProbeFile));
    vfs->xOpen = open_probe;
}
