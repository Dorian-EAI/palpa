#!/usr/bin/env python3
"""Dump Windows PE resources (dialogs, strings, menus) — Tianzheng's GUI logic.

The TArch GUI is an MFC/ARX extension: its dialogs are RT_DIALOG resources
inside `tch_*.arx`, its labels are RT_STRING entries, its menus RT_MENU. Reading
them answers "what does the 墙体 dialog ask for, in what order, with which
control ids" without a Windows machine — and control ids are what the ARX code
compares against, so they tie the dialogs back to `dwgInFields` evidence.

Usage:
    python3 tools/arx/winres.py list    <file.arx>
    python3 tools/arx/winres.py dialogs <file.arx> [--json out.json]
    python3 tools/arx/winres.py strings <file.arx> [--json out.json]
"""

import json
import struct
import sys

RT_DIALOG = 5
RT_STRING = 6
RT_MENU = 4
RT_DIALOGEX = 240

TYPE_NAMES = {
    1: "CURSOR", 2: "BITMAP", 3: "ICON", 4: "MENU", 5: "DIALOG", 6: "STRING",
    7: "FONTDIR", 8: "FONT", 9: "ACCELERATOR", 10: "RCDATA", 11: "MESSAGETABLE",
    12: "GROUP_CURSOR", 14: "GROUP_ICON", 16: "VERSION", 17: "DLGINCLUDE",
    19: "PLUGPLAY", 20: "VXD", 21: "ANICURSOR", 22: "ANIICON", 23: "HTML",
    24: "MANIFEST", 240: "DIALOGEX",
}


class Pe:
    def __init__(self, data: bytes):
        self.data = data
        self.sections = []
        self._read_headers()

    def _read_headers(self):
        d = self.data
        pe = struct.unpack_from("<I", d, 0x3C)[0]
        if d[pe:pe + 4] != b"PE\0\0":
            raise ValueError("not a PE file")
        coff = pe + 4
        num_sections = struct.unpack_from("<H", d, coff + 2)[0]
        opt_size = struct.unpack_from("<H", d, coff + 16)[0]
        opt = coff + 20
        magic = struct.unpack_from("<H", d, opt)[0]
        self.pe32plus = magic == 0x20B
        # data directories start at opt + 96 (PE32) / +112 (PE32+)
        dirs = opt + (112 if self.pe32plus else 96)
        self.res_rva, self.res_size = struct.unpack_from("<II", d, dirs + 16)
        sec = opt + opt_size
        for i in range(num_sections):
            off = sec + i * 40
            name = d[off:off + 8].rstrip(b"\0").decode("latin1")
            vsize, vaddr, raw_size, raw_ptr = struct.unpack_from("<IIII", d, off + 8)
            self.sections.append(
                {"name": name, "vaddr": vaddr, "vsize": vsize,
                 "raw": raw_ptr, "raw_size": raw_size}
            )

    def off(self, rva: int) -> int:
        for s in self.sections:
            if s["vaddr"] <= rva < s["vaddr"] + max(s["raw_size"], 1):
                return s["raw"] + (rva - s["vaddr"])
        return -1

    def walk(self):
        """Yield (type_id, name_id, lang, rva, size)."""
        base = self.off(self.res_rva)
        if base < 0:
            return

        def entries(dir_off):
            named = struct.unpack_from("<H", self.data, dir_off + 12)[0]
            ids = struct.unpack_from("<H", self.data, dir_off + 14)[0]
            out = []
            for i in range(named + ids):
                e = dir_off + 16 + i * 8
                name, target = struct.unpack_from("<II", self.data, e)
                out.append((name, target))
            return out

        for tname, toff in entries(base):
            if not (toff & 0x80000000):
                continue
            tdir = base + (toff & 0x7FFFFFFF)
            tid = tname
            for nname, noff in entries(tdir):
                if not (noff & 0x80000000):
                    continue
                ndir = base + (noff & 0x7FFFFFFF)
                for lname, loff in entries(ndir):
                    if loff & 0x80000000:
                        continue
                    data_entry = base + loff
                    rva, size = struct.unpack_from("<II", self.data, data_entry)
                    yield tid, nname, lname, rva, size


def read_sz(d: bytes, p: int, wide: bool):
    """A NUL-terminated string: UTF-16LE when `wide`, else the GBK code page."""
    if wide:
        out = bytearray()
        while p + 1 < len(d):
            ch = struct.unpack_from("<H", d, p)[0]
            p += 2
            if ch == 0:
                break
            out += struct.pack("<H", ch)
        return out.decode("utf-16-le", "replace"), p
    end = d.find(b"\0", p)
    if end < 0:
        end = len(d)
    return d[p:end].decode("gbk", "replace"), end + 1


def align4(p: int) -> int:
    return (p + 3) & ~3


def read_name_or_ord(d: bytes, p: int, wide: bool):
    """Menu/class/title: 0x0000 (none) | 0xFFFF + ordinal | string."""
    if p + 2 > len(d):
        return None, p
    v = struct.unpack_from("<H", d, p)[0]
    if v == 0:
        return None, p + 2
    if v == 0xFFFF:
        o = struct.unpack_from("<H", d, p + 2)[0]
        return f"#{o}", p + 4
    return read_sz(d, p, wide)


def parse_dialog(d: bytes, extended: bool, wide: bool):
    p = 0
    if extended:
        dlg_ver, sig = struct.unpack_from("<HH", d, p)
        p += 4
        if sig != 0xFFFF:
            return None
        p += 4  # helpID
        ex_style, style = struct.unpack_from("<II", d, p)
        p += 8
        count = struct.unpack_from("<H", d, p)[0]
        p += 2
    else:
        style, ex_style = struct.unpack_from("<II", d, p)
        p += 8
        count = struct.unpack_from("<H", d, p)[0]
        p += 2
    x, y, cx, cy = struct.unpack_from("<hhhh", d, p)
    p += 8
    menu, p = read_name_or_ord(d, p, wide)
    klass, p = read_name_or_ord(d, p, wide)
    title, p = read_sz(d, p, wide)
    if style & 0x40:  # DS_SETFONT
        p += 6 if extended else 2
        _, p = read_sz(d, p, wide)
    p = align4(p)

    items = []
    for _ in range(count):
        try:
            if extended:
                p += 8  # helpID, exStyle
                i_style = struct.unpack_from("<I", d, p)[0]
                p += 4
                i_x, i_y, i_cx, i_cy = struct.unpack_from("<hhhh", d, p)
                p += 8
                i_id = struct.unpack_from("<I", d, p)[0]
                p += 4
            else:
                i_style, _ex = struct.unpack_from("<II", d, p)
                p += 8
                i_x, i_y, i_cx, i_cy = struct.unpack_from("<hhhh", d, p)
                p += 8
                i_id = struct.unpack_from("<H", d, p)[0]
                p += 2
            i_class, p = read_name_or_ord(d, p, wide)
            i_text, p = read_sz(d, p, wide)
            extra = struct.unpack_from("<H", d, p)[0]
            p += 2
            p += extra
            p = align4(p)
            items.append({
                "id": i_id,
                "class": i_class or "Button",
                "text": i_text,
                "rect": [i_x, i_y, i_cx, i_cy],
                "style": i_style,
            })
        except struct.error:
            break
    return {
        "title": title,
        "class": klass,
        "menu": menu,
        "rect": [x, y, cx, cy],
        "style": style,
        "ex_style": ex_style,
        "items": items,
    }


def plausible(s: str) -> int:
    """How much a decoded string looks like text a dialog would show."""
    if not s:
        return 0
    score = 0
    for ch in s:
        o = ord(ch)
        if ch in "\t\n":
            continue
        if o < 0x20:
            score -= 8
        elif o < 0x7F:
            score += 1
        elif 0x4E00 <= o <= 0x9FFF:
            score += 4
        elif o in (0xFFFD,) or 0x80 <= o <= 0x24F:
            score -= 6  # mojibake / replacement
    return score


def looks_extended(d: bytes) -> bool:
    """A DIALOGEX template starts with dlgVer=1, signature=0xFFFF.

    Tianzheng's resources are typed loosely: some RT_DIALOG entries carry a
    DIALOGEX template, and some RT_DIALOGEX entries carry plain data (combo
    lists). The content, not the type, says which is which.
    """
    return len(d) >= 4 and struct.unpack_from("<HH", d, 0) == (1, 0xFFFF)


def parse_best(d: bytes, extended: bool):
    """Try UTF-16 and GBK; keep the reading whose strings look like real text."""
    best, best_score = None, None
    for wide in (True, False):
        try:
            parsed = parse_dialog(d, extended, wide)
        except (struct.error, IndexError):
            continue
        if not parsed:
            continue
        score = plausible(parsed["title"])
        for it in parsed["items"]:
            score += plausible(it["text"]) + plausible(it["class"])
        score += 3 * len(parsed["items"])
        if best_score is None or score > best_score:
            best, best_score = parsed, score
            parsed["encoding"] = "utf-16" if wide else "gbk"
    return best


def parse_string_table(data: bytes):
    """RT_STRING: 16 length-prefixed UTF-16 strings per block, id = (block-1)*16 + i."""
    out = {}
    p = 0
    for i in range(16):
        if p + 2 > len(data):
            break
        n = struct.unpack_from("<H", data, p)[0]
        p += 2
        s = data[p:p + n * 2].decode("utf-16-le", "replace")
        p += n * 2
        if s:
            out[i] = s
    return out


def main():
    if len(sys.argv) < 3:
        print(__doc__)
        return 1
    mode, path = sys.argv[1], sys.argv[2]
    as_json = "--json" in sys.argv
    pe = Pe(open(path, "rb").read())

    if mode == "list":
        from collections import Counter
        counts = Counter()
        names = {}
        for tid, nname, lang, rva, size in pe.walk():
            counts[tid] += 1
            labels = names.setdefault(tid, [])
            if len(labels) < 8:
                labels.append(nname)
        for tid, n in sorted(counts.items()):
            label = TYPE_NAMES.get(tid, str(tid))
            sample = ", ".join(str(x) for x in names[tid])
            print(f"{label:12s} {n:5d}   ids: {sample}")
        return 0

    result = {}
    string_base = {}
    for tid, nname, lang, rva, size in pe.walk():
        off = pe.off(rva)
        if off < 0:
            continue
        blob = pe.data[off:off + size]
        if mode == "dialogs" and tid in (RT_DIALOG, RT_DIALOGEX):
            parsed = parse_best(blob, looks_extended(blob))
            if parsed:
                parsed["resource_type"] = TYPE_NAMES.get(tid, str(tid))
                result[str(nname)] = parsed
        elif mode == "strings" and tid == RT_STRING:
            block = parse_string_table(blob)
            base = (nname - 1) * 16
            for i, s in block.items():
                string_base[base + i] = s
    if mode == "strings":
        result = {str(k): v for k, v in sorted(string_base.items())}

    if as_json:
        out = sys.argv[sys.argv.index("--json") + 1]
        with open(out, "w", encoding="utf-8") as f:
            json.dump(result, f, ensure_ascii=False, indent=1)
        print(f"{len(result)} entries -> {out}")
    else:
        print(json.dumps(result, ensure_ascii=False, indent=1)[:4000])
    return 0


if __name__ == "__main__":
    sys.exit(main())
