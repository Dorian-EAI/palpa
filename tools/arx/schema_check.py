# -*- coding: utf-8 -*-
"""palpa schema TOML 的 Python 复刻校验器（镜像 crates/palpa-codec/src/{engine.rs,cond.rs}）。

本机没有 cargo/rustc，`palpa verify` 跑不了；这里按 engine.rs 的 decode/encode_fields/
roundtrip 语义 + cond.rs 的条件语法逐条复刻，用来对 schema/classes/*.toml 做
main.bin 的位精确往返（equal=true 才算通过）。与 Rust 版唯一差别是性能与错误信息。

用法：
  python tools/arx/schema_check.py                 # 校验 schema/classes 下全部 TOML，对 out/s01/body/<class>
  python tools/arx/schema_check.py TCH_WALL out/s01/body
  python tools/arx/schema_check.py --dir <body_dir> [class ...]
"""
import glob
import os
import struct
import sys
import tomllib

ROOT = r"/Users/dorian/Documents/troe_projects2/tianz"
SCHEMA_DIR = os.path.join(ROOT, "schema", "classes")


# ── cond.rs 的条件语言 ────────────────────────────────────────────────────────
class CondError(Exception):
    pass


def _lex(src):
    toks = []
    i, n = 0, len(src)
    while i < n:
        c = src[i]
        if c.isspace():
            i += 1
            continue
        if c == "(":
            toks.append(("(", "(")); i += 1
        elif c == ")":
            toks.append((")", ")")); i += 1
        elif c == "!":
            if src[i:i+2] == "!=":
                toks.append(("!=", "!=")); i += 2
            else:
                toks.append(("!", "!")); i += 1
        elif c == "=":
            if src[i:i+2] == "==":
                toks.append(("==", "==")); i += 2
            else:
                raise CondError("unexpected char '='")
        elif c == "<":
            if src[i:i+2] == "<=":
                toks.append(("<=", "<=")); i += 2
            else:
                toks.append(("<", "<")); i += 1
        elif c == ">":
            if src[i:i+2] == ">=":
                toks.append((">=", ">=")); i += 2
            else:
                toks.append((">", ">")); i += 1
        elif c == "&":
            if src[i:i+2] == "&&":
                toks.append(("&&", "&&")); i += 2
            else:
                toks.append(("&", "&")); i += 1
        elif c == "|":
            if src[i:i+2] == "||":
                toks.append(("||", "||")); i += 2
            else:
                toks.append(("|", "|")); i += 1
        elif c in "'\"":
            q = c; i += 1; s = i
            while i < n and src[i] != q:
                i += 1
            if i >= n:
                raise CondError("unterminated string")
            toks.append(("str", src[s:i])); i += 1
        elif c.isdigit():
            s = i
            while i < n and src[i].isdigit():
                i += 1
            isf = False
            if i < n and src[i] == ".":
                isf = True; i += 1
                while i < n and src[i].isdigit():
                    i += 1
            toks.append(("float" if isf else "int", src[s:i]))
        elif c.isalpha() or c == "_":
            s = i
            while i < n and (src[i].isalnum() or src[i] == "_"):
                i += 1
            t = src[s:i]
            if t == "and": toks.append(("&&", t))
            elif t == "or": toks.append(("||", t))
            elif t == "not": toks.append(("!", t))
            else: toks.append(("ident", t))
        else:
            raise CondError("unexpected char %r" % c)
    return toks


class _P:
    def __init__(self, toks):
        self.t = toks; self.i = 0

    def peek(self):
        return self.t[self.i] if self.i < len(self.t) else None

    def bump(self):
        if self.i >= len(self.t):
            raise CondError("unexpected end")
        x = self.t[self.i]; self.i += 1
        return x

    def parse_or(self):
        left = self.parse_and()
        while self.peek() and self.peek()[0] == "||":
            self.i += 1
            left = ("or", left, self.parse_and())
        return left

    def parse_and(self):
        left = self.parse_not()
        while self.peek() and self.peek()[0] == "&&":
            self.i += 1
            left = ("and", left, self.parse_not())
        return left

    def parse_not(self):
        if self.peek() and self.peek()[0] == "!":
            self.i += 1
            return ("not", self.parse_not())
        return self.parse_compare()

    def parse_compare(self):
        left = self.parse_bitor()
        ops = ("==", "!=", "<", "<=", ">", ">=")
        if self.peek() and self.peek()[0] in ops:
            op = self.bump()[0]
            return ("cmp", op, left, self.parse_bitor())
        return left

    def parse_bitor(self):
        left = self.parse_bitand()
        while self.peek() and self.peek()[0] == "|":
            self.i += 1
            left = ("bor", left, self.parse_bitand())
        return left

    def parse_bitand(self):
        left = self.parse_unary()
        while self.peek() and self.peek()[0] == "&":
            self.i += 1
            left = ("band", left, self.parse_unary())
        return left

    def parse_unary(self):
        if self.peek() and self.peek()[0] == "!":
            self.i += 1
            return ("not", self.parse_unary())
        return self.parse_primary()

    def parse_primary(self):
        k, t = self.bump()
        if k == "(":
            e = self.parse_or()
            if self.bump()[0] != ")":
                raise CondError("expected )")
            return e
        if k == "int":
            return ("lit", int(t))
        if k == "float":
            return ("lit", float(t))
        if k == "str":
            return ("lit", t)
        if k == "ident":
            if t == "true": return ("lit", True)
            if t == "false": return ("lit", False)
            return ("ident", t)
        raise CondError("expected value, found %r" % t)


def _parse_cond(src):
    toks = _lex(src)
    if not toks:
        raise CondError("unexpected end")
    p = _P(toks)
    e = p.parse_or()
    if p.i != len(toks):
        raise CondError("trailing tokens")
    return e


def _eval_node(n, lookup):
    k = n[0]
    if k == "lit":
        return n[1]
    if k == "ident":
        v = lookup(n[1])
        if v is None:
            raise CondError("unknown identifier `%s`" % n[1])
        return v
    if k == "not":
        return not _truthy(_eval_node(n[1], lookup))
    if k == "and":
        a = _eval_node(n[1], lookup)
        b = _eval_node(n[2], lookup)
        return _truthy(a) and _truthy(b)
    if k == "or":
        a = _eval_node(n[1], lookup)
        b = _eval_node(n[2], lookup)
        return _truthy(a) or _truthy(b)
    if k == "cmp":
        op = n[1]
        a = _eval_node(n[2], lookup)
        b = _eval_node(n[3], lookup)
        return _compare(op, a, b)
    if k == "band":
        return _bit_int(_eval_node(n[1], lookup)) & _bit_int(_eval_node(n[2], lookup))
    if k == "bor":
        return _bit_int(_eval_node(n[1], lookup)) | _bit_int(_eval_node(n[2], lookup))
    raise CondError("bad node")


def _bit_int(v):
    if isinstance(v, bool):
        return int(v)
    if isinstance(v, (int, float)):
        return int(v)
    raise CondError("not numeric")


def _truthy(v):
    if isinstance(v, bool):
        return v
    if isinstance(v, (int, float)):
        return v != 0
    if isinstance(v, str):
        return v != ""
    return False


def _numeric(v):
    if isinstance(v, bool):
        raise CondError("not numeric")
    if isinstance(v, (int, float)):
        return float(v)
    raise CondError("not numeric")


def _compare(op, a, b):
    if op in ("==", "!="):
        if isinstance(a, bool) and isinstance(b, bool):
            eq = a == b
        elif isinstance(a, str) and isinstance(b, str):
            eq = a == b
        elif isinstance(a, int) and isinstance(b, int) and not isinstance(a, bool) and not isinstance(b, bool):
            eq = a == b
        elif isinstance(a, (int, float)) and isinstance(b, (int, float)) and not isinstance(a, bool) and not isinstance(b, bool):
            eq = float(a) == float(b)
        else:
            eq = False
        return eq if op == "==" else not eq
    if isinstance(a, str) and isinstance(b, str):
        x, y = a, b
    else:
        x, y = _numeric(a), _numeric(b)
    if op == "<": return x < y
    if op == "<=": return x <= y
    if op == ">": return x > y
    if op == ">=": return x >= y
    raise CondError("bad op")


# ── engine.rs 复刻 ────────────────────────────────────────────────────────────
class Eof(Exception):
    pass


class FieldError(Exception):
    pass


class R:
    def __init__(self, data):
        self.data = data
        self.bits = "".join(format(b, "08b") for b in data)
        self.pos = 0
        self.total = len(data) * 8

    def read_bits(self, n):
        if self.pos + n > self.total:
            raise Eof("eof need %d at %d" % (n, self.pos))
        s = self.bits[self.pos:self.pos + n]
        self.pos += n
        return int(s, 2) if n else 0

    def read_bytes(self, n):
        if self.pos + n * 8 > self.total:
            raise Eof("eof need bytes %d at %d" % (n, self.pos))
        out = bytearray()
        for _ in range(n):
            out.append(self.read_bits(8))
        return bytes(out)

    def read_le_u16(self):
        b = self.read_bytes(2)
        return b[0] | (b[1] << 8)

    def read_le_u32(self):
        b = self.read_bytes(4)
        return b[0] | (b[1] << 8) | (b[2] << 16) | (b[3] << 24)

    def read_le_f64(self):
        return struct.unpack("<d", self.read_bytes(8))[0]


def _read_bs(r):
    c = r.read_bits(2)
    if c == 0:
        v = r.read_le_u16()
        return v - 65536 if v > 32767 else v
    if c == 1:
        return r.read_bits(8)
    if c == 2:
        return 0
    return 256


def _read_bl(r):
    c = r.read_bits(2)
    if c == 0:
        v = r.read_le_u32()
        return v - (1 << 32) if v >= (1 << 31) else v
    if c == 1:
        return r.read_bits(8)
    if c == 2:
        return 0
    return 0


def _read_bd(r):
    c = r.read_bits(2)
    if c == 0:
        return r.read_le_f64()
    if c == 1:
        return 1.0
    return 0.0


def _dd_default(f, env):
    d = f.get("default")
    if isinstance(d, (int, float)) and not isinstance(d, bool):
        return float(d)
    if isinstance(d, str):
        v = env.values.get(d)
        if v is not None and v[0] in ("float", "int"):
            return float(v[1])
    raise FieldError("dd field %s: unresolved default" % f["name"])


def _read_dd(r, default):
    c = r.read_bits(2)
    if c == 0:
        return default
    arr = bytearray(struct.pack("<d", default))
    if c == 1:
        for i in range(4):
            arr[i] = r.read_bits(8)
    elif c == 2:
        arr[4] = r.read_bits(8)
        arr[5] = r.read_bits(8)
        for i in range(4):
            arr[i] = r.read_bits(8)
    else:
        for i in range(8):
            arr[i] = r.read_bits(8)
    return struct.unpack("<d", bytes(arr))[0]


def _read_handle(r):
    b = r.read_bits(8)
    code = b >> 4
    counter = b & 0x0f
    if code == 0:
        return ("handle", code, counter, b"")
    if counter > 8:
        raise FieldError("handle byte count %d exceeds 8" % counter)
    raw = r.read_bytes(counter)
    return ("handle", code, counter, raw)


def _read_text(r, utf16, version):
    n = _read_bs(r)
    if n <= 0:
        return ("text", b"")
    if utf16:
        if version < 1021:
            raise FieldError("tu requires version >= 1021")
        return ("text", r.read_bytes(n * 2))
    return ("text", r.read_bytes(n))


class Env:
    def __init__(self, version):
        self.version = version
        self.values = {}

    def lit(self, name):
        if name == "version":
            return self.version
        if name not in self.values:
            return None
        v = self.values[name]
        k = v[0]
        if k == "bool": return v[1]
        if k == "int": return v[1]
        if k == "float": return v[1]
        if k == "text": return v[1]
        return None

    def int(self, name):
        if name not in self.values:
            return None
        v = self.values[name]
        if v[0] in ("int", "bool", "float"):
            return int(v[1])
        return None


def _eval_cond(f, env):
    src = f.get("if")
    if src is None:
        return True
    return _truthy(_eval_node(_parse_cond(src), env.lit))


def _repeat_count(f, env):
    rp = f.get("repeat")
    if rp is None:
        return 1
    if isinstance(rp, int):
        return rp
    if rp not in env.values:
        raise FieldError("repeat field `%s` not decoded" % rp)
    v = env.values[rp]
    if v[0] not in ("int", "bool", "float"):
        raise FieldError("repeat field `%s` is not an integer" % rp)
    return int(v[1])


def _coerce(f, v):
    ty = f["type"]
    k = v[0]
    if ty == "bool":
        if k == "bool": return v
        if k == "int": return ("bool", v[1] != 0)
    if ty in ("u8", "u16", "u32", "i16", "i32", "i64"):
        if k == "int": return v
    if ty == "f64":
        if k == "float": return v
        if k == "int": return ("float", float(v[1]))
    raise FieldError("cannot coerce %s to %s (field %s)" % (k, ty, f["name"]))


def _dec_value_string(s):
    """v9 value-string codec (0x42f690 / 0x4abf90): 'A'-pairs → base-26 → xor 5 → ASCII."""
    if len(s) % 2:
        return None
    out = []
    for i in range(0, len(s), 2):
        a = ord(s[i]) - 65
        c = ord(s[i + 1]) - 65
        if not (0 <= a < 26 and 0 <= c < 26):
            return None
        out.append(chr(((a * 26 + c) ^ 5) & 0xff))
    return "".join(out)


def _read_tu(t):
    """TU from the text stream: BS char count + UTF-16LE bytes."""
    n = _read_bs(t)
    if n <= 0:
        return b""
    return t.read_bytes(n * 2)


def _read_sv(t, f):
    """sv reader: TU value string from the text stream, parsed per field type."""
    raw = _read_tu(t)
    txt = _dec_value_string(raw.decode("utf-16-le", "replace"))
    if txt is None:
        raise FieldError("bad value string (field %s)" % f["name"])
    txt = txt.strip()
    ty = f["type"]
    if ty == "f64":
        return ("float", float(txt))
    if ty == "bool":
        return ("bool", int(txt) != 0)
    v = int(txt)
    if ty == "u8":
        v &= 0xff
    elif ty == "u16":
        v &= 0xffff
    elif ty == "i16":
        v &= 0xffff
        v = v - 65536 if v > 32767 else v
    elif ty == "u32":
        v &= 0xffffffff
    elif ty == "i32":
        v &= 0xffffffff
        v = v - 4294967296 if v > 2147483647 else v
    return ("int", v)


def _decode_one(f, r, version, env, t=None):
    ty = f["type"]
    rd = f["reader"]
    if ty in ("point2", "point3"):
        n = 2 if ty == "point2" else 3
        comps = []
        for _ in range(n):
            if rd == "bd":
                comps.append(_read_bd(r))
            elif rd == "rd":
                comps.append(r.read_le_f64())
            else:
                raise FieldError("bad point reader")
        return ("point", comps)
    if ty == "bytes":
        spec = f.get("length", "0")
        if isinstance(spec, int):
            n = spec
        elif str(spec).lstrip("-").isdigit():
            n = int(spec)
        else:
            n = env.int(str(spec))
            if n is None:
                raise FieldError("length %r unresolved" % spec)
        return ("bytes", r.read_bytes(n))
    if ty == "handle":
        return _read_handle(r)
    if ty == "string":
        if rd == "tv":
            return _read_text(r, False, version)
        if rd == "tu":
            return _read_text(r, True, version)
        if rd == "stu":
            if t is None:
                raise FieldError("reader stu needs a text stream (field %s)" % f["name"])
            return ("text", _read_tu(t))
        raise FieldError("bad string reader")
    if rd == "sv":
        if t is None:
            raise FieldError("reader sv needs a text stream (field %s)" % f["name"])
        return _coerce(f, _read_sv(t, f))
    if rd == "bit":
        raw = ("bool", r.read_bits(1) == 1)
    elif rd == "bb":
        raw = ("int", r.read_bits(2))
    elif rd == "bs":
        raw = ("int", _read_bs(r))
    elif rd == "bl":
        raw = ("int", _read_bl(r))
    elif rd == "rc":
        raw = ("int", r.read_bits(8))
    elif rd == "rs":
        raw = ("int", r.read_le_u16())
    elif rd == "rl":
        raw = ("int", r.read_le_u32())
    elif rd == "rd":
        raw = ("float", r.read_le_f64())
    elif rd == "bd":
        raw = ("float", _read_bd(r))
    elif rd == "dd":
        raw = ("float", _read_dd(r, _dd_default(f, env)))
    else:
        raise FieldError("unsupported reader %s" % rd)
    return _coerce(f, raw)


def _decode_fields(fields_schema, r, version, env, t=None):
    fields = []
    for f in fields_schema:
        if not _eval_cond(f, env):
            continue
        cnt = _repeat_count(f, env)
        if f.get("type") == "group":
            items = []
            for _ in range(cnt):
                child = Env(version)
                child.values = dict(env.values)
                items.append(("object", _decode_fields(f["fields"], r, version, child, t)))
            val = ("array", items) if f.get("repeat") is not None else items[0]
        elif f.get("repeat") is not None:
            val = ("array", [_decode_one(f, r, version, env, t) for _ in range(cnt)])
        else:
            val = _decode_one(f, r, version, env, t)
        env.values[f["name"]] = val
        fields.append((f["name"], val))
    return fields


def decode(schema, data, version, text=None):
    r = R(data)
    t = R(text) if text is not None else None
    env = Env(version)
    fields = _decode_fields(schema["fields"], r, version, env, t)
    return r.pos, fields


def decode_full(schema, data, version, text=None):
    """v9 版：同时返回主流位/文本流位消耗。"""
    r = R(data)
    t = R(text) if text is not None else None
    env = Env(version)
    fields = _decode_fields(schema["fields"], r, version, env, t)
    return {
        "fields": fields,
        "main_consumed": r.pos,
        "main_total": r.total,
        "text_consumed": t.pos if t is not None else 0,
        "text_total": t.total if t is not None else 0,
    }


# ── 编码 ─────────────────────────────────────────────────────────────────────
class W:
    def __init__(self):
        self.bits = []

    def bits_n(self, v, n):
        for i in range(n - 1, -1, -1):
            self.bits.append((v >> i) & 1)

    def bytes_(self, b):
        for x in b:
            self.bits_n(x, 8)

    def le_u16(self, v): self.bytes_([v & 0xff, (v >> 8) & 0xff])
    def le_u32(self, v): self.bytes_([v & 0xff, (v >> 8) & 0xff, (v >> 16) & 0xff, (v >> 24) & 0xff])

    def le_f64(self, v):
        self.bytes_(struct.pack("<d", v))

    def bit_len(self):
        return len(self.bits)

    def packed(self):
        out = bytearray()
        for i in range(0, len(self.bits), 8):
            chunk = self.bits[i:i + 8] + [0] * (8 - len(self.bits[i:i + 8]))
            v = 0
            for b in chunk:
                v = (v << 1) | b
            out.append(v)
        return bytes(out)


def _write_bs(w, v):
    if v == 0:
        w.bits_n(2, 2)
    elif v == 256:
        w.bits_n(3, 2)
    elif 0 <= v <= 255:
        w.bits_n(1, 2); w.bits_n(v, 8)
    else:
        w.bits_n(0, 2); w.le_u16(v & 0xffff)


def _write_bl(w, v):
    if v == 0:
        w.bits_n(2, 2)
    elif 0 <= v <= 255:
        w.bits_n(1, 2); w.bits_n(v, 8)
    else:
        w.bits_n(0, 2); w.le_u32(v & 0xffffffff)


def _write_bd(w, v):
    if v == 0.0 and not (v < 0 or str(v) == "-0.0"):
        w.bits_n(2, 2)
    elif v == 1.0:
        w.bits_n(1, 2)
    else:
        w.bits_n(0, 2); w.le_f64(v)


def _write_handle(w, v):
    _, code, counter, raw = v
    w.bits_n((code << 4) | (counter & 0x0f), 8)
    w.bytes_(raw)


def _encode_one(f, v, w, version, env):
    ty = f["type"]; rd = f["reader"]
    if ty in ("point2", "point3"):
        comps = v[1]
        for c in comps:
            if rd == "bd":
                _write_bd(w, c)
            elif rd == "rd":
                w.le_f64(c)
            else:
                raise FieldError("bad point reader")
        return
    if ty == "bytes":
        spec = f.get("length", "0")
        n = int(spec) if str(spec).lstrip("-").isdigit() else env.int(str(spec))
        raw = v[1]
        if len(raw) != n:
            raise FieldError("bytes length mismatch")
        w.bytes_(raw)
        return
    if ty == "handle":
        _write_handle(w, v)
        return
    if ty == "string":
        raw = v[1]
        if rd == "tv":
            _write_bs(w, len(raw)); w.bytes_(raw)
        elif rd == "tu":
            if version < 1021:
                raise FieldError("tu requires version >= 1021")
            if len(raw) % 2:
                raise FieldError("odd utf16")
            _write_bs(w, len(raw) // 2); w.bytes_(raw)
        elif rd == "stu":
            pass  # 文本流字符串：不占主流位
        return
    if rd == "sv":
        return  # 文本流数值：不占主流位
    # scalars
    if rd == "bit":
        b = v[1]
        if not isinstance(b, bool):
            raise FieldError("expected bool")
        w.bits_n(1 if b else 0, 1)
    elif rd == "bb":
        w.bits_n(int(v[1]) & 3, 2)
    elif rd == "bs":
        _write_bs(w, int(v[1]))
    elif rd == "bl":
        _write_bl(w, int(v[1]))
    elif rd == "rc":
        w.bits_n(int(v[1]) & 0xff, 8)
    elif rd == "rs":
        w.le_u16(int(v[1]) & 0xffff)
    elif rd == "rl":
        w.le_u32(int(v[1]) & 0xffffffff)
    elif rd == "rd":
        w.le_f64(float(v[1]))
    elif rd == "bd":
        _write_bd(w, float(v[1]))
    elif rd == "dd":
        _write_dd(w, float(v[1]), _dd_default(f, env))
    else:
        raise FieldError("unsupported reader %s" % rd)


def _write_dd(w, v, default):
    if v == default:
        w.bits_n(0, 2)
        return
    vb = struct.pack("<d", v)
    db = struct.pack("<d", default)
    m = 0
    for i in range(8):
        if vb[7 - i] == db[7 - i]:
            m += 1
        else:
            break
    if m >= 4:
        w.bits_n(1, 2)
        w.bytes_(vb[:4])
    elif m >= 2:
        w.bits_n(2, 2)
        for idx in (4, 5, 0, 1, 2, 3):
            w.bits_n(vb[idx], 8)
    else:
        w.bits_n(3, 2)
        w.le_f64(v)


def _encode_fields(fields_schema, by_name, w, version, env):
    for f in fields_schema:
        if not _eval_cond(f, env):
            continue
        cnt = _repeat_count(f, env)
        val = by_name.get(f["name"])
        if val is None:
            raise FieldError("missing value for field %s" % f["name"])
        if f.get("type") == "group":
            if f.get("repeat") is not None:
                items = val[1]
                if len(items) != cnt:
                    raise FieldError("array length mismatch")
                for it in items:
                    _encode_group_item(f, it, w, version, env)
            else:
                _encode_group_item(f, val, w, version, env)
        elif f.get("repeat") is not None:
            items = val[1]
            if len(items) != cnt:
                raise FieldError("array length mismatch")
            for it in items:
                _encode_one(f, it, w, version, env)
        else:
            _encode_one(f, val, w, version, env)
        env.values[f["name"]] = val


def _encode_group_item(f, it, w, version, env):
    if it[0] != "object":
        raise FieldError("expected object for group %s" % f["name"])
    sub = {n: v for n, v in it[1]}
    child = Env(version)
    child.values = dict(env.values)
    _encode_fields(f["fields"], sub, w, version, child)


def encode_fields(schema, fields, version):
    by_name = {n: v for n, v in fields}
    w = W()
    env = Env(version)
    _encode_fields(schema["fields"], by_name, w, version, env)
    return w.bit_len(), w.packed()


def bit_at(data, bit):
    if bit // 8 >= len(data):
        return 0
    return (data[bit // 8] >> (7 - (bit % 8))) & 1


def roundtrip(schema, data, version, text=None):
    d = decode_full(schema, data, version, text)
    fields = d["fields"]
    consumed = d["main_consumed"]
    enc_bits, enc_bytes = encode_fields(schema, fields, version)
    cmp_bits = max(consumed, enc_bits)
    first_diff = None
    for bit in range(cmp_bits):
        if bit_at(data, bit) != bit_at(enc_bytes, bit):
            first_diff = bit
            break
    text_ok = True
    if text is not None:
        rem = d["text_total"] - d["text_consumed"]
        text_ok = rem < 8 and all(bit_at(text, i) == 0 for i in range(d["text_consumed"], d["text_total"]))
    return {
        "bits_in": len(data) * 8,
        "bits_consumed": consumed,
        "encoded_bits": enc_bits,
        "equal": first_diff is None and text_ok,
        "first_diff_bit": first_diff,
        "text_bits_in": d["text_total"] if text is not None else 0,
        "text_bits_consumed": d["text_consumed"] if text is not None else 0,
        "fields": fields,
    }


def load_schema(path):
    with open(path, "rb") as f:
        s = tomllib.load(f)
    return s


def check_class(schema, body_dir, version=1027):
    cls = schema["class"]
    variants = schema.get("variant")
    d = os.path.join(body_dir, cls)
    if not os.path.isdir(d):
        return None
    import json as _json
    man_bits = {}
    man_text = {}
    for mname in ("manifest.json", "manifest_all.json"):
        mp = os.path.join(body_dir, mname)
        if not os.path.isfile(mp):
            continue
        for r in _json.load(open(mp, encoding="utf-8-sig")).get("records", []):
            if r.get("class") == cls:
                man_bits[r["handle"].lower()] = r.get("main_bits")
                man_text[r["handle"].lower()] = r.get("text_bits")
    # v9 schemas（versions 带 v9 后缀）额外读 <stem>.text.bin，要求文本流消耗到位
    use_text = any(str(v).endswith("v9") for v in schema.get("versions", []))
    files = sorted(glob.glob(os.path.join(d, "*.main.bin")))
    ok = 0
    fails = []
    covered = 0
    full = 0
    for fp in files:
        data = open(fp, "rb").read()
        stem = os.path.basename(fp).replace(".main.bin", "")
        want = man_bits.get("0x" + stem.lower(), man_bits.get(stem.lower()))
        want_text = man_text.get("0x" + stem.lower(), man_text.get(stem.lower()))
        tdata = None
        if use_text:
            tp = fp[:-len(".main.bin")] + ".text.bin"
            tdata = open(tp, "rb").read() if os.path.isfile(tp) else None
        try:
            rep = roundtrip(schema, data, version, tdata)
            if rep["equal"]:
                ok += 1
                covered += rep["bits_consumed"]
                if want is not None and rep["bits_consumed"] == want and (
                        not use_text or (rep["text_bits_consumed"] == want_text)):
                    full += 1
            else:
                fails.append((os.path.basename(fp), "diff@%s" % rep["first_diff_bit"], rep["bits_consumed"], rep["bits_in"]))
        except Exception as e:
            fails.append((os.path.basename(fp), repr(e), 0, len(data) * 8))
    return {"files": len(files), "ok": ok, "fails": fails, "avg_consumed": covered // ok if ok else 0,
            "variant": variants, "full": full}


def main():
    args = sys.argv[1:]
    body_dir = os.path.join(ROOT, "out", "s01", "body")
    if "--dir" in args:
        i = args.index("--dir")
        body_dir = args[i + 1]
        args = args[:i] + args[i + 2:]
    paths = sorted(glob.glob(os.path.join(SCHEMA_DIR, "*.toml")))
    if args:
        want = {a.lower() for a in args}
        paths = []
        for p in sorted(glob.glob(os.path.join(SCHEMA_DIR, "*.toml"))):
            s = load_schema(p)
            key = (s["class"].lower() + (("." + s["variant"]) if s.get("variant") else "")).lower()
            if s["class"].lower() in want or key in want or os.path.basename(p).lower() in want:
                paths.append(p)
    for p in paths:
        try:
            s = load_schema(p)
        except Exception as e:
            print("PARSE FAIL", p, e)
            continue
        res = check_class(s, body_dir)
        name = os.path.basename(p)
        if res is None:
            print("%-28s (no bodies in %s)" % (name, body_dir))
            continue
        print("%-28s %-8s %s: %d/%d equal (%d full-bit), avg bits consumed %d%s" % (
            name, s.get("variant") or "-", s.get("status"), res["ok"], res["files"], res["full"],
            res["avg_consumed"],
            "" if not res["fails"] else "  FAILS: " + str(res["fails"][:4])))


if __name__ == "__main__":
    main()
