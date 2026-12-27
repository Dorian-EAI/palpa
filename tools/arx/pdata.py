# -*- coding: utf-8 -*-
"""Function boundaries from .pdata + whole-function annotated dump."""
import sys, struct, bisect
sys.path.insert(0, r"/Users/dorian/Documents/troe_projects2/tianz\out\arx")
from arxlib import Arx
from ann import annotate

a = Arx()
pdata = a.read(0x8f1000, 0x3ebd4)
funcs = []
for i in range(0, len(pdata) - 11, 12):
    b, e, u = struct.unpack_from("<III", pdata, i)
    if b:
        funcs.append((b, e))
funcs.sort()
starts = [b for b, _ in funcs]

def find(addr):
    i = bisect.bisect_right(starts, addr) - 1
    if i >= 0 and funcs[i][0] <= addr < funcs[i][1]:
        return funcs[i]
    return None

if __name__ == "__main__":
    addr = int(sys.argv[1], 16)
    f = find(addr)
    if not f:
        print("no function contains", hex(addr)); sys.exit(1)
    b, e = f
    print("function %#x .. %#x (%d bytes) contains %#x" % (b, e, e - b, addr))
    n = min(e - b, int(sys.argv[2], 16) if len(sys.argv) > 2 else 0x4000)
    for ln in annotate(b, n, 2000):
        print(ln)
