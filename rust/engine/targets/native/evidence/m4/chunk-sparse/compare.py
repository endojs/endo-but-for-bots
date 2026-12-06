"""Apply the frozen arena envelope to matched fresh-process observations."""
import gzip
import json
from pathlib import Path
import sys

HERE = Path(__file__).resolve().parent


def read(path):
    path = Path(path)
    opener = gzip.open if path.suffix == ".gz" else open
    with opener(path, "rt") as source:
        return json.load(source)


envelope = read(HERE / "envelope.json")
baseline = read(HERE / "baseline.json.gz")
candidate = read(sys.argv[1]) if len(sys.argv) == 2 else None
assert list(baseline) == [str(mib) for mib in envelope["historical_payload_mib"]]
if candidate is not None:
    assert list(candidate) == list(baseline)
print("history_mib\tbuild\tphase\tlogical_bytes\tarena_requested\tarena_usable"
      "\tscratch_upper\tsparse_entries\tadapter_rows\told_resident\tother_live_delta"
      "\tprocess_peak_rss")
for mib, old in baseline.items():
    phases = old["cold"]["phases"]
    assert phases["append"]["raw"] == envelope["fixed_expected_raw_receipt"]
    assert phases["append"]["len"] - phases["attach"]["len"] == envelope["fixed_append_encoded_bytes"]
    assert phases["attach"]["rows"] == 2 and phases["append"]["rows"] == 4
    for phase in ("attach", "append"):
        sample = phases[phase]
        assert sample["cap"] > envelope["max_fixed_work_chunk_backing_bytes"]
        arena_usable = sample["calloc_usable"] if phase == "attach" else sample["new_usable"]
        other = sample["owned"] - phases["open"]["owned"] - arena_usable
        assert other <= envelope["max_process_other_live_bytes_above_same_child_open"]
        print(mib, "baseline", phase, sample["len"], sample["cap"], arena_usable,
              "-", "-", sample["rows"], sample["resident"], other,
              old["cold"]["peak_rss"], sep="\t")
    if candidate is None:
        continue

    new = candidate[mib]
    assert set(new) == set(old) == {"none", "cold", "resident", "evicted"}
    for mode in ("cold", "resident", "evicted"):
        new_phases = new[mode]["phases"]
        old_phases = old[mode]["phases"]
        for phase in ("attach", "append"):
            assert new_phases[phase]["len"] == old_phases[phase]["len"]
        assert new_phases["append"]["raw"] == envelope["fixed_expected_raw_receipt"]
    cold = new["cold"]["phases"]
    for phase in ("attach", "append"):
        capacity = cold[phase]["cap"]
        assert capacity <= envelope["max_vm_retained_extent_bytes"], (
            f"{mib} MiB cold {phase}: extent allocation request {capacity} exceeds "
            f"{envelope['max_vm_retained_extent_bytes']} bytes"
        )
    assert cold["attach"]["resident"] <= envelope["max_attach_resident_extents"]
    assert cold["append"]["resident"] <= envelope["max_cold_append_resident_extents"]
    assert cold["append"]["rows"] <= envelope["max_attach_plus_cold_append_backing_reads"]
    evicted = new["evicted"]["phases"]
    assert evicted["evict"]["resident"] == evicted["evict"]["cap"] == 0
    assert evicted["evict"]["chunk_usable"] == evicted["evict"]["entries"] == 0
    assert evicted["append"]["rows"] - evicted["evict"]["rows"] <= 4
    for build, child, names in (
        ("candidate", new["cold"], ("attach", "append")),
        ("candidate-evicted", new["evicted"], ("evict", "append")),
    ):
        phases = child["phases"]
        for phase in names:
            sample = phases[phase]
            assert sample["cap"] <= envelope["max_vm_retained_extent_bytes"], (
                f"{mib} MiB {build} {phase}: extent allocation request {sample['cap']} exceeds "
                f"{envelope['max_vm_retained_extent_bytes']} bytes"
            )
            usable = sample["chunk_usable"]
            scratch = sample["scratch"]
            # Charge a full 4 KiB per sparse metadata entry as a conservative
            # small-work bound, including directory nodes and ownership cells.
            metadata = (sample["entries"] + sample["pins"]) * 4096
            assert sample["usable_known"] == 1
            assert sample["cap"] <= usable <= envelope["max_vm_retained_extent_bytes"]
            assert sample["spans"] <= envelope["max_cold_append_resident_extents"]
            assert sample["scratch_max"] <= scratch <= envelope["max_vm_simultaneous_range_scratch_bytes"]
            assert metadata <= envelope["max_vm_directory_metadata_bytes"]
            assert usable + scratch + metadata <= envelope["max_fixed_work_chunk_backing_bytes"]
            other = sample["owned"] - phases["open"]["owned"] - usable
            assert other <= envelope["max_process_other_live_bytes_above_same_child_open"]
            print(mib, build, phase, sample["len"], sample["cap"], usable, scratch,
                  sample["entries"], sample["rows"], sample["resident"], other,
                  child["peak_rss"], sep="\t")

    # These counters record all calls at the 512 KiB threshold. Scope them
    # to the cold interval so prefetch and deliberate materialization do
    # not affect the fixed-work control.
    for field in ("large_mallocs", "large_callocs", "large_reallocs"):
        assert cold["append"][field] == cold["open"][field]
