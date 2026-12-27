# -*- coding: utf-8 -*-
"""exact-fit 模拟 TDbGroupOpening::dwgInFields / TDbOpening::dwgInFields（tch_kernal.arx sys24x64）。

地址（本次 ARX 反编译）：
  TDbOpening::dwgInFields       0x278600   TDbOpening::dwgOutFields 0x279140（写序对照）
  TDbGroupOpening::dwgInFields  0x2576e0
  TDbEntity::dwgInFields        0x426c70   （assertWriteEnabled + AcDbEntity::dwgInFields + TEntityBase::DwgInFields）
  TEntityBase::DwgInFields      0x421340   TEntityFields::DwgIn 0x418160   TDbXDataMap::Read 0x41f0c0
  版本化读 helper：0x42eab0=Double(s<16) 0x42ebe0=HardPointerId 0x42f490=Point3d 0x42f070=UInt8
                  0x42f470=SoftPointerId 0x42f480=Point2d 0x42f190=UInt16 0x42ed10=Int32
                  0x42e870=readBool(slot 0x178)  0x7f530=读内置 0x28 字节结构
"""
import json, os, struct, sys

ROOT = r"/Users/dorian/Documents/troe_projects2/tianz\out\s01\body"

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
        if c == 1: return int(self.raw(8), 2)   # acadrust: bits(8) as i16 -> 0..255
        if c == 2: return 0
        return 256
    def u16(self):
        c = int(self.raw(2), 2)
        if c == 0:
            raw = int(self.raw(16), 2)
            return int.from_bytes(raw.to_bytes(2, "big"), "little")
        if c == 1: return int(self.raw(8), 2)
        if c == 2: return 0
        return 256
    def i32(self):
        c = int(self.raw(2), 2)
        if c == 0:
            raw = int(self.raw(32), 2)
            return int.from_bytes(raw.to_bytes(4, "big"), "little", signed=True)
        if c == 1: return int(self.raw(8), 2)   # acadrust: bits(8) as i32 -> 0..255
        if c == 2: return 0
        return 256
    def f64(self):
        c = int(self.raw(2), 2)
        if c == 0:
            b = int(self.raw(64), 2)
            raw = bytes(int(format(b, "064b")[8*i:8*i+8], 2) for i in range(8))
            return struct.unpack("<d", raw)[0]
        if c == 1: return 1.0
        if c == 2: return 0.0
        return 0.0   # acadrust read_bit_double(): 11 = "not used" -> 0.0 (2 bits)
    def rd(self):
        """RD：64 位原始 IEEE double（小端）。AcDbDwgFiler::readPoint2d(0x198) = 2×RD（TDbColumn 0x455f10 段验证）。"""
        b = int(self.raw(64), 2)
        raw = bytes(int(format(b, "064b")[8*i:8*i+8], 2) for i in range(8))
        return struct.unpack("<d", raw)[0]
    def p2d(self):
        return [self.rd(), self.rd()]
    def p3d(self):
        return [self.f64(), self.f64(), self.f64()]

class TextStream:
    def __init__(self, data, nbits):
        self.b = Bits(data, nbits)
    def next(self):
        p = self.b
        c = int(p.raw(2), 2)
        if c == 0:
            n = int.from_bytes(int(p.raw(16), 2).to_bytes(2, "big"), "little")
        elif c == 1: n = int(p.raw(8), 2)
        elif c == 2: n = 0
        else: n = 256
        raw = bytes(int(p.raw(8), 2) for _ in range(2 * n))
        return raw.decode("utf-16-le", errors="replace")

class HandleRefs:
    """按顺序取 acadrust filer 已解出的 handle 引用（层/样式等），只为可读性。"""
    def __init__(self, refs):
        self.refs = refs or []
        self.i = 0
    def next(self, want_code=0):
        if self.i < len(self.refs):
            r = self.refs[self.i]; self.i += 1
            h = r["handle"]
            h = int(h, 16) if isinstance(h, str) else h
            return "0x%X(c%d)" % (h, r["code"])
        return "?"

def read_fields_map(bits, texts, refs, out):
    count = bits.i32()
    out["fields_count"] = count
    items = []
    for _ in range(count):
        name = texts.next()
        tag = bits.i16()
        val = read_tag_value(bits, texts, refs, tag)
        items.append({"name": name, "tag": tag, "value": val})
    out["fields"] = items

def read_tag_value(bits, texts, refs, tag):
    if tag == 0: return bits.bit()
    if tag in (1, 2): return bits.u8(signed=True)
    if tag == 3: return bits.u8()
    if tag == 4: return bits.i16()
    if tag == 5: return bits.u16()
    if tag == 6: return bits.i32()
    if tag == 7: return bits.u32() if hasattr(bits, "u32") else bits.i32()
    if tag == 0x64: raise NotImplementedError("nested fields")
    if tag == 0x65: return texts.next()
    if tag == 0xc8: return bits.f64()
    if tag == 0xc9: return bits.p2d()
    if tag == 0xca: return bits.p3d()
    if tag == 0xcb: return bits.p2d()
    if tag == 0xcc: return bits.p3d()
    if tag == 0xcd: return bits.p3d()
    if tag in (0xce, 0xcf, 0xd0, 0xd1, 0xd2): return refs.next(0)
    raise NotImplementedError("TEntityField tag %#x" % tag)

def read_xdata_map(bits, texts, refs, out):
    while True:
        s = texts.next()
        if s == "TDBXDATAMAP_BLOCK_BEGIN_":
            break
    entries = []
    while True:
        key = texts.next()
        if key == "TDBXDATAMAP_BLOCK_END_":
            break
        typ = bits.i32()
        if typ == 3: val = bits.i32()
        elif typ == 5: val = bits.f64()
        elif typ == 8 or typ == 0x4009: val = texts.next()
        elif typ == 0x13: val = bits.p3d()
        elif typ == 0x15: val = refs.next(0)
        elif typ in (0x4005, 0x4006): val = bits.p3d()
        elif typ in (0x4007, 0x4008): val = bits.p3d()
        else: raise NotImplementedError("XDataMap type %#x" % typ)
        entries.append({"key": key, "type": typ, "value": val})
    out["xdata"] = entries

def t_entity_base(bits, texts, refs, out):
    v = bits.u8()
    out["eb_v"] = v
    assert v <= 9
    if v == 9:
        raise NotImplementedError("TEntityBase v==9 path")
    if v > 1: out["eb_d1"] = bits.f64()
    if v > 2: out["eb_d2"] = bits.f64()
    if v > 3:
        flag = bits.u8()
        out["eb_flag"] = flag
        if flag & 1:
            n = bits.u8()
            if v > 6: n = (n - 5) & 0xff
            out["eb_list1"] = ["h" for _ in range(n)]
            for _ in range(n): refs.next(0)
        if flag & 2:
            n = bits.u8()
            if v > 6: n = (n - 3) & 0xff
            out["eb_list2"] = ["h" for _ in range(n)]
            for _ in range(n): refs.next(0)
    if v > 4: read_fields_map(bits, texts, refs, out)
    if v > 5: read_xdata_map(bits, texts, refs, out)
    if v > 7: out["eb_tail_string"] = texts.next()

def read_struct_7f530(bits, v):
    """0x7f530: struct {u8 tag; double a, b, c; (v>4) double d}"""
    s = {"kind": bits.u8()}
    s["a"] = bits.f64()
    s["b"] = bits.f64()
    s["c"] = bits.f64()
    if v > 4:
        s["d"] = bits.f64()
    return s

def read_curve_list(bits, n):
    segs = []
    for _ in range(n):
        p1 = bits.p2d()
        p2 = bits.p2d()
        d = bits.f64()
        segs.append({"p1": p1, "p2": p2, "d": d})
    return segs

def t_db_opening(bits, texts, refs, out, depth=0):
    """TDbOpening::dwgInFields (0x278600) —— 不含外层 TDbEntity（由调用方先跑 TEntityBase）。"""
    v = bits.u8()
    out["v"] = v
    if v > 6:
        raise ValueError("TDbOpening version %d > 6" % v)
    s = 0
    if v > 5:
        s = bits.u8()
        out["s"] = s
        out["pt_138"] = bits.p3d()
        out["d150"] = bits.f64()
        out["d158"] = bits.f64()
        out["d160"] = bits.f64()
        out["d168"] = bits.f64()
        out["u170"] = bits.u8()
        out["t174"] = bits.u8()
        out["d178"] = bits.f64()
        out["str198"] = texts.next()
        out["hp1a0"] = refs.next(0)
        out["hp1a8"] = refs.next(0)
        out["pt180"] = bits.p3d()
        out["sp1b0"] = refs.next(0)
        out["flag1b8"] = bits.u16()
        t = out["t174"]
        if (out["flag1b8"] & 1) or t == 0xa:
            out["d1c0"] = bits.f64()
            out["d1c8"] = bits.f64()
        if t == 4:
            out["s1d0"] = read_struct_7f530(bits, v)
        elif t in (6, 7, 10):
            out["d1d8"] = bits.f64()
            if t in (6, 10):
                out["d1e0"] = bits.f64()
        # v>5 分支到此直接返回（jmp 0x279110）
        return
    # ---- v <= 5 ----
    out["pt_138"] = bits.p3d()
    out["d150"] = bits.f64()
    out["d158"] = bits.f64()
    out["d160"] = bits.f64()
    out["d168"] = bits.f64()
    out["u170"] = bits.u8()
    out["t174"] = bits.u8()
    out["d178"] = bits.f64()
    out["str198"] = texts.next()
    out["hp1a0"] = refs.next(0)
    out["hp1a8"] = refs.next(0)
    out["pt180"] = bits.p3d()
    out["sp1b0"] = refs.next(0)
    if v > 1:
        out["flag1b8"] = bits.u16()
    else:
        b = bits.u8()
        w = b | (0x100 if (b & 1) else 0)
        out["flag1b8"] = w
    t = out["t174"]
    if (out["flag1b8"] & 1) or t == 0xa:
        out["d1c0"] = bits.f64()
        out["d1c8"] = bits.f64()
    if t == 4:
        out["s1d0"] = read_struct_7f530(bits, v)
    elif t in (6, 7, 10):
        out["d1d8"] = bits.f64()
        if t in (6, 10):
            out["d1e0"] = bits.f64()
    if v > 1:
        out["hp228"] = refs.next(0)
        out["hp230"] = refs.next(0)
        out["hp2c8"] = refs.next(0)
        out["hp2d0"] = refs.next(0)
        out["hp2d8"] = refs.next(0)
        out["d238"] = bits.f64()
        out["d2c0"] = bits.f64()
        out["d2e0"] = bits.f64()
        out["d2e8"] = bits.f64()
        n = bits.u16()
        out["segs"] = read_curve_list(bits, n)
    if v > 2:
        out["i1e8"] = bits.i32()
        out["w330"] = bits.u16()
        out["b332"] = bits.bit()
        out["str338"] = texts.next()
        out["d340"] = bits.f64()
        out["d348"] = bits.f64()
        out["d350"] = bits.f64()
        out["d358"] = bits.f64()
    if v > 3:
        out["d1f0"] = bits.f64()

def t_group_opening(bits, texts, refs, out):
    """TDbGroupOpening::dwgInFields (0x2576e0)"""
    t_db_opening(bits, texts, refs, out)
    vg = bits.u8()
    out["g_v"] = vg
    if vg > 1:
        raise ValueError("group version %d > 1" % vg)
    if vg == 1:
        out["g_s"] = bits.u8()
        count = bits.i32()       # 0x42ed10 with s<16 → readInt32
    else:
        count = bits.i32()
    out["g_count"] = count
    subs = []
    for i in range(count):
        sub = {"index": i}
        t_db_opening(bits, texts, refs, sub)
        subs.append(sub)
    out["sub_openings"] = subs

def main():
    man = json.load(open(os.path.join(ROOT, "manifest.json"), encoding="utf-8"))
    fil = json.load(open(r"/Users/dorian/Documents/troe_projects2/tianz\out\s01\filer.json", encoding="utf-8"))
    refs_by_handle = {}
    for r in fil["records"]:
        refs_by_handle[int(r["handle"], 16)] = r.get("references") or []
    recs = [b for b in man["records"] if b.get("class") == "TCH_OPENING"]
    print("openings:", len(recs))
    results = []
    ok = 0
    for b in recs:
        main_b = open(os.path.join(ROOT, b["files"]["main"]), "rb").read()
        text_b = open(os.path.join(ROOT, b["files"]["text"]), "rb").read()
        bits = Bits(main_b, b["main_bits"])
        texts = TextStream(text_b, b["text_bits"])
        refs = HandleRefs(refs_by_handle.get(int(b["handle"], 16)))
        out = {"handle": b["handle"], "main_bits": b["main_bits"]}
        try:
            t_entity_base(bits, texts, refs, out)
            # 样本 01 的 40 条 TCH_OPENING 在 TDbOpening::dwgInFields 处就用满全部 main bits
            # （没有组扩展；t_group_opening 留给将来带组扩展的记录）
            t_db_opening(bits, texts, refs, out)
            out["bits_used"] = bits.pos
            out["exact_fit"] = (bits.pos == b["main_bits"])
            if out["exact_fit"]:
                ok += 1
        except Exception as e:
            import traceback
            out["error"] = repr(e)
            out["pos"] = bits.pos
            out["trace"] = traceback.format_exc().splitlines()[-3:]
        results.append(out)
    print("exact fit: %d / %d" % (ok, len(recs)))
    for r in results[:4]:
        print("  ", r["handle"], "v", r.get("v"), "t174", r.get("t174"), "flag", r.get("flag1b8"),
              "pt138", r.get("pt_138"), "g_v", r.get("g_v"), "g_count", r.get("g_count"),
              "used", r.get("bits_used"), "/", r.get("main_bits"), r.get("error", ""), r.get("trace", ""))
    json.dump(results, open(r"/Users/dorian/Documents/troe_projects2/tianz\out\arx\TCH_OPENING_decoded.json", "w", encoding="utf-8"),
              ensure_ascii=False, indent=1)

if __name__ == "__main__":
    main()
