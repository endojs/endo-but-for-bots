// Disposable Darwin allocator observer. Loaded only into measured children.
#include <inttypes.h>
#include <mach/mach.h>
#include <malloc/malloc.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>

#define LARGE (512 * 1024)
#define INTERPOSE(replacement, original)                                      \
  __attribute__((used)) static const struct {                                 \
    const void *replacement, *original;                                       \
  } interpose_##original __attribute__((section("__DATA,__interpose"))) = {  \
      (const void *)(uintptr_t)&replacement,                                  \
      (const void *)(uintptr_t)&original}

static _Atomic size_t large_callocs, calloc_request, calloc_usable;
static _Atomic size_t large_reallocs, old_usable, new_usable, realloc_request;
static _Atomic uintptr_t calloc_addr, old_addr, new_addr;

static void *observed_calloc(size_t count, size_t size) {
  void *p = calloc(count, size);
  if (p && size && count <= SIZE_MAX / size && count * size >= LARGE) {
    atomic_fetch_add(&large_callocs, 1);
    atomic_store(&calloc_request, count * size);
    atomic_store(&calloc_usable, malloc_size(p));
    atomic_store(&calloc_addr, (uintptr_t)p);
  }
  return p;
}

static void *observed_realloc(void *before, size_t size) {
  size_t usable = before ? malloc_size(before) : 0;
  uintptr_t address = (uintptr_t)before;
  void *after = realloc(before, size);
  if (usable >= LARGE && after) {
    atomic_fetch_add(&large_reallocs, 1);
    atomic_store(&old_addr, address);
    atomic_store(&new_addr, (uintptr_t)after);
    atomic_store(&old_usable, usable);
    atomic_store(&new_usable, malloc_size(after));
    atomic_store(&realloc_request, size);
  }
  return after;
}

static ssize_t observed_read(int fd, void *buf, size_t size) {
  if (fd == STDIN_FILENO) {
    malloc_statistics_t stats;
    malloc_zone_statistics(NULL, &stats);
    mach_task_basic_info_data_t vm = {0};
    mach_msg_type_number_t count = MACH_TASK_BASIC_INFO_COUNT;
    kern_return_t task_status =
        task_info(mach_task_self(), MACH_TASK_BASIC_INFO, (task_info_t)&vm, &count);
    char line[1024];
    int n = snprintf(
        line, sizeof line,
        "allocator owned=%zu peak_owned=%zu reserved=%zu live_blocks=%u"
        " large_callocs=%zu calloc_request=%zu calloc_usable=%zu calloc_addr=%" PRIuPTR
        " large_reallocs=%zu realloc_request=%zu old_usable=%zu new_usable=%zu"
        " old_addr=%" PRIuPTR " new_addr=%" PRIuPTR
        " task_status=%d rss=%zu rss_peak=%zu virtual=%zu\n",
        stats.size_in_use, stats.max_size_in_use, stats.size_allocated,
        stats.blocks_in_use, atomic_load(&large_callocs),
        atomic_load(&calloc_request), atomic_load(&calloc_usable),
        atomic_load(&calloc_addr), atomic_load(&large_reallocs),
        atomic_load(&realloc_request), atomic_load(&old_usable),
        atomic_load(&new_usable), atomic_load(&old_addr), atomic_load(&new_addr),
        task_status, (size_t)vm.resident_size, (size_t)vm.resident_size_max,
        (size_t)vm.virtual_size);
    if (n > 0 && (size_t)n < sizeof line) {
      write(STDERR_FILENO, line, (size_t)n);
    }
  }
  return read(fd, buf, size);
}

INTERPOSE(observed_calloc, calloc);
INTERPOSE(observed_realloc, realloc);
INTERPOSE(observed_read, read);
