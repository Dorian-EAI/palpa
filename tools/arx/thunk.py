# -*- coding: utf-8 -*-
"""Resolve jmp [rip+disp] thunks in tch_kernal.arx to imported function names."""
import sys, struct
sys.path.insert(0, r"/Users/dorian/Documents/troe_projects2/tianz\out\arx")
from arxlib import Arx

a = Arx()
iat = {}
for entry in a.pe.DIRECTORY_ENTRY_IMPORT:
    dll = entry.dll.decode(errors="replace")
    for imp in entry.imports:
        nm = imp.name.decode(errors="replace") if imp.name else ("ord_%d" % imp.ordinal)
        # imp.address is absolute VA; .rva = VA - base
        iat[imp.address - a.base] = dll + "!" + nm

def resolve(rva):
    b = a.read(rva, 6)
    if b[0] == 0xFF and b[1] == 0x25:
        disp = struct.unpack_from("<i", b, 2)[0]
        tgt = rva + 6 + disp
        return iat.get(tgt) or ("thunk to unknown %#x" % tgt)
    if b[0] == 0xE9:
        disp = struct.unpack_from("<i", b, 1)[0]
        return "jmp %#x" % (rva + 5 + disp)
    return None

if __name__ == "__main__":
    for arg in sys.argv[1:]:
        r = int(arg, 16)
        print("%#x -> %s" % (r, resolve(r)))
