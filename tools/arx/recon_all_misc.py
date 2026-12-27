# -*- coding: utf-8 -*-
"""Rebuild main-bit bodies for the misc AC1027 classes from out/filer/f*.json.

Writes out/misc_1027_body/<CLASS>/<handle>.main.bin + manifest.json so the
`palpa verify` / schema_check roundtrip can run on classes whose source DWGs
are not on this machine (filer token streams are the only surviving evidence).
"""
import glob
import json
import os
import sys

sys.path.insert(0, r"/Users/dorian/Documents/troe_projects2/tianz\tools\arx")
import recon_filer_main as R

ROOT = r"/Users/dorian/Documents/troe_projects2/tianz"
CLASSES = [
    "TCH_SLAB", "TCH_HANDRAIL", "TCH_DRAWINGNAME", "TCH_ERRORMSG", "TCH_RECTSTAIR",
    "TCH_SPACE", "TCH_ARROW", "TCH_ELEVATION", "TCH_DBCONFIG",
]


def main():
    out_dir = os.path.join(ROOT, "out", "misc_1027_body")
    os.makedirs(out_dir, exist_ok=True)
    records = []
    for p in sorted(glob.glob(os.path.join(ROOT, "out", "filer", "f*.json"))):
        d = json.load(open(p, encoding="utf-8"))
        for r in d["records"]:
            cls = r.get("class")
            if cls not in CLASSES or r.get("decode") != "ok":
                continue
            bits = R.enc_fields(r["fields"])
            handle = r["handle"]
            stem = handle[2:] if handle.lower().startswith("0x") else handle
            cdir = os.path.join(out_dir, cls)
            os.makedirs(cdir, exist_ok=True)
            fn = "%s.main.bin" % stem
            with open(os.path.join(cdir, fn), "wb") as f:
                f.write(R.bits_to_bytes(bits))
            records.append({
                "class": cls, "handle": handle, "main_bits": len(bits),
                "files": {"main": "%s/%s" % (cls, fn)},
                "source": "out/filer/%s" % os.path.basename(p),
            })
    with open(os.path.join(out_dir, "manifest.json"), "w", encoding="utf-8") as f:
        json.dump({"out_dir": "out/misc_1027_body", "records": records}, f, ensure_ascii=False, indent=1)
    print("wrote %d records to %s" % (len(records), out_dir))


if __name__ == "__main__":
    main()
