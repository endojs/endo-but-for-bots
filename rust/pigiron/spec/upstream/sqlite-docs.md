---
id: sqlite-docs
kind: upstream
source: sqlite-source:src/sqlite.h.in
section: Test For Auto-Commit Mode
lines: 6830-6851
sha256: e149dfa2e85b7810ad4001b1951f9d6a4e7bf49d6cd2432f19a6f4338fd6f76b
affects: [SQLITE-TRANSACTIONS-1, SQLITE-ERRORS-1]
---

SQLite documents how a transaction may roll back on a statement failure and how a caller can inspect its status.
[Read the primary source.](https://sqlite.org/c3ref/get_autocommit.html)
