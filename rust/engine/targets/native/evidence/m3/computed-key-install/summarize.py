import re
import sys

case = phase = None
counts = {}
stage = {}
with open(sys.argv[1]) as log:
    for line in log:
        if match := re.search(r"case (.+) phase=(\w+)", line):
            case, phase = match.groups()
            stage[(case, phase)] = [0, 0, 0, 0, 0, 0, 0]
        if case is None:
            continue
        row = stage[(case, phase)]
        if match := re.search(r"key site=(\w+) armed=true", line):
            counts[(case, phase, match[1])] = counts.get((case, phase, match[1]), 0) + 1
        if match := re.search(r"ready installer armed=(true|false).*surface_rows=(\d+) global_rows=(\d+) raw=(\d+) gross=(\d+) polls=(\d+)", line):
            armed, surface, global_, raw, gross, polls = match.groups()
            index = 0 if armed == "true" else 2
            row[index] += int(surface)
            row[index + 1] += int(global_)
            row[4] += int(raw)
            row[5] += int(gross)
            row[6] += int(polls)
        if "result " in line:
            print(line.rstrip())

print("case\tphase\tsites\tarmed_surface\tarmed_globals\tunarmed_surface\tunarmed_globals\tinstaller_raw\tinstaller_gross\tinstaller_polls")
for (case, phase), row in stage.items():
    sites = ",".join(f"{s}:{n}" for (c, p, s), n in counts.items() if (c, p) == (case, phase)) or "-"
    print(case, phase, sites, *row, sep="\t")
