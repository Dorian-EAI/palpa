# -*- coding: utf-8 -*-
"""从 out/filer/<sample>.json 的取值流重建 main.bin（R2007+ 主位流），供无原始 DWG 的
样本（如 f3 的 TCH_MTEXT）做 schema 校验 / `palpa verify`。

filer.json 的 fields 是 acadrust filer_record 的规范化 token（bit / long / double），
只有能逐位重编码回源字节的记录才会被写出，所以按下面规则编码即可还原主位流：
  bit    → 1 位
  long   → 0: 10 ; 1..255: 01 + u8 ; else 00 + i32 LE
  double → 0.0: 10 ; 1.0: 01 ; else 00 + f64 LE
只有主位流被重建；text / handle 流不在 main.bin 里（schema 里对应字段不占主位）。
"""
import json
import os
import struct
import sys

ROOT = r"/Users/dorian/Documents/troe_projects2/tianz"


def enc_fields(fields):
    b = []
    for f in fields:
        k = f["k"]
        v = f["v"]
        if k == "bit":
            b.append("1" if v else "0")
        elif k == "long":
            if v == 0:
                b.append("10")
            elif 0 <= v <= 255:
                b.append("01" + format(v, "08b"))
            else:
                raw = struct.pack("<i", v)
                b.append("00" + "".join(format(x, "08b") for x in raw))
        elif k == "double":
            if v == 0.0:
                b.append("10")
            elif v == 1.0:
                b.append("01")
            else:
                raw = struct.pack("<d", v)
                b.append("00" + "".join(format(x, "08b") for x in raw))
        else:
            raise ValueError("unknown token kind %r" % k)
    return "".join(b)


def bits_to_bytes(b):
    if len(b) % 8:
        b += "0" * (8 - len(b) % 8)
    return bytes(int(b[i:i + 8], 2) for i in range(0, len(b), 8))


def main():
    if len(sys.argv) < 4:
        print("usage: python tools/arx/recon_filer_main.py <filer.json> <CLASS> <out_dir>")
        return
    src, cls, out_dir = sys.argv[1], sys.argv[2], sys.argv[3]
    d = json.load(open(src, encoding="utf-8"))
    cdir = os.path.join(out_dir, cls)
    os.makedirs(cdir, exist_ok=True)
    recs = []
    for r in d["records"]:
        if r.get("class") != cls or r.get("decode") != "ok":
            continue
        bits = enc_fields(r["fields"])
        handle = r["handle"]
        stem = handle[2:] if handle.lower().startswith("0x") else handle
        with open(os.path.join(cdir, stem + ".main.bin"), "wb") as f:
            f.write(bits_to_bytes(bits))
        recs.append({
            "class": cls, "handle": handle, "main_bits": len(bits),
            "files": {"main": "%s/%s.main.bin" % (cls, stem)},
            "source": "reconstructed from %s fields (filer tokenizer, canonical re-encoding)" % os.path.basename(src),
            "texts": r.get("texts"), "references": r.get("references"),
        })
    with open(os.path.join(out_dir, "manifest.json"), "w", encoding="utf-8") as f:
        json.dump({"out_dir": out_dir, "records": recs}, f, ensure_ascii=False, indent=1)
    print("wrote %d %s bodies to %s" % (len(recs), cls, cdir))


if __name__ == "__main__":
    main()
