# -*- coding: utf-8 -*-
"""Resolve TDb* vtables in tch_kernal.arx and emit dwgInFields/dwgOutFields/dwgIn/dwgOut per class.

Slot indices come from acdb24.dll: AcDbObject/AcDbEntity vtable slot 31 = dwgInFields,
32 = dwgOutFields, 33 = dwgIn, 34 = dwgOut (verified against exported symbols of acdb24).
"""
import sys, os, re, struct, json
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from arxlib import Arx

a = Arx()
exp = []
for rva, nm, ordi in a.exports:
    if nm and nm.startswith("??_7") and ("AcDbEntity@@@" in nm or "AcDbCurve@@@" in nm or "AcDbObject@@@" in nm):
        m = re.match(r"\?\?_7([A-Za-z0-9_]+)@@", nm)
        if m:
            exp.append((m.group(1), nm, rva))

rows = []
byclass = {}
for cls, sym, vt in exp:
    slots = a.qwords(vt + 31 * 8, 4)
    addrs = [q - a.base for q in slots]
    d = byclass.setdefault(cls, {"class": cls, "vtable": sym, "vtable_rva": vt})
    d["dwgInFields"], d["dwgOutFields"], d["dwgIn"], d["dwgOut"] = addrs

out = r"/Users/dorian/Documents/troe_projects2/tianz\out\arx\classes.tsv"
with open(out, "w", encoding="utf-8") as f:
    f.write("class\tvtable_rva\tdwgInFields\tdwgOutFields\tdwgIn\tdwgOut\tvtable\n")
    for cls in sorted(byclass):
        d = byclass[cls]
        f.write("%s\t%#x\t%#x\t%#x\t%#x\t%#x\t%s\n" % (cls, d["vtable_rva"], d["dwgInFields"], d["dwgOutFields"], d["dwgIn"], d["dwgOut"], d["vtable"]))
print("classes:", len(byclass), "->", out)
for d in byclass.values():
    print("  %-28s in=%#8x out=%#8x" % (d["class"], d["dwgInFields"], d["dwgOutFields"]))
