# -*- coding: utf-8 -*-
"""Condensed view of a filer_ann disassembly (out/arx/*_dwgInFields.txt).

usage: python tools/arx/summ.py out/arx/TDbXxx_dwgInFields.txt [lo_addr hex] [hi_addr hex]
Prints call/branch/ret lines, annotating calls with the last `lea r8/rsi/rdx/rcx, [rdi+off]`.
"""
import re
import sys

HELP = {
    "0x1c42eab0": "Double_v",
    "0x1c42ebe0": "HardPtr_v",
    "0x1c42f190": "UInt16_v",
    "0x1c42f070": "UInt8_v",
    "0x1c42ed10": "Int32_v",
    "0x1c42f2b0": "UInt32_v",
    "0x1c42f480": "Point2d_v",
    "0x1c42f490": "Point3d_v",
    "0x1c42f470": "SoftPtr_v",
    "0x1c42e870": "Bool_v",
    "0x1c00cc90": "readString",
    "0x1c426c70": "TDbEntity::dwgInFields",
    "0x1c29ee10": "Base_29ee10",
}


def main():
    path = sys.argv[1]
    lo = int(sys.argv[2], 16) if len(sys.argv) > 2 else 0
    hi = int(sys.argv[3], 16) if len(sys.argv) > 3 else 1 << 40
    lines = open(path, encoding="utf-8").read().splitlines()
    for i, l in enumerate(lines):
        parts = l.split()
        if not parts or not re.match(r"^[0-9a-f]{6}$", parts[0]):
            continue
        addr = int(parts[0], 16)
        if not (lo <= addr <= hi):
            continue
        mn = parts[1] if len(parts) > 1 else ""
        if mn not in ("call", "jmp", "je", "jne", "jbe", "ja", "jae", "jb", "jl", "jle", "jg", "jge", "ret"):
            continue
        hint = ""
        dst = ""
        if mn == "call":
            for k in range(1, 7):
                p = lines[i - k]
                m = re.search(r"lea\s+(r8|rsi|rdx|rcx),\s*\[(rdi)\s*([+\-]\s*0x[0-9a-f]+)?\]", p)
                if m:
                    hint = "%s=%s" % (m.group(1), (m.group(3) or "+0").replace(" ", ""))
                    break
                m2 = re.search(r"lea\s+(r8|rsi|rdx|rcx),\s*\[(rbp)\s*([+\-]\s*0x[0-9a-f]+)?\]", p)
                if m2 and not hint:
                    hint = "%s=[rbp%s]" % (m2.group(1), (m2.group(3) or "+0").replace(" ", ""))
            tgt = parts[2] if len(parts) > 2 else ""
            dst = HELP.get(tgt, tgt)
            note = l.split(";")[-1].strip() if ";" in l else ""
            if "FILER" in note:
                dst = note.replace("FILER ", "")
        else:
            dst = parts[2] if len(parts) > 2 else ""
        print("%s  %-5s %-34s %s" % (parts[0], mn, dst, hint))


if __name__ == "__main__":
    main()
