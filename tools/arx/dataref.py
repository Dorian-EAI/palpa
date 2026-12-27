# -*- coding: utf-8 -*-
"""Find data references (vtable/function pointer tables) to a code RVA."""
import sys, struct
sys.path.insert(0, r"/Users/dorian/Documents/troe_projects2/tianz\out\arx")
from arxlib import Arx
from pdata import find

a = Arx()

def datarefs(target):
    hits = []
    for name, va, vsz, raw, rsz in a.sections:
        sec = a.data[raw:raw + rsz]
        # absolute VA (with imagebase)
        needle = struct.pack("<Q", a.base + target)
        start = 0
        while True:
            i = sec.find(needle, start)
            if i < 0: break
            hits.append((name, va + i, "VA"))
            start = i + 1
        # 32-bit RVA
        needle4 = struct.pack("<I", target)
        start = 0
        while True:
            i = sec.find(needle4, start)
            if i < 0: break
            hits.append((name, va + i, "RVA32"))
            start = i + 1
    return hits

if __name__ == "__main__":
    for t in [int(x, 16) for x in sys.argv[1:]]:
        hs = datarefs(t)
        print("datarefs of %#x: %d" % (t, len(hs)))
        for sec, rva, kind in hs[:20]:
            # name of enclosing export if any
            print("   %s %#x %s" % (sec, rva, kind))
