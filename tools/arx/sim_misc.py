# -*- coding: utf-8 -*-
"""AC1027 filer-reconstructed simulations for the remaining TCH_* classes.

Source of truth: dwgInFields disassembly in out/arx/TDb*_dwgInFields.txt.
Records come from out/filer/f*.json (filer token streams); main bits are
re-encoded by recon_filer_main.enc_fields.
"""
import glob
import json
import os
import struct
import sys

sys.path.insert(0, r"/Users/dorian/Documents/troe_projects2/tianz\tools\arx")
import sim_opening as S
import recon_filer_main as R

ROOT = r"/Users/dorian/Documents/troe_projects2/tianz"


class SeqTexts:
    def __init__(self, items):
        self.items = list(items or [])
        self.i = 0

    def next(self):
        v = self.items[self.i]
        self.i += 1
        return v


def load_records(cls):
    """Yield (fname, record, bitstr) for one class from out/filer/f*.json."""
    for p in sorted(glob.glob(os.path.join(ROOT, "out", "filer", "f*.json"))):
        d = json.load(open(p, encoding="utf-8"))
        for r in d["records"]:
            if r.get("class") != cls or r.get("decode") != "ok":
                continue
            yield os.path.basename(p), r, R.enc_fields(r["fields"])


class Stream:
    """Wraps S.Bits + texts + refs for one filer record."""

    def __init__(self, r, bitstr):
        self.bits = S.Bits(b"", len(bitstr))
        self.bits.bits = bitstr
        self.nbits = len(bitstr)
        self.texts = SeqTexts(r.get("texts"))
        self.refs = S.HandleRefs(r.get("references") or [])
        self.out = {}

    def left(self):
        return self.nbits - self.bits.pos


def read_poly2d(bits):
    """0x455f10: u8 ver; u16 n; n*(readPoint2d=2xRD, readDouble=BD)."""
    ver = bits.u8()
    n = bits.u16()
    pts = []
    for _ in range(n):
        p = bits.p2d()
        d = bits.f64()
        pts.append((p[0], p[1], d))
    return {"ver": ver, "n": n, "pts": pts}


def read_coord_sys(bits):
    """0x455f10 reader for coordinate-system style objects: same primitive layout."""
    return read_poly2d(bits)


def t_entity_base(bits, texts, refs, out):
    """TEntityBase::DwgInFields 0x421340, v<=8 path.

    The v==9 / s>=16 "string-encoded" form written by AutoCAD 2024 + T20V8 is
    decoded separately in tools/arx/sim_space_v9.py.
    """
    S.t_entity_base(bits, texts, refs, out)


def t_db_slab(bits, texts, refs, out):
    """TDbSlab::dwgInFields 0x2b02c0 (v<=3)."""
    t_entity_base(bits, texts, refs, out)
    v = bits.u8()
    out["v"] = v
    if v > 3:
        raise ValueError("slab v=%d > 3" % v)
    if v > 2:
        out["s"] = bits.u8()
    out["d200"] = bits.f64()
    out["u208"] = bits.i32() & 0xffffffff
    out["d210"] = bits.f64()
    out["poly130"] = read_poly2d(bits)
    n = bits.u16()
    out["polys"] = [read_poly2d(bits) for _ in range(n)]
    if v > 1:
        out["vec228"] = bits.p3d()


def t_base_softptr(bits, texts, refs, out):
    """0x29ee10: TDbEntity::dwgInFields + vb=u8(<=3); [vb>2: sb=u8]; soft-ptr -> +0x130; status."""
    t_entity_base(bits, texts, refs, out)
    vb = bits.u8()
    out["base_v"] = vb
    if vb > 3:
        raise ValueError("base_v=%d > 3" % vb)
    if vb > 2:
        out["base_s"] = bits.u8()
    out["base_sp130"] = refs.next(0)


def t_db_handrail(bits, texts, refs, out):
    """TDbHandRail::dwgInFields 0x3737b0 (calls 0x29ee10 base first)."""
    t_base_softptr(bits, texts, refs, out)
    v = bits.u8()
    out["v"] = v
    if v > 3:
        raise ValueError("handrail v=%d > 3" % v)
    if v > 2:
        out["s"] = bits.u8()
        out["e138"] = bits.u8()
        if out["e138"] == 0x64:
            out["hp140"] = refs.next(0)
        out["pver"] = bits.u8()
        n = bits.u16()
        out["pts"] = [(bits.p3d(), bits.f64()) for _ in range(n)]
        out["d1e0"] = bits.f64()
        if v > 1:
            out["d1e8"] = bits.f64()
        out["d1d8"] = bits.f64()
        out["u13c"] = bits.u8()
        out["u1f0"] = bits.u8()
    else:
        out["e138"] = bits.u8()
        if out["e138"] == 0x64:
            out["hp140"] = refs.next(0)
        out["pver"] = bits.u8()
        n = bits.u16()
        out["pts"] = [(bits.p3d(), bits.f64()) for _ in range(n)]
        out["d1e0"] = bits.f64()
        if v > 1:
            out["d1e8"] = bits.f64()
        out["d1d8"] = bits.f64()
        out["u13c"] = bits.u8()
        out["u1f0"] = bits.u8()


def t_db_drawingname(bits, texts, refs, out):
    """TDbDrawingName::dwgInFields 0x2439e0."""
    t_entity_base(bits, texts, refs, out)
    v = bits.i16()
    out["v"] = v
    if v > 3:
        out["s"] = bits.u8()
    out["pt130"] = bits.p3d()
    out["s148"] = texts.next()
    out["s150"] = texts.next()
    for k in ("d158", "d160", "d168", "d170", "d178"):
        out[k] = bits.f64()
    out["hp180"] = refs.next(0)
    out["hp188"] = refs.next(0)
    out["b190"] = bits.bit()
    out["u192"] = bits.u16()
    out["u194"] = bits.u16()
    if v > 1:
        out["pt1a0"] = bits.p3d()


def t_db_promptmark(bits, texts, refs, out):
    """TDbPromptMark::dwgInFields 0x2a2720 (DXF TCH_ERRORMSG, v<=4)."""
    t_entity_base(bits, texts, refs, out)
    v = bits.u8()
    out["v"] = v
    if v > 4:
        raise ValueError("promptmark v=%d > 4" % v)
    if v > 3:
        out["s"] = bits.u8()
        out["u138"] = bits.i32() & 0xffffffff
        out["e13c"] = bits.u8()
        out["str130"] = texts.next()
        out["hp140"] = refs.next(0)
        out["pt148"] = bits.p2d()
        out["d160"] = bits.f64()
        out["d168"] = bits.f64()
        out["d170"] = bits.f64()
        out["u178"] = bits.u16()
        return
    if v == 1:
        p1 = bits.p3d()
        p2 = bits.p3d()
        out["str130"] = texts.next()
        out["pt148"] = [(p1[0] + p2[0]) * 0.5, (p1[1] + p2[1]) * 0.5]
        out["d160"] = p2[0] - p1[0]
        out["d168"] = p2[1] - p1[1]
        out["d170"] = 0.0
        return
    out["u138"] = bits.i32() & 0xffffffff
    out["e13c"] = bits.u8()
    out["str130"] = texts.next()
    out["hp140"] = refs.next(0)
    out["pt148"] = bits.p2d()
    out["d160"] = bits.f64()
    out["d168"] = bits.f64()
    out["d170"] = bits.f64()
    if v > 2:
        out["u178"] = bits.u16()


def t_db_rectstair(bits, texts, refs, out):
    """TDbRectStair::dwgInFields 0x3ab520 (base 0x29ee10, v<=7)."""
    t_base_softptr(bits, texts, refs, out)
    v = bits.u8()
    out["v"] = v
    if v > 7:
        raise ValueError("rectstair v=%d > 7" % v)
    if v > 6:
        out["s"] = bits.u8()
    out["pt158"] = bits.p3d()
    out["d170"] = bits.f64()
    for k in ("d138", "d140", "d148", "d150"):
        out[k] = bits.f64()
    out["u178"] = bits.u8()
    out["u179"] = bits.u8()
    out["d180"] = bits.f64()
    out["d188"] = bits.f64()
    out["u1a0"] = bits.u8()
    out["u1a1"] = bits.u8()
    out["u1a2"] = bits.u8()
    out["d190"] = bits.f64()
    out["d198"] = bits.f64()
    if v > 6 or v >= 2:
        out["u1a4"] = bits.i32() & 0xffffffff
        out["d1a8"] = bits.f64()
        out["d1b0"] = bits.f64()
        out["d1b8"] = bits.f64()
        out["hp1c0"] = refs.next(0)
        out["hp1c8"] = refs.next(0)
        out["hp1d0"] = refs.next(0)
        out["hp1d8"] = refs.next(0)
    if v > 6 or v >= 3:
        out["d1e0"] = bits.f64()
        out["d1e8"] = bits.f64()
        out["u1f0"] = bits.u8()
    if v > 6 or v >= 4:
        for k in ("d1f8", "d200", "d208", "d210", "d218", "d228", "d220", "d230", "d238"):
            out[k] = bits.f64()
        out["hp248"] = refs.next(0)
        out["hp258"] = refs.next(0)
        out["hp250"] = refs.next(0)
    if v > 6 or v >= 5:
        out["u240"] = bits.u16()


def t_db_space(bits, texts, refs, out):
    """TDbSpace::dwgInFields 0x2bcd70 (v<=8; sample v=7 -> legacy branch 0x2bd34b)."""
    t_entity_base(bits, texts, refs, out)
    v = bits.u8()
    out["v"] = v
    if v > 8:
        raise ValueError("space v=%d > 8" % v)
    if v > 7:
        raise NotImplementedError("space v=8 new path")
    out["u130"] = bits.u16()
    out["pt138"] = bits.p3d()
    out["s150"] = texts.next()
    out["s158"] = texts.next()
    for k in ("d160", "d168", "d170", "d178", "d180", "d188", "d190", "d198", "d1a0", "d1a8"):
        out[k] = bits.f64()
    out["poly1b0"] = read_poly2d(bits)
    if v > 1:
        out["u288"] = bits.u8()
    if v > 2:
        out["hp290"] = refs.next(0)
        out["d298"] = bits.f64()
        out["d2a0"] = bits.f64()
        out["d2a8"] = bits.f64()
        n = bits.u8()
        out["sp2c0"] = [refs.next(0) for _ in range(n)]
    if v > 3:
        for k in ("d300", "d308", "d310", "d318", "d320"):
            out[k] = bits.f64()
        out["s328"] = texts.next()
        out["s330"] = texts.next()
    if v > 4:
        out["u338"] = bits.i32() & 0xffffffff
        out["i33c"] = bits.u8(signed=True)
        out["s340"] = texts.next()
        out["u348"] = bits.u16()
        out["hp350"] = refs.next(0)
        out["d358"] = bits.f64()
        out["d360"] = bits.f64()
        out["u3e8"] = bits.u8()
        out["s3f0"] = texts.next()
        n1 = bits.i32()
        out["sp368"] = [refs.next(0) for _ in range(n1)]
        n2 = bits.i32()
        out["sp3a8"] = [refs.next(0) for _ in range(n2)]
    if v > 5:
        n = bits.u16()
        out["polys240"] = [read_poly2d(bits) for _ in range(n)]
        out["d280"] = bits.f64()
    if v > 6:
        out["hp2b0"] = refs.next(0)
        out["d2b8"] = bits.f64()


def t_base_30c8f0(bits, texts, refs, out):
    """0x30c8f0: TDbEntity::dwgInFields; vb=u8(<=4); [vb>3: sb=u8, HardPtr/Double/Double/HardPtr/UInt16]
    else: HardPtr, Double, [vb>1: Double, HardPtr] else default, [vb>2: UInt16 else 7]."""
    t_entity_base(bits, texts, refs, out)
    vb = bits.u8()
    out["base_v"] = vb
    if vb > 4:
        raise ValueError("base_30c8f0 vb=%d > 4" % vb)
    if vb > 3:
        out["base_s"] = bits.u8()
    out["base_hp130"] = refs.next(0)
    out["base_d138"] = bits.f64()
    if vb > 3 or vb > 1:
        out["base_d140"] = bits.f64()
        out["base_hp148"] = refs.next(0)
    if vb > 3 or vb > 2:
        out["base_u150"] = bits.u16()


def t_db_symb_arrow(bits, texts, refs, out):
    """TDbSymbArrow::dwgInFields 0x309980 (base 0x30c8f0; v<=6; sample v=3)."""
    t_base_30c8f0(bits, texts, refs, out)
    v = bits.u8()
    out["v"] = v
    if v > 6:
        raise ValueError("arrow v=%d > 6" % v)
    if v > 5:
        out["s"] = bits.u8()
    out["e158"] = bits.u8()
    out["s1f0"] = texts.next()
    out["pt"] = bits.p3d()
    out["poly160"] = read_poly2d(bits)
    if v > 1:
        out["d210"] = bits.f64()
    if v > 2:
        out["e218"] = bits.u8()
    if v > 3:
        out["d220"] = bits.f64()
        out["b228"] = bits.bit()
        out["s230"] = texts.next()
        out["pt2"] = bits.p3d()


def t_db_symb_elevation(bits, texts, refs, out):
    """TDbSymbElevation::dwgInFields 0x30a970 (base 0x30c8f0; v<=5; sample v=3)."""
    t_base_30c8f0(bits, texts, refs, out)
    v = bits.u8()
    out["v"] = v
    if v > 5:
        raise ValueError("elevation v=%d > 5" % v)
    if v > 4:
        out["s"] = bits.u8()
    flag = bits.u8()
    out["e158"] = flag
    out["pt160"] = bits.p2d()
    out["s178"] = texts.next()
    out["d180"] = bits.f64()
    if flag & 4:
        out["d190"] = bits.f64()
    if flag & 8:
        out["d188"] = bits.f64()
    if v > 4 or v > 1:
        out["d198"] = bits.f64()
        out["u1b8"] = bits.u8()
        out["pt_a"] = bits.p2d()
        out["pt_b"] = bits.p2d()
        out["s1c0"] = texts.next()
    if v > 4 or v >= 4:
        out["u1e0"] = bits.u8()


def t_db_config(bits, texts, refs, out):
    """TDbConfig::dwgInFields 0x1ede70 (non-entity, v<=11)."""
    v = bits.u8()
    out["v"] = v
    if v > 11:
        raise ValueError("config v=%d > 11" % v)
    out["d20"] = bits.f64()
    out["d28"] = bits.f64()
    out["u30"] = bits.u16()
    if v == 1:
        refs.next(0)
    out["e32"] = bits.u8()
    out["e33"] = bits.u8()
    if v == 1:
        out["s_discard"] = texts.next()
    out["e34"] = bits.u8()
    if v == 1:
        bits.u8()
    out["e35"] = bits.u8()
    if v == 1:
        bits.u8()
        bits.f64()
    else:
        out["d38"] = bits.f64()
        out["d40"] = bits.f64()
        out["e48"] = bits.u8()
        out["e49"] = bits.u8()
        if v > 2:
            if v > 3:
                out["u4c"] = bits.i32() & 0xffffffff
            else:
                out["u4c"] = bits.u8()
    if v > 3:
        out["d50"] = bits.f64()
        out["d58"] = bits.f64()
        for off in (0x60, 0x68, 0x80, 0x88, 0x90, 0x98, 0xa0, 0xa8, 0xc0, 0xc8, 0xd0, 0xd8):
            out["s%x" % off] = texts.next()
        for off in (0xe0, 0xe8, 0x100, 0x108, 0x110, 0x118, 0x120, 0x128, 0x140, 0x148, 0x150, 0x158):
            out["d%x" % off] = bits.f64()
    if v > 4:
        out["hp1d0"] = refs.next(0)
        out["hp1d8"] = refs.next(0)
    if v > 5:
        out["s1e0"] = texts.next()
        out["s1e8"] = texts.next()
        out["s70"] = texts.next()
        out["sb0"] = texts.next()
        out["df0"] = bits.f64()
        out["d130"] = bits.f64()
        out["s78"] = texts.next()
        out["sb8"] = texts.next()
        out["df8"] = bits.f64()
        out["d138"] = bits.f64()
        for off in (0x160, 0x164, 0x168, 0x16c, 0x170, 0x174, 0x178, 0x17c):
            out["b%x" % off] = bits.bit()
        for off in (0x180, 0x188, 0x190, 0x198, 0x1a0, 0x1a8, 0x1b0, 0x1b8):
            out["hp%x" % off] = refs.next(0)
        for off in (0x1c0, 0x1c2, 0x1c4, 0x1c6, 0x1c8, 0x1ca, 0x1cc, 0x1ce):
            out["u%x" % off] = bits.u16()
    if v > 6:
        out["d1f0"] = bits.f64()
        out["e1f8"] = bits.u8()
        out["d200"] = bits.f64()
        out["e208"] = bits.u8()
        out["d210"] = bits.f64()
        out["d218"] = bits.f64()
        out["d220"] = bits.f64()
    if v > 7:
        S.read_fields_map(bits, texts, refs, out)
    if v > 8:
        if v > 10 or v >= 9:
            out["e258"] = bits.u8()
            out["e259"] = bits.u8()
    if v > 9:
        out["b19b"] = bits.bit()
        out["b198"] = bits.bit()
        out["b19a"] = bits.bit()
    if v > 10:
        out["d260"] = bits.f64()


def run_class(cls, fn, verbose=True):
    ok = 0
    tot = 0
    rows = []
    for fname, r, bitstr in load_records(cls):
        st = Stream(r, bitstr)
        st.out["handle"] = r["handle"]
        st.out["src"] = fname
        st.out["nbits"] = st.nbits
        try:
            fn(st.bits, st.texts, st.refs, st.out)
            st.out["used"] = st.bits.pos
            st.out["exact"] = st.bits.pos == st.nbits
        except Exception as e:  # noqa: BLE001
            st.out["error"] = repr(e)
            st.out["used"] = st.bits.pos
        tot += 1
        if st.out.get("exact"):
            ok += 1
        rows.append(st.out)
        if verbose:
            print("  %s %s %d/%d v=%s exact=%s %s" % (
                fname, r["handle"], st.out.get("used", 0), st.nbits,
                st.out.get("v"), st.out.get("exact"), st.out.get("error", "")))
    print("%s exact fit: %d / %d" % (cls, ok, tot))
    return rows


if __name__ == "__main__":
    ALL = [
        ("TCH_SLAB", t_db_slab),
        ("TCH_HANDRAIL", t_db_handrail),
        ("TCH_DRAWINGNAME", t_db_drawingname),
        ("TCH_ERRORMSG", t_db_promptmark),
        ("TCH_RECTSTAIR", t_db_rectstair),
        ("TCH_SPACE", t_db_space),
        ("TCH_ARROW", t_db_symb_arrow),
        ("TCH_ELEVATION", t_db_symb_elevation),
        ("TCH_DBCONFIG", t_db_config),
    ]
    for cls, fn in ALL:
        run_class(cls, fn, verbose=False)
