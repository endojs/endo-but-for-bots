#!/usr/bin/env python3
"""Run the native vat-wake fixture with counters in its pinned bundled SQLite.

The same file is Cargo's C compiler wrapper. A fresh build directory prevents
reuse of uninstrumented SQLite objects and keeps the probe out of normal builds.
"""
import hashlib
import os
from pathlib import Path
import shlex
import subprocess
import sys
import tempfile


AMALGAMATION_SHA256 = "7956a38f236a6be6c0bb30c96ba4f85f19e5a69f6beb6d2c62c9d246972a6775"
SUPPORT = Path(__file__).resolve().parent
ROOT = SUPPORT.parents[3]

COUNTERS = r"""
/* Fixture diagnostics. Each measured child uses SQLite on one thread. */
#include <stdio.h>
#include <stdlib.h>

enum { PROBE_OTHER, PROBE_MAP_POINT, PROBE_MAP_METADATA, PROBE_RANGE, PROBE_BUCKETS };
static int probeBucket;
static int probeEnabled = -1;
static unsigned char probeMapId[8];
static int probeHasMapId;
static int probeInGet;
static int probeEvents;
static const char *const probeNames[] = {"other", "map-point", "map-metadata", "range"};
static struct {
  unsigned long long visits[3], bytes;
} probeCounts[PROBE_BUCKETS];

static void probeReport(void){
  int i;
  for(i = 0; i < PROBE_BUCKETS; ++i){
    printf("sqlite-pages %s %llu %llu %llu %llu\n", probeNames[i],
      probeCounts[i].visits[0], probeCounts[i].visits[1],
      probeCounts[i].visits[2], probeCounts[i].bytes);
  }
}

static void probeInit(void){
  const char *id = getenv("PIGIRON_SQLITE_PROBE_MAP");
  int i;
  probeEnabled = getenv("PIGIRON_SQLITE_PAGE_PROBE")!=0;
  if( !probeEnabled ) return;
  if( atexit(probeReport)!=0 ) abort();
  probeEvents = getenv("PIGIRON_SQLITE_PAGE_EVENTS")!=0;
  if( id ){
    if( strlen(id)!=2*sizeof(probeMapId) || strspn(id, "0123456789abcdef")!=strlen(id) ) abort();
    for(i = 0; i < (int)sizeof(probeMapId); ++i){
      char byte[3] = {id[2*i], id[2*i+1], 0};
      probeMapId[i] = (unsigned char)strtoul(byte, 0, 16);
    }
    probeHasMapId = 1;
  }
}

static void probePage(int method, Pager *pager, Pgno page){
  int bytes = pager->pageSize;
  if( probeEnabled<0 ) probeInit();
  if( !probeEnabled ) return;
  probeCounts[probeBucket].visits[method]++;
  probeCounts[probeBucket].bytes += bytes;
  if( probeEvents ){
    const char *methods[] = {"get", "cache-lookup", "direct-overflow"};
    printf("sqlite-page %s %s %p %u %d\n",
      probeNames[probeBucket], methods[method], (void*)pager, page, bytes);
    fflush(stdout);
  }
}
"""

STEP_WRAPPER = r"""
static int probeOriginalStep(Vdbe *p);

static int sqlite3Step(Vdbe *p){
  int previous = probeBucket;
  int result;
  const char *sql = p->zSql;
  if( probeEnabled<0 ) probeInit();
  if( !probeEnabled ) return probeOriginalStep(p);
  if( probeHasMapId && sql && strstr(sql, "FROM pigiron_record WHERE space = ?1 AND key = ?2")
    && p->nVar>=2 && (p->aVar[0].flags & MEM_Int) && p->aVar[0].u.i==1
    && (p->aVar[1].flags & MEM_Blob) && p->aVar[1].n>=9
    && memcmp(p->aVar[1].z+1, probeMapId, sizeof(probeMapId))==0
  ){
    int prefix = p->aVar[1].z[0];
    if( prefix==3 || prefix==4 || prefix==0x12 ) probeBucket = PROBE_MAP_POINT;
    if( prefix==1 || prefix==2 ) probeBucket = PROBE_MAP_METADATA;
  }else if( sql &&
    strstr(sql, "FROM pigiron_record WHERE space = ?1 AND key >= ?2 AND key < ?3")
  ){
    probeBucket = PROBE_RANGE;
  }
  result = probeOriginalStep(p);
  probeBucket = previous;
  return result;
}

static int probeOriginalStep(Vdbe *p){
"""


def instrument(source):
    if hashlib.sha256(source).hexdigest() != AMALGAMATION_SHA256:
        raise SystemExit("SQLite page probe requires the reviewed libsqlite3-sys 0.28.0 amalgamation")
    sql = source.decode()
    edits = [
        (
            "/* Dispatch all page fetch requests to the appropriate getter method.",
            COUNTERS + "\n/* Dispatch all page fetch requests to the appropriate getter method.",
        ),
        (
            "  return pPager->xGet(pPager, pgno, ppPage, flags);",
            "  int rc;\n"
            "  ++probeInGet;\n"
            "  rc = pPager->xGet(pPager, pgno, ppPage, flags);\n"
            "  --probeInGet;\n"
            "  if( rc==SQLITE_OK && *ppPage ) probePage(0, pPager, pgno);\n"
            "  return rc;",
        ),
        (
            "  if( pPage==0 ) return 0;\n"
            "  return sqlite3PcacheFetchFinish(pPager->pPCache, pgno, pPage);",
            "  if( pPage==0 ) return 0;\n"
            "  if( !probeInGet ) probePage(1, pPager, pgno);\n"
            "  return sqlite3PcacheFetchFinish(pPager->pPCache, pgno, pPage);",
        ),
        (
            "          rc = sqlite3OsRead(fd, aWrite, a+4, (i64)pBt->pageSize*(nextPage-1));",
            "          rc = sqlite3OsRead(fd, aWrite, a+4, (i64)pBt->pageSize*(nextPage-1));\n"
            "          if( rc==SQLITE_OK ) probePage(2, pBt->pPager, nextPage);",
        ),
        ("static int sqlite3Step(Vdbe *p){", STEP_WRAPPER),
    ]
    for before, after in edits:
        if sql.count(before) != 1:
            raise SystemExit(f"unexpected SQLite hook location {before!r}")
        sql = sql.replace(before, after)
    return sql


def compile_with_probe(args):
    compiler = shlex.split(os.environ["PIGIRON_PROBE_REAL_CC"])
    sources = [(index, Path(arg)) for index, arg in enumerate(args) if Path(arg).name == "sqlite3.c"]
    if not sources:
        os.execvp(compiler[0], [*compiler, *args])
    if len(sources) != 1:
        raise SystemExit("expected one SQLite amalgamation")
    index, source = sources[0]
    with tempfile.TemporaryDirectory(prefix="pigiron-amalgamation-") as workspace:
        modified = Path(workspace) / "sqlite3.c"
        modified.write_text(instrument(source.read_bytes()))
        args[index:index + 1] = ["-I", str(source.resolve().parent), str(modified)]
        subprocess.run([*compiler, *args], check=True)


def run_fixture(args):
    environment = os.environ.copy()
    for prefix in ("CC_", "CFLAGS_", "LIBSQLITE3_"):
        if any(name.startswith(prefix) for name in environment):
            raise SystemExit(f"unset {prefix} overrides to run the pinned SQLite page probe")
    if any(name in environment for name in ("CFLAGS", "TARGET_CC", "HOST_CC", "TARGET_CFLAGS", "HOST_CFLAGS")):
        raise SystemExit("unset compiler and C flag overrides to run the SQLite page probe")
    environment.update(
        CC=str(Path(__file__).resolve()),
        PIGIRON_PROBE_REAL_CC=environment.get("CC", "cc"),
        PIGIRON_SQLITE_PAGE_PROBE="1",
    )
    with tempfile.TemporaryDirectory(prefix="pigiron-page-probe-") as target:
        environment["CARGO_TARGET_DIR"] = target
        subprocess.run(
            ["cargo", "test", "--locked", "-p", "pigiron", "--features", "native-sqlite",
             "--test", "vat_wake", "--", "--nocapture", *(args or ["cold_guest_map_at_two_scales"])],
            cwd=ROOT, env=environment, check=True,
        )


if __name__ == "__main__":
    try:
        if "PIGIRON_PROBE_REAL_CC" in os.environ:
            compile_with_probe(sys.argv[1:])
        else:
            run_fixture(sys.argv[1:])
    except subprocess.CalledProcessError as error:
        raise SystemExit(error.returncode)
