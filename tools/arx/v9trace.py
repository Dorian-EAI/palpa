# -*- coding: utf-8 -*-
"""Annotated disassembly with T20V8 v9 filer-helper names (for reading dwgInFields).

usage: python tools/arx/v9trace.py <rva_hex> [max_insns] [start_offset_hex] [--no-imm]
Example: python tools/arx/v9trace.py 0x186480 400
"""
import sys
sys.path.insert(0, r"/Users/dorian/Documents/troe_projects2/tianz\out\arx")
from arxlib import Arx
from capstone import Cs, CS_ARCH_X86, CS_MODE_64

HELP = {
    0x42e870: "X_v(slot178?)",
    0x42e990: "Bool_v",
    0x42eab0: "Double_v",
    0x42ebf0: "Int16_v",
    0x42ed10: "Int32_v",
    0x42ee30: "Int64_v",
    0x42ef50: "Int8_v",
    0x42f070: "UInt8_v",
    0x42f190: "UInt16_v",
    0x42f2b0: "UInt32_v",
    0x42f470: "SoftPtr",
    0x42f480: "Point2d",
    0x42f490: "Point3d",
    0x42f4a0: "Scale3d",
    0x42f4b0: "Vector2d",
    0x42f4c0: "Vector3d",
    0x42f4d0: "Str_v?",
    0x42ebe0: "HardPtr",
    0x455f10: "Poly2D_in",
    0x1c00cc90: "readString",
    0x421340: "TEntityBase::DwgInFields",
    0x426c70: "TDbEntity::dwgInFields",
    0x421740: "TEntityBase::DwgOutFields",
    0x47a010: "TEntityField::DwgIn",
    0x47a4f0: "TEntityField::DwgOut",
    0x418160: "TEntityFields::DwgIn",
    0x41f0c0: "TDbXDataMap::Read",
}
SLOT = {0x158: "F.readUInt8", 0x148: "F.readUInt16", 0x138: "F.readUInt32", 0x108: "F.readInt32",
        0x118: "F.readInt16", 0xa8: "F.readInt8", 0x168: "F.readBoolean", 0x188: "F.readDouble",
        0x190: "F.writeDouble", 0x160: "F.writeUInt8", 0x1a8: "F.readPoint3d", 0x198: "F.readPoint2d",
        0x1b8: "F.readVector2d", 0x1c8: "F.readVector3d", 0x1d8: "F.readScale3d",
        0xc0: "F.readString", 0xd0: "F.writeString", 0x98: "F.readSoftPointerId",
        0x88: "F.readHardPointerId", 0x68: "F.readHardOwnershipId", 0x78: "F.readSoftOwnershipId",
        0xf8: "F.readInt64", 0xe8: "F.readAcDbHandle", 0x1e8: "F.readBytes", 0x1f0: "F.writeBytes",
        0x178: "F.read178?", 0x128: "F.read128?", 0x180: "F.read180?", 0x190 - 0x10: "F.?",
        0x120: "F.writeInt16", 0x110: "F.writeInt32", 0x140: "F.writeUInt32", 0x150: "F.writeUInt16",
        0xb0: "F.writeInt8", 0x170: "F.writeBoolean", 0x1a0: "F.writePoint2d", 0x1b0: "F.writePoint3d",
        0x1c0: "F.writeVector2d", 0x1d0: "F.writeVector3d", 0x1e0: "F.writeScale3d",
        0x70: "F.writeHardOwnershipId", 0x80: "F.writeSoftOwnershipId", 0x90: "F.writeHardPointerId",
        0xa0: "F.writeSoftPointerId", 0xf0: "F.writeAcDbHandle", 0x100: "F.writeInt64",
        0x38: "F.status/abort?", 0x50: "F.?50"}


def main():
    arx_path = None
    argv = sys.argv[1:]
    if "--arx" in argv:
        i = argv.index("--arx")
        arx_path = argv[i + 1]
        argv = argv[:i] + argv[i + 2:]
    args = [x for x in argv if not x.startswith("--")]
    rva = int(args[0], 16)
    if rva >= 0x1c000000:
        rva -= 0x1c000000
    n = int(args[1]) if len(args) > 1 else 400
    a = Arx(arx_path) if arx_path else Arx()
    md = Cs(CS_ARCH_X86, CS_MODE_64)
    data = a.read(rva, 0x4000)
    for i, ins in enumerate(md.disasm(data, a.base + rva)):
        if i >= n:
            break
        off = ins.address - a.base
        ops = ins.op_str
        note = ""
        if ins.mnemonic == "call":
            if ops.startswith("0x"):
                tgt = int(ops, 16) - a.base
                nm = a.name_at(tgt)
                if nm:
                    note = "  ; " + nm.split("@@")[0].lstrip("?")
                elif arx_path is None and tgt in HELP:
                    note = "  ; " + HELP[tgt]
                else:
                    note = "  ; sub_%x" % tgt
            elif "[rax + 0x" in ops or "[r" in ops:
                try:
                    slot = int(ops.split("+")[1].split("]")[0], 16)
                    note = "  ; " + SLOT.get(slot, "F.slot_%x" % slot)
                except Exception:  # noqa: BLE001
                    pass
        print("%7x  %-8s %-52s%s" % (off, ins.mnemonic, ops, note))


if __name__ == "__main__":
    main()
