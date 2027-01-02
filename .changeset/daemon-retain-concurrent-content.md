---
'@endo/daemon': patch
---

Keep a blob readable when another formula for identical bytes is collected
during the write. This fixes intermittent missing-file errors when reading
the surviving blob after a daemon restart.
