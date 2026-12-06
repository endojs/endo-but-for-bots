# Native relink when a delivery arrives already cancelled

At `3a46b3410`, a valid delivery with an already-set cancellation flag linked its
78-byte artifact on both memory and reopened SQLite. Six program names included
one new spelling. The table and its installation floor grew from 896 to 897 names,
and reverse-map capacity grew from 896 to 1,792 before the caller received
`Cancelled`. Zero guest instructions ran and the committed predecessor survived.

The fixture first stages a successful delivery. A funded successor publishes
bytes 17 and 18 in order. The table shows what happens to that private prefix
when the cancellation flag is already set on entry.

| Input | Existing caller outcome | Earlier private input |
| --- | --- | --- |
| Unknown entry, wrong ordinal or unrepresentable budget | Specific adapter rejection before relink | Retained |
| Truncated internal artifact | VM entry refusal during relink | Retained |
| Valid new name | Cancellation after relink | Discarded |

The public compiler cannot create the truncated case. The diagnostic truncates
a fixture artifact before computing its catalog identity to exercise VM admission.
Moving the cancellation check immediately after adapter admission saved relink work
on the valid input. On the truncated input it returned cancellation and discarded
the earlier private input. Both results came from the same instrumented binary.
The comparison covers a flag set before submission. Mid-operation response time,
deadline checks, indexed execution and the cost of restoring the predecessor remain open.

The [measurements](observations.tar.xz) contain the build, baseline, modified control
and independent verification logs. Copy the [runner](run.sh), [observer](instrument.py),
[fixture](probe.rs) and [checker](verify.py) to a temporary output directory.
Run `bash run.sh /path/to/endo`, then `python3 -B verify.py` there with the
initialized native prerequisites. The runner builds an isolated copy of the pinned engine.
