# -*- coding: utf-8 -*-
import sys, bisect
sys.path.insert(0, r"/Users/dorian/Documents/troe_projects2/tianz\out\arx")
from arxlib import Arx

a = Arx()
exp = sorted(a.by_rva.items())

def near(rva):
    if rva in a.by_rva:
        return "EXACT " + a.by_rva[rva]
    i = bisect.bisect_right(exp, (rva, "", ))
    # find nearest below and above
    lo = exp[i-1] if i > 0 else None
    hi = exp[i] if i < len(exp) else None
    parts = []
    if lo and rva - lo[0] < 0x300: parts.append("-%#x %s" % (rva - lo[0], lo[1]))
    if hi and hi[0] - rva < 0x300: parts.append("+%#x %s" % (hi[0] - rva, hi[1]))
    return " ; ".join(parts)

for arg in sys.argv[1:]:
    r = int(arg, 16)
    print("%#x -> %s" % (r, near(r)))
