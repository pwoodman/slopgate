import json
import os
import re

data = json.loads(os.environ["SG_PATTERN"])
flags = sum({"i": re.I, "s": re.S, "m": re.M}[f] for f in data["flags"])
rx = re.compile(data["pattern"], flags)
matches = []
for m in rx.finditer(data["sample"]):
    matches.append([list(p) if p[0] != -1 else None for p in m.regs[:12]])
    if len(matches) == 9:
        break
out = dict(matches=matches, unit="code points", groups=rx.groups)
if data["replacement"] is not None and len(matches) <= 8:
    out["replacement"] = rx.sub(data["replacement"], data["sample"])
print(json.dumps(out, ensure_ascii=False))
