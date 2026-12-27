# -*- coding: utf-8 -*-
"""Simulate the ARX field-read order of TEntityBase::DwgInFields + TDbText::dwgInFields
on the TCH_TEXT class bodies (main stream only + text stream), for AC1027 sample 01.

Derived from tch_kernal.arx (T20V8 sys24x64):
  TDbText::dwgInFields          @ 0x32bbf0
  TEntityBase::DwgInFields      @ 0x421340   (legacy v<=8 branch @ 0x42154f)
  TEntityFields::DwgIn         @ 0x418160
  TDbXDataMap::Read            @ 0x41f0c0
Filer slot map: see tools/arx/README / docs/ARX-REPORT.md.
"""
import json, os, struct, sys

ROOT = r"/Users/dorian/Documents/troe_projects2/tianz\out\s01\body"

class Bits:
    def __init__(self, data, nbits):
        self.bits = "".join(format(x, "08b") for x in data)[:nbits]
        self.pos = 0
        self.n = nbits
    def raw(self, n):
        s = self.bits[self.pos:self.pos + n]
        if len(s) < n:
            raise EOFError("need %d bits at %d" % (n, self.pos))
        self.pos += n
        return s
    def bit(self):
        return self.raw(1) == "1"
    def u8(self):
        return int(self.raw(8), 2)
    def i16(self):  # BS
        c = int(self.raw(2), 2)
        if c == 0: return int.from_bytes(int(self.raw(16), 2).to_bytes(2, "big"), "little", signed=True)
        if c == 1: return int(self.raw(8), 2)
        if c == 2: return 0
        return 256
    def i32(self):  # BL
        c = int(self.raw(2), 2)
        if c == 0: return int.from_bytes(int(self.raw(32), 2).to_bytes(4, "big"), "little", signed=True)
        if c == 1: return int(self.raw(8), 2)
        if c == 2: return 0
        return 256
    def f64(self):  # BD
        c = int(self.raw(2), 2)
        if c == 0:
            b = int(self.raw(64), 2)
            # stream stores the 8 bytes little-endian, each byte MSB-first
            raw = bytes(int(format(b, "064b")[8*i:8*i+8], 2) for i in range(8))
            return struct.unpack("<d", raw)[0]
        if c == 1: return 1.0
        if c == 2: return 0.0
        raise ValueError("bad BD code 3")
    def p3d(self):
        return [self.f64(), self.f64(), self.f64()]

def entity_fields_map(bits, texts, out):
    count = bits.i32()
    out["fields_count"] = count
    items = []
    for _ in range(count):
        name = texts["next"]()
        tag = bits.i16()
        val = read_tag_value(bits, texts, tag, out)
        items.append({"name": name, "tag": tag, "value": val})
    out["fields"] = items

def read_tag_value(bits, texts, tag, out):
    if tag == 0: return bits.bit()
    if tag in (1, 2): return bits.u8()
    if tag == 3: return bits.u8()
    if tag == 4: return bits.i16()
    if tag == 5: return bits.i16()
    if tag == 6: return bits.i32()
    if tag == 7: return bits.i32()
    if tag == 0x65: return texts["next"]()
    if tag == 0xc8: return bits.f64()
    if tag == 0xc9: return [bits.f64(), bits.f64()]
    if tag == 0xca: return bits.p3d()
    if tag == 0xcb: return [bits.f64(), bits.f64()]
    if tag == 0xcc: return bits.p3d()
    if tag == 0xcd: return bits.p3d()
    raise NotImplementedError("tag %#x" % tag)

def xdata_map(bits, texts, out):
    # Read: skip strings until BEGIN; then (key=string; if key==END stop; type=i32; value)
    skipped = []
    while True:
        s = texts["next"]()
        if s == "TDBXDATAMAP_BLOCK_BEGIN_":
            break
        skipped.append(s)
    out["xdata_skipped_strings"] = skipped
    entries = []
    while True:
        key = texts["next"]()
        if key == "TDBXDATAMAP_BLOCK_END_":
            break
        typ = bits.i32()
        if typ == 3: val = bits.i32()
        elif typ == 5: val = bits.f64()
        elif typ == 8: val = texts["next"]()
        elif typ == 0x13: val = bits.p3d()
        elif typ == 0x15: val = "handle(p3d-like)"
        else: raise NotImplementedError("xdata type %#x" % typ)
        entries.append({"key": key, "type": typ, "value": val})
    out["xdata"] = entries

def t_entity_base(bits, texts, out):
    v = bits.u8()
    out["eb_version"] = v
    assert v <= 9
    if v == 9:
        raise NotImplementedError("v==9 path not modeled")
    if v > 1: out["eb_d1"] = bits.f64()
    if v > 2: out["eb_d2"] = bits.f64()
    if v > 3:
        flag = bits.u8()
        out["eb_flag"] = flag
        if flag & 1:
            n = bits.u8()
            if v > 6: n = (n + 0xfb) & 0xff
            out["eb_list1"] = n
        if flag & 2:
            n = bits.u8()
            if v > 6: n = (n + 0xfd) & 0xff
            out["eb_list2"] = n
    if v > 4:
        entity_fields_map(bits, texts, out)
    if v > 5:
        xdata_map(bits, texts, out)
    if v > 7:
        out["eb_trailing_string"] = texts["next"]()

def t_db_text(bits, texts, out):
    v = bits.u8()
    out["text_version"] = v
    assert v <= 3, v
    if v >= 3:
        s = bits.u8()
        out["text_subversion"] = s
        out["text_style_id"] = "handle"
        out["text_str"] = texts["next"]()
        out["text_pt"] = bits.p3d()
        out["text_d1"] = bits.f64()
        out["text_d2"] = bits.f64()
        out["text_u1"] = bits.u8()
        out["text_u2"] = bits.u8()
    else:
        out["text_style_id"] = "handle"
        out["text_str"] = texts["next"]()
        out["text_pt"] = bits.p3d()
        out["text_d1"] = bits.f64()
        out["text_d2"] = bits.f64()
        out["text_u1"] = bits.u8()
        if v > 1:
            out["text_u2"] = bits.u8()

def main():
    man = json.load(open(os.path.join(ROOT, "manifest.json"), encoding="utf-8"))
    recs = [b for b in man["records"] if b.get("class") == "TCH_TEXT"]
    results = []
    ok = 0
    for b in recs:
        main = open(os.path.join(ROOT, b["files"]["main"]), "rb").read()
        text = open(os.path.join(ROOT, b["files"]["text"]), "rb").read()
        bits = Bits(main, b["main_bits"])
        tbits = Bits(text, b["text_bits"])
        # text stream: R2007+ strings are length-prefixed (BS char count, UTF-16LE) -- use acadrust-style
        tstate = {"pos": tbits}
        def next_str():
            p = tstate["pos"]
            c = int(p.raw(2), 2)
            if c == 0: n = int.from_bytes(int(p.raw(16), 2).to_bytes(2, "big"), "little")
            elif c == 1: n = int(p.raw(8), 2)
            elif c == 2: n = 0
            else: n = 256
            raw = bytes(int(p.raw(8), 2) for _ in range(2 * n))
            return raw.decode("utf-16-le", errors="replace")
        texts = {"next": next_str}
        out = {"handle": b["handle"]}
        try:
            t_entity_base(bits, texts, out)
            t_db_text(bits, texts, out)
            out["bits_used"] = bits.pos
            out["bits_total"] = b["main_bits"]
            out["exact_fit"] = (bits.pos == b["main_bits"])
            out["text_cursor"] = tbits.pos
            if out["exact_fit"]:
                ok += 1
        except Exception as e:
            out["error"] = repr(e)
        results.append(out)
    print("exact fit: %d / %d" % (ok, len(recs)))
    for r in results[:6]:
        print("  ", r["handle"], r.get("text_str"), r.get("text_pt"), r.get("text_d1"), r.get("text_d2"),
              r.get("text_u1"), r.get("text_u2"), "v", r.get("text_version"), "eb", r.get("eb_version"),
              "d1", r.get("eb_d1"), "d2", r.get("eb_d2"), "flag", r.get("eb_flag"), "fc", r.get("fields_count"),
              "xd", len(r.get("xdata", [])), "used", r.get("bits_used"), "/", r.get("bits_total"), r.get("error", ""))
    outpath = r"/Users/dorian/Documents/troe_projects2/tianz\out\arx\TCH_TEXT_decoded.json"
    json.dump(results, open(outpath, "w", encoding="utf-8"), ensure_ascii=False, indent=1)
    print("wrote", outpath)

if __name__ == "__main__":
    main()
