# -*- coding: utf-8 -*-
"""AC1018 (R2004) 双流 exact-fit 模拟：TDbMText（样本 09，4 条）+ TDbDimension2（样本 09，8 条）交叉验证。

AC1018 与 AC1027 的区别（均来自 acadrust bit_reader/merged_reader 与 ARX 代码）：
  * 只有两条流：main（从 body_start 到 handle_start）与 handle（handle_start 到记录末尾）；
    没有独立 text 流，readString = TV：BS 字节数 + GBK 字节，内联在 main 流。
  * readHardPointerId / SoftPointerId 等读 handle 流：H = 1 字节 (code<<4|counter) + counter 字节。
  * 其余位编码（BS/BL/BD/RD/B）相同。

ARX：
  TDbMText::dwgInFields 0x32bb10：assert；TDbText::dwgInFields(0x32bbf0)；v=u8≤2；
      v==2：s=u8；+0x170=f64；+0x178=f64；v<=1：+0x170=f64；+0x178=f64；filer status
  TDbText::dwgInFields 0x32bbf0：TDbEntity::dwgInFields；v=u8≤3；
      v==3：s=u8；HardPtr→+0x160；String(0xcc90)→+0x130；Point3d→+0x138；Double→+0x150；
            Double→+0x158；u8→+0x168；u8→+0x16c
      v<=2：HardPtr(slot 0x88)→+0x160；String→+0x130；Point3d(slot 0x1a8)→+0x138；
            Double→+0x150；Double→+0x158；u8→+0x168；if v>1: u8→+0x16c
  TDbDimension2::dwgInFields 0x22af40（见 sim_dim.py，AC1018 下 v≤1 走原始槽）。
"""
import json, os, sys
sys.path.insert(0, r"/Users/dorian/Documents/troe_projects2/tianz\tools\arx")
import ac1018 as A

SAMPLE09 = r"/Users/dorian/Documents/troe_projects2/tianz\out\sample09\payloads"


class Body:
    """main 流（body_start..handle_start）+ handle 流（从公共头读完之后的游标继续）。"""
    def __init__(self, raw, body_start, handle_start, handle_pos=None):
        self.m = A.BR(raw, body_start)
        self.m_end = handle_start
        self.h = A.BR(raw, handle_start if handle_pos is None else handle_pos)
        self.h_start = handle_start
        self.total = len(raw) * 8

    def tv(self):
        n = self.m.bit_short()
        if n <= 0:
            return ""
        raw = bytes(self.m.byte() for _ in range(n))
        # acadrust read_legacy_text(): decoded.replace('\0', "") —— TV 串带结尾 NUL，读侧剥掉
        return raw.decode("gbk", errors="replace").replace("\x00", "")

    def handle(self):
        c, k, v = self.h.handle()
        return "0x%X(c%d)" % (v, c)

    def p2d(self):
        return [self.m.raw_double(), self.m.raw_double()]

    def p3d(self):
        return [self.m.bit_double(), self.m.bit_double(), self.m.bit_double()]

    def used(self):
        return (self.m_end - self.m.pos), (self.h.pos - self.h_start), (self.h.n - self.h.pos)


def read_fields_map(b, out):
    count = b.m.bit_long()
    out["fields_count"] = count
    items = []
    for _ in range(count):
        name = b.tv()
        tag = b.m.bit_short()
        val = read_tag_value(b, tag)
        items.append({"name": name, "tag": tag, "value": val})
    out["fields"] = items


def read_tag_value(b, tag):
    if tag == 0: return b.m.bit()
    if tag in (1, 2): return b.m.byte()
    if tag == 3: return b.m.byte()
    if tag == 4: return b.m.bit_short()
    if tag == 5: return b.m.bit_short()
    if tag == 6: return b.m.bit_long()
    if tag == 7: return b.m.bit_long()
    if tag == 0x65: return b.tv()
    if tag == 0xc8: return b.m.bit_double()
    if tag == 0xc9: return [b.m.bit_double(), b.m.bit_double()]
    if tag == 0xca: return b.p3d()
    if tag == 0xcb: return [b.m.bit_double(), b.m.bit_double()]
    if tag == 0xcc: return b.p3d()
    if tag == 0xcd: return b.p3d()
    if tag in (0xce, 0xcf, 0xd0, 0xd1, 0xd2): return b.handle()
    raise NotImplementedError("tag %#x" % tag)


def read_xdata_map(b, out):
    skipped = []
    while True:
        s = b.tv()
        if s == "TDBXDATAMAP_BLOCK_BEGIN_":
            break
        skipped.append(s)
    out["xdata_skipped_strings"] = skipped
    entries = []
    while True:
        key = b.tv()
        if key == "TDBXDATAMAP_BLOCK_END_":
            break
        typ = b.m.bit_long()
        if typ == 3: val = b.m.bit_long()
        elif typ == 5: val = b.m.bit_double()
        elif typ in (8, 0x4009): val = b.tv()
        elif typ == 0x13: val = b.p3d()
        elif typ == 0x15: val = b.handle()
        elif typ in (0x4005, 0x4006, 0x4007, 0x4008): val = b.p3d()
        else: raise NotImplementedError("xdata type %#x" % typ)
        entries.append({"key": key, "type": typ, "value": val})
    out["xdata"] = entries


def t_entity_base(b, out):
    v = b.m.byte()
    out["eb_v"] = v
    assert v <= 9, v
    if v == 9:
        raise NotImplementedError("TEntityBase v==9")
    if v > 1: out["eb_d1"] = b.m.bit_double()
    if v > 2: out["eb_d2"] = b.m.bit_double()
    if v > 3:
        flag = b.m.byte()
        out["eb_flag"] = flag
        if flag & 1:
            n = b.m.byte()
            if v > 6: n = (n - 5) & 0xff
            out["eb_list1"] = n
            for _ in range(n): b.handle()
        if flag & 2:
            n = b.m.byte()
            if v > 6: n = (n - 3) & 0xff
            out["eb_list2"] = n
            for _ in range(n): b.handle()
    if v > 4: read_fields_map(b, out)
    if v > 5: read_xdata_map(b, out)
    if v > 7: out["eb_tail_string"] = b.tv()


def t_db_text(b, out):
    v = b.m.byte()
    out["text_v"] = v
    assert v <= 3, v
    if v >= 3:
        out["text_s"] = b.m.byte()
        out["text_style"] = b.handle()
        out["text_str"] = b.tv()
        out["text_pt"] = b.p3d()
        out["text_d1"] = b.m.bit_double()
        out["text_d2"] = b.m.bit_double()
        out["text_u1"] = b.m.byte()
        out["text_u2"] = b.m.byte()
    else:
        out["text_style"] = b.handle()
        out["text_str"] = b.tv()
        out["text_pt"] = b.p3d()
        out["text_d1"] = b.m.bit_double()
        out["text_d2"] = b.m.bit_double()
        out["text_u1"] = b.m.byte()
        if v > 1:
            out["text_u2"] = b.m.byte()


def t_db_mtext(b, out):
    v = b.m.byte()
    out["mt_v"] = v
    assert v <= 2, v
    if v > 1:
        out["mt_s"] = b.m.byte()
    out["mt_d170"] = b.m.bit_double()
    out["mt_d178"] = b.m.bit_double()


def t_db_dimension2(b, out):
    v = b.m.byte()
    out["dim_v"] = v
    assert v <= 2, v
    if v > 1:
        out["dim_s"] = b.m.byte()
    out["pt_130"] = b.p3d()
    out["d_148"] = b.m.bit_double()
    out["d_150"] = b.m.bit_double()
    out["hp_168"] = b.handle()
    n = b.m.bit_short()
    out["l_170"] = [b.m.bit_double() for _ in range(n)]
    flags = b.m.bit_short()
    out["flags_1f8"] = flags
    if flags & 0x02:
        n = b.m.bit_short()
        pts = []
        for _ in range(n):
            tag = b.m.bit_short()
            pts.append([tag, b.p2d()])
        out["l_1b0"] = pts
    if flags & 0x04:
        n = b.m.bit_short()
        items = []
        for _ in range(n):
            w = b.m.bit_short()
            items.append([w, b.tv()])
        out["l_200"] = items
    if flags & 0x01:
        out["sp_1f0"] = b.handle()
    if (flags >> 4) & 1:
        out["d_158"] = b.m.bit_double()
        out["d_160"] = b.m.bit_double()
    if flags & 0x80:
        n = b.m.bit_short()
        out["l_240"] = [b.m.bit_double() for _ in range(n)]


def main():
    man = json.load(open(os.path.join(SAMPLE09, "manifest.json"), encoding="utf-8"))
    allr = []
    for x in man["files"]:
        if x["class"] not in ("TCH_MTEXT", "TCH_DIMENSION2"):
            continue
        raw = open(os.path.join(r"/Users/dorian/Documents/troe_projects2/tianz", x["file"]), "rb").read()
        out = {"class": x["class"], "handle": x["handle"], "len": len(raw)}
        try:
            bs, hs, tot, info, _, hreader = A.parse_layout(raw)
            out["layout"] = {"body_start": bs, "handle_start": hs, "total_bits": tot,
                             "layer_handle": info["layer"], "line_weight": info["line_weight"],
                             "handle_hdr_pos": hreader.pos}
            b = Body(raw, bs, hs, hreader.pos)
            t_entity_base(b, out)
            if x["class"] == "TCH_MTEXT":
                t_db_text(b, out)
                t_db_mtext(b, out)
            else:
                t_db_dimension2(b, out)
            rest_main, hused, hleft = b.used()
            out["rest_main"] = rest_main
            out["handle_used"] = hused
            out["handle_left"] = hleft
            out["exact"] = (rest_main == 0) and (hleft <= 7)
            out["me"] = b.m.pos
            out["mend"] = b.m_end
            out["hp"] = b.h.pos
            out["h"] = b.h.n
        except Exception as e:
            import traceback
            out["error"] = repr(e)
            out["trace"] = traceback.format_exc().splitlines()[-3:]
        allr.append(out)
        print(x["class"], x["handle"], "eb_v", out.get("eb_v"), "rest_main", out.get("rest_main"),
              "handle", out.get("handle_used"), "/", out.get("handle_left"), "exact", out.get("exact"),
              out.get("error", ""), out.get("trace", ""))
        print("    ", {k: out[k] for k in out if k not in ("class", "handle", "len", "layout", "trace")})
    ok = sum(1 for r in allr if r.get("exact"))
    print("ac1018 exact fit: %d / %d" % (ok, len(allr)))
    json.dump(allr, open(r"/Users/dorian/Documents/troe_projects2/tianz\out\arx\sample09_ac1018_decoded.json", "w", encoding="utf-8"),
              ensure_ascii=False, indent=1)


if __name__ == "__main__":
    main()
