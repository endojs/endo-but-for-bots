/* Test-only object linked into a dedicated worker with bundled SQLite.
 * IH_SQLITE_HEAP selects the database, including its rollback journal.
 * IH_SQLITE_TRACE.stage arms the selected IH_SQLITE_FAULT at a publication
 * stage. The first matching operation gets an SQLite I/O error and a trace
 * row. All other operations use SQLite's native VFS. */
#define _XOPEN_SOURCE 700

#include "sqlite3.h"

#include <limits.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct {
    const char *mode;
    const char *stage;
    int open_flag;
    int error;
} Fault;

static const Fault faults[] = {
    {"delete-write", "before-delete", SQLITE_OPEN_MAIN_JOURNAL, SQLITE_IOERR_WRITE},
    {"delete-sync", "before-delete", SQLITE_OPEN_MAIN_JOURNAL, SQLITE_IOERR_FSYNC},
    {"checkpoint-write", "after-delete", SQLITE_OPEN_MAIN_DB, SQLITE_IOERR_WRITE},
    {"checkpoint-sync", "after-delete", SQLITE_OPEN_MAIN_DB, SQLITE_IOERR_FSYNC},
    {"wal-write", "before-wal", SQLITE_OPEN_MAIN_JOURNAL, SQLITE_IOERR_WRITE},
    {"wal-sync", "before-wal", SQLITE_OPEN_MAIN_JOURNAL, SQLITE_IOERR_FSYNC},
    {"seed-write", "before-delete", SQLITE_OPEN_MAIN_DB, SQLITE_IOERR_WRITE},
    {"seed-sync", "before-delete", SQLITE_OPEN_MAIN_DB, SQLITE_IOERR_FSYNC},
};

typedef struct {
    sqlite3_io_methods methods;
    const sqlite3_io_methods *native;
} FaultFile;

static int (*native_open)(sqlite3_vfs *, const char *, sqlite3_file *, int, int *);
static size_t fault_offset;
static const Fault *fault;
static const char *trace_path;
static char *target_path;
static char *stage_path;
static atomic_int fired;

static FaultFile *fault_file(sqlite3_file *file) {
    return (FaultFile *)((char *)file + fault_offset);
}

static int stage_matches(void) {
    FILE *stage = fopen(stage_path, "r");
    if (!stage) return 0;

    char value[32];
    int match = 0;
    if (fgets(value, sizeof(value), stage) && fgetc(stage) == EOF && !ferror(stage)) {
        value[strcspn(value, "\r\n")] = '\0';
        match = strcmp(value, fault->stage) == 0;
    }
    fclose(stage);
    return match;
}

static int inject_fault(void) {
    if (atomic_load(&fired) || !stage_matches() || atomic_exchange(&fired, 1)) {
        return SQLITE_OK;
    }

    FILE *trace = fopen(trace_path, "a");
    if (!trace) abort();
    const char *role = fault->open_flag == SQLITE_OPEN_MAIN_DB ? "main" : "journal";
    if (fprintf(trace, "{\"role\":\"%s\",\"op\":\"%s\",\"armed\":true,\"rc\":%d}\n",
                role, fault->mode, fault->error) < 0 || fclose(trace)) {
        abort();
    }
    return fault->error;
}

static int fault_write(sqlite3_file *file, const void *data, int bytes,
                       sqlite3_int64 offset) {
    int rc = inject_fault();
    if (rc != SQLITE_OK) return rc;
    return fault_file(file)->native->xWrite(file, data, bytes, offset);
}

static int fault_sync(sqlite3_file *file, int flags) {
    int rc = inject_fault();
    if (rc != SQLITE_OK) return rc;
    return fault_file(file)->native->xSync(file, flags);
}

static int is_target(const char *name) {
    if (strcmp(name, target_path) == 0) return 1;

    /* The journal may not exist until xOpen creates it. Resolve aliases
     * afterward, including Darwin's /tmp mapping to /private/tmp. */
    char *opened = realpath(name, NULL);
    char *target = realpath(target_path, NULL);
    int match = opened && target && strcmp(opened, target) == 0;
    free(opened);
    free(target);
    return match;
}

static int fault_open(sqlite3_vfs *vfs, const char *name, sqlite3_file *file,
                      int flags, int *used_flags) {
    int rc = native_open(vfs, name, file, flags, used_flags);
    if (rc != SQLITE_OK || !file->pMethods || !name ||
        !(flags & fault->open_flag) || !is_target(name)) {
        return rc;
    }

    /* The native file stays at its original address. The copied methods table
     * lives in an aligned suffix of the same SQLite allocation. */
    FaultFile *probe = fault_file(file);
    probe->native = file->pMethods;
    probe->methods = *probe->native;
    if (fault->error == SQLITE_IOERR_WRITE) {
        probe->methods.xWrite = fault_write;
    } else {
        probe->methods.xSync = fault_sync;
    }
    file->pMethods = &probe->methods;
    return rc;
}

__attribute__((constructor)) static void install_publication_fault(void) {
    const char *heap = getenv("IH_SQLITE_HEAP");
    const char *mode = getenv("IH_SQLITE_FAULT");
    trace_path = getenv("IH_SQLITE_TRACE");
    if (!heap || !mode || !trace_path) return;

    for (size_t i = 0; i < sizeof(faults) / sizeof(faults[0]); ++i) {
        if (strcmp(mode, faults[i].mode) == 0) {
            fault = &faults[i];
            break;
        }
    }
    if (!fault) return;

    target_path = sqlite3_mprintf("%s%s", heap,
        fault->open_flag == SQLITE_OPEN_MAIN_JOURNAL ? "-journal" : "");
    stage_path = sqlite3_mprintf("%s.stage", trace_path);
    sqlite3_vfs *vfs = sqlite3_vfs_find(NULL);
    if (!vfs || vfs->szOsFile <= 0 || !target_path || !stage_path) abort();

    size_t alignment = _Alignof(FaultFile);
    fault_offset = ((size_t)vfs->szOsFile + alignment - 1) / alignment * alignment;
    if (fault_offset > INT_MAX - sizeof(FaultFile)) abort();
    native_open = vfs->xOpen;
    vfs->szOsFile = (int)(fault_offset + sizeof(FaultFile));
    vfs->xOpen = fault_open;
}
