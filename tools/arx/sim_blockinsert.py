# -*- coding: utf-8 -*-
"""TCH_BLOCK_INSERT（TDbBlockInsert，10 条 s01 body）模拟。

TDbBlockInsert::dwgInFields（vtable ??_7TDbBlockInsert@@6BAcDbBlockReference@@@ slot31 = 0x465be0）：
  1) AcDbEntity::dwgInFields（0x5f4e3c thunk → acdb24 AcDbEntity::dwgInFields 0x7de3c，
     R2000+ 不占主位流）+ AcDbBlockReference 的字段（格式见 acadrust read_insert，
     AC1027）：Point3d(3×BD) 插入点；BB data_flags；按 flags 读 scale（0: x=RD, y=DD(x), z=DD(x)；
     1: y=DD(1),z=DD(1)；2: x=RD 且 y=z=x；3: 全 1）；BD rotation；normal=3×BD；
     B has_attribs；R2004+ 若 has_attribs: BL owned_count；块 handle（handle 流）。
  2) v = readUInt8（≤4）
  3) u8 → +0x130
  4) v==1：0x465950 由 (this+0x138) 经 GetBlock2dFromBlock3d 推 2D 块 id（不占主位）；
     否则 readHardPointerId → +0x138（handle 流）
  5) 若 (u8>>2)&1 且 v==2：置位 +0x130 bit3（不占主位）
  6) v>3：TEntityBase::DwgInFields(this+0x18)（0x421340，同 sim_opening.t_entity_base）
  7) filer status
"""
import json
import os
import struct
import sys
sys.path.insert(0, r"/Users/dorian/Documents/troe_projects2/tianz\tools\arx")
import sim_opening as S

ROOT = r"/Users/dorian/Documents/troe_projects2/tianz\out\s01\body"


def dd(bits, default):
    """bit double with default (DD): 00=default, 01=4 bytes low, 10=6 bytes, 11=RD."""
    c = int(bits.raw(2), 2)
    if c == 0:
        return default
    arr = bytearray(struct.pack("<d", default))
    if c == 1:
        for i in range(4):
            arr[i] = int(bits.raw(8), 2)
    elif c == 2:
        arr[4] = int(bits.raw(8), 2)
        arr[5] = int(bits.raw(8), 2)
        for i in range(4):
            arr[i] = int(bits.raw(8), 2)
    else:
        for i in range(8):
            arr[i] = int(bits.raw(8), 2)
    return struct.unpack("<d", bytes(arr))[0]


def acdb_blockref(bits, out):
    out["insert_pt"] = bits.p3d()
    fl = int(bits.raw(2), 2)
    out["data_flags"] = fl
    if fl in (0, 2):
        x = bits.rd()
    else:
        x = 1.0
    if fl == 0:
        y = dd(bits, x)
        z = dd(bits, x)
    elif fl == 1:
        y = dd(bits, 1.0)
        z = dd(bits, 1.0)
    else:
        y = z = x
    out["scale"] = [x, y, z]
    out["rotation"] = bits.f64()
    out["normal"] = bits.p3d()
    ha = bits.bit()
    out["has_attribs"] = ha
    if ha:
        out["owned_count"] = bits.i32()


def t_db_block_insert(bits, texts, refs, out):
    acdb_blockref(bits, out)
    v = bits.u8()
    out["v"] = v
    if v > 4:
        raise ValueError("blockinsert v=%d > 4" % v)
    out["u130"] = bits.u8()
    if v == 1:
        out["blk2d"] = "derived (no bits)"
    else:
        out["hp138"] = refs.next(0)
    if v > 3:
        S.t_entity_base(bits, texts, refs, out)


def main():
    man = json.load(open(os.path.join(ROOT, "manifest.json"), encoding="utf-8"))
    fil = json.load(open(r"/Users/dorian/Documents/troe_projects2/tianz\out\s01\filer.json", encoding="utf-8"))
    refs_by_handle = {}
    for r in fil["records"]:
        refs_by_handle[int(r["handle"], 16)] = r.get("references") or []
    recs = [b for b in man["records"] if b.get("class") == "TCH_BLOCK_INSERT"]
    ok = 0
    results = []
    for b in recs:
        main_b = open(os.path.join(ROOT, b["files"]["main"]), "rb").read()
        text_b = open(os.path.join(ROOT, b["files"]["text"]), "rb").read()
        bits = S.Bits(main_b, b["main_bits"])
        texts = S.TextStream(text_b, b["text_bits"])
        refs = S.HandleRefs(refs_by_handle.get(int(b["handle"], 16)))
        out = {"handle": b["handle"], "main_bits": b["main_bits"]}
        try:
            t_db_block_insert(bits, texts, refs, out)
            out["used"] = bits.pos
            out["exact"] = (bits.pos == b["main_bits"])
            if out["exact"]:
                ok += 1
        except Exception as e:
            out["error"] = repr(e)
            out["pos"] = bits.pos
        results.append(out)
        print(b["handle"], b["main_bits"], "v", out.get("v"), "u130", out.get("u130"),
              "pt", [round(x, 2) for x in out.get("insert_pt", [])], "scale", [round(x, 3) for x in out.get("scale", [])],
              "rot", round(out.get("rotation", 0), 3), "eb_v", out.get("eb_v"), "fc", out.get("fields_count"),
              "used", out.get("used"), "/", out["main_bits"], out.get("exact"), out.get("error", ""))
    print("block_insert exact fit: %d / %d" % (ok, len(recs)))
    json.dump(results, open(r"/Users/dorian/Documents/troe_projects2/tianz\out\arx\TCH_BLOCK_INSERT_decoded.json", "w", encoding="utf-8"),
              ensure_ascii=False, indent=1)


if __name__ == "__main__":
    main()
