# -*- coding: utf-8 -*-
"""对每个 body 目录的 TCH_WALL / TCH_COLUMN 跑模拟，统计 exact fit。"""
import json, os, sys
sys.path.insert(0, r"/Users/dorian/Documents/troe_projects2/tianz\tools\arx")
import sim_opening as S
import sim_wall as W

DIRS = ["out/s01/body", "out/body_f1", "out/body_f2", "out/body_f3", "out/body_f4", "out/body_f6"]
ROOT = r"/Users/dorian/Documents/troe_projects2/tianz"

def run(d, cls, fn):
    mp = os.path.join(ROOT, d, "manifest.json")
    if not os.path.exists(mp): return
    man = json.load(open(mp, encoding="utf-8"))
    recs = [b for b in man.get("records", []) if b.get("class") == cls and b.get("files")]
    ok = 0; fails = {}; vs = {}
    for b in recs:
        main_b = open(os.path.join(ROOT, d, b["files"]["main"]), "rb").read()
        text_b = open(os.path.join(ROOT, d, b["files"]["text"]), "rb").read()
        bits = S.Bits(main_b, b["main_bits"]); texts = S.TextStream(text_b, b["text_bits"]); refs = S.HandleRefs(None)
        out = {"handle": b["handle"]}
        try:
            S.t_entity_base(bits, texts, refs, out)
            fn(bits, texts, refs, out)
            vs[out.get("v")] = vs.get(out.get("v"), 0) + 1
            if bits.pos == b["main_bits"]: ok += 1
            else: fails["diff %+d" % (bits.pos - b["main_bits"])] = fails.get("diff %+d" % (bits.pos - b["main_bits"]), 0) + 1
        except Exception as e:
            key = repr(e)[:50]; fails[key] = fails.get(key, 0) + 1
    print("== %s %s: %d, exact %d, v %s, fails %s" % (d, cls, len(recs), ok, vs, dict(list(fails.items())[:3])))

if __name__ == "__main__":
    for d in DIRS:
        run(d, "TCH_WALL", W.t_db_wall)
