---
id: ecma262-typed-iterator-next
kind: upstream
source: ecmascript:spec.html
section: %ArrayIteratorPrototype%.next
lines: 41208-41241
sha256: 880070a0a859b9e80dd07b1c944201ef5a54b90bf8a26784c6a32df1c492ea2b
affects: [LANG-BINARY-1, UINT8ITER-NEXT-1, UINT8ITER-NEXT-2]
---

A completed iterator returns a fresh done result without examining its former receiver. An
active iterator over a typed array checks current bounds and internal length, excludes
ordinary length lookup, and yields the index or retrieves the indexed value. Normal exhaustion
clears the receiver. The typed-array out-of-bounds throw occurs before changing the cursor.
[Read the pinned language edition.](https://262.ecma-international.org/16.0/#sec-%arrayiteratorprototype%.next)
