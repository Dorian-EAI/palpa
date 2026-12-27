# -*- coding: utf-8 -*-
"""AC1018 (R2004) 双流 TDbOpening 模拟 —— out/body_ac1018*（palpa body 切好的
main.bin / handles.bin；text_bits=0，字符串内联在 main 流里，TV: BS 长度 + GBK 字节 + NUL）。

读序同 tch_kernal.arx 的 TDbOpening::dwgInFields（v≤5 分支，见 sim_opening.py），
只把 readString 换成 bits.tv()（内联主位流），handle 引用不占 main 位。
"""
import json, os, sys
sys.path.insert(0, r"/Users/dorian/Documents/troe_projects2/tianz\tools\arx")
import sim_opening as S

ROOT = r"/Users/dorian/Documents/troe_projects2/tianz"


class Bits18(S.Bits):
    def tv(self):
        n = self.u16()
        if n <= 0:
            return ""
        raw = bytes(int(self.raw(8), 2) for _ in range(n))
        # acadrust read_legacy_text: decoded.replace('\0', "")
        return raw.decode("gbk", errors="replace").replace("\x00", "")


class Handles18:
    """handles.bin：顺序读 H（1 字节 code<<4|counter + counter 字节），只为计数/记录。"""
    def __init__(self, data):
        self.b = S.Bits(data, len(data) * 8)
        self.n = 0
        self.list = []

    def next(self, want_code=0):
        if self.b.pos + 8 > self.b.n:
            self.list.append("end")
            return "end"
        form = int(self.b.raw(8), 2)
        code = form >> 4
        counter = form & 0x0f
        val = 0
        if code not in (0x6, 0x8):
            for _ in range(counter):
                val = (val << 8) | int(self.b.raw(8), 2)
        self.n += 1
        s = "0x%X(c%d)" % (val, code)
        self.list.append(s)
        return s


def fields_map(bits, out):
    count = bits.i32()
    out["fields_count"] = count
    items = []
    for _ in range(count):
        name = bits.tv()
        tag = bits.i16()
        val = tag_value(bits, tag)
        items.append({"name": name, "tag": tag, "value": val})
    out["fields"] = items


def tag_value(bits, tag):
    if tag == 0: return bits.bit()
    if tag in (1, 2, 3): return bits.u8()
    if tag in (4, 5): return bits.u16()
    if tag in (6, 7): return bits.i32()
    if tag == 0x65: return bits.tv()
    if tag == 0xc8: return bits.f64()
    if tag == 0xc9: return [bits.f64(), bits.f64()]
    if tag == 0xca: return bits.p3d()
    if tag == 0xcb: return [bits.f64(), bits.f64()]
    if tag == 0xcc: return bits.p3d()
    if tag == 0xcd: return bits.p3d()
    if tag in (0xce, 0xcf, 0xd0, 0xd1, 0xd2): return "handle"
    raise NotImplementedError("tag %#x" % tag)


def xdata_map(bits, out):
    skipped = []
    while True:
        s = bits.tv()
        if s == "TDBXDATAMAP_BLOCK_BEGIN_":
            break
        skipped.append(s)
    out["xdata_skipped_strings"] = skipped
    entries = []
    while True:
        key = bits.tv()
        if key == "TDBXDATAMAP_BLOCK_END_":
            break
        typ = bits.i32()
        if typ == 3: val = bits.i32()
        elif typ == 5: val = bits.f64()
        elif typ in (8, 0x4009): val = bits.tv()
        elif typ == 0x13: val = bits.p3d()
        elif typ == 0x15: val = "handle"
        elif typ in (0x4005, 0x4006, 0x4007, 0x4008): val = bits.p3d()
        else: raise NotImplementedError("xdata type %#x" % typ)
        entries.append({"key": key, "type": typ, "value": val})
    out["xdata"] = entries


def t_entity_base18(bits, out):
    v = bits.u8()
    out["eb_v"] = v
    assert v <= 9, v
    if v == 9:
        raise NotImplementedError("TEntityBase v==9")
    if v > 1: out["eb_d1"] = bits.f64()
    if v > 2: out["eb_d2"] = bits.f64()
    if v > 3:
        flag = bits.u8()
        out["eb_flag"] = flag
        if flag & 1:
            n = bits.u8()
            if v > 6: n = (n - 5) & 0xff
            out["eb_list1"] = n
        if flag & 2:
            n = bits.u8()
            if v > 6: n = (n - 3) & 0xff
            out["eb_list2"] = n
    if v > 4: fields_map(bits, out)
    if v > 5: xdata_map(bits, out)
    if v > 7: out["eb_tail_string"] = bits.tv()


def t_db_opening18(bits, refs, out):
    v = bits.u8()
    out["v"] = v
    if v > 6:
        raise ValueError("opening version %d > 6" % v)
    if v > 5:
        raise NotImplementedError("v>5 branch")
    out["insert_x"] = bits.f64()
    out["insert_y"] = bits.f64()
    out["insert_z"] = bits.f64()
    out["d150"] = bits.f64()
    out["d158"] = bits.f64()
    out["d160"] = bits.f64()
    out["d168"] = bits.f64()
    out["u170"] = bits.u8()
    out["t174"] = bits.u8()
    out["d178"] = bits.f64()
    out["str198"] = bits.tv()
    refs.next(); refs.next()
    out["pt180"] = bits.p3d()
    refs.next()
    flag = bits.u16()
    out["flag1b8"] = flag
    t = out["t174"]
    if (flag & 1) or t == 0xa:
        out["d1c0"] = bits.f64(); out["d1c8"] = bits.f64()
    if t == 4:
        raise NotImplementedError("type 4 struct")
    elif t in (6, 7, 10):
        out["d1d8"] = bits.f64()
        if t in (6, 10):
            out["d1e0"] = bits.f64()
    if v > 1:
        for _ in range(5): refs.next()
        out["d238"] = bits.f64(); out["d2c0"] = bits.f64(); out["d2e0"] = bits.f64(); out["d2e8"] = bits.f64()
        n = bits.u16()
        out["segs"] = []
        for _ in range(n):
            out["segs"].append([bits.p2d(), bits.p2d(), bits.f64()])
    if v > 2:
        out["i1e8"] = bits.i32(); out["w330"] = bits.u16(); out["b332"] = bits.bit()
        out["str338"] = bits.tv()
        out["d340"] = bits.f64(); out["d348"] = bits.f64(); out["d350"] = bits.f64(); out["d358"] = bits.f64()
    if v > 3:
        out["d1f0"] = bits.f64()


def run(dirname, limit=None):
    d = os.path.join(ROOT, dirname)
    man = json.load(open(os.path.join(d, "manifest.json"), encoding="utf-8"))
    recs = [r for r in man["records"] if r.get("class") == "TCH_OPENING"]
    ok = 0
    fails = {}
    results = []
    for i, r in enumerate(recs):
        main_b = open(os.path.join(d, r["files"]["main"]), "rb").read()
        hand_b = open(os.path.join(d, r["files"]["handles"]), "rb").read()
        bits = Bits18(main_b, r["main_bits"])
        refs = Handles18(hand_b)
        out = {"handle": r["handle"], "main_bits": r["main_bits"]}
        try:
            t_entity_base18(bits, out)
            t_db_opening18(bits, refs, out)
            out["used"] = bits.pos
            out["exact"] = (bits.pos == r["main_bits"])
            out["handles_used"] = refs.n
            if out["exact"]:
                ok += 1
        except Exception as e:
            out["error"] = repr(e); out["pos"] = bits.pos
        if out.get("error"):
            k = out["error"].split("(")[0]
            fails[k] = fails.get(k, 0) + 1
        results.append(out)
        if limit and i >= limit:
            break
    print("%s: %d openings, exact fit %d, eb_v %s, fields %s, fails %s" % (
        dirname, len(results), ok,
        sorted({str(x.get("eb_v")) for x in results}),
        {str(x.get("fields_count")) for x in results},
        fails))
    if results:
        r0 = results[0]
        print("  sample:", {k: (str(v)[:70]) for k, v in r0.items() if k not in ("xdata", "segs")})
    return results


if __name__ == "__main__":
    which = sys.argv[1:] or ["out/body_ac1018"]
    for w in which:
        run(w)
