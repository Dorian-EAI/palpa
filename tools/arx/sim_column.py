# -*- coding: utf-8 -*-
"""TDbColumn::dwgInFields (0xcdaa0) 模拟 —— AC1027 TCH_COLUMN（样本 01）。

路径：TDbEntity（TEntityBase）→ v=readUInt8(≤7)
  v>6（0xcdb22）：s=readUInt8；Point3d(+0x1b8)；0x455f10 段；double(+0x1d0)；
      clear +0x270；[u8→+0x1d8；u8 n→n×SoftPtr→+0x270；u8 枚举→+0x1dc]；
      UInt16(+0x2c0)；HardPtr(+0x2c8)；[(+0x2c0>>3)&1 → String(+0x2d0),Point2d(+0x2d8),HardPtr×2,double(+0x300)]；
      clear +0x138；u8 n→n×SoftPtr→+0x138；double(+0x2b0)；HardPtr(+0x2b8)
  v<=6（0xcdd82）：同型但不带 s，分支门槛不同（见代码）。
辅助段 0x455f10(filer, obj)：u8；u16 n；n×(Point2d, Double)。
"""
import json, os, sys, struct
sys.path.insert(0, r"/Users/dorian/Documents/troe_projects2/tianz\tools\arx")
import sim_opening as S

def raw_f64(bits):
    """RD：64 位原始 IEEE double（小端）。TDbColumn 0x455f10 段里的 Point2d 是 2×RD。"""
    b = int(bits.raw(64), 2)
    raw = bytes(int(format(b, "064b")[8*i:8*i+8], 2) for i in range(8))
    return struct.unpack("<d", raw)[0]

def seg_455f10(bits, refs, out):
    b = bits.u8()
    n = bits.u16()
    pts = []
    for _ in range(n):
        p = [raw_f64(bits), raw_f64(bits)]
        d = bits.f64()
        pts.append((p, d))
    out["seg_flag"] = b
    out["seg_list"] = pts

def t_db_column(bits, texts, refs, out):
    v = bits.u8()
    out["v"] = v
    if v > 7:
        raise ValueError("column version %d > 7" % v)
    if v > 6:
        s = bits.u8()
        out["s"] = s
        out["pt_1b8"] = bits.p3d()
        seg_455f10(bits, refs, out)
        out["d1d0"] = bits.f64()
        out["d1d8"] = bits.u8()
        n = bits.u8(); out["n270"] = n
        for _ in range(n): refs.next()
        b = bits.u8()
        if v < 3:
            out["e1dc"] = {0: 0x3c, 1: 0x46, 2: 0x28}.get(b, "raw:%d" % b)
        else:
            out["e1dc"] = b
        out["w2c0"] = bits.u16()
        out["hp2c8"] = refs.next()
        if (out["w2c0"] >> 3) & 1:
            out["s2d0"] = texts.next()
            out["pt2d8"] = bits.p2d()
            out["hp2f0"] = refs.next()
            out["hp2f8"] = refs.next()
            out["d300"] = bits.f64()
        n = bits.u8(); out["n138"] = n
        for _ in range(n): refs.next()
        out["d2b0"] = bits.f64()
        out["hp2b8"] = refs.next()
        return
    # ---- v <= 6 ----
    out["pt_1b8"] = bits.p3d()
    seg_455f10(bits, refs, out)
    out["d1d0"] = bits.f64()
    out["d1d8"] = bits.u8()
    n = bits.u8(); out["n270"] = n
    for _ in range(n): refs.next()
    if v > 1:
        b = bits.u8()
        if v < 3:
            out["e1dc"] = {0: 0x3c, 1: 0x46, 2: 0x28}.get(b, "raw:%d" % b)
        else:
            out["e1dc"] = b
    if v > 3:
        out["w2c0"] = bits.u16()
        out["hp2c8"] = refs.next()
        if (out["w2c0"] >> 3) & 1:
            out["s2d0"] = texts.next()
            out["pt2d8"] = bits.p2d()
            out["hp2f0"] = refs.next()
            out["hp2f8"] = refs.next()
            out["d300"] = bits.f64()
    else:
        raise NotImplementedError("v<=3 branch (0xcd850 default) not modeled")
    n = bits.u8(); out["n138"] = n
    for _ in range(n): refs.next()
    if v > 5:
        out["d2b0"] = bits.f64()
        out["hp2b8"] = refs.next()

def main():
    man = json.load(open(os.path.join(S.ROOT, "manifest.json"), encoding="utf-8"))
    recs = [b for b in man["records"] if b.get("class") == "TCH_COLUMN"]
    ok = 0
    allr = []
    for i, b in enumerate(recs):
        main_b = open(os.path.join(S.ROOT, b["files"]["main"]), "rb").read()
        text_b = open(os.path.join(S.ROOT, b["files"]["text"]), "rb").read()
        bits = S.Bits(main_b, b["main_bits"]); texts = S.TextStream(text_b, b["text_bits"]); refs = S.HandleRefs(None)
        out = {"handle": b["handle"], "bits": b["main_bits"]}
        try:
            S.t_entity_base(bits, texts, refs, out)
            t_db_column(bits, texts, refs, out)
            out["used"] = bits.pos
            out["exact"] = (bits.pos == b["main_bits"])
            if out["exact"]: ok += 1
        except Exception as e:
            out["error"] = repr(e); out["pos"] = bits.pos
        allr.append(out)
        if i == 0:
            print("first", out)
    print("columns exact fit: %d / %d" % (ok, len(recs)))
    json.dump(allr, open(r"/Users/dorian/Documents/troe_projects2/tianz\out\arx\TCH_COLUMN_decoded.json", "w", encoding="utf-8"), ensure_ascii=False, indent=1)

if __name__ == "__main__":
    main()
