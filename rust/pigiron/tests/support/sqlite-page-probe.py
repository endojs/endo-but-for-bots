#!/usr/bin/env python3
"""Run a native wake or inventory fixture with counters in its pinned bundled SQLite.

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
#include <errno.h>
#include <stdio.h>
#include <stdlib.h>

enum {
  PROBE_OTHER, PROBE_MAP_POINT, PROBE_MAP_METADATA, PROBE_RANGE,
  PROBE_RECORD, PROBE_BUCKETS
};
enum {
  PROBE_COMPARE, PROBE_MAP_CANDIDATE, PROBE_MIXED_ACQUISITION, PROBE_COLLECTION_PAGE, PROBE_DATABASE_HEADER,
  PROBE_ADVANCE, PROBE_PAYLOAD,
  PROBE_VM_HEADER, PROBE_VM_COLUMN, PROBE_VM_HEX,
  PROBE_READ, PROBE_WRITE, PROBE_FETCH, PROBE_WAL_HASH, PROBE_WAL_RECOVER,
  PROBE_WAL_CHECKPOINT, PROBE_WAL_ITERATE, PROBE_WAL_SORT,
  PROBE_WAL_RECOVER_COLLECTION, PROBE_WAL_CHECKPOINT_COLLECTION,
  PROBE_WAL_RECOVER_OUTSIDE, PROBE_WAL_CHECKPOINT_OUTSIDE, PROBE_WORK_KINDS
};
static int probeBucket;
static int probeEnabled = -1;
static unsigned char probeMapId[8];
static int probeHasMapId;
static unsigned probeRecordRoot, probeCollectionRoot, probeMaskRoot;
static const char *probeDatabase;
static FILE *probeOwners;
static unsigned long probeOwnersSize;
static unsigned long long probeOwnerLookups, probeWalOwnerLookups, probeOwnerReads;
static struct {
  unsigned page;
  unsigned char owned;
} probeOwnerCache[256];
static int probeInGet;
static int probeEvents, probeDynamicOwnership, probeWeak;
static unsigned probeRoot;
static const char *const probeNames[] = {
  "other", "map-point", "map-metadata", "range", "record-other"
};
static const char *const probeWorkNames[] = {
  "index-compare", "map-candidate", "mixed-acquisition", "collection-page", "database-header",
  "cursor-advance", "btree-payload",
  "vm-header", "vm-column", "vm-hex",
  "vfs-read", "vfs-write", "vfs-fetch", "wal-hash", "wal-recover",
  "wal-checkpoint", "wal-iterate", "wal-sort",
  "wal-recover-collection", "wal-checkpoint-collection",
  "wal-recover-outside", "wal-checkpoint-outside"
};
static struct {
  unsigned long long visits[3], bytes;
} probeCounts[PROBE_BUCKETS];
static struct {
  unsigned long long calls, bytes;
} probeWorkCounts[PROBE_BUCKETS][PROBE_WORK_KINDS];

static void probeReport(void){
  int i, j;
  const char *mode = getenv("PIGIRON_VAT_MODE");
  const char *size = getenv("PIGIRON_VAT_COUNT");
  const char *revision = getenv("PIGIRON_VAT_REVISION");
  printf("sqlite-probe %s %s %s\n", mode ? mode : "-", size ? size : "-",
    revision ? revision : "-");
  if( probeOwners ){
    printf("sqlite-ownership %lu %llu %llu %llu\n", probeOwnersSize,
      probeOwnerLookups, probeWalOwnerLookups, probeOwnerReads);
    if( fclose(probeOwners)!=0 ) abort();
  }
  for(i = 0; i < PROBE_BUCKETS; ++i){
    printf("sqlite-pages %s %llu %llu %llu %llu\n", probeNames[i],
      probeCounts[i].visits[0], probeCounts[i].visits[1],
      probeCounts[i].visits[2], probeCounts[i].bytes);
    for(j = 0; j < PROBE_WORK_KINDS; ++j){
      if( probeWorkCounts[i][j].calls ){
        printf("sqlite-work %s %s %llu %llu\n", probeNames[i], probeWorkNames[j],
          probeWorkCounts[i][j].calls, probeWorkCounts[i][j].bytes);
      }
    }
  }
}

static void probeInit(void){
  const char *id = getenv("PIGIRON_SQLITE_PROBE_MAP");
  const char *roots = getenv("PIGIRON_SQLITE_PROBE_ROOTS");
  const char *ownerPath = getenv("PIGIRON_SQLITE_PROBE_OWNER");
  int i;
  probeEnabled = getenv("PIGIRON_SQLITE_PAGE_PROBE")!=0;
  if( !probeEnabled ) return;
  if( atexit(probeReport)!=0 ) abort();
  probeWeak = getenv("PIGIRON_WEAK_NATIVE_PAGE_PROBE")!=0;
  probeDatabase = getenv("PIGIRON_SQLITE_PROBE_DB");
  probeEvents = getenv("PIGIRON_SQLITE_PAGE_EVENTS")!=0;
  probeDynamicOwnership = getenv("PIGIRON_SQLITE_PROBE_DYNAMIC_OWNER")!=0;
  if( id ){
    if( !roots || sscanf(roots, "%u:%u:%u", &probeRecordRoot, &probeCollectionRoot, &probeMaskRoot)<2
      || !probeRecordRoot || probeRecordRoot==probeCollectionRoot
      || (probeMaskRoot && (probeMaskRoot==probeRecordRoot || probeMaskRoot==probeCollectionRoot)) ) abort();
    if( strlen(id)!=2*sizeof(probeMapId) || strspn(id, "0123456789abcdef")!=strlen(id) ) abort();
    for(i = 0; i < (int)sizeof(probeMapId); ++i){
      char byte[3] = {id[2*i], id[2*i+1], 0};
      probeMapId[i] = (unsigned char)strtoul(byte, 0, 16);
    }
    probeHasMapId = 1;
    if( probeCollectionRoot ){
      long size;
      if( !probeDatabase || !ownerPath || !(probeOwners = fopen(ownerPath, "rb")) ) abort();
      if( setvbuf(probeOwners, 0, _IONBF, 0)!=0
        || fseek(probeOwners, 0, SEEK_END)!=0 || (size = ftell(probeOwners))<=0
        || (probeCollectionRoot>=(unsigned long)size || probeMaskRoot>=(unsigned long)size) ) abort();
      probeOwnersSize = (unsigned long)size;
    }
  }
}

/* Pager and WAL events request census bytes. The direct-mapped cache is fixed
** size and an uncached page costs one byte of unbuffered diagnostic I/O. */
static int probeOwnsPage(unsigned page, int wal){
  unsigned slot;
  int byte;
  if( !probeOwners || page==0 || page>=probeOwnersSize ) return 0;
  if( wal ) ++probeWalOwnerLookups;
  else ++probeOwnerLookups;
  slot = page % (sizeof(probeOwnerCache)/sizeof(probeOwnerCache[0]));
  if( probeOwnerCache[slot].page!=page ){
    if( fseek(probeOwners, (long)page, SEEK_SET)!=0
      || (byte = fgetc(probeOwners))<0 || byte>2 ) abort();
    ++probeOwnerReads;
    probeOwnerCache[slot].page = page;
    probeOwnerCache[slot].owned = (unsigned char)byte;
  }
  return probeOwnerCache[slot].owned;
}

static void probeWork(int kind, unsigned long long bytes, unsigned root, unsigned page){
  if( probeEnabled<0 ) probeInit();
  if( !probeEnabled ) return;
  probeWorkCounts[probeBucket][kind].calls++;
  probeWorkCounts[probeBucket][kind].bytes += bytes;
  if( probeEvents ){
    printf("sqlite-inspect %s %s root=%u page=%u bytes=%llu\n",
      probeNames[probeBucket], probeWorkNames[kind], root, page, bytes);
    fflush(stdout);
  }
}

/* File roles are checked against the measured database's canonical pathname. */
static const char *probeFileRole(const char *path){
  size_t length;
  if( !path || !probeDatabase ) return "other";
  length = strlen(probeDatabase);
  if( strncmp(path, probeDatabase, length)!=0 ) return "other";
  path += length;
  if( !*path ) return "db";
  if( strcmp(path, "-wal")==0 ) return "wal";
  if( strcmp(path, "-shm")==0 ) return "shm";
  return "other";
}

/* The Unix hooks report returned I/O bytes and mapping extents, which
** are distinct from bytes serviced by the device or faulted into memory.
** A sync event is one SQLite full_fsync invocation. */
static void probeUnixIo(
  const char *kind, const char *path, sqlite3_int64 offset, sqlite3_int64 requested,
  sqlite3_int64 result
){
  int savedErrno = errno;
  if( probeEnabled<0 ) probeInit();
  if( probeEvents ){
    printf("sqlite-unix %s %s offset=%lld requested=%lld result=%lld\n",
      probeFileRole(path), kind, (long long)offset, (long long)requested, (long long)result);
    fflush(stdout);
  }
  errno = savedErrno;
}

/* Emit page-number events for the external weak-collection census. */
static void probeWeakPage(const char *kind, const char *path, unsigned page, unsigned bytes){
  const char *role;
  if( probeEnabled<0 ) probeInit();
  if( !probeWeak || !probeEvents ) return;
  role = probeFileRole(path);
  if( strcmp(role, "other")==0 ) return;
  printf("sqlite-weak-page %s %s %u %u\n", kind, role, page, bytes);
  fflush(stdout);
}

/* Classify frames using the seed census. For mutating wakes also report any
** other frame by page number for the endpoint and allocation owner checks.
** Invalid recovery frames remain in unattributed WAL and Unix events. */
static void probeWalPage(int recover, unsigned bytes, const char *path, unsigned page){
  int owned;
  if( probeEnabled<0 ) probeInit();
  probeWeakPage(recover ? "recover" : "checkpoint", path, page, bytes);
  if( !probeOwners || strcmp(probeFileRole(path), "wal")!=0 ) return;
  owned = probeOwnsPage(page, 1);
  if( probeDynamicOwnership && !owned ){
    printf("sqlite-owner-event %s %s %u %u\n",
      recover ? "recovery" : "checkpoint", probeNames[probeBucket], page, bytes);
    fflush(stdout);
  }
  probeWork(recover
    ? (owned ? PROBE_WAL_RECOVER_COLLECTION : PROBE_WAL_RECOVER_OUTSIDE)
    : (owned ? PROBE_WAL_CHECKPOINT_COLLECTION : PROBE_WAL_CHECKPOINT_OUTSIDE),
    bytes, owned==2 ? probeMaskRoot : owned ? probeCollectionRoot : 0, page);
}
"""

PAGE_COUNTER = r"""
static void probePage(int method, Pager *pager, Pgno page, PgHdr *header){
  int bytes = pager->pageSize;
  if( probeEnabled<0 ) probeInit();
  if( !probeEnabled ) return;
  const char *methods[] = {"get", "cache-lookup", "direct-overflow"};
  probeWeakPage(methods[method], sqlite3PagerFilename(pager, 0), page, bytes);
  int mainDb = probeOwners && strcmp(sqlite3PagerFilename(pager, 0), probeDatabase)==0;
  int owned = mainDb ? probeOwnsPage(page, 0) : 0;
  if( owned ) probeWork(PROBE_COLLECTION_PAGE, bytes, owned==2 ? probeMaskRoot : probeCollectionRoot, page);
  if( probeDynamicOwnership && mainDb && !owned ){
    printf("sqlite-owner-event acquire %s %u %d\n", probeNames[probeBucket], page, bytes);
    fflush(stdout);
  }
  if( mainDb && page==1 ) probeWork(PROBE_DATABASE_HEADER, bytes, 1, page);
  if( header ) header->probeNeedsAttribution = !owned && probeBucket==PROBE_RECORD;
  probeCounts[probeBucket].visits[method]++;
  probeCounts[probeBucket].bytes += bytes;
  if( probeEvents ){
    printf("sqlite-page %s %s %p %u %d\n",
      probeNames[probeBucket], methods[method], (void*)pager, page, bytes);
    fflush(stdout);
  }
}
"""

BTREE_COUNTER = r"""
static void probeCursor(int kind, BtCursor *cursor, unsigned bytes){
  probeWork(kind, bytes, cursor->pgnoRoot, cursor->pPage ? cursor->pPage->pgno : 0);
}

static unsigned probeVmRoot(VdbeCursor *cursor){
  if( !probeWeak || cursor->eCurType!=CURTYPE_BTREE || !cursor->uc.pCursor ) return 0;
  return cursor->uc.pCursor->pgnoRoot;
}

static int probeVarint(const u8 *record, unsigned limit, unsigned *pos, u32 *value){
  unsigned i;
  *value = 0;
  for(i = 0; i<5 && *pos<limit; ++i){
    u8 byte = record[(*pos)++];
    *value = (*value<<7) | (byte&0x7f);
    if( (byte&0x80)==0 ) return 1;
  }
  return 0;
}

/* Diagnostic decoding of a valid three-column WITHOUT ROWID fixture record.
** This tags search candidates that belong to the measured Map even when
** the statement is accessing a different record. It does not charge the
** payload column as consumed just because it resides in the same record. */
static void probeIndex(
  BtCursor *cursor, UnpackedRecord *search, const u8 *record,
  unsigned bytes, unsigned envelope
){
  u32 header, space, type, keyBytes;
  unsigned pos = 0;
  const u8 *key;
  int prefix;
  unsigned root = cursor->pgnoRoot;
  if( probeBucket==PROBE_MAP_POINT && root!=(probeCollectionRoot ? probeCollectionRoot : probeRecordRoot)
    && (!probeMaskRoot || root!=probeMaskRoot) ){
    abort();
  }
  if( probeBucket==PROBE_MAP_METADATA && root!=probeRecordRoot ) abort();
  probeCursor(PROBE_COMPARE, cursor, bytes+envelope);
  if( !probeHasMapId || (root!=probeRecordRoot && root!=probeCollectionRoot && root!=probeMaskRoot)
    || bytes<9 || search->nField<2
    || !(search->aMem[0].flags & MEM_Int) || search->aMem[0].u.i!=1
    || !(search->aMem[1].flags & MEM_Blob) || search->aMem[1].n<=0
  ) return;
  if( !probeVarint(record, bytes, &pos, &header) || header<pos+2 || header>bytes ) return;
  if( !probeVarint(record, header, &pos, &space) || (space!=9 && space!=1) ) return;
  if( !probeVarint(record, header, &pos, &type) || pos>=header || type<12 || (type&1)!=0 ){
    return;
  }
  key = record+header;
  if( space==1 ){
    if( header==bytes || *key!=1 ) return;
    ++key;
    ++header;
  }
  keyBytes = (type-12)/2;
  if( keyBytes<9 || keyBytes>bytes-header ) return;
  prefix = key[0];
  if( (prefix==1 || prefix==2 || prefix==3 || prefix==4 || prefix==0x12
    || (prefix>=0x18 && prefix<=0x1a))
    && memcmp(key+1, probeMapId, sizeof(probeMapId))==0
  ){
    PgHdr *page = cursor->pPage->pDbPage;
    probeCursor(PROBE_MAP_CANDIDATE, cursor, header+keyBytes+envelope);
    if( page->probeNeedsAttribution ){
      probeCursor(PROBE_MIXED_ACQUISITION, cursor, cursor->pBt->pageSize);
      page->probeNeedsAttribution = 0;
    }
  }
}
"""

STEP_WRAPPER = r"""
static int probeOriginalStep(Vdbe *p);

static int sqlite3Step(Vdbe *p){
  int previous = probeBucket;
  unsigned previousRoot = probeRoot;
  int result;
  unsigned root = 0;
  int i;
  if( probeEnabled<0 ) probeInit();
  if( !probeEnabled ) return probeOriginalStep(p);
  if( probeHasMapId ){
    for(i = 0; i < p->nOp; ++i){
      const VdbeOp *op = &p->aOp[i];
      if( (op->opcode==OP_OpenRead || op->opcode==OP_OpenWrite)
        && op->p3==0 && !(op->p5&OPFLAG_P2ISREG)
        && ((unsigned)op->p2==probeRecordRoot
          || (probeCollectionRoot && (unsigned)op->p2==probeCollectionRoot)
          || (probeMaskRoot && (unsigned)op->p2==probeMaskRoot))
      ){
        root = (unsigned)op->p2;
        break;
      }
    }
  }
  if( root ){
    probeBucket = PROBE_RECORD;
    if( p->readOnly && p->nVar>=2 && (p->aVar[0].flags & MEM_Int) && p->aVar[0].u.i==1
      && (p->aVar[1].flags & MEM_Blob) && p->aVar[1].n>=9
      && memcmp(p->aVar[1].z+1, probeMapId, sizeof(probeMapId))==0
    ){
      int prefix = p->aVar[1].z[0];
      if( p->nVar==3 && (p->aVar[2].flags & MEM_Blob) ){
        probeBucket = PROBE_RANGE;
      }else if( prefix==3 || prefix==4 || prefix==0x12 || (prefix>=0x18 && prefix<=0x1a) ){
        if( probeMaskRoot && root==probeMaskRoot ){
          const unsigned char *key = (const unsigned char *)p->aVar[1].z;
          if( prefix!=0x1a || p->aVar[1].n!=26 || key[17]>15 || (key[25]&15) ) abort();
          if( !key[17] ){
            int byte;
            for(byte = 18; byte < 26; ++byte) if( key[byte] ) abort();
          }
        }else if( root!=(probeCollectionRoot ? probeCollectionRoot : probeRecordRoot) ){
          abort();
        }
        probeBucket = PROBE_MAP_POINT;
      }else if( prefix==1 || prefix==2 ){
        if( root!=probeRecordRoot ) abort();
        probeBucket = PROBE_MAP_METADATA;
      }
    }
  }
  probeRoot = root;
  result = probeOriginalStep(p);
  probeRoot = previousRoot;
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
        ("  u16 flags;                     /* PGHDR flags defined below */",
         "  u16 flags;                     /* PGHDR flags defined below */\n"
         "  u8 probeNeedsAttribution;"),
        (
            "SQLITE_PRIVATE int sqlite3OsRead(sqlite3_file *id, void *pBuf, int amt, i64 offset){",
            COUNTERS + "\nSQLITE_PRIVATE int sqlite3OsRead(sqlite3_file *id, void *pBuf, int amt, i64 offset){",
        ),
        (
            "/* Dispatch all page fetch requests to the appropriate getter method.",
            PAGE_COUNTER + "\n/* Dispatch all page fetch requests to the appropriate getter method.",
        ),
        ("  return id->pMethods->xRead(id, pBuf, amt, offset);",
         "  probeWork(PROBE_READ, amt, 0, 0);\n  return id->pMethods->xRead(id, pBuf, amt, offset);"),
        ("  return id->pMethods->xWrite(id, pBuf, amt, offset);",
         "  probeWork(PROBE_WRITE, amt, 0, 0);\n  return id->pMethods->xWrite(id, pBuf, amt, offset);"),
        ("  return id->pMethods->xFetch(id, iOff, iAmt, pp);",
         "  int rc = id->pMethods->xFetch(id, iOff, iAmt, pp);\n"
         "  if( rc==SQLITE_OK && *pp ) probeWork(PROBE_FETCH, iAmt, 0, 0);\n  return rc;"),
        ("  rc = walWriteToLog(p, pData, p->szPage, iOffset+sizeof(aFrame));",
         "  rc = walWriteToLog(p, pData, p->szPage, iOffset+sizeof(aFrame));\n"
         "  if( !rc ) probeWeakPage(\"frame\", p->pWal->zWalName, pPage->pgno, p->szPage+sizeof(aFrame));"),
        ("        p->flags &= ~PGHDR_WAL_APPEND;",
         "        probeWeakPage(\"overwrite\", pWal->zWalName, p->pgno, szPage);\n"
         "        p->flags &= ~PGHDR_WAL_APPEND;"),
        ("    if( got==cnt ) break;",
         "    probeUnixIo(\"read\", id->zPath, offset, cnt, got);\n"
         "    if( got==cnt ) break;"),
        ("  return seekAndWriteFd(id->h, offset, pBuf, cnt, &id->lastErrno);",
         "  int rc = seekAndWriteFd(id->h, offset, pBuf, cnt, &id->lastErrno);\n"
         "  probeUnixIo(\"write\", id->zPath, offset, cnt, rc);\n  return rc;"),
        ("  rc = full_fsync(pFile->h, isFullsync, isDataOnly);",
         "  rc = full_fsync(pFile->h, isFullsync, isDataOnly);\n"
         "  probeUnixIo(\"sync\", pFile->zPath, 0, 0, rc);"),
        ("            if( seekAndWriteFd(pShmNode->hShm, iPg*pgsz + pgsz-1,\"\",1,&x)!=1 ){",
         "            i64 offset = (i64)iPg*pgsz + pgsz-1;\n"
         "            int wrote = seekAndWriteFd(pShmNode->hShm, offset, \"\", 1, &x);\n"
         "            probeUnixIo(\"write\", pShmNode->zFilename, offset, 1, wrote);\n"
         "            if( wrote!=1 ){"),
        ("        if( pMem==MAP_FAILED ){",
         "        probeUnixIo(\"mmap\", pShmNode->zFilename,\n"
         "                    szRegion*(i64)pShmNode->nRegion, nMap,\n"
         "                    pMem==MAP_FAILED ? -1 : nMap);\n"
         "        if( pMem==MAP_FAILED ){"),
        ("    pNew = osMmap(pReq, nNew-nReuse, flags, MAP_SHARED, h, nReuse);",
         "    pNew = osMmap(pReq, nNew-nReuse, flags, MAP_SHARED, h, nReuse);\n"
         "    probeUnixIo(\"mmap\", pFd->zPath, nReuse, nNew-nReuse,\n"
         "                pNew==MAP_FAILED ? -1 : nNew-nReuse);"),
        ("    pNew = osMmap(0, nNew, flags, MAP_SHARED, h, 0);",
         "    pNew = osMmap(0, nNew, flags, MAP_SHARED, h, 0);\n"
         "    probeUnixIo(\"mmap\", pFd->zPath, 0, nNew, pNew==MAP_FAILED ? -1 : nNew);"),
        ("      memcpy(pBuf, &((u8 *)(pFile->pMapRegion))[offset], amt);\n      return SQLITE_OK;",
         "      probeUnixIo(\"mapped-read\", pFile->zPath, offset, amt, amt);\n"
         "      memcpy(pBuf, &((u8 *)(pFile->pMapRegion))[offset], amt);\n      return SQLITE_OK;"),
        ("      int nCopy = pFile->mmapSize - offset;\n      memcpy(pBuf, &((u8 *)(pFile->pMapRegion))[offset], nCopy);",
         "      int nCopy = pFile->mmapSize - offset;\n"
         "      probeUnixIo(\"mapped-read\", pFile->zPath, offset, nCopy, nCopy);\n"
         "      memcpy(pBuf, &((u8 *)(pFile->pMapRegion))[offset], nCopy);"),
        ("static int accessPayload(", BTREE_COUNTER + "\nstatic int accessPayload("),
        ("  getCellInfo(pCur);\n  aPayload = pCur->info.pPayload;",
         "  probeCursor(PROBE_PAYLOAD, pCur, amt);\n"
         "  getCellInfo(pCur);\n  aPayload = pCur->info.pPayload;"),
        ("c = xRecordCompare(nCell, (void*)&pCell[1], pIdxKey);",
         "probeIndex(pCur, pIdxKey, &pCell[1], nCell, 3);\n"
         "        c = xRecordCompare(nCell, (void*)&pCell[1], pIdxKey);", 2),
        ("c = xRecordCompare(nCell, (void*)&pCell[2], pIdxKey);",
         "probeIndex(pCur, pIdxKey, &pCell[2], nCell, 4);\n"
         "        c = xRecordCompare(nCell, (void*)&pCell[2], pIdxKey);", 2),
        ("        c = sqlite3VdbeRecordCompare(nCell, pCellKey, pIdxKey);",
         "        probeIndex(pCur, pIdxKey, pCellKey, nCell, 11);\n"
         "        c = sqlite3VdbeRecordCompare(nCell, pCellKey, pIdxKey);"),
        ("SQLITE_PRIVATE int sqlite3BtreeNext(BtCursor *pCur, int flags){",
         "SQLITE_PRIVATE int sqlite3BtreeNext(BtCursor *pCur, int flags){\n"
         "  probeCursor(PROBE_ADVANCE, pCur, 0);"),
        ("SQLITE_PRIVATE int sqlite3BtreePrevious(BtCursor *pCur, int flags){",
         "SQLITE_PRIVATE int sqlite3BtreePrevious(BtCursor *pCur, int flags){\n"
         "  probeCursor(PROBE_ADVANCE, pCur, 0);"),
        ("    pC->cacheStatus = p->cacheCtr;\n    if( (aOffset[0] = pC->aRow[0])<0x80 ){",
         "    pC->cacheStatus = p->cacheCtr;\n"
         "    probeWork(PROBE_VM_HEADER, 5, probeVmRoot(pC), 0);\n"
         "    if( (aOffset[0] = pC->aRow[0])<0x80 ){"),
        ("      pC->nHdrParsed = i;\n      pC->iHdrOffset = (u32)(zHdr - zData);",
         "      probeWork(PROBE_VM_HEADER, (u32)(zHdr-zData)-pC->iHdrOffset, probeVmRoot(pC), 0);\n"
         "      pC->nHdrParsed = i;\n      pC->iHdrOffset = (u32)(zHdr - zData);"),
        ("    zData = pC->aRow + aOffset[p2];",
         "    probeWork(PROBE_VM_COLUMN, aOffset[p2+1]-aOffset[p2], probeVmRoot(pC), 0);\n"
         "    zData = pC->aRow + aOffset[p2];"),
        ("      rc = vdbeColumnFromOverflow(pC, p2, t, aOffset[p2],",
         "      probeWork(PROBE_VM_COLUMN, aOffset[p2+1]-aOffset[p2], probeVmRoot(pC), 0);\n"
         "      rc = vdbeColumnFromOverflow(pC, p2, t, aOffset[p2],"),
        ("  z = zHex = contextMalloc(context, ((i64)n)*2 + 1);",
         "  probeWork(PROBE_VM_HEX, 3*(unsigned long long)n+1, 0, 0);\n"
         "  z = zHex = contextMalloc(context, ((i64)n)*2 + 1);"),
        ("    while( (iH = AtomicLoad(&sLoc.aHash[iKey]))!=0 ){",
         "    probeWork(PROBE_WAL_HASH, sizeof(sLoc.aHash[0]), 0, pgno);\n"
         "    while( (iH = AtomicLoad(&sLoc.aHash[iKey]))!=0 ){\n"
         "      probeWork(PROBE_WAL_HASH, sizeof(sLoc.aHash[0])+sizeof(sLoc.aPgno[0]), 0, pgno);"),
        ("        rc = sqlite3OsRead(pWal->pWalFd, aFrame, szFrame, iOffset);",
         "        probeWork(PROBE_WAL_RECOVER, szFrame, 0, 0);\n"
         "        rc = sqlite3OsRead(pWal->pWalFd, aFrame, szFrame, iOffset);"),
        ("\n    rc = sqlite3OsRead(pWal->pWalFd, aFrame, szFrame, iOffset);",
         "\n    probeWork(PROBE_WAL_RECOVER, szFrame, 0, 0);\n"
         "    rc = sqlite3OsRead(pWal->pWalFd, aFrame, szFrame, iOffset);"),
        ("        rc = sqlite3OsRead(pWal->pWalFd, zBuf, szPage, iOffset);",
         "        probeWork(PROBE_WAL_CHECKPOINT, 2*szPage, 0, iDbpage);\n"
         "        rc = sqlite3OsRead(pWal->pWalFd, zBuf, szPage, iOffset);"),
        ("        if( !isValid ) break;\n        rc = walIndexAppend",
         "        if( !isValid ) break;\n"
         "        probeWalPage(1, szFrame, pWal->zWalName, pgno);\n"
         "        rc = walIndexAppend"),
        ("    if( !walDecodeFrame(pWal, &pgno, &nTruncate, aData, aFrame) ) break;",
         "    if( !walDecodeFrame(pWal, &pgno, &nTruncate, aData, aFrame) ) break;\n"
         "    probeWalPage(1, szFrame, pWal->zWalName, pgno);"),
        ("        rc = sqlite3OsWrite(pWal->pDbFd, zBuf, szPage, iOffset);\n"
         "        if( rc!=SQLITE_OK ) break;",
         "        rc = sqlite3OsWrite(pWal->pDbFd, zBuf, szPage, iOffset);\n"
         "        if( rc!=SQLITE_OK ) break;\n"
         "        probeWalPage(0, 2*szPage, pWal->zWalName, iDbpage);"),
        ("      u32 iPg = pSegment->aPgno[pSegment->aIndex[pSegment->iNext]];",
         "      u32 iPg = pSegment->aPgno[pSegment->aIndex[pSegment->iNext]];\n"
         "      probeWork(PROBE_WAL_ITERATE, 2*sizeof(ht_slot)+sizeof(u32), 0, iPg);"),
        ("    aTmp[iOut++] = logpage;",
         "    probeWork(PROBE_WAL_SORT, 4*sizeof(ht_slot)+4*sizeof(u32), 0, dbpage);\n"
         "    aTmp[iOut++] = logpage;"),
        ("    ** the page. Return without further ado.  */",
         "    ** the page. Return without further ado.  */\n"
         "    probeWeakPage(\"cache-get\", sqlite3PagerFilename(pPager, 0), pgno, pPager->pageSize);"),
        (
            "  return pPager->xGet(pPager, pgno, ppPage, flags);",
            "  int rc;\n"
            "  ++probeInGet;\n"
            "  rc = pPager->xGet(pPager, pgno, ppPage, flags);\n"
            "  --probeInGet;\n"
            "  if( rc==SQLITE_OK && *ppPage ) probePage(0, pPager, pgno, *ppPage);\n"
            "  return rc;",
        ),
        (
            "  if( pPage==0 ) return 0;\n"
            "  return sqlite3PcacheFetchFinish(pPager->pPCache, pgno, pPage);",
            "  if( pPage==0 ) return 0;\n"
            "  PgHdr *header = sqlite3PcacheFetchFinish(pPager->pPCache, pgno, pPage);\n"
            "  if( !probeInGet ) probePage(1, pPager, pgno, header);\n"
            "  return header;",
        ),
        (
            "          rc = sqlite3OsRead(fd, aWrite, a+4, (i64)pBt->pageSize*(nextPage-1));",
            "          rc = sqlite3OsRead(fd, aWrite, a+4, (i64)pBt->pageSize*(nextPage-1));\n"
            "          if( rc==SQLITE_OK ) probePage(2, pBt->pPager, nextPage, 0);",
        ),
        ("  assert( rc!=SQLITE_OK || (*ppPage)->isInit==0 );",
         "  assert( rc!=SQLITE_OK || (*ppPage)->isInit==0 );\n"
         "  if( probeDynamicOwnership && rc==SQLITE_OK && (probeRoot==probeCollectionRoot || (probeMaskRoot && probeRoot==probeMaskRoot))\n"
         "    && probeCollectionRoot && probeOwners\n"
         "    && strcmp(sqlite3PagerFilename(pBt->pPager, 0), probeDatabase)==0 ){\n"
         "    printf(\"sqlite-owner-allocation %u\\n\", *pPgno);\n"
         "    fflush(stdout);\n"
         "  }"),
        ("static int sqlite3Step(Vdbe *p){", STEP_WRAPPER),
    ]
    for before, after, *multiplicity in edits:
        if sql.count(before) != (multiplicity[0] if multiplicity else 1):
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
        if os.environ.get("PIGIRON_WEAK_NATIVE_PAGE_PROBE"):
            args += ["-DSQLITE_ENABLE_OFFSET_SQL_FUNC"]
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
    )
    if args and args[0] == "--finalization-token":
        test = None
        default = [
            "--exact",
            "sqlite::finalization::tests::token_seek_is_selective_and_reclaims_held_overflow_without_reading_body",
        ]
        fixture_args = args[1:]
        features = "native-sqlite"
        environment.pop("PIGIRON_SQLITE_PAGE_PROBE", None)
        environment["PIGIRON_FINALIZATION_PAGE_PROBE"] = "1"
    elif args and args[0] == "--gc-weak-seek":
        test = "weak_incidence_sqlite_seek_workload"
        default = ["--exact", "bounded_weak_seek_with_a_million_unrelated_pairs"]
        fixture_args = args[1:]
        features = "native-sqlite,conformance-cli"
        environment.pop("PIGIRON_SQLITE_PAGE_PROBE", None)
        environment["PIGIRON_WEAK_NATIVE_PAGE_PROBE"] = "1"
    elif args and args[0] == "--weak-collections":
        test = "weak_collection_workload"
        default = ["--exact", "selected_weak_work_is_size_independent_cold_and_warm"]
        fixture_args = args[1:]
        features = "native-sqlite,conformance-cli"
        environment.pop("PIGIRON_SQLITE_PAGE_PROBE", None)
        environment["PIGIRON_WEAK_NATIVE_PAGE_PROBE"] = "1"
    elif args and args[0] == "--inventory":
        test = "sqlite_inventory_pages"
        default = ["--exact", "native_inventory_page_probe", "--ignored"]
        fixture_args = args[1:]
        features = "native-sqlite,conformance-cli"
        environment.pop("PIGIRON_SQLITE_PAGE_PROBE", None)
    elif args and args[0] == "--set":
        test = "set_wake"
        default = ["cold_guest_set"]
        fixture_args = args[1:]
        features = "native-sqlite"
        # The Set parent provisions the million-entry fixture. Only the
        # independent cold children should enable the native counters.
        environment.pop("PIGIRON_SQLITE_PAGE_PROBE", None)
        environment["PIGIRON_SET_NATIVE_PAGE_PROBE"] = "1"
    else:
        test = "vat_wake"
        default = ["cold_guest_map_at_two_scales"]
        fixture_args = args
        features = "native-sqlite"
        environment["PIGIRON_SQLITE_PAGE_PROBE"] = "1"
    with tempfile.TemporaryDirectory(prefix="pigiron-page-probe-") as target:
        environment["CARGO_TARGET_DIR"] = target
        subprocess.run(
            ["cargo", "test", "--locked", "-p", "pigiron", "--features", features,
             *(["--test", test] if test else ["--lib"]), "--", "--nocapture",
             *(fixture_args or default)],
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
