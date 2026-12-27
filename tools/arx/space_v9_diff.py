# -*- coding: utf-8 -*-
"""Field-level diff of sim_space_v9 decoded TCH_SPACE JSON files.

usage: python tools/arx/space_v9_diff.py <base.json> <other.json> [<other2.json> ...]
Each argument is a space_v9_decoded.json produced by sim_space_v9.py.
Prints, per handle whose decoded fields differ, the changed field paths.
"""
import json
import sys


def load(p):
    return {r["handle"]: r for r in json.load(open(p, encoding="utf-8"))}


def cmp(a, b, path=""):
    out = []
    if isinstance(a, dict) and isinstance(b, dict):
        for k in dict.fromkeys(list(a.keys()) + list(b.keys())):
            if k in ("handle",):
                continue
            out += cmp(a.get(k), b.get(k), path + "." + k if path else k)
    elif isinstance(a, list) and isinstance(b, list):
        if len(a) != len(b):
            out.append((path + ".len", "%d->%d" % (len(a), len(b))))
        else:
            for i, (x, y) in enumerate(zip(a, b)):
                out += cmp(x, y, path + "[%d]" % i)
    elif a != b:
        out.append((path, a, b))
    return out


def report(name, A, B):
    print("########", name)
    n = 0
    for h in A:
        d = cmp(A[h], B[h])
        if d:
            n += 1
            print(" --", h, A[h].get("s158"), "diffs", len(d))
            for item in d:
                if len(item) == 2:
                    print("    %s | %s" % (item[0], item[1]))
                else:
                    p, x, y = item
                    print("    %s | %s => %s" % (p, str(x)[:110], str(y)[:110]))
    if n == 0:
        print("  (identical)")
    return n


if __name__ == "__main__":
    paths = sys.argv[1:]
    if len(paths) < 2:
        print(__doc__)
        sys.exit(1)
    base = load(paths[0])
    for p in paths[1:]:
        report("%s  ->  %s" % (paths[0], p), base, load(p))
