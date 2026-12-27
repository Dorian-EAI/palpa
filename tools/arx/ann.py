# -*- coding: utf-8 -*-
"""Annotated disassembly helper: resolve direct call targets to exported names."""
import sys, struct, re
sys.path.insert(0, r"/Users/dorian/Documents/troe_projects2/tianz\out\arx")
from arxlib import Arx

a = Arx()

def annotate(rva, nbytes=600, maxins=200):
    md_ins = a.disasm(rva, nbytes, maxins)
    out = []
    for off, mn, ops in md_ins:
        note = ""
        if mn in ("call", "jmp") and ops.startswith("0x"):
            try:
                tgt = int(ops, 16) - a.base
                nm = a.name_at(tgt)
                if nm:
                    note = "   ; " + nm
            except ValueError:
                pass
        out.append("  %06x  %-8s %-50s%s" % (off, mn, ops, note))
    return out

if __name__ == "__main__":
    names = sys.argv[1:]
    for nm in names:
        if nm.startswith("0x"):
            rva = int(nm, 16)
            label = nm
        else:
            rva = a.by_name.get(nm)
            label = nm
        print("==", label, hex(rva) if rva else None)
        if rva:
            print("\n".join(annotate(rva, 1400, 400)))
