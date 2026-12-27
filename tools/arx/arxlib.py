# -*- coding: utf-8 -*-
"""Small helpers to inspect tch_kernal.arx (PE x64, exports kept by name)."""
import struct
import pefile
from capstone import Cs, CS_ARCH_X86, CS_MODE_64

ARX = r"/Users/dorian/Documents/troe_projects2/tianz\out\arx\sys24x64\tch_kernal.arx"

class Arx:
    def __init__(self, path=ARX):
        self.path = path
        self.data = open(path, "rb").read()
        self.pe = pefile.PE(data=self.data, fast_load=False)
        self.base = self.pe.OPTIONAL_HEADER.ImageBase
        self.sections = []
        for s in self.pe.sections:
            self.sections.append((s.Name.rstrip(b"\0").decode(errors="replace"),
                                  s.VirtualAddress, s.Misc_VirtualSize,
                                  s.PointerToRawData, s.SizeOfRawData))
        self.by_rva = {}
        self.by_name = {}
        self.exports = []
        for s in self.pe.DIRECTORY_ENTRY_EXPORT.symbols:
            nm = s.name.decode(errors="replace") if s.name else None
            self.exports.append((s.address, nm, s.ordinal))
            if nm:
                self.by_rva[s.address] = nm
                self.by_name.setdefault(nm, s.address)

    def off(self, rva):
        for name, va, vsz, raw, rsz in self.sections:
            if va <= rva < va + max(vsz, rsz):
                return raw + (rva - va)
        raise ValueError("rva not mapped: %#x" % rva)

    def read(self, rva, n):
        o = self.off(rva)
        return self.data[o:o + n]

    def qwords(self, rva, n):
        return struct.unpack("<%dQ" % n, self.read(rva, 8 * n))

    def u32(self, rva):
        return struct.unpack("<I", self.read(rva, 4))[0]

    def name_at(self, rva):
        return self.by_rva.get(rva)

    def disasm(self, rva, nbytes, count=0):
        md = Cs(CS_ARCH_X86, CS_MODE_64)
        md.detail = False
        res = []
        for ins in md.disasm(self.read(rva, nbytes), self.base + rva):
            res.append((ins.address - self.base, ins.mnemonic, ins.op_str))
            if count and len(res) >= count:
                break
        return res

    def dump_vtable(self, rva, n=120, stop_zero_run=3):
        """Print vtable slots until a long run of zero/out-of-text pointers."""
        rows = []
        zero = 0
        for i in range(n):
            q = self.qwords(rva + 8 * i, 1)[0]
            q -= self.base  # relocations: prefer VA; if already RVA, keep
            if not (0x1000 <= q < 0x61e9ac):
                # try raw RVA (if relocation not applied)
                raw = self.qwords(rva + 8 * i, 1)[0]
                if 0x1000 <= raw < 0x61e9ac:
                    q = raw
                else:
                    zero += 1
                    if zero >= stop_zero_run:
                        break
                    rows.append((i, None, None))
                    continue
            zero = 0
            rows.append((i, q, self.name_at(q)))
        return rows

if __name__ == "__main__":
    a = Arx()
    print("base", hex(a.base), "exports", len(a.exports), "named", len(a.by_name))
