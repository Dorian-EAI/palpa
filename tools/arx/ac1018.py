# -*- coding: utf-8 -*-
"""AC1018 (R2004) 记录头解析 —— 移植 acadrust DwgObjectReader::read_raw_record/
read_common_data/read_common_entity_data 的 R2004 分支，用来求 body_start_bit。

R2004 记录布局（acadrust object_reader/mod.rs 第 400-466 行 + merged_reader.rs）：
  [BS type_code][RL main_size_bits][H 对象自身 handle][EED ...]
  [B has_graphic (+RL size + bytes)]
  [BB entity_mode][(H owner)] [BL reactors + H×n] [B xdic_missing][(H xdic)]
  [BS EN 颜色字 (+BL packed / +BL transparency)] [(H color_book)]
  [BD linetype_scale] [H layer] [BB lt flags (+H)] [BB plotstyle flags (+H)]
  [BS invisible] [RC line_weight]
  之后 main 流（bit body_start .. main_size_bits）就是 dwgOutFields 写的类字段；
  字符串（TV）内联在 main 流：BS 字节数 + 字节（GBK）。
  handle 流从 bit main_size_bits 开始一直到记录末尾（各自的 H = 1 字节 + counter 字节）。
"""
import struct


class BR:
    """MSB-first bit reader over a bytes buffer."""
    def __init__(self, data, pos=0):
        self.d = data
        self.pos = pos
        self.n = len(data) * 8

    def bits(self, n):
        v = 0
        for _ in range(n):
            if self.pos >= self.n:
                raise EOFError("eof at %d" % self.pos)
            byte = self.d[self.pos >> 3]
            v = (v << 1) | ((byte >> (7 - (self.pos & 7))) & 1)
            self.pos += 1
        return v

    def bit(self):
        return self.bits(1) == 1

    def byte(self):
        return self.bits(8)

    def bytes(self, n):
        return bytes(self.byte() for _ in range(n))

    def raw_short(self):
        b = [self.byte(), self.byte()]
        return b[0] | (b[1] << 8)

    def raw_long(self):
        b = [self.byte() for _ in range(4)]
        return b[0] | (b[1] << 8) | (b[2] << 16) | (b[3] << 24)

    def raw_double(self):
        b = bytes(self.byte() for _ in range(8))
        return struct.unpack("<d", b)[0]

    def bit_short(self):
        c = self.bits(2)
        if c == 0:
            v = self.raw_short()
            return v - 65536 if v > 32767 else v
        if c == 1:
            return self.byte()
        if c == 2:
            return 0
        return 256

    def bit_long(self):
        c = self.bits(2)
        if c == 0:
            v = self.raw_long()
            return v - (1 << 32) if v >= (1 << 31) else v
        if c == 1:
            return self.byte()
        return 0

    def bit_double(self):
        c = self.bits(2)
        if c == 0:
            return self.raw_double()
        if c == 1:
            return 1.0
        return 0.0

    def handle(self):
        """H：1 字节 (code<<4|counter) + counter 字节。6/8 不跟字节。"""
        b = self.byte()
        code = b >> 4
        counter = b & 0x0f
        if code in (0x6, 0x8):
            return (code, counter, 0)
        val = 0
        for _ in range(counter):
            val = (val << 8) | self.byte()
        return (code, counter, val)

    def legacy_text(self):
        n = self.bit_short()
        if n <= 0:
            return ""
        raw = bytes(self.byte() for _ in range(n))
        return raw.decode("gbk", errors="replace")


def parse_layout(raw):
    """返回 (body_start_bit, handle_start_bit, total_bits, info)。"""
    t = BR(raw, 0)
    tc0 = t.bit_short()
    handle_start = t.raw_long()
    main = BR(raw, 0)
    handle = BR(raw, handle_start)
    info = {"tc0": tc0, "handle_start": handle_start, "total_bits": len(raw) * 8}
    type_code = main.bit_short()
    info["type_code"] = type_code
    _size_bits = main.raw_long()
    obj_handle = main.handle()
    info["own_handle"] = "0x%X" % obj_handle[2]
    eed = []
    while True:
        size = main.bit_short()
        if size <= 0:
            break
        app = main.handle()
        main.bytes(size)
        eed.append((size, app))
    info["eed"] = eed
    has_graphic = main.bit()
    info["has_graphic"] = has_graphic
    if has_graphic:
        gsize = main.raw_long()
        main.bytes(gsize)
        info["graphic_bytes"] = gsize
    entity_mode = main.bits(2)
    info["entity_mode"] = entity_mode
    if entity_mode == 0:
        info["owner"] = handle.handle()
    n = main.bit_long()
    info["reactors"] = n
    for _ in range(n):
        handle.handle()
    no_xdic = main.bit()
    if not no_xdic:
        info["xdic"] = handle.handle()
    # color (EN)
    word = main.bit_short() & 0xffff
    info["color_word"] = hex(word)
    has_book = (word & 0x4000) != 0
    has_rgb = (word & 0x8000) != 0 and not has_book
    if has_rgb:
        info["color_packed"] = hex(main.bit_long() & 0xffffffff)
    names = 0
    if has_book:
        info["color_book_handle"] = handle.handle()
        if (word & 0x1FFF) > 257:
            names = word & 0x300
    if names & 0x100:
        info["color_name"] = main.legacy_text()
    if names & 0x200:
        info["book_name"] = main.legacy_text()
    if word & 0x2000:
        info["transparency"] = hex(main.bit_long() & 0xffffffff)
    info["lt_scale"] = main.bit_double()
    info["layer"] = handle.handle()
    lt = main.bits(2)
    if lt == 3:
        info["linetype"] = handle.handle()
    info["lt_flags"] = lt
    ps = main.bits(2)
    if ps == 3:
        info["plotstyle"] = handle.handle()
    info["ps_flags"] = ps
    info["invisible"] = main.bit_short()
    info["line_weight"] = main.byte()
    return main.pos, handle_start, len(raw) * 8, info, main, handle


if __name__ == "__main__":
    import json, os, sys
    ROOT = r"/Users/dorian/Documents/troe_projects2/tianz\out\sample09\payloads"
    man = json.load(open(os.path.join(ROOT, "manifest.json"), encoding="utf-8"))
    for x in man["files"]:
        if x["class"] in ("TCH_MTEXT", "TCH_DIMENSION2"):
            raw = open(os.path.join(r"/Users/dorian/Documents/troe_projects2/tianz", x["file"]), "rb").read()
            try:
                bs, hs, tot, info, main, handle = parse_layout(raw)
                print(x["class"], x["handle"], "len", len(raw), "body_start", bs, "handle_start", hs,
                      "main_bits", hs - bs, "handle_bits", tot - hs, "info", info)
            except Exception as e:
                import traceback
                print(x["class"], x["handle"], "ERR", repr(e), traceback.format_exc().splitlines()[-3:])
