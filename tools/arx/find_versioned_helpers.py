# -*- coding: utf-8 -*-
"""Locate the T20V8 `*_v(s)` versioned-filer helper functions in tch_kernal.arx.

A helper looks like:
    cmp ecx, 0x10
    jge  <text path>
    mov  rax, [rdx] ; ... ; jmp qword ptr [rax + SLOT]   (old path -> main bits)
    <text path>: TWCString + readString + _wtof...
So scan for `cmp ecx,0x10; jge` (bytes 83 F9 10 7D) and report the fallback filer slot.
"""
import sys
sys.path.insert(0, r"/Users/dorian/Documents/troe_projects2/tianz\out\arx")
from arxlib import Arx
from capstone import Cs, CS_ARCH_X86, CS_MODE_64

SLOTS = {
    0x68: "readHardOwnershipId", 0x78: "readSoftOwnershipId", 0x88: "readHardPointerId",
    0x98: "readSoftPointerId", 0xa8: "readInt8", 0xc0: "readString", 0xe8: "readAcDbHandle",
    0xf8: "readInt64", 0x108: "readInt32", 0x118: "readInt16", 0x138: "readUInt32",
    0x148: "readUInt16", 0x158: "readUInt8", 0x168: "readBoolean", 0x188: "readDouble",
    0x198: "readPoint2d", 0x1a8: "readPoint3d", 0x1b8: "readVector2d", 0x1c8: "readVector3d",
    0x1d8: "readScale3d", 0x1e8: "readBytes",
}

a = Arx()
txt = None
for name, va, vsz, raw, rsz in a.sections:
    if name == ".text":
        txt = (va, vsz, raw)
        break
va, vsz, raw = txt
data = a.data
md = Cs(CS_ARCH_X86, CS_MODE_64)
pat = b"\x83\xf9\x10\x7d"
i = raw
end = raw + min(vsz, rsz)
hits = []
while True:
    j = data.find(pat, i, end)
    if j < 0:
        break
    rva = va + (j - raw)
    # disassemble a window from 0x10 bytes before to 0x140 after
    insns = list(md.disasm(data[j - 0x18:j + 0x120], a.base + rva - 0x18))
    slot = None
    for k, ins in enumerate(insns):
        if ins.mnemonic == "jmp" and "[rax + 0x" in ins.op_str:
            slot = int(ins.op_str.split("+")[1].split("]")[0], 16)
            break
        if ins.mnemonic == "call" and k > 4 and "[rax + 0x" in ins.op_str:
            break
    hits.append((rva, slot))
    i = j + 4
for rva, slot in hits:
    print("%#x  slot %#x  %s" % (rva, slot or 0, SLOTS.get(slot, "?")))
print("total", len(hits))
