"""Inspect on-disk space and classify the probed slot page's object bodies."""
from pathlib import Path
import sqlite3


def reference(slot):
    # The pinned IronHorse codec puts the Reference tag at byte 8 and the ID at 10.
    return int.from_bytes(slot[10:14], "big") if slot[8] == 5 else None


def on_page(slot, page):
    ref = reference(slot)
    return ref is not None and ref // 256 == page


for directory in ("stock", "indexed"):
    for db in sorted(Path(directory).glob("*.sqlite")):
        key_kind, size, ballast = db.stem.split("-")
        with sqlite3.connect(f"{db.resolve().as_uri()}?mode=ro", uri=True) as conn:
            def pragma(name):
                return conn.execute(f"PRAGMA {name}").fetchone()[0]

            page_size = pragma("page_size")
            pages = pragma("page_count")
            free = pragma("freelist_count")
            print(db, f"page_size={page_size}", f"pages={pages}", f"free={free}",
                  f"used_bytes={(pages-free)*page_size}")
            try:
                allocated = dict(conn.execute("SELECT name, SUM(pgsize) FROM dbstat GROUP BY name"))
                print(allocated)
            except sqlite3.OperationalError:
                pass
            if directory == "indexed":
                mid = int(size) // 2
                middle_slot, = conn.execute(
                    "SELECT value_slot FROM trial_map_row WHERE ordinal = ?", (mid,)
                ).fetchone()
                page = reference(middle_slot) // 256
                cohort = list(conn.execute(
                    "SELECT key_slot, value_slot FROM trial_map_row WHERE ordinal BETWEEN ? AND ?",
                    (max(0, mid - 256), mid + 256),
                ))
                print(f"probed_page={page}",
                      f"map_keys_on_page={sum(on_page(k, page) for k, _ in cohort)}",
                      f"map_values_on_page={sum(on_page(v, page) for _, v in cohort)}")
