# -*- coding: utf-8 -*-
"""把 out/sample09/payloads 的 AC1018 raw payload 按 ac1018.parse_layout 切成
out/sample09_1018_body/<class>/<handle>.main.bin / .handles.bin（text 空），
格式与 `palpa body` 输出一致，供 `palpa verify --version 1018` 使用。

main 位流 = raw[body_start .. main_size_bits)，handles 位流 = raw[handle_body_start .. 末尾)。
"""
import json
import os
import sys
sys.path.insert(0, r"/Users/dorian/Documents/troe_projects2/tianz\tools\arx")
import ac1018 as A

ROOT = r"/Users/dorian/Documents/troe_projects2/tianz"
SRC = os.path.join(ROOT, "out", "sample09", "payloads")
DST = os.path.join(ROOT, "out", "sample09_1018_body")


def bit_slice(raw, start, length):
    out = bytearray((length + 7) // 8)
    for i in range(length):
        src = start + i
        if (raw[src // 8] >> (7 - (src % 8))) & 1:
            out[i // 8] |= 0x80 >> (i % 8)
    return bytes(out)


def main():
    man = json.load(open(os.path.join(SRC, "manifest.json"), encoding="utf-8"))
    recs = []
    bad = []
    for x in man["files"]:
        raw = open(os.path.join(ROOT, x["file"]), "rb").read()
        try:
            bs, hs, tot, info, main_r, hand_r = A.parse_layout(raw)
        except Exception as e:
            bad.append((x["class"], x["handle"], repr(e)))
            continue
        cls = x["class"]
        d = os.path.join(DST, cls)
        os.makedirs(d, exist_ok=True)
        stem = x["handle"][2:] if x["handle"].lower().startswith("0x") else x["handle"]
        main_bits = hs - bs
        main_bin = bit_slice(raw, bs, main_bits)
        hand_bits = tot - hand_r.pos
        hand_bin = bit_slice(raw, hand_r.pos, hand_bits)
        open(os.path.join(d, stem + ".main.bin"), "wb").write(main_bin)
        open(os.path.join(d, stem + ".handles.bin"), "wb").write(hand_bin)
        open(os.path.join(d, stem + ".text.bin"), "wb").write(b"")
        recs.append({
            "class": cls, "kind": x.get("kind"), "handle": x["handle"],
            "body_start_bit": bs, "main_bits": main_bits, "text_bits": 0,
            "files": {"main": "%s/%s.main.bin" % (cls, stem), "text": "%s/%s.text.bin" % (cls, stem),
                      "handles": "%s/%s.handles.bin" % (cls, stem)},
            "layer_handle": info.get("layer"), "line_weight": info.get("line_weight"),
        })
    json.dump({"out_dir": DST, "records": recs}, open(os.path.join(DST, "manifest.json"), "w", encoding="utf-8"),
              ensure_ascii=False, indent=1)
    print("split %d records to %s, %d bad" % (len(recs), DST, len(bad)))
    for b in bad[:8]:
        print("  BAD", b)
    import collections
    print(dict(collections.Counter(r["class"] for r in recs)))


if __name__ == "__main__":
    main()
