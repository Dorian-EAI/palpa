# -*- coding: utf-8 -*-
"""TCH_LINESTAIR（TDbLineStair）模拟。

ARX：
  TDbLineStair::dwgInFields 0x3cb920：
    TDbStair::dwgInFields 0x3cba90：
      TDbEntity::dwgInFields（TEntityBase）
      v=readUInt8（≤4）
      v>3：s=readUInt8；+0x130=UInt16(0x42f190)；+0x138=Double；+0x150=UInt8(0x42f070)；
           +0x140=Double；+0x148=Double；+0x170=UInt32(0x42f2b0)；+0x178/+0x180/+0x188=Double；
           +0x198/+0x190=HardPointerId
      v≤3：+0x130=UInt16；+0x138=Double；+0x150=UInt8；[v≥2:+0x140,+0x148 Double]；
           [v≥3:+0x170 UInt32;+0x178/+0x180/+0x188 Double;+0x198/+0x190 HardPtr]
    v2=readUInt8（≤3）
    v2>2：s=readUInt8；+0x1a0,+0x1a8=Double；+0x1b0=Point3d；+0x1c8,+0x1d0=Double
    v2≤2：+0x1a0,+0x1a8=Double；+0x1b0=Point3d；+0x1c8=Double；[v2>1:+0x1d0 Double]
    filer status
"""
import json
import os
import sys
sys.path.insert(0, r"/Users/dorian/Documents/troe_projects2/tianz\tools\arx")
import sim_opening as S

ROOT = r"/Users/dorian/Documents/troe_projects2/tianz"


def t_db_stair(bits, refs, out):
    v = bits.u8()
    out["v"] = v
    assert v <= 4, v
    out["stair_130"] = bits.u16()
    out["stair_138"] = bits.f64()
    out["stair_150"] = bits.u8()
    if v >= 2:
        out["stair_140"] = bits.f64()
        out["stair_148"] = bits.f64()
    if v >= 3:
        out["stair_170"] = int(bits.raw(32), 2) if False else bits.i32() & 0xffffffff
        out["stair_178"] = bits.f64()
        out["stair_180"] = bits.f64()
        out["stair_188"] = bits.f64()
        out["stair_198"] = refs.next(0)
        out["stair_190"] = refs.next(0)


def t_db_linestair(bits, refs, out):
    v2 = bits.u8()
    out["ls_v"] = v2
    assert v2 <= 3, v2
    out["ls_1a0"] = bits.f64()
    out["ls_1a8"] = bits.f64()
    out["ls_1b0"] = bits.p3d()
    out["ls_1c8"] = bits.f64()
    if v2 > 1:
        out["ls_1d0"] = bits.f64()


def run_ac1027():
    import glob
    import recon_filer_main as R
    cls = "TCH_LINESTAIR"
    tot = 0
    ok = 0
    rows = []
    for p in sorted(glob.glob(os.path.join(ROOT, "out", "filer", "f*.json"))):
        d = json.load(open(p, encoding="utf-8"))
        for r in d["records"]:
            if r.get("class") != cls or r.get("decode") != "ok":
                continue
            bitstr = R.enc_fields(r["fields"])
            bits = S.Bits(b"", len(bitstr))
            bits.bits = bitstr
            # texts: minimal sequential; TEntityBase xdata map strings come from filer texts list
            texts_list = list(r.get("texts") or [])
            st = {"i": 0}

            class T:
                def next(self):
                    v = texts_list[st["i"]]
                    st["i"] += 1
                    return v
            refs = S.HandleRefs(r.get("references") or [])
            out = {"handle": r["handle"], "src": os.path.basename(p), "bits": len(bitstr)}
            try:
                S.t_entity_base(bits, T(), refs, out)
                t_db_stair(bits, refs, out)
                t_db_linestair(bits, refs, out)
                out["used"] = bits.pos
                out["exact"] = (bits.pos == len(bitstr))
            except Exception as e:
                out["error"] = repr(e)
                out["used"] = bits.pos
            tot += 1
            if out.get("exact"):
                ok += 1
            rows.append(out)
    print("AC1027 (filer-reconstructed) TCH_LINESTAIR exact fit: %d / %d" % (ok, tot))
    for x in rows:
        print("  ", x.get("handle"), x.get("src"), "bits", x["bits"], "v", x.get("v"), "v2", x.get("ls_v"),
              "used", x.get("used"), x.get("exact"), x.get("error", ""))
    if rows:
        print("   sample:", {k: (str(v)[:60]) for k, v in rows[0].items() if k not in ("handle", "src", "error")})
    return rows


def run_ac1018():
    import ac1018 as A
    import sim_sample09_1018 as B
    import sim_ac1018 as T
    d = os.path.join(ROOT, "out", "sample09_1018_body")
    man = json.load(open(os.path.join(d, "manifest.json"), encoding="utf-8"))
    recs = [r for r in man["records"] if r["class"] == "TCH_LINESTAIR"]
    ok = 0
    rows = []
    for r in recs:
        raw = open(os.path.join(d, r["files"]["main"]), "rb").read()
        br = A.BR(raw, 0)
        bits = B.M18(br, r["main_bits"])
        texts = B.TextAdapter(bits)
        refs = S.HandleRefs([])
        out = {"handle": r["handle"], "bits": r["main_bits"]}
        try:
            S.t_entity_base(bits, texts, refs, out)
            t_db_stair(bits, refs, out)
            t_db_linestair(bits, refs, out)
            bits._sync()
            out["used"] = bits.pos
            out["exact"] = (bits.pos == r["main_bits"])
        except Exception as e:
            out["error"] = repr(e)
            out["used"] = bits.pos
        if out.get("exact"):
            ok += 1
        rows.append(out)
        print("  1018", r["handle"], r["main_bits"], "v", out.get("v"), "v2", out.get("ls_v"),
              "used", out.get("used"), out.get("exact"), out.get("error", ""))
    print("AC1018 TCH_LINESTAIR exact fit: %d / %d" % (ok, len(recs)))
    if rows:
        print("   sample:", {k: (str(v)[:60]) for k, v in rows[0].items() if k not in ("handle", "error")})
    return rows


if __name__ == "__main__":
    which = sys.argv[1:] or ["ac1027", "ac1018"]
    res = {}
    if "ac1027" in which:
        res["ac1027"] = run_ac1027()
    if "ac1018" in which:
        res["ac1018"] = run_ac1018()
    if "--json" in sys.argv:
        json.dump(res, open(os.path.join(ROOT, "out", "arx", "TCH_LINESTAIR_decoded.json"), "w", encoding="utf-8"),
                  ensure_ascii=False, indent=1)
