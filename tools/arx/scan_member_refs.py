# -*- coding: utf-8 -*-
"""Find code references to dialog/object member displacements in tch_kerncmd.arx.

usage: python tools/arx/scan_member_refs.py <hex_disp> [<hex_disp> ...]
Scans the .text section linearly with capstone and prints instructions whose
operand references `[reg + disp]` for the requested displacements.
"""
import sys
sys.path.insert(0, r"/Users/dorian/Documents/troe_projects2/tianz\out\arx")
from arxlib import Arx
from capstone import Cs, CS_ARCH_X86, CS_MODE_64

ARX = r"/Users/dorian/Documents/troe_projects2/tianz\out\arx\sys24x64\tch_kerncmd.arx"


def main():
    disps = [int(x, 16) for x in sys.argv[1:]]
    a = Arx(ARX)
    md = Cs(CS_ARCH_X86, CS_MODE_64)
    md.skipdata = True
    for name, va, vsz, raw, rsz in a.sections:
        if name != ".text":
            continue
        data = a.data[raw:raw + min(vsz, rsz)]
        for ins in md.disasm(data, a.base + va):
            ops = ins.op_str
            if "+ 0x" not in ops and "+ 0x" not in ops:
                continue
            for d in disps:
                if ("+ 0x%x]" % d) in ops:
                    print("%7x  %-8s %-46s ; disp %#x" % (ins.address - a.base, ins.mnemonic, ops, d))
                    break


if __name__ == "__main__":
    main()
