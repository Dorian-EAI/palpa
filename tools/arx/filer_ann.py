# -*- coding: utf-8 -*-
"""Annotated disassembly of tch_kernal.arx code with AcDbDwgFiler slot names + export/thunk names."""
import sys, struct, re
sys.path.insert(0, r"/Users/dorian/Documents/troe_projects2/tianz\out\arx")
from arxlib import Arx
from ann import annotate

a = Arx()

READ = {
    0x68: "readHardOwnershipId", 0x78: "readSoftOwnershipId", 0x88: "readHardPointerId",
    0x98: "readSoftPointerId", 0xa8: "readInt8", 0xb8: "readBChunk?", 0xc0: "readString",
    0xe8: "readAcDbHandle", 0xf8: "readInt64", 0x108: "readInt32", 0x118: "readInt16",
    0x138: "readUInt32", 0x148: "readUInt16", 0x158: "readUInt8", 0x168: "readBoolean",
    0x188: "readDouble", 0x198: "readPoint2d", 0x1a8: "readPoint3d", 0x1b8: "readVector2d",
    0x1c8: "readVector3d", 0x1d8: "readScale3d", 0x1e8: "readBytes",
}
WRITE = {
    0x70: "writeHardOwnershipId", 0x80: "writeSoftOwnershipId", 0x90: "writeHardPointerId",
    0xa0: "writeSoftPointerId", 0xb0: "writeInt8", 0xc0: "writeBChunk", 0xd0: "writeString",
    0xf0: "writeAcDbHandle", 0x100: "writeInt64", 0x110: "writeInt32", 0x120: "writeInt16",
    0x140: "writeUInt32", 0x150: "writeUInt16", 0x160: "writeUInt8", 0x170: "writeBoolean",
    0x190: "writeDouble", 0x1a0: "writePoint2d", 0x1b0: "writePoint3d", 0x1c0: "writeVector2d",
    0x1d0: "writeVector3d", 0x1e0: "writeScale3d", 0x1f0: "writeBytes",
}
ALL = {}
ALL.update(READ); ALL.update(WRITE)

def ann(rva, nbytes, out=sys.stdout):
    for off, mn, ops in a.disasm(rva, nbytes, 100000):
        note = ""
        m = re.search(r"call\s+qword ptr \[(\w+) \+ (0x[0-9a-f]+)\]", mn + " " + ops)
        if m:
            s = int(m.group(2), 16)
            nm = ALL.get(s)
            if nm:
                note = "   ; FILER %s" % nm
        elif mn == "call" and ops.startswith("0x"):
            t = int(ops, 16) - a.base
            nm = a.name_at(t)
            if nm:
                note = "   ; " + nm[:110]
        elif mn == "jmp" and ops.startswith("0x"):
            t = int(ops, 16) - a.base
            nm = a.name_at(t)
            if nm:
                note = "   ; -> " + nm[:110]
        out.write("  %06x  %-8s %-44s%s\n" % (off, mn, ops, note))

if __name__ == "__main__":
    rva = int(sys.argv[1], 16)
    n = int(sys.argv[2], 16)
    outpath = sys.argv[3] if len(sys.argv) > 3 else None
    if outpath:
        with open(outpath, "w", encoding="utf-8") as f:
            ann(rva, n, f)
        print("wrote", outpath)
    else:
        ann(rva, n)
