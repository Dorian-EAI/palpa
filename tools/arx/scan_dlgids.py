# -*- coding: utf-8 -*-
"""Scan T20V8 ARX modules for the edit-room dialog control IDs / captions.

usage: python tools/arx/scan_dlgids.py
Looks for:
  * UTF-16LE caption "显示房间名称" / "显示房间编号" / "按一半面积计算"
  * 32-bit immediates 0x1532 (5426), 0x1533 (5427), 0x14FA (5370)
"""
import glob
import os
import struct
import sys

DIRS = [r"A:\Tangent\TArchT20V8\sys24x64", r"/Users/dorian/Documents/troe_projects2/tianz\out\arx\sys24x64"]

CAPS = ["显示房间名称", "显示房间编号", "按一半面积计算", "标注面积", "面积单位", "屏蔽掉背景", "显示轮廓线"]
IDS = {5426: "显示房间名称", 5427: "显示房间编号", 5166: "标注面积", 5169: "面积单位",
       5066: "屏蔽掉背景", 5098: "封三维地面", 5373: "显示轮廓线", 5374: "按一半面积计算",
       5429: "显示填充", 5370: "类型combo", 1066: "板厚", 1067: "粉刷层厚"}


def main():
    for d in DIRS:
        for path in sorted(glob.glob(os.path.join(d, "*.arx"))):
            data = open(path, "rb").read()
            hits = []
            for cap in CAPS:
                pat = cap.encode("utf-16-le")
                i = data.find(pat)
                if i >= 0:
                    hits.append("cap %r @%#x" % (cap, i))
            for cid in (0x1532, 0x1533):
                pat = struct.pack("<I", cid)
                cnt = data.count(pat)
                if cnt:
                    hits.append("imm %#x x%d" % (cid, cnt))
            if hits:
                print(os.path.basename(path), "|", "; ".join(hits))


if __name__ == "__main__":
    main()
