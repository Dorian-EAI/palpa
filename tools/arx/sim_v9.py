# -*- coding: utf-8 -*-
"""Generalized AC1027 body decoder for files saved by AutoCAD 2024 + 天正 T20V8
("v9/s16" wire format: versioned filer helpers read numeric values from the
text stream as 'A'-based value strings, see sim_space_v9.py).

Common pieces:
  * TEntityBase::DwgInFields 0x421340 v==9 branch  -> entity_base()
  * TEntityFields / TDbXDataMap                    -> shared by entity_base()
  * per-class dwgInFields v9 branch (v = class version byte read after the base)

In the v9 world every `Xxx_v(s)` helper (Double 0x42eab0, UInt8 0x42f070,
UInt16 0x42f190, UInt32 0x42f2b0, Int32 0x42ed10, Int8 0x42ef50, Bool 0x42e990,
Int16 0x42ebf0, ... see tools/arx/find_versioned_helpers.py) checks `s >= 16`:
  s <  16 -> raw filer call on the main bit stream
  s >= 16 -> filer readString() on the text stream, then _dec_text() -> int/float
Raw filer calls (readPoint3d 0x42f490, readString 0x1c00cc90, TGGePoly2D 0x455f10,
readBytes, ...) are unchanged. Handle-stream reads never consume main/text bits.

usage: python tools/arx/sim_v9.py <body_dir> [manifest_name]
Writes <body_dir>/v9_decoded.json and prints per-class exact-fit counts.
"""
import json
import os
import struct
import sys

sys.path.insert(0, r"/Users/dorian/Documents/troe_projects2/tianz\tools\arx")
from sim_space_v9 import Bits, Texts, _dec_text, read_poly

ROOT = r"/Users/dorian/Documents/troe_projects2/tianz"


class Ctx:
    """Main bits + text stream + value-string helpers bound to the current s."""

    def __init__(self, mb, mn, tb, tn):
        self.b = Bits(mb, mn)
        self.t = Texts(tb, tn)

    # ── text stream ──────────────────────────────────────────────────────────
    def s(self):
        return self.t.next()

    # ── versioned value helpers ──────────────────────────────────────────────
    def val(self, s):
        raw = self.t.next()
        d = _dec_text(raw)
        return d if d is not None else raw

    def dbl(self, s):
        if s >= 16:
            v = self.val(s)
            try:
                return float(v)
            except ValueError:
                return float("nan")
        return self.b.f64()

    def u8v(self, s):
        return (int(self.val(s)) & 0xff) if s >= 16 else self.b.u8()

    def i8v(self, s):
        v = int(self.val(s)) if s >= 16 else self.b.u8(signed=True)
        return v - 256 if v > 127 else v

    def u16v(self, s):
        return (int(self.val(s)) & 0xffff) if s >= 16 else self.b.u16()

    def i16v(self, s):
        v = int(self.val(s)) if s >= 16 else self.b.i16()
        return v - 65536 if v > 32767 else v

    def u32v(self, s):
        return (int(self.val(s)) & 0xffffffff) if s >= 16 else self.b.i32() & 0xffffffff

    def i32v(self, s):
        return int(self.val(s)) if s >= 16 else self.b.i32()

    def p2d(self):
        """T20 filer readPoint2d (slot 0x198) = 2 raw 64-bit doubles (RD, no BD code)."""
        return [self.b.rd(), self.b.rd()]

    def boolv(self, s):
        if s >= 16:
            v = self.val(s)
            return bool(int(v)) if v not in ("", None) else False
        return self.b.bit()


# ── shared TEntityBase v==9 prefix ──────────────────────────────────────────
def read_fields(c, o):
    o["fields_count"] = c.b.i32()
    fields = []
    for _ in range(max(0, o["fields_count"])):
        name = c.t.next()
        tag = c.b.i16()
        rec = {"name": name, "tag": tag}
        if tag == 0:
            rec["value"] = c.b.bit()
        elif tag in (1, 2):
            rec["value"] = c.b.u8(signed=True)
        elif tag == 3:
            rec["value"] = c.b.u8()
        elif tag == 4:
            rec["value"] = c.b.i16()
        elif tag == 5:
            rec["value"] = c.b.u16()
        elif tag in (6, 7):
            rec["value"] = c.b.i32() & 0xffffffff
        elif tag == 0x64:
            rec["value"] = read_fields(c, {})
        elif tag == 0x65:
            rec["value"] = c.t.next()
        elif tag == 0xc8:
            rec["value"] = c.b.f64()
        elif tag in (0xc9, 0xcb):
            rec["value"] = [c.b.f64(), c.b.f64()]
        elif tag in (0xca, 0xcc):
            rec["value"] = c.b.p3d()
        elif tag == 0xcd:
            rec["value"] = c.b.p3d()
        elif tag in (0xce, 0xcf, 0xd0, 0xd1, 0xd2):
            rec["value"] = None  # handle stream, no main bits
        else:
            raise NotImplementedError("TEntityField tag %#x (%s)" % (tag, name))
        fields.append(rec)
    o["fields"] = fields


def read_xdata(c, o):
    while True:
        s = c.t.next()
        if s == "TDBXDATAMAP_BLOCK_BEGIN_":
            break
    xd = []
    while True:
        key = c.t.next()
        if key == "TDBXDATAMAP_BLOCK_END_":
            break
        typ = c.b.i32()
        rec = {"key": key, "type": typ}
        if typ == 3:
            rec["value"] = c.b.i32()
        elif typ == 5:
            rec["value"] = c.b.f64()
        elif typ in (8, 0x4009):
            rec["value"] = c.t.next()
        elif typ in (0x13, 0x15):
            rec["value"] = None  # handle stream
        elif typ == 0x4005:
            rec["value"] = c.b.p3d()
        elif typ == 0x4006:
            rec["value"] = c.b.p3d()
        elif typ == 0x4007:
            rec["value"] = [c.b.p3d(), c.t.next()]
        elif typ == 0x4008:
            rec["value"] = [c.b.p3d(), c.t.next()]
        else:
            raise NotImplementedError("xdata type %#x key=%r" % (typ, key))
        xd.append(rec)
    o["xdata"] = xd


def entity_base(c, o, p="eb_"):
    o[p + "v"] = c.b.u8()
    assert o[p + "v"] == 9, o[p + "v"]
    o[p + "s"] = c.b.u8()
    s = o[p + "s"]
    o[p + "d1"] = c.dbl(s)
    o[p + "d2"] = c.dbl(s)
    o[p + "flag"] = c.u8v(s)
    flag = o[p + "flag"]
    if isinstance(flag, int):
        if flag & 1:
            o[p + "list1_n"] = (c.u8v(s) - 5) & 0xff
        if flag & 2:
            o[p + "list2_n"] = (c.u8v(s) - 3) & 0xff
    o[p + "fields_count"] = c.b.i32()
    fl = []
    for _ in range(max(0, o[p + "fields_count"])):
        name = c.t.next()
        tag = c.b.i16()
        rec = {"name": name, "tag": tag}
        if tag == 0:
            rec["value"] = c.b.bit()
        elif tag in (1, 2):
            rec["value"] = c.b.u8(signed=True)
        elif tag == 3:
            rec["value"] = c.b.u8()
        elif tag == 4:
            rec["value"] = c.b.i16()
        elif tag == 5:
            rec["value"] = c.b.u16()
        elif tag in (6, 7):
            rec["value"] = c.b.i32() & 0xffffffff
        elif tag == 0x64:
            rec["value"] = "nested"
            raise NotImplementedError("nested TEntityFields")
        elif tag == 0x65:
            rec["value"] = c.t.next()
        elif tag == 0xc8:
            rec["value"] = c.b.f64()
        elif tag in (0xc9, 0xcb):
            rec["value"] = [c.b.f64(), c.b.f64()]
        elif tag in (0xca, 0xcc, 0xcd):
            rec["value"] = c.b.p3d()
        elif tag in (0xce, 0xcf, 0xd0, 0xd1, 0xd2):
            rec["value"] = None
        else:
            raise NotImplementedError("TEntityField tag %#x (%s)" % (tag, name))
        fl.append(rec)
    o[p + "fields"] = fl
    while True:
        s2 = c.t.next()
        if s2 == "TDBXDATAMAP_BLOCK_BEGIN_":
            break
    xd = []
    while True:
        key = c.t.next()
        if key == "TDBXDATAMAP_BLOCK_END_":
            break
        typ = c.b.i32()
        rec = {"key": key, "type": typ}
        if typ == 3:
            rec["value"] = c.b.i32()
        elif typ == 5:
            rec["value"] = c.b.f64()
        elif typ in (8, 0x4009):
            rec["value"] = c.t.next()
        elif typ in (0x13, 0x15):
            rec["value"] = None
        elif typ in (0x4005, 0x4006):
            rec["value"] = c.b.p3d()
        elif typ in (0x4007, 0x4008):
            rec["value"] = [c.b.p3d(), c.t.next()]
        else:
            raise NotImplementedError("xdata type %#x" % typ)
        xd.append(rec)
    o[p + "xdata"] = xd
    o[p + "tail"] = c.t.next()


# ── per-class decoders ──────────────────────────────────────────────────────
def dec_space(c, o):
    """TDbSpace::dwgInFields 0x2bcd70 v==8 branch (kept from sim_space_v9)."""
    entity_base(c, o)
    o["v"] = c.b.u8()
    o["s"] = c.b.u8()
    s = o["s"]
    o["u130"] = c.u16v(s)
    o["pt138"] = c.b.p3d()
    o["s150"] = c.t.next()
    o["s158"] = c.t.next()
    for k in ("d160", "d168", "d170", "d178", "d180", "d188", "d190", "d198", "d1a0", "d1a8"):
        o[k] = c.dbl(s)
    o["poly1b0"] = read_poly(c.b)
    o["u288"] = c.u8v(s)
    # +0x2c0 list reset (0x1c03e2c0), +0x290 hardptr (0x42ebe0, handle stream)
    o["d298"] = c.dbl(s)
    o["d2a0"] = c.dbl(s)
    o["d2a8"] = c.dbl(s)
    cnt2 = c.u8v(s)
    o["cnt2"] = cnt2
    o["list2c0"] = []
    for _ in range(cnt2):
        o["list2c0"].append(None)  # 0x42f470 = readSoftPointerId per item
    o["d300"] = c.dbl(s)
    o["d308"] = c.dbl(s)
    o["d310"] = c.dbl(s)
    o["d318"] = c.dbl(s)
    o["d320"] = c.dbl(s)
    o["s328"] = c.t.next()
    o["s330"] = c.t.next()
    o["u338"] = c.u32v(s)
    o["i33c"] = c.i8v(s)
    o["s340"] = c.t.next()
    o["u348"] = c.u16v(s)
    o["d358"] = c.dbl(s)
    o["d360"] = c.dbl(s)
    o["u3e8"] = c.u8v(s)
    o["s3f0"] = c.t.next()
    o["n1"] = c.i32v(s)
    o["n2"] = c.i32v(s)
    o["cntp"] = c.u16v(s)
    o["polys240"] = [read_poly(c.b) for _ in range(o["cntp"])]
    o["d280"] = c.dbl(s)
    o["d2b8"] = c.dbl(s)


def dec_text(c, o):
    """TDbText::dwgInFields 0x32bbf0: v<=3, v>=3 reads s; v>2 branch uses *_v helpers:
      0x42ebe0 hardptr(+0x160) [handle stream]; readString(+0x130);
      0x42f490 Point3d(+0x138); Double_v +0x150, +0x158; UInt8_v +0x168, +0x16c."""
    entity_base(c, o)
    o["v"] = c.b.u8()
    s = 0
    if o["v"] >= 3:
        o["s"] = s = c.b.u8()
    o["text_str"] = c.t.next()
    o["pt138"] = c.b.p3d()
    o["d150"] = c.dbl(s)
    o["d158"] = c.dbl(s)
    o["u168"] = c.u8v(s)
    if o["v"] > 1:
        o["u16c"] = c.u8v(s)


def dec_wall(c, o):
    """TDbWall::dwgInFields 0x186480, v==12 branch (v > 0xB, 0x1864e9).
    Replaces the old 0x55-byte obfuscated blob with plain versioned fields."""
    if "v" not in o:
        entity_base(c, o)
    o["v"] = c.b.u8()
    assert o["v"] > 0xB, o["v"]
    s = c.b.u8()
    o["s"] = s
    o["pt138"] = c.b.p3d()           # start point (+0x138)
    o["pt150"] = c.b.p3d()           # end point   (+0x150)
    o["d28"] = c.dbl(s)              # Double_v into local (elevation?)
    o["flags180"] = c.u32v(s)        # +0x180 dword flags
    o["d190"] = c.dbl(s)             # +0x190
    o["d198"] = c.dbl(s)             # +0x198
    o["d1a0"] = c.dbl(s)             # +0x1a0 height
    # sub_1a4f50(+0x130, xmm1) — no stream reads
    # 6× SoftPtr (+0x1c8..+0x1f0) — handle stream only
    o["u17c"] = c.u8v(s)             # +0x17c
    if o["flags180"] & 0x10:
        o["poly"] = read_poly(c.b)
    o["n2d8"] = c.u16v(s)            # handle-list +0x2d8
    for _ in range(o["n2d8"]):
        pass                          # SoftPtr (handle stream)
    raw = c.u8v(s)
    o["enum178_raw"] = raw
    if o["v"] < 4:
        o["enum178"] = {0: 10, 1: 20, 2: 20}.get(raw, 60 if raw == 3 else 10)
    else:
        o["enum178"] = raw
    o["n318"] = c.u8v(s)             # handle-list +0x318
    for _ in range(o["n318"]):
        pass
    o["d188"] = c.dbl(s)             # +0x188 (80.08)
    o["d1a8"] = c.dbl(s)
    o["d1b0"] = c.dbl(s)
    o["d1b8"] = c.dbl(s)
    o["d1c0"] = c.dbl(s)
    # 4× HardPtr (+0x360..+0x378), 2× SoftPtr (+0x380,+0x388) — handle stream
    o["n210"] = c.u8v(s)             # handle-list +0x210
    for _ in range(o["n210"]):
        pass
    o["x2c0_raw"] = c.val(s)         # 0x42e870 (versioned, slot 0x178)
    o["s2c8"] = c.t.next()           # readString +0x2c8
    o["d2d0"] = c.dbl(s)             # +0x2d0
    # 2× SoftPtr (+0x1f8,+0x200)
    o["n390"] = c.u8v(s)             # handle-list +0x390
    for _ in range(o["n390"]):
        pass


def sub_7f530(c, ver):
    """Opening type 4 extra sub-object: raw filer reads (main bits)."""
    o = {"u0": c.b.u8(), "d8": c.b.f64(), "d10": c.b.f64(), "d18": c.b.f64()}
    if ver > 4:
        o["d20"] = c.b.f64()
    return o


def dec_opening(c, o):
    """TDbOpening::dwgInFields 0x278600, v==6 branch (v > 5, 0x278684)."""
    entity_base(c, o)
    o["v"] = c.b.u8()
    assert o["v"] > 5, o["v"]
    s = c.b.u8()
    o["s"] = s
    o["pt138"] = c.b.p3d()             # insert point
    o["d150"] = c.dbl(s)
    o["d158"] = c.dbl(s)
    o["d160"] = c.dbl(s)
    o["d168"] = c.dbl(s)
    o["u170"] = c.u8v(s)
    o["u174"] = c.u8v(s)               # type enum (+0x174)
    o["d178"] = c.dbl(s)
    o["s198"] = c.t.next()
    # 2× HardPtr (+0x1a0,+0x1a8) — handle stream
    o["pt180"] = c.b.p3d()
    # SoftPtr (+0x1b0)
    o["u1b8"] = c.u16v(s)
    if (o["u1b8"] & 1) or o["u174"] == 10:
        o["d1c0"] = c.dbl(s)
        o["d1c8"] = c.dbl(s)
    if o["u174"] == 4:
        o["sub7f530"] = sub_7f530(c, o["v"])
    elif o["u174"] in (6, 7, 10):
        o["d1d8"] = c.dbl(s)
        if o["u174"] in (6, 10):
            o["d1e0"] = c.dbl(s)
    # list +0x2f0 reset (sub_74df0)
    # 5× HardPtr (+0x228,+0x230,+0x2c8,+0x2d0,+0x2d8)
    o["d238"] = c.dbl(s)
    o["d2c0"] = c.dbl(s)
    o["d2e0"] = c.dbl(s)
    o["d2e8"] = c.dbl(s)
    ncurve = c.u16v(s)
    o["ncurve"] = ncurve
    o["curves"] = []
    for _ in range(ncurve):
        a = c.p2d()                    # Point2d (0x42f480 -> slot 0x198, 2×RD)
        b = c.p2d()
        r = c.dbl(s)
        o["curves"].append({"a": a, "b": b, "r": r})
    o["i1e8"] = c.i32v(s)
    o["u330"] = c.u16v(s)
    o["x332_raw"] = c.val(s)           # 0x42e870 (versioned, slot 0x178)
    o["s338"] = c.t.next()
    o["d340"] = c.dbl(s)
    o["d348"] = c.dbl(s)
    o["d350"] = c.dbl(s)
    o["d358"] = c.dbl(s)
    o["d1f0"] = c.dbl(s)


def dec_column(c, o):
    """TDbColumn::dwgInFields 0xcdaa0, v==7 branch (v > 6, 0xcdb22)."""
    entity_base(c, o)
    o["v"] = c.b.u8()
    assert o["v"] > 6, o["v"]
    s = c.b.u8()
    o["s"] = s
    o["pt1b8"] = c.b.p3d()             # +0x1b8 (insert point)
    o["poly1e0"] = read_poly(c.b)      # +0x1e0 section polygon (TGGePoly2D)
    o["d1d0"] = c.dbl(s)               # +0x1d0 (rotation?)
    # list +0x270 reset
    o["u1d8"] = c.u8v(s)               # +0x1d8
    n = c.u8v(s)                       # handle list +0x270
    o["n270"] = n
    for _ in range(n):
        pass                            # SoftPtr
    raw = c.u8v(s)
    o["u1dc_raw"] = raw
    if o["v"] < 3:
        o["u1dc"] = {0: 60, 1: 70, 2: 40}.get(raw, raw)
    else:
        o["u1dc"] = raw
    o["u2c0"] = c.u16v(s)              # +0x2c0 flags word
    # HardPtr +0x2c8
    if (o["u2c0"] >> 3) & 1:           # sub_ccd10 = GetColumnFlag bit3
        o["s2d0"] = c.t.next()
        o["pt2d8"] = c.p2d()           # Point2d (0x42f480 -> slot 0x198, 2×RD)
        # HardPtr ×2 (+0x2f0, +0x2f8)
        o["d300"] = c.dbl(s)
    # list +0x138 reset
    n138 = c.u8v(s)
    o["n138"] = n138
    for _ in range(n138):
        pass                            # SoftPtr
    o["d2b0"] = c.dbl(s)
    # HardPtr +0x2b8


def dec_curtain(c, o):
    """TDbCurtainWall::dwgInFields 0x205270: TDbWall::dwgInFields (0x186480) first,
    then own v2<=3 (v2>2 branch 0x205328 with s2)."""
    dec_wall(c, o)
    o["v2"] = c.b.u8()
    assert o["v2"] > 2, o["v2"]
    s2 = c.b.u8()
    o["s2"] = s2
    o["u450"] = c.u8v(s2)
    for k in ("d458", "d460", "d468", "d470", "d478", "d480"):
        o[k] = c.dbl(s2)
    o["u488"] = c.u8v(s2)
    o["u489"] = c.u8v(s2)
    flags = o["flags180"]
    o["list3d0"] = []
    if not (flags & 0x100):
        for _ in range(o["u488"]):
            o["list3d0"].append(c.dbl(s2))
    o["list410"] = []
    if not (flags & 0x10000):
        for _ in range(o["u489"]):
            o["list410"].append(c.dbl(s2))
    # 3× HardPtr (+0x490,+0x498,+0x4a0) — handle stream


def dec_dim2(c, o):
    """TDbDimension2::dwgInFields 0x22af40, v==2 branch (v > 1, 0x22afc4)."""
    entity_base(c, o)
    o["v"] = c.b.u8()
    assert o["v"] > 1, o["v"]
    s = c.b.u8()
    o["s"] = s
    o["pt130"] = c.b.p3d()
    o["d148"] = c.dbl(s)
    o["d150"] = c.dbl(s)
    # HardPtr +0x168
    o["n170"] = c.u16v(s)
    o["list170"] = [c.dbl(s) for _ in range(o["n170"])]
    o["u1f8"] = c.u16v(s)              # +0x1f8 flag word
    fl = o["u1f8"]
    o["list1b0"] = []
    if fl & 2:
        n = c.u16v(s)
        for _ in range(n):
            tag = c.u16v(s)
            pt = c.p2d()                    # Point2d (0x42f480 -> slot 0x198, 2×RD)
            o["list1b0"].append([tag, pt])
    o["list200"] = []
    if fl & 4:
        n = c.u16v(s)
        for _ in range(n):
            o["list200"].append([c.u16v(s), c.t.next()])
    if fl & 1:
        pass                           # SoftPtr +0x1f0 (handle stream)
    if (fl >> 4) & 1:                  # sub_225d90 = (u1f8>>4)&1
        o["d158"] = c.dbl(s)
        o["d160"] = c.dbl(s)
    o["list240"] = []
    if fl & 0x80:
        n = c.u16v(s)
        o["list240"] = [c.dbl(s) for _ in range(n)]


def acdb_blockref(c, o):
    """AcDbBlockReference fields read by TDbBlockInsert (same as old format, raw)."""
    b = c.b
    o["insert_pt"] = b.p3d()
    fl = int(b.raw(2), 2)
    o["data_flags"] = fl
    x = b.rd() if fl in (0, 2) else 1.0
    if fl == 0:
        y = _dd(b, x)
        z = _dd(b, x)
    elif fl == 1:
        y = _dd(b, 1.0)
        z = _dd(b, 1.0)
    else:
        y = z = x
    o["scale"] = [x, y, z]
    o["rotation"] = b.f64()
    o["normal"] = b.p3d()
    ha = b.bit()
    o["has_attribs"] = ha
    if ha:
        o["owned_count"] = b.i32()


def _dd(bits, default):
    """bit double with default (DD): 00=default, 01=4 bytes low, 10=6 bytes, 11=RD."""
    cc = int(bits.raw(2), 2)
    if cc == 0:
        return default
    arr = bytearray(struct.pack("<d", default))
    if cc == 1:
        for i in range(4):
            arr[i] = int(bits.raw(8), 2)
    elif cc == 2:
        arr[4] = int(bits.raw(8), 2)
        arr[5] = int(bits.raw(8), 2)
        for i in range(4):
            arr[i] = int(bits.raw(8), 2)
    else:
        for i in range(8):
            arr[i] = int(bits.raw(8), 2)
    return struct.unpack("<d", bytes(arr))[0]


def dec_block_insert(c, o):
    """TDbBlockInsert::dwgInFields 0x465be0: AcDbBlockReference fields first (raw),
    then v<=4, u8 +0x130, [v!=1: hardptr], [v>3] TEntityBase (v9)."""
    acdb_blockref(c, o)
    o["v"] = c.b.u8()
    assert o["v"] <= 4, o["v"]
    o["u130"] = c.b.u8()
    # v!=1: HardPtr +0x138 (handle stream)
    if o["v"] > 3:
        entity_base(c, o)


def dec_dbconfig(c, o):
    """TDbConfig::dwgInFields 0x1ede70, v==11 (raw filer reads only, no s byte,
    no TEntityBase). Linear max-version path from the v9 trace."""
    b = c.b
    o["v"] = b.u8()
    assert o["v"] == 11, o["v"]
    o["d20"] = b.f64()
    o["d28"] = b.f64()
    o["u30"] = b.u16()
    o["e32"] = b.u8()
    o["e33"] = b.u8()
    o["e34"] = b.u8()
    o["e35"] = b.u8()
    o["d38"] = b.f64()
    o["d40"] = b.f64()
    o["e48"] = b.u8()
    o["e49"] = b.u8()
    o["u4c"] = b.i32() & 0xffffffff
    o["d50"] = b.f64()
    o["d58"] = b.f64()
    o["strs60"] = [c.t.next() for _ in range(12)]
    keys12 = ("e0", "e8", "100", "108", "110", "118", "120", "128", "140", "148", "150", "158")
    for k in keys12:
        o["d" + k] = b.f64()
    # v>4: 2× HardPtr (+0x1d0,+0x1d8) — handle stream
    # v>5:
    o["s1e0"] = c.t.next()
    o["s1e8"] = c.t.next()
    o["s70"] = c.t.next()
    o["sb0"] = c.t.next()
    o["df0"] = b.f64()
    o["d130"] = b.f64()
    o["s78"] = c.t.next()
    o["sb8"] = c.t.next()
    o["df8"] = b.f64()
    o["d138"] = b.f64()
    keys_b = ("160", "164", "168", "16c", "170", "174", "178", "17c")
    for k in keys_b:
        o["b" + k] = b.bit()
    # 8× HardPtr (+0x180..+0x1b8) — handle stream
    for k in ("1c0", "1c2", "1c4", "1c6", "1c8", "1ca", "1cc", "1ce"):
        o["u" + k] = b.u16()
    # v>6:
    o["d1f0"] = b.f64()
    o["e1f8"] = b.u8()
    o["d200"] = b.f64()
    o["e208"] = b.u8()
    o["d210"] = b.f64()
    o["d218"] = b.f64()
    o["d220"] = b.f64()
    # v>7: TEntityFields::DwgIn(this+0x228)
    read_fields(c, o)
    # v>10: +0x258,+0x259 UInt8
    o["e258"] = b.u8()
    o["e259"] = b.u8()
    # v>9: 3× filer slot 0x178 into bytes +0x19,+0x18,+0x1a
    o["q19"] = _slot178(c)
    o["q18"] = _slot178(c)
    o["q1a"] = _slot178(c)
    # v>10: +0x260 Double
    o["d260"] = b.f64()


def _slot178(c):
    """Filer slot 0x178: T20 bool-like 1-byte read (readBoolean?/readBool?) — 1 bit."""
    return c.b.bit()


DECODERS = {
    "TCH_SPACE": dec_space,
    "TCH_TEXT": dec_text,
    "TCH_WALL": dec_wall,
    "TCH_OPENING": dec_opening,
    "TCH_COLUMN": dec_column,
    "TCH_CURTAIN_WALL": dec_curtain,
    "TCH_DIMENSION2": dec_dim2,
    "TCH_BLOCK_INSERT": dec_block_insert,
    "TCH_DBCONFIG": dec_dbconfig,
}


def main():
    body_dir = sys.argv[1]
    man_name = sys.argv[2] if len(sys.argv) > 2 else "manifest_all.json"
    man = json.load(open(os.path.join(body_dir, man_name), encoding="utf-8-sig"))
    out = {}
    tally = {}
    for r in man["records"]:
        cls = r["class"]
        dec = DECODERS.get(cls)
        if dec is None:
            continue
        mb = open(os.path.join(body_dir, r["files"]["main"]), "rb").read()
        tb = open(os.path.join(body_dir, r["files"]["text"]), "rb").read()
        c = Ctx(mb, r["main_bits"], tb, r["text_bits"])
        o = {"handle": r["handle"], "class": cls}
        try:
            dec(c, o)
            o["exact_main"] = c.b.pos == c.b.n
            o["exact_text"] = c.t.pos == c.t.n
            o["main_pos"] = c.b.pos
            o["text_pos"] = c.t.pos
            o["text_count"] = c.t.count
            o["ast"] = [c.b.n, c.t.n]
        except Exception as e:  # noqa: BLE001
            o["error"] = "%s: %s" % (type(e).__name__, e)
            o["main_pos"] = c.b.pos
            o["text_pos"] = c.t.pos
            o["ast"] = [c.b.n, c.t.n]
        out.setdefault(cls, []).append(o)
        st = tally.setdefault(cls, [0, 0, 0])
        st[0] += 1
        if o.get("exact_main") and o.get("exact_text"):
            st[1] += 1
        elif "error" in o:
            st[2] += 1
    for cls, rows in out.items():
        n, ok, err = tally[cls]
        print("%-18s exact %3d/%3d  errors %d" % (cls, ok, n, err))
        if err:
            r0 = rows[0]
            print("    first error:", r0.get("error"), "main", r0.get("main_pos"), "/", r0["ast"][0],
                  "text", r0.get("text_pos"), "/", r0["ast"][1])
    json.dump(out, open(os.path.join(body_dir, "v9_decoded.json"), "w", encoding="utf-8"),
              ensure_ascii=False, indent=1)


if __name__ == "__main__":
    main()
