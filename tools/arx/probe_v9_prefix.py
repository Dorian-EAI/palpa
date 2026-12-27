# -*- coding: utf-8 -*-
"""Probe the common v9 TEntityBase prefix across all classes in a body dir.

usage: python tools/arx/probe_v9_prefix.py <body_dir> [manifest_name]
"""
import json
import os
import sys

sys.path.insert(0, r"/Users/dorian/Documents/troe_projects2/tianz\tools\arx")
from sim_space_v9 import Bits, Texts, _dec_text


def probe_prefix(mb, mn, tb, tn):
    b = Bits(mb, mn)
    t = Texts(tb, tn)
    o = {}
    o["eb_v"] = b.u8()
    o["eb_s"] = b.u8()
    s = o["eb_s"]

    def vs():
        raw = t.next()
        d = _dec_text(raw)
        return raw, d

    def dbl():
        if s >= 16:
            raw, d = vs()
            return float(d if d is not None else raw)
        return b.f64()

    def u8v():
        if s >= 16:
            raw, d = vs()
            return int(d if d is not None else raw)
        return b.u8()

    o["eb_d1"] = dbl()
    o["eb_d2"] = dbl()
    o["eb_flag"] = u8v()
    if isinstance(o["eb_flag"], int):
        if o["eb_flag"] & 1:
            o["eb_list1_n"] = (u8v() - 5) & 0xff
        if o["eb_flag"] & 2:
            o["eb_list2_n"] = (u8v() - 3) & 0xff
    o["fields_count"] = b.i32()
    fields = []
    for _ in range(max(0, o["fields_count"])):
        name = t.next()
        tag = b.i16()
        fields.append((name, tag))
        # skip value conservatively: unknown tags stop here
        raise SystemExit("field tag %#x name %r needs skipping" % (tag, name))
    o["fields"] = fields
    return o, b, t


def main():
    body_dir = sys.argv[1]
    man_name = sys.argv[2] if len(sys.argv) > 2 else "manifest_all.json"
    man = json.load(open(os.path.join(body_dir, man_name), encoding="utf-8-sig"))
    by = {}
    for r in man["records"]:
        by.setdefault(r["class"], []).append(r)
    for cls, recs in by.items():
        r = recs[0]
        mb = open(os.path.join(body_dir, r["files"]["main"]), "rb").read()
        tb = open(os.path.join(body_dir, r["files"]["text"]), "rb").read()
        print("==", cls, "records", len(recs), "mainbits", r["main_bits"], "textbits", r["text_bits"],
              "kind", r["kind"])
        print("   main head:", mb[:16].hex())
        try:
            o, b, t = probe_prefix(mb, r["main_bits"], tb, r["text_bits"])
            print("   prefix:", {k: v for k, v in o.items() if k != "fields"},
                  "fields", o["fields"], "bitpos", b.pos, "/", b.n, "tpos", t.pos, "/", t.n, "tcnt", t.count)
            # next few raw bytes after prefix
            rest = b.bits[b.pos:b.pos + 64]
            print("   next bits:", rest[:32], "...")
            nxt = t.next()
            print("   next text:", repr(nxt[:60]))
        except Exception as e:  # noqa: BLE001
            print("   ERR", repr(e))
        # first text strings of the record
        tt = Texts(tb, r["text_bits"])
        strs = []
        try:
            for _ in range(6):
                strs.append(tt.next())
        except Exception:  # noqa: BLE001
            pass
        print("   text head:", [repr(x[:40]) for x in strs])


if __name__ == "__main__":
    main()
