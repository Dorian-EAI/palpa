# -*- coding: utf-8 -*-
"""TCH_SPACE decoder for AC1027 files saved by AutoCAD 2024 + 天正 T20V8 (v9 / string form).

New wire format observed in space-base.dwg (saved by T20V8 through AutoCAD 2024):
  TEntityBase::DwgInFields 0x421340 v==9 branch:
    v=u8(9); s=u8(16); d1=Double_v(s); d2=Double_v(s); flag=UInt8_v(s);
    [flag&1: u8 raw, n=(raw-5)&0xff, n×SoftPtr] [flag&2: u8 raw, n=(raw-3)&0xff, n×SoftPtr]
    TEntityFields::DwgIn (Int32 BL count + items) ; TDbXDataMap::Read ; readString tail
  TDbSpace::dwgInFields 0x2bcd70 v==8 branch (v>7):
    v=u8(8); s=u8(16); all versioned helpers with s>=16 read a *string* from the text stream
    (0x42eab0 Double→_wtof, 0x42f070 UInt8, 0x42f190 UInt16, 0x42f2b0 UInt32, 0x42ed10 Int32,
     0x42ef50 Int8) ; Point3d (0x42f490: 3×BD) and TGGePoly2D (0x455f10: raw) stay in main bits.
  Text-stream strings are TU: BS count + UTF-16LE.

usage: python tools/arx/sim_space_v9.py <body_dir>
Each <body_dir>/TCH_SPACE/<handle>.{main,text}.bin is decoded; prints one line per
record + writes <body_dir>/space_v9_decoded.json.
"""
import json
import os
import re
import sys

sys.path.insert(0, r"/Users/dorian/Documents/troe_projects2/tianz\tools\arx")
import sim_misc as M

ROOT = r"/Users/dorian/Documents/troe_projects2/tianz"


class Bits:
    def __init__(self, data, nbits):
        self.bits = "".join(format(x, "08b") for x in data)[:nbits]
        self.pos = 0
        self.n = nbits

    def raw(self, n):
        s = self.bits[self.pos:self.pos + n]
        if len(s) < n:
            raise EOFError("need %d bits at %d" % (n, self.pos))
        self.pos += n
        return s

    def bit(self):
        return self.raw(1) == "1"

    def u8(self, signed=False):
        v = int(self.raw(8), 2)
        return v - 256 if (signed and v > 127) else v

    def i16(self):
        c = int(self.raw(2), 2)
        if c == 0:
            raw = int(self.raw(16), 2)
            return int.from_bytes(raw.to_bytes(2, "big"), "little", signed=True)
        if c == 1:
            return int(self.raw(8), 2)
        if c == 2:
            return 0
        return 256

    def u16(self):
        c = int(self.raw(2), 2)
        if c == 0:
            raw = int(self.raw(16), 2)
            return int.from_bytes(raw.to_bytes(2, "big"), "little")
        if c == 1:
            return int(self.raw(8), 2)
        if c == 2:
            return 0
        return 256

    def i32(self):
        c = int(self.raw(2), 2)
        if c == 0:
            raw = int(self.raw(32), 2)
            return int.from_bytes(raw.to_bytes(4, "big"), "little", signed=True)
        if c == 1:
            return int(self.raw(8), 2)
        if c == 2:
            return 0
        return 256

    def f64(self):
        c = int(self.raw(2), 2)
        if c == 0:
            b = int(self.raw(64), 2)
            raw = bytes(int(format(b, "064b")[8 * i:8 * i + 8], 2) for i in range(8))
            import struct
            return struct.unpack("<d", raw)[0]
        if c == 1:
            return 1.0
        return 0.0

    def rd(self):
        import struct
        b = int(self.raw(64), 2)
        raw = bytes(int(format(b, "064b")[8 * i:8 * i + 8], 2) for i in range(8))
        return struct.unpack("<d", raw)[0]

    def p3d(self):
        return [self.f64(), self.f64(), self.f64()]


class Texts:
    """TU text stream: BS count + UTF-16LE chars, one string per next()."""

    def __init__(self, data, nbits):
        self.bits = "".join(format(x, "08b") for x in data)[:nbits]
        self.n = nbits
        self.pos = 0
        self.count = 0

    def _bs(self):
        c = int(self.bits[self.pos:self.pos + 2], 2)
        self.pos += 2
        if c == 0:
            v = int(self.bits[self.pos:self.pos + 16], 2)
            self.pos += 16
            raw = format(v, "016b")
            return int(raw[8:] + raw[:8], 2)
        if c == 1:
            v = int(self.bits[self.pos:self.pos + 8], 2)
            self.pos += 8
            return v
        if c == 2:
            return 0
        return 256

    def next(self):
        n = self._bs()
        self.count += 1
        if n <= 0:
            return ""
        if self.pos + 16 * n > self.n:
            raise EOFError("text string len %d at %d" % (n, self.pos))
        raw = bytes(int(self.bits[self.pos + 8 * i:self.pos + 8 * i + 8], 2) for i in range(2 * n))
        self.pos += 16 * n
        return raw.decode("utf-16-le", "replace")


def read_poly(bits):
    ver = bits.u8()
    n = bits.u16()
    pts = []
    for _ in range(n):
        x = bits.rd()
        y = bits.rd()
        d = bits.f64()
        pts.append([x, y, d])
    return {"ver": ver, "n": n, "pts": pts}


def _dec_text(s):
    """T20V8 v9 value-string codec (0x42f690 / 0x4abf90): each 2-letter pair is
    base-26 (A=0) -> value 0..675 -> XOR 0x05 -> ASCII char.  e.g. 'CB' -> '0'."""
    if len(s) % 2:
        return None
    out = []
    for i in range(0, len(s), 2):
        a = ord(s[i]) - 65
        c = ord(s[i + 1]) - 65
        if not (0 <= a < 26 and 0 <= c < 26):
            return None
        out.append(chr((a * 26 + c) ^ 5))
    return "".join(out)


def decode(main_bytes, main_nbits, text_bytes, text_nbits):
    b = Bits(main_bytes, main_nbits)
    t = Texts(text_bytes, text_nbits)
    o = {}
    o["eb_v"] = b.u8()
    assert o["eb_v"] == 9, o["eb_v"]
    o["eb_s"] = b.u8()

    def val_str(s):
        """s>=16: read a text-stream value string and decode it (see _dec_text)."""
        raw = t.next()
        d = _dec_text(raw)
        return d if d is not None else raw

    def dbl(s):
        if s >= 16:
            return float(val_str(s))
        return b.f64()

    def u8v(s):
        return int(val_str(s)) & 0xff if s >= 16 else b.u8()

    def u16v(s):
        return int(val_str(s)) & 0xffff if s >= 16 else b.u16()

    def u32v(s):
        return int(val_str(s)) & 0xffffffff if s >= 16 else b.i32() & 0xffffffff

    def i32v(s):
        return int(val_str(s)) if s >= 16 else b.i32()

    def i8v(s):
        return int(val_str(s)) if s >= 16 else b.u8(signed=True)

    o["eb_d1"] = dbl(o["eb_s"])
    o["eb_d2"] = dbl(o["eb_s"])
    o["eb_flag"] = u8v(o["eb_s"])
    flag = o["eb_flag"]
    if isinstance(flag, int):
        # v9: the list count byte goes through UInt8_v(s) as well (string when s>=16)
        if flag & 1:
            raw = u8v(o["eb_s"])
            o["eb_list1_n"] = (raw - 5) & 0xff
        if flag & 2:
            raw = u8v(o["eb_s"])
            o["eb_list2_n"] = (raw - 3) & 0xff
    o["fields_count"] = b.i32()
    o["fields"] = []
    for _ in range(o["fields_count"]):
        name = t.next()
        tag = b.i16()
        val = None
        if tag == 0:
            val = b.bit()
        elif tag in (1, 2):
            val = b.u8(signed=True)
        elif tag == 3:
            val = b.u8()
        elif tag == 4:
            val = b.i16()
        elif tag == 5:
            val = b.u16()
        elif tag == 6:
            val = b.i32()
        elif tag == 7:
            val = b.i32()
        elif tag == 0x65:
            val = t.next()
        elif tag == 0xC8:
            val = b.f64()
        else:
            raise NotImplementedError("TEntityField tag %#x" % tag)
        o["fields"].append({"name": name, "tag": tag, "value": val})
    while True:
        s = t.next()
        if s == "TDBXDATAMAP_BLOCK_BEGIN_":
            break
    o["xdata"] = []
    while True:
        key = t.next()
        if key == "TDBXDATAMAP_BLOCK_END_":
            break
        typ = b.i32()
        raise NotImplementedError("xdata entry type %#x" % typ)
    o["eb_tail"] = t.next()
    # ── TDbSpace v==8 branch (0x2bcd70, v>7) ──────────────────────────────
    o["v"] = b.u8()
    o["s"] = b.u8()
    assert o["v"] == 8, o["v"]
    s2 = o["s"]
    o["u130"] = u16v(s2)
    o["pt138"] = b.p3d()
    o["s150"] = t.next()
    o["s158"] = t.next()
    for k in ("d160", "d168", "d170", "d178", "d180", "d188", "d190", "d198", "d1a0", "d1a8"):
        o[k] = dbl(s2)
    o["poly1b0"] = read_poly(b)
    o["u288"] = u8v(s2)
    o["d298"] = dbl(s2)
    o["d2a0"] = dbl(s2)
    o["d2a8"] = dbl(s2)
    o["cnt2"] = u8v(s2)
    o["d300"] = dbl(s2)
    o["d308"] = dbl(s2)
    o["d310"] = dbl(s2)
    o["d318"] = dbl(s2)
    o["d320"] = dbl(s2)
    o["s328"] = t.next()
    o["s330"] = t.next()
    o["u338"] = u32v(s2)
    o["i33c"] = i8v(s2)
    o["s340"] = t.next()
    o["u348"] = u16v(s2)
    o["d358"] = dbl(s2)
    o["d360"] = dbl(s2)
    o["u3e8"] = u8v(s2)
    o["s3f0"] = t.next()
    o["n1"] = i32v(s2)
    o["n2"] = i32v(s2)
    cntp = u16v(s2)
    o["polys240"] = []
    if isinstance(cntp, int):
        for _ in range(cntp):
            o["polys240"].append(read_poly(b))
    o["cntp"] = cntp
    o["d280"] = dbl(s2)
    o["d2b8"] = dbl(s2)
    return o, b.pos, b.n, t.pos, t.n, t.count


def run(body_dir):
    man = json.load(open(os.path.join(body_dir, "manifest.json"), encoding="utf-8"))
    rows = []
    ok = 0
    for r in man["records"]:
        if r["class"] != "TCH_SPACE":
            continue
        stem = os.path.splitext(os.path.basename(r["files"]["main"]))[0]
        mb = open(os.path.join(body_dir, r["files"]["main"]), "rb").read()
        tb = open(os.path.join(body_dir, r["files"]["text"]), "rb").read()
        try:
            o, mpos, mn, tpos, tn, tcnt = decode(mb, r["main_bits"], tb, r["text_bits"])
            o["handle"] = r["handle"]
            o["exact_main"] = mpos == mn
            o["exact_text"] = tpos == tn
            if o["exact_main"] and o["exact_text"]:
                ok += 1
            rows.append(o)
            print("%s main %d/%d text %d/%d s150=%r s158=%r eb_tail=%s" % (
                r["handle"], mpos, mn, tpos, tn, o["s150"], o["s158"], o["eb_tail"]))
        except Exception as e:  # noqa: BLE001
            print(r["handle"], "ERR", repr(e))
    print("TCH_SPACE v9 decode: %d/%d exact" % (ok, len(rows)))
    json.dump(rows, open(os.path.join(body_dir, "space_v9_decoded.json"), "w", encoding="utf-8"),
              ensure_ascii=False, indent=1)
    return rows


if __name__ == "__main__":
    d = sys.argv[1] if len(sys.argv) > 1 else os.path.join(ROOT, "out", "exp_space", "body-base-space")
    run(d)
