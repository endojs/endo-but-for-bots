import re
from pathlib import Path

packet = Path(__file__).resolve().parent
phases = re.compile(r"phase backend=(\w+) ([\w-]+)")
relinks = re.compile(
    r"relink code=(\d+) artifact_names=(\d+) names=(\d+)->(\d+) "
    r"floor=(\d+)->(\d+) quiescent=(\w+) dispatch_delta=(\d+) inverse_capacity=(\d+)->(\d+) result=(.+)"
)

def read(label):
    output = (packet / f"{label}.log").read_text()
    assert "test result: ok. 1 passed" in output, label
    rows = {}
    for match in phases.finditer(output):
        end = output.find("\nphase ", match.end())
        part = output[match.end() : end if end >= 0 else len(output)]
        prefix, marker, result = part.partition("\nresult ")
        assert marker, match.groups()
        part = prefix + marker + result.splitlines()[0]
        rows[match.groups()] = relinks.findall(part), part
    return rows

baseline, early = map(read, ("baseline", "early-control"))
for backend in ("memory", "sqlite"):
    for invalid in ("unknown", "wrong-ordinal", "unrepresentable-fuel"):
        a, _ = baseline[backend, invalid]
        b, _ = early[backend, invalid]
        assert not a and not b, (backend, invalid)
    a, evidence = baseline[backend, "malformed"]
    assert len(a) == 1 and "MalformedBytecode" in a[0][-1], (backend, evidence)
    assert "result Rejected(\"VM entry refused\") inputs=1" in evidence
    b, evidence = early[backend, "malformed"]
    assert not b and "result Cancelled inputs=0" in evidence
    a, evidence = baseline[backend, "pre-cancelled-valid"]
    assert len(a) == 1, (backend, evidence)
    _, _, before, after, floor, final_floor, state, dispatches, capacity, new_capacity, result = a[0]
    assert (int(after), final_floor, state, dispatches) == (int(before) + 1, after, "true", "0")
    assert (capacity, new_capacity) == ("896", "1792"), evidence
    assert "entry interruption=Cancelled quiescent=true jobs=false hosts=1" in evidence
    assert "result Cancelled inputs=0 outputs=0" in evidence
    b, evidence = early[backend, "pre-cancelled-valid"]
    assert not b and "result Cancelled inputs=0 outputs=0" in evidence
    a_funded, a_evidence = baseline[backend, "funded-valid"]
    b_funded, b_evidence = early[backend, "funded-valid"]
    assert a_funded == b_funded
    assert a_funded[-1] == a[0], (backend, a_funded, a)
    assert a_evidence.split("result DeliveryReceipt", 1)[1].splitlines()[0] == (
        b_evidence.split("result DeliveryReceipt", 1)[1].splitlines()[0]
    )
    print(f"{backend}: valid pre-cancelled/funded relink {before}->{after}, floor "
          f"{floor}->{final_floor}, capacity {capacity}->{new_capacity}, {dispatches} guest dispatches during relink; "
          "early control changes malformed refusal precedence")
