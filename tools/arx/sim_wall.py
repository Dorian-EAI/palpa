# -*- coding: utf-8 -*-
"""TDbWall::dwgInFields (0x186480) 的 v=10 路径 exact-fit 模拟（AC1027，TCH_WALL）。

v=10 分支（0x186ec2 起）：
  readBytes(0x1e8, 0x55) 读 85 字节 blob → 原地反混淆（rol4 ^ b0，最后字节半字节交换）
  → 解出 +0x150/+0x158/+0x160（3 doubles）、+0x138/+0x140/+0x148（3 doubles）、
        blob[0x31] 8B temp、+0x180 dword、+0x1a0/+0x198/+0x190 三个 double；
  校验 blob+0x55 处 dword - [this+0x180] == 0xf（见报告说明）
  然后 0x1873fc 尾段：6×SoftPointerId、u8(+0x17c)、[+0x180]&0x10 特殊、u16 句柄表(+0x2d8)、
  u8 枚举(+0x178)、u8 句柄表(+0x318)、v>2 double(+0x188)、v>3 4 doubles、v>4 4 HardPtr+2 SoftPtr、
  v>5 u8 句柄表(+0x210)+bool(+0x2c0)+String(+0x2c8)+double(+0x2d0)、
  v>8 2 SoftPtr + u8 句柄表(+0x390 容器)
"""
import json, os, struct, sys
sys.path.insert(0, r"/Users/dorian/Documents/troe_projects2/tianz\tools\arx")
import sim_opening as S

def rol4(x):
    return ((x << 4) | (x >> 4)) & 0xff

def deobf(blob, n=0x59):
    b = bytearray(blob) + bytearray(max(0, n - len(blob)))
    r8 = 3
    while True:
        for i in range(r8 - 2, r8 + 0x13):
            b[i] = rol4(b[i]) ^ b[0]
        i = r8 + 0x13
        v = b[i]
        b[i] = (((v & 0x0f) << 4) | ((v & 0xf0) >> 4)) ^ b[0]
        r8 += 0x16
        if not (r8 - 2 < 0x59):
            break
    return bytes(b)

def t_db_wall(bits, texts, refs, out, trace=False):
    v = bits.u8()
    out["v"] = v
    if v != 10:
        raise NotImplementedError("TDbWall v=%d path not modeled" % v)
    raw = bytes(int(bits.raw(8), 2) for _ in range(0x55))
    if trace: print("   after blob pos", bits.pos)
    dec = deobf(raw)
    out["blob_header"] = dec[0]
    if (dec[0] & 0x0f) != 0xa:
        raise ValueError("blob header mismatch %#x" % dec[0])
    d = lambda o: struct.unpack_from("<d", dec, o)[0]
    q = lambda o: struct.unpack_from("<Q", dec, o)[0]
    w = lambda o: struct.unpack_from("<I", dec, o)[0]
    out["d150"], out["d158"], out["d160"] = d(1), d(9), d(17)
    out["d138"], out["d140"], out["d148"] = d(25), d(33), d(41)
    out["tmp31"] = q(0x31)
    w180 = w(0x39)
    out["w180"] = w180
    out["q1a0"], out["q198"], out["q190"] = q(0x3d), q(0x45), q(0x4d)
    # 尾段（0x1873fc 起）
    for _ in range(6): refs.next()            # +0x1c8..+0x1f0 soft pointers
    out["u17c"] = bits.u8()
    if trace: print("   after u17c pos", bits.pos)
    if w180 & 0x10:
        raise NotImplementedError("w180 bit 0x10 set (poly2D branch)")
    n = bits.u16(); out["n2d8"] = n
    for _ in range(n): refs.next()
    b = bits.u8()
    out["enum178"] = b
    nb = bits.u8(); out["n318"] = nb
    for _ in range(nb): refs.next()
    out["d188"] = bits.f64()
    if trace: print("   after d188 pos", bits.pos)
    if v > 3:
        out["d1a8"] = bits.f64(); out["d1b0"] = bits.f64()
        out["d1b8"] = bits.f64(); out["d1c0"] = bits.f64()
    if trace: print("   after doubles pos", bits.pos)
    if v > 4:
        for _ in range(4): refs.next()        # +0x360..+0x378 hard pointers
        refs.next(); refs.next()              # +0x380,+0x388 soft pointers
    if v > 5:
        nb2 = bits.u8(); out["n210"] = nb2
        for _ in range(nb2): refs.next()
        out["b2c0"] = bits.bit()
        out["s2c8"] = texts.next()
        out["d2d0"] = bits.f64()
    if trace: print("   after v>5 block pos", bits.pos)
    if v > 8:
        refs.next(); refs.next()              # +0x1f8,+0x200 soft pointers
        n3 = bits.u8(); out["n390"] = n3
        for _ in range(n3): refs.next()
    if trace: print("   end pos", bits.pos)

def main():
    man = json.load(open(os.path.join(S.ROOT, "manifest.json"), encoding="utf-8"))
    recs = [b for b in man["records"] if b.get("class") == "TCH_WALL"]
    ok = 0
    for i, b in enumerate(recs):
        main_b = open(os.path.join(S.ROOT, b["files"]["main"]), "rb").read()
        text_b = open(os.path.join(S.ROOT, b["files"]["text"]), "rb").read()
        bits = S.Bits(main_b, b["main_bits"]); texts = S.TextStream(text_b, b["text_bits"]); refs = S.HandleRefs(None)
        out = {"handle": b["handle"]}
        try:
            S.t_entity_base(bits, texts, refs, out)
            t_db_wall(bits, texts, refs, out, trace=(i == 0))
            if bits.pos == b["main_bits"]:
                ok += 1
            elif i == 0:
                print("   diff", bits.pos - b["main_bits"])
        except Exception as e:
            if i == 0:
                print("   ERR", repr(e), "pos", bits.pos, "/", b["main_bits"])
            out["error"] = repr(e)
    print("walls exact fit: %d / %d" % (ok, len(recs)))

if __name__ == "__main__":
    main()
