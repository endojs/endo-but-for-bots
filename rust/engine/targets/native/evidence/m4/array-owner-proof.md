# Trusted-store Array owner and item proof trial

This provisional packet tests a storage seam for the
[end-to-end owner-selection contract](../../../../spec/registries/native-selective-arrays.md#end-to-end-owner-selection).
The supported reader takes an independently expected head and accesses only its root
occupancy, resource total, and a bounded keyed path for each selected owner or item.
The fixture compares complete ordinary Array exports outside the measured path
against the real M4A1 Array-filled Map histories at 1,024 and 40,256 entries.
The real consumer continues to attach through canonical ARRY.
The new reader and writer run in separate storage-only processes over disposable
SQLite stores and carry no guest execution or release authority.

The trial tries authoritative keyed rows with linked bitmaps before requiring a
separate content-authentication scheme.
An unset branch is evidence of absence under the trusted-store model.
A set branch requires the child row to exist.
An owner leaf distinguishes an existing empty Array from an absent Array.
An item leaf distinguishes a hole or outside-length result from a deleted item row.
A flat optional occupancy query is an adverse control: deleting its page can mimic a
hole.
The ordinary Array charge is represented by a head total in declared capacity-class
units and changed from the selected owner transition.
The edit witness must write only touched membership paths, owner and item rows, and
a single head/outbox transaction.
The complete reconstructed ordinary export must match the independently retained
canonical bytes.
Physical transfer, GC reachability, branded Arguments, aliases under the VM, and
consensus accounting remain separate qualification work.
