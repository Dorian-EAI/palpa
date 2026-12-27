# -*- coding: utf-8 -*-
"""按主位流（main.bin）记录每一类模拟器的读取序列，便于转写 palpa schema TOML。"""
import json, os, sys
sys.path.insert(0, r"/Users/dorian/Documents/troe_projects2/tianz\tools\arx")
import sim_opening as S
import sim_text as ST


class LoggedBits(S.Bits):
    def __init__(self, data, nbits):
        super().__init__(data, nbits)
        self.log = []

    def raw(self, n):
        p = self.pos
        s = super().raw(n)
        self.log.append(("raw", p, n, s))
        return s

    def bit(self):
        p = self.pos
        v = super().bit()
        self.log.append(("bit", p, self.pos - p, v))
        return v

    def u8(self, signed=False):
        p = self.pos
        v = super().u8(signed)
        self.log.append(("u8", p, self.pos - p, v))
        return v

    def i16(self):
        p = self.pos
        v = super().i16()
        self.log.append(("bs", p, self.pos - p, v))
        return v

    def u16(self):
        p = self.pos
        v = super().u16()
        self.log.append(("bs", p, self.pos - p, v))
        return v

    def i32(self):
        p = self.pos
        v = super().i32()
        self.log.append(("bl", p, self.pos - p, v))
        return v

    def f64(self):
        p = self.pos
        v = super().f64()
        self.log.append(("bd", p, self.pos - p, v))
        return v

    def rd(self):
        p = self.pos
        v = super().rd()
        self.log.append(("rd", p, self.pos - p, v))
        return v


def drop_raw(log):
    """保留未被语义条目覆盖的 raw 条目（如 readBytes blob）。"""
    sem = [(p, p + n) for (k, p, n, v) in log if k != "raw"]
    out = []
    for e in log:
        k, p, n, v = e
        if k == "raw" and any(a <= p and p + n <= b for a, b in sem):
            continue
        out.append(e)
    return out


def trace(name, fn):
    man = json.load(open(os.path.join(S.ROOT, "manifest.json"), encoding="utf-8"))
    fil = json.load(open(r"/Users/dorian/Documents/troe_projects2/tianz\out\s01\filer.json", encoding="utf-8"))
    refs_by_handle = {}
    for r in fil["records"]:
        refs_by_handle[int(r["handle"], 16)] = r.get("references") or []
    recs = [b for b in man["records"] if b.get("class") == name]
    print("=" * 20, name, len(recs))
    for b in recs[:3]:
        main_b = open(os.path.join(S.ROOT, b["files"]["main"]), "rb").read()
        text_b = open(os.path.join(S.ROOT, b["files"]["text"]), "rb").read()
        bits = LoggedBits(main_b, b["main_bits"])
        texts = S.TextStream(text_b, b["text_bits"])
        refs = S.HandleRefs(refs_by_handle.get(int(b["handle"], 16)))
        out = {}
        S.t_entity_base(bits, texts, refs, out)
        fn(bits, texts, refs, out)
        log = drop_raw(bits.log)
        print(b["handle"], "bits", b["main_bits"], "used", bits.pos)
        for k, p, n, v in log:
            vs = repr(v)
            if len(vs) > 50:
                vs = vs[:50] + "..."
            print("   %4d +%-3d %-3s %s" % (p, n, k, vs))
        print("   out keys:", {k: (str(v)[:60]) for k, v in out.items() if k in (
            "eb_v", "eb_d1", "eb_d2", "eb_flag", "fields_count", "xdata", "v", "s", "text_version")})


def main():
    which = sys.argv[1] if len(sys.argv) > 1 else "all"
    import sim_wall, sim_column, sim_curtain, sim_dim
    if which in ("all", "wall"):
        trace("TCH_WALL", sim_wall.t_db_wall)
    if which in ("all", "column"):
        trace("TCH_COLUMN", sim_column.t_db_column)
    if which in ("all", "curtain"):
        trace("TCH_CURTAIN_WALL", sim_curtain.t_db_curtain)
    if which in ("all", "dim"):
        trace("TCH_DIMENSION2", sim_dim.t_db_dimension2)
    if which in ("all", "opening"):
        trace("TCH_OPENING", S.t_db_opening)


if __name__ == "__main__":
    main()
