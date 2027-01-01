/* Test-only object for a dedicated worker executable linked with bundled SQLite.
 * IH_PUBLICATION_LOG names a separate append-only trace file. Each completed
 * native call appends kind, operation, amount and SQLite result code as
 * tab-separated fields. The amount is the requested byte count for writes,
 * the requested lock level for locks and unlocks, and zero for sync and
 * close. Lock, unlock and close records cover only the main database. */
#define _POSIX_C_SOURCE 200809L

#include "sqlite3.h"

#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>

typedef struct {
    sqlite3_io_methods methods;
    const sqlite3_io_methods *native;
    const char *kind;
} PublicationFile;

static int (*native_open)(sqlite3_vfs *, const char *, sqlite3_file *, int, int *);
static size_t probe_offset;
static int log_fd;

static PublicationFile *publication_file(sqlite3_file *file) {
    return (PublicationFile *)((char *)file + probe_offset);
}

static void record(const char *kind, const char *op, int amount, int rc) {
    char line[80];
    int length = snprintf(line, sizeof(line), "%s\t%s\t%d\t%d\n",
                          kind, op, amount, rc);
    if (length < 0 || (size_t)length >= sizeof(line)) abort();

    /* A single append keeps each row together. The completed write is visible
     * to the sampler before control returns to SQLite. */
    ssize_t written;
    do {
        written = write(log_fd, line, (size_t)length);
    } while (written < 0 && errno == EINTR);
    if (written != length) abort();
}

static int publication_write(sqlite3_file *file, const void *data, int bytes,
                             sqlite3_int64 offset) {
    PublicationFile *probe = publication_file(file);
    int rc = probe->native->xWrite(file, data, bytes, offset);
    record(probe->kind, "write", bytes, rc);
    return rc;
}

static int publication_sync(sqlite3_file *file, int flags) {
    PublicationFile *probe = publication_file(file);
    int rc = probe->native->xSync(file, flags);
    record(probe->kind, "sync", 0, rc);
    return rc;
}

static int publication_lock(sqlite3_file *file, int level) {
    PublicationFile *probe = publication_file(file);
    int rc = probe->native->xLock(file, level);
    record("main", "lock", level, rc);
    return rc;
}

static int publication_unlock(sqlite3_file *file, int level) {
    PublicationFile *probe = publication_file(file);
    int rc = probe->native->xUnlock(file, level);
    record("main", "unlock", level, rc);
    return rc;
}

static int publication_close(sqlite3_file *file) {
    PublicationFile *probe = publication_file(file);
    const sqlite3_io_methods *native = probe->native;
    int rc = native->xClose(file);
    record("main", "close", 0, rc);
    return rc;
}

static const char *file_kind(int flags) {
    if (flags & SQLITE_OPEN_MAIN_DB) return "main";
    if (flags & SQLITE_OPEN_WAL) return "wal";
    if (flags & SQLITE_OPEN_MAIN_JOURNAL) return "journal";
    return "other";
}

static int publication_open(sqlite3_vfs *vfs, const char *name,
                            sqlite3_file *file, int flags, int *used_flags) {
    int rc = native_open(vfs, name, file, flags, used_flags);
    if (rc != SQLITE_OK || !file->pMethods) return rc;

    /* SQLite owns this aligned suffix through xClose. The native file itself
     * stays at its original address and retains every other VFS method. */
    PublicationFile *probe = publication_file(file);
    probe->native = file->pMethods;
    probe->methods = *probe->native;
    probe->kind = file_kind(flags);
    if (probe->native->xWrite) probe->methods.xWrite = publication_write;
    if (probe->native->xSync) probe->methods.xSync = publication_sync;
    if (flags & SQLITE_OPEN_MAIN_DB) {
        if (probe->native->xLock) probe->methods.xLock = publication_lock;
        if (probe->native->xUnlock) probe->methods.xUnlock = publication_unlock;
        probe->methods.xClose = publication_close;
    }
    file->pMethods = &probe->methods;
    return rc;
}

__attribute__((constructor)) static void install_publication_probe(void) {
    const char *log_path = getenv("IH_PUBLICATION_LOG");
    if (!log_path) return;
    log_fd = open(log_path, O_WRONLY | O_CREAT | O_APPEND | O_CLOEXEC, 0600);
    if (log_fd < 0) {
        perror("IH_PUBLICATION_LOG");
        abort();
    }

    /* Install before SQLite allocates any files, on its default native VFS. */
    sqlite3_vfs *vfs = sqlite3_vfs_find(NULL);
    if (!vfs || vfs->szOsFile <= 0) abort();
    size_t alignment = _Alignof(PublicationFile);
    probe_offset = ((size_t)vfs->szOsFile + alignment - 1) / alignment * alignment;
    if (probe_offset > INT_MAX - sizeof(PublicationFile)) abort();
    native_open = vfs->xOpen;
    vfs->szOsFile = (int)(probe_offset + sizeof(PublicationFile));
    vfs->xOpen = publication_open;
}
