# -*- coding: utf-8 -*-
"""TDbCurtainWall::dwgInFields (0x205270) 模拟 —— AC1027 TCH_CURTAIN_WALL（样本 01）。

= TDbWall::dwgInFields（0x186480）→ v=readUInt8(≤3)
  v>2（0x205328）：s=readUInt8；u8→+0x450；6×double→+0x458..+0x480；u8→+0x488；u8→+0x489；
      清 +0x3d0/+0x410；若 !(flags180&0x100)：[+0x488]×double→+0x3d0；
      若 !(flags180&0x10000)：[+0x489]×double→+0x410；3×HardPointerId→+0x490,+0x498,+0x4a0
  v≤2（0x2054f2）：同上但不带 s，double 走 slot 0x188
  另外 v==1 时会把 flags180 的 bit7 清掉、bit0x10 置上。
"""
import json, os, sys
sys.path.insert(0, r"/Users/dorian/Documents/troe_projects2/tianz\tools\arx")
import sim_opening as S
import sim_wall as W

def t_db_curtain(bits, texts, refs, out):
    W.t_db_wall(bits, texts, refs, out)          # TDbWall::dwgInFields 部分
    flags = out.get("w180", 0)
    v = bits.u8()
    out["cw_v"] = v
    if v > 3:
        raise ValueError("curtain version %d > 3" % v)
    if v == 1 and (flags & 0x80):
        flags = (flags & ~0x80) | 0x10
        out["w180_after"] = flags
    if v > 2:
        s = bits.u8(); out["cw_s"] = s
        out["cw_450"] = bits.u8()
        out["cw_d458"] = [bits.f64() for _ in range(6)]
        n1 = bits.u8(); n2 = bits.u8()
    else:
        out["cw_450"] = bits.u8()
        out["cw_d458"] = [bits.f64() for _ in range(6)]
        n1 = bits.u8(); n2 = bits.u8()
    out["cw_n3d0"] = n1; out["cw_n410"] = n2
    if not (flags & 0x100):
        out["cw_l3d0"] = [bits.f64() for _ in range(n1)]
    if not (flags & 0x10000):
        out["cw_l410"] = [bits.f64() for _ in range(n2)]
    out["cw_hp490"] = refs.next(); out["cw_hp498"] = refs.next(); out["cw_hp4a0"] = refs.next()

def main():
    man = json.load(open(os.path.join(S.ROOT, "manifest.json"), encoding="utf-8"))
    recs = [b for b in man["records"] if b.get("class") == "TCH_CURTAIN_WALL"]
    ok = 0; allr = []
    for i, b in enumerate(recs):
        main_b = open(os.path.join(S.ROOT, b["files"]["main"]), "rb").read()
        text_b = open(os.path.join(S.ROOT, b["files"]["text"]), "rb").read()
        bits = S.Bits(main_b, b["main_bits"]); texts = S.TextStream(text_b, b["text_bits"]); refs = S.HandleRefs(None)
        out = {"handle": b["handle"], "bits": b["main_bits"]}
        try:
            S.t_entity_base(bits, texts, refs, out)
            t_db_curtain(bits, texts, refs, out)
            out["used"] = bits.pos
            out["exact"] = (bits.pos == b["main_bits"])
            if out["exact"]: ok += 1
        except Exception as e:
            out["error"] = repr(e); out["pos"] = bits.pos
        allr.append(out)
        print(b["handle"], "bits", b["main_bits"], "wall_v", out.get("v"), "w180", out.get("w180"),
              "cw_v", out.get("cw_v"), "s", out.get("cw_s"), "450", out.get("cw_450"), "d458", [round(x, 3) for x in out.get("cw_d458", [])],
              "n", out.get("cw_n3d0"), out.get("cw_n410"), "used", out.get("used"), out.get("exact"), out.get("error", ""), out.get("pos", ""))
    print("curtain walls exact fit: %d / %d" % (ok, len(recs)))
    json.dump(allr, open(r"/Users/dorian/Documents/troe_projects2/tianz\out\arx\TCH_CURTAIN_WALL_decoded.json", "w", encoding="utf-8"), ensure_ascii=False, indent=1)

if __name__ == "__main__":
    main()
