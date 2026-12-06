#!/usr/bin/env python3
"""Compile an observed copy only when cc-rs invokes the bundled amalgamation."""

import hashlib
import os
from pathlib import Path
import sys


HERE = Path(__file__).resolve().parent
AMALGAMATION = "7956a38f236a6be6c0bb30c96ba4f85f19e5a69f6beb6d2c62c9d246972a6775"


def once(source, old, new):
    if source.count(old) != 1:
        raise ValueError(f"expected exactly one anchor: {old}")
    return source.replace(old, new)


def instrument(original):
    if hashlib.sha256(original).hexdigest() != AMALGAMATION:
        raise ValueError("unexpected bundled SQLite source")
    code = original.decode()
    code = once(code, "static int unixRead(",
                (HERE / "probe.c").read_text() + "\nstatic int unixRead(")
    for stat in ("hit", "miss", "write", "spill"):
        increment = f"pPager->aStat[PAGER_STAT_{stat.upper()}]++;"
        sites = code.count(increment)
        if sites != (2 if stat == "write" else 1):
            raise ValueError(f"unexpected number of {stat} counter sites")
        code = code.replace(increment, f'{increment} wake_pager("{stat}", 1);')
    increment = "pPager->aStat[PAGER_STAT_WRITE] += nList;"
    code = once(code, increment, increment + ' wake_pager("write", nList);')
    for function, after, op, length in (
        ("unixRead", "  int got;", "read", "amt"),
        ("unixWrite", "  int wrote = 0;", "write", "amt"),
        ("unixSync", "  int isFullsync = (flags&0x0F)==SQLITE_SYNC_FULL;", "sync", "0"),
    ):
        begin = code.index(f"static int {function}(")
        end = code.index(after, begin) + len(after)
        code = code[:end] + f'\n  wake_vfs(pFile->zPath, "{op}", {length});' + code[end:]
    begin = code.index("SQLITE_PRIVATE int sqlite3PagerClose(Pager *pPager, sqlite3 *db){")
    end = code.index("  sqlite3_free(pPager);", begin)
    stopped = """\
  if( wake_observed() ){
    fprintf(stderr, "PG1 retired %u %u %u %u %llu\\n",
        pPager->aStat[PAGER_STAT_HIT], pPager->aStat[PAGER_STAT_MISS],
        pPager->aStat[PAGER_STAT_WRITE], pPager->aStat[PAGER_STAT_SPILL],
        wake_sequence++);
  }
"""
    code = code[:end] + stopped + code[end:]
    begin = code.index("static int sqlite3Close(sqlite3 *db, int forceZombie){")
    end = code.index("  sqlite3_mutex_enter(db->mutex);", begin)
    code = code[:end] + "  wake_status(db);\n" + code[end:]
    end = code.index("  sqlite3LeaveMutexAndCloseZombie(db);", begin)
    end += len("  sqlite3LeaveMutexAndCloseZombie(db);")
    return code[:end] + "\n  wake_close_complete();" + code[end:]


def main():
    args = sys.argv[1:]
    for index, arg in enumerate(args):
        if arg == "sqlite3/sqlite3.c":
            output = Path(os.environ["IH_PG1_BUILD"])
            (output / "sqlite3.observed.c").write_text(instrument(Path(arg).read_bytes()))
            args[index] = str(output / "sqlite3.observed.c")
    compiler = os.environ["IH_PG1_CC"]
    os.execv(compiler, [compiler, *args])


if __name__ == "__main__":
    main()
