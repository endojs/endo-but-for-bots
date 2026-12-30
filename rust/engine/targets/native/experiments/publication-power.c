/* Test-only VFS for virtual power cuts during the first-publication
 * journal mode transitions. The disposable worker supplies the stage file. */
#define _XOPEN_SOURCE 700

#include "sqlite3.h"

#include <limits.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

enum { PAGE_SIZE = 4096, WRITE_VERSION = 18, READ_VERSION = 19 };

typedef struct {
    const char *boundary;
    const char *stage;
    unsigned char version;
    int after_sync;
} Cut;

static const Cut cuts[] = {
    {"first-delete-before-sync", "before-delete", 1, 0},
    {"first-delete-after-sync", "before-delete", 1, 1},
    {"first-wal-before-sync", "before-wal", 2, 0},
    {"first-wal-after-sync", "before-wal", 2, 1},
};

typedef struct {
    sqlite3_io_methods methods;
    const sqlite3_io_methods *native;
    int pending;
} PowerFile;

static int (*native_open)(sqlite3_vfs *, const char *, sqlite3_file *, int, int *);
static size_t probe_offset;
static const Cut *cut;
static const char *heap_path;
static const char *trace_path;
static char *stage_path;

static PowerFile *power_file(sqlite3_file *file) {
    return (PowerFile *)((char *)file + probe_offset);
}

static int stage_matches(void) {
    FILE *stage = fopen(stage_path, "r");
    if (!stage) return 0;

    char value[32];
    size_t length = fread(value, 1, sizeof(value), stage);
    int match = !ferror(stage) && length == strlen(cut->stage) &&
                memcmp(value, cut->stage, length) == 0;
    if (fclose(stage)) abort();
    return match;
}

static int power_write(sqlite3_file *file, const void *data, int length,
                       sqlite3_int64 offset) {
    PowerFile *probe = power_file(file);
    if (probe->pending && length > 0 && offset < PAGE_SIZE) {
        /* A second write to page 1 could replace some or all of the witness. */
        abort();
    }

    int rc = probe->native->xWrite(file, data, length, offset);
    const unsigned char *page = data;
    /* Folding the seed WAL can write page 1 in before-delete too.
     * Its WAL-format header is distinct from the transition to DELETE. */
    if (rc == SQLITE_OK && offset == 0 && length == PAGE_SIZE &&
        memcmp(page, "SQLite format 3", sizeof("SQLite format 3")) == 0 &&
        page[16] == (PAGE_SIZE >> 8) && page[17] == (PAGE_SIZE & 0xff) &&
        page[WRITE_VERSION] == cut->version && page[READ_VERSION] == cut->version &&
        stage_matches()) {
        probe->pending = 1;
        FILE *trace = fopen(trace_path, "a");
        if (!trace || fprintf(trace,
            "{\"role\":\"main\",\"armed\":true,\"rc\":0,\"op\":\"write\","
            "\"stage\":\"%s\",\"offset\":0,\"length\":%d,"
            "\"writeVersion\":%u,\"readVersion\":%u}\n",
            cut->stage, length, (unsigned)page[WRITE_VERSION],
            (unsigned)page[READ_VERSION]) < 0 || fclose(trace)) abort();
    }
    return rc;
}

static int power_sync(sqlite3_file *file, int flags) {
    PowerFile *probe = power_file(file);
    if (!probe->pending) return probe->native->xSync(file, flags);
    if (!stage_matches()) abort();
    probe->pending = 0;

    if (cut->after_sync) {
        int rc = probe->native->xSync(file, flags);
        if (rc != SQLITE_OK) return rc;
    }

    FILE *trace = fopen(trace_path, "a");
    if (!trace) abort();
    if (cut->after_sync && fprintf(trace,
        "{\"role\":\"main\",\"armed\":true,\"rc\":0,\"op\":\"sync\","
        "\"stage\":\"%s\",\"syncFlags\":%d}\n", cut->stage, flags) < 0) abort();
    if (fprintf(trace,
        "{\"role\":\"main\",\"armed\":true,\"rc\":0,\"op\":\"cut\","
        "\"boundary\":\"%s\",\"stage\":\"%s\",\"pid\":%ld,\"syncFlags\":%d}\n",
        cut->boundary, cut->stage, (long)getpid(), flags) < 0 ||
        fclose(trace)) abort();

    if (raise(SIGSTOP)) abort();
    for (;;) pause();
}

static int is_target(const char *name) {
    if (strcmp(name, heap_path) == 0) return 1;

    /* Resolve aliases after xOpen, including Darwin's /tmp mapping. */
    char *opened = realpath(name, NULL);
    char *target = realpath(heap_path, NULL);
    int match = opened && target && strcmp(opened, target) == 0;
    free(opened);
    free(target);
    return match;
}

static int power_open(sqlite3_vfs *vfs, const char *name, sqlite3_file *file,
                      int flags, int *used_flags) {
    int rc = native_open(vfs, name, file, flags, used_flags);
    if (rc != SQLITE_OK || !file->pMethods || !name ||
        !(flags & SQLITE_OPEN_MAIN_DB) || !is_target(name)) return rc;

    /* Leave the native handle in place and store the copied methods in
     * the aligned suffix of the SQLite file allocation. */
    PowerFile *probe = power_file(file);
    *probe = (PowerFile){0};
    probe->native = file->pMethods;
    probe->methods = *probe->native;
    probe->methods.xWrite = power_write;
    probe->methods.xSync = power_sync;
    file->pMethods = &probe->methods;
    return rc;
}

__attribute__((constructor)) static void install_publication_power(void) {
    heap_path = getenv("IH_SQLITE_HEAP");
    const char *mode = getenv("IH_SQLITE_FAULT");
    trace_path = getenv("IH_SQLITE_TRACE");
    if (!heap_path || !mode || !trace_path) return;

    for (size_t i = 0; i < sizeof(cuts) / sizeof(cuts[0]); ++i) {
        if (strcmp(mode, cuts[i].boundary) == 0) {
            cut = &cuts[i];
            break;
        }
    }
    if (!cut) return;

    stage_path = sqlite3_mprintf("%s.stage", trace_path);
    sqlite3_vfs *vfs = sqlite3_vfs_find(NULL);
    if (!vfs || vfs->szOsFile <= 0 || !stage_path) abort();

    size_t alignment = _Alignof(PowerFile);
    probe_offset = ((size_t)vfs->szOsFile + alignment - 1) / alignment * alignment;
    if (probe_offset > INT_MAX - sizeof(PowerFile)) abort();
    native_open = vfs->xOpen;
    vfs->szOsFile = (int)(probe_offset + sizeof(PowerFile));
    vfs->xOpen = power_open;
}
