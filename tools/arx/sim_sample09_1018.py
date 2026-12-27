# -*- coding: utf-8 -*-
"""样本 09（AC1018）六类 exact-fit 模拟：在 out/sample09_1018_body 的切分流上跑
TEntityBase + 各类 ARX 读序，核对 main 位逐位用满。

* TCH_TEXT / TCH_MTEXT / TCH_DIMENSION2：复用 sim_ac1018 的 Body 版模拟。
* TCH_WALL / TCH_CURTAIN_WALL：用 M18 适配器把同一个 A.BR 包成 S.Bits 接口，
  交给 sim_wall.t_db_wall / sim_curtain.t_db_curtain；TV 字符串（+0x2c8）内联在 main 流。
* TCH_OPENING：sim_ac1018_open（body 目录版）。
"""
import json
import os
import sys
sys.path.insert(0, r"/Users/dorian/Documents/troe_projects2/tianz\tools\arx")
import ac1018 as A
import sim_opening as S
import sim_ac1018 as T
import sim_wall
import sim_curtain
import sim_ac1018_open as O

ROOT = r"/Users/dorian/Documents/troe_projects2/tianz"
BODY = os.path.join(ROOT, "out", "sample09_1018_body")


def read_tv(br):
    n = br.bit_short()
    if n <= 0:
        return ""
    rawb = bytes(br.byte() for _ in range(n))
    return rawb.decode("gbk", errors="replace").replace("\x00", "")


class M18:
    """A.BR(main) → S.Bits 接口（共享 reader；TV 串也从同一 reader 读）。"""
    def __init__(self, br, end):
        self.r = br
        self.r.n = end
        self.bits = ""
        self.pos = br.pos
        self.n = end

    def _sync(self):
        self.pos = self.r.pos

    def raw(self, n):
        v = self.r.bits(n)
        self._sync()
        return format(v, "0%db" % n)

    def bit(self):
        v = self.r.bit(); self._sync(); return v

    def u8(self, signed=False):
        v = self.r.byte(); self._sync(); return v

    def u16(self):
        v = self.r.bit_short(); self._sync(); return v

    def i16(self):
        v = self.r.bit_short(); self._sync(); return v

    def i32(self):
        v = self.r.bit_long(); self._sync(); return v

    def f64(self):
        v = self.r.bit_double(); self._sync(); return v

    def rd(self):
        v = self.r.raw_double(); self._sync(); return v

    def p2d(self):
        v = [self.r.raw_double(), self.r.raw_double()]; self._sync(); return v

    def p3d(self):
        v = [self.r.bit_double(), self.r.bit_double(), self.r.bit_double()]; self._sync(); return v

    def tv(self):
        v = read_tv(self.r); self._sync(); return v


class TextAdapter:
    def __init__(self, bits):
        self.bits = bits
        self.list = []

    def next(self):
        s = self.bits.tv()
        self.list.append(s)
        return s


def main():
    man = json.load(open(os.path.join(BODY, "manifest.json"), encoding="utf-8"))
    byc = {}
    for r in man["records"]:
        byc.setdefault(r["class"], []).append(r)
    print({k: len(v) for k, v in byc.items()})

    for cls in ("TCH_TEXT", "TCH_MTEXT", "TCH_DIMENSION2"):
        recs = byc.get(cls, [])
        ok = 0
        fails = {}
        samples = []
        for r in recs:
            raw = open(os.path.join(BODY, r["files"]["main"]), "rb").read()
            b = T.Body(raw, 0, r["main_bits"])
            b.h = A.BR(b"\x00" * 32, 0)  # split bodies: handle refs live in .handles.bin, not in main bytes
            out = {"handle": r["handle"]}
            try:
                T.t_entity_base(b, out)
                if cls == "TCH_TEXT":
                    T.t_db_text(b, out)
                elif cls == "TCH_MTEXT":
                    T.t_db_text(b, out)
                    T.t_db_mtext(b, out)
                else:
                    T.t_db_dimension2(b, out)
                if b.m.pos == r["main_bits"]:
                    ok += 1
                samples.append(out)
            except Exception as e:
                fails[repr(e)] = fails.get(repr(e), 0) + 1
        print("%s: %d/%d exact, fails %s" % (cls, ok, len(recs), list(fails.items())[:3]))
        if samples:
            s0 = samples[0]
            print("   sample:", {k: (str(v)[:70]) for k, v in s0.items() if k in (
                "eb_v", "eb_d1", "eb_flag", "fields_count", "text_v", "text_str", "text_pt", "text_d1",
                "text_u1", "text_u2", "mt_v", "mt_d170", "mt_d178", "dim_v", "pt_130", "d_148", "d_150", "flags_1f8")})

    for cls in ("TCH_WALL", "TCH_CURTAIN_WALL"):
        recs = byc.get(cls, [])
        ok = 0
        fails = {}
        out0 = None
        for r in recs:
            raw = open(os.path.join(BODY, r["files"]["main"]), "rb").read()
            br = A.BR(raw, 0)
            bits = M18(br, r["main_bits"])
            texts = TextAdapter(bits)
            refs = S.HandleRefs([])
            out = {"handle": r["handle"], "main_bits": r["main_bits"]}
            try:
                S.t_entity_base(bits, texts, refs, out)
                if cls == "TCH_WALL":
                    sim_wall.t_db_wall(bits, texts, refs, out)
                else:
                    sim_curtain.t_db_curtain(bits, texts, refs, out)
                bits._sync()
                if bits.pos == r["main_bits"]:
                    ok += 1
                if out0 is None:
                    out0 = out
            except Exception as e:
                fails[repr(e)[:70]] = fails.get(repr(e)[:70], 0) + 1
        print("%s: %d/%d exact, fails %s" % (cls, ok, len(recs), list(fails.items())[:3]))
        if out0:
            print("   sample:", {k: (str(v)[:50]) for k, v in out0.items() if k in (
                "v", "u17c", "enum178", "d188", "d1a8", "d2d0", "s2c8", "cw_v", "cw_450", "cw_n3d0", "cw_n410")})

    O.run("out/sample09_1018_body")


if __name__ == "__main__":
    main()


