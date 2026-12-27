# -*- coding: utf-8 -*-
"""TDbDimension2::dwgInFields (0x22af40) 模拟 —— AC1027 TCH_DIMENSION2（样本 01，9 条）。

反汇编见 out/arx/TDbDimension2_dwgInFields.txt（0x22af40..0x22b7e5）。
路径：TDbEntity::dwgInFields → v=readUInt8(≤2)
  v==2（0x22afc4）：s=readUInt8；0x42f490(s)=Point3d→+0x130（+0x140 清零）；
      +0x148,+0x150=Double(s)；+0x168=HardPointerId(s,0x42ebe0)；
      u16(s) n → n×Double(s) 表 +0x170；
      flags=u16(s)→+0x1f8；清表 +0x1b0；
      flags&0x02 → u16(s) n → n×[u16(s) tag, Point2d(s,0x42f480)] → 表 +0x1b0；
      flags&0x04 → u16(s) n → n×[u16(s), readString(slot 0xc0, text 流)] → 表 +0x200；
      flags&0x01 → SoftPointerId(s,0x42f470)→+0x1f0；
      (flags>>4)&1（0x225d90）→ Double(s)+0x158，Double(s)+0x160；
      flags&0x80 → u16(s) n → n×Double(s) → 表 +0x240
  v<=1（0x22b3cf）：同型，但走原始槽（0x1a8 Point3d / 0x188 Double / 0x88 HardPtr /
      0x148 UInt16 / 0x198 Point2d / 0xc0 String / 0x98 SoftPtr），无 s 字节。
"""
import json, os, sys
sys.path.insert(0, r"/Users/dorian/Documents/troe_projects2/tianz\tools\arx")
import sim_opening as S


def t_db_dimension2(bits, texts, refs, out):
    v = bits.u8()
    out["v"] = v
    if v > 2:
        raise ValueError("dimension2 version %d > 2" % v)
    s = None
    if v > 1:
        s = bits.u8()
        out["s"] = s
        out["pt_130"] = bits.p3d()
        out["d_148"] = bits.f64()
        out["d_150"] = bits.f64()
        out["hp_168"] = refs.next()
    else:
        out["pt_130"] = bits.p3d()
        out["d_148"] = bits.f64()
        out["d_150"] = bits.f64()
        out["hp_168"] = refs.next()
    n = bits.u16()
    out["l_170"] = [bits.f64() for _ in range(n)]
    flags = bits.u16()
    out["flags_1f8"] = flags
    if flags & 0x02:
        n = bits.u16()
        pts = []
        for _ in range(n):
            tag = bits.u16()
            pts.append([tag, bits.p2d()])
        out["l_1b0"] = pts
    if flags & 0x04:
        n = bits.u16()
        items = []
        for _ in range(n):
            w = bits.u16()
            items.append([w, texts.next()])
        out["l_200"] = items
    if flags & 0x01:
        out["sp_1f0"] = refs.next()
    if (flags >> 4) & 1:
        out["d_158"] = bits.f64()
        out["d_160"] = bits.f64()
    if flags & 0x80:
        n = bits.u16()
        out["l_240"] = [bits.f64() for _ in range(n)]


def main():
    man = json.load(open(os.path.join(S.ROOT, "manifest.json"), encoding="utf-8"))
    fil = json.load(open(r"/Users/dorian/Documents/troe_projects2/tianz\out\s01\filer.json", encoding="utf-8"))
    refs_by_handle = {}
    for r in fil["records"]:
        refs_by_handle[int(r["handle"], 16)] = r.get("references") or []
    recs = [b for b in man["records"] if b.get("class") == "TCH_DIMENSION2"]
    ok = 0
    allr = []
    for i, b in enumerate(recs):
        main_b = open(os.path.join(S.ROOT, b["files"]["main"]), "rb").read()
        text_b = open(os.path.join(S.ROOT, b["files"]["text"]), "rb").read()
        bits = S.Bits(main_b, b["main_bits"])
        texts = S.TextStream(text_b, b["text_bits"])
        refs = S.HandleRefs(refs_by_handle.get(int(b["handle"], 16)))
        out = {"handle": b["handle"], "bits": b["main_bits"], "text_bits": b["text_bits"]}
        try:
            S.t_entity_base(bits, texts, refs, out)
            t_db_dimension2(bits, texts, refs, out)
            out["used"] = bits.pos
            out["text_used"] = texts.b.pos
            out["exact"] = (bits.pos == b["main_bits"]) and (texts.b.pos == b["text_bits"])
            if out["exact"]:
                ok += 1
        except Exception as e:
            import traceback
            out["error"] = repr(e)
            out["pos"] = bits.pos
            out["trace"] = traceback.format_exc().splitlines()[-3:]
        allr.append(out)
        print(b["handle"], "bits", b["main_bits"], "v", out.get("v"), "s", out.get("s"),
              "flags", hex(out.get("flags_1f8", 0)), "used", out.get("used"), "text", out.get("text_used"), "/", b["text_bits"],
              "exact", out.get("exact"), out.get("error", ""), out.get("pos", ""), out.get("trace", ""))
    print("dimension2 exact fit: %d / %d" % (ok, len(recs)))
    json.dump(allr, open(r"/Users/dorian/Documents/troe_projects2/tianz\out\arx\TCH_DIMENSION2_decoded.json", "w", encoding="utf-8"),
              ensure_ascii=False, indent=1)


if __name__ == "__main__":
    main()
