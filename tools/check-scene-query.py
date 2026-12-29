"""Object/range query checks and timing regression for cad_scene over MCP.

Usage:
  python3 tools/check-scene-query.py BINARY DRAWING [--record FILE] [--check FILE]

* Verifies object queries (wall/opening/room + refs), bbox and near range
  queries against the full scene of the same revision, unknown-id errors, and
  preview consistency (preview ids exist in the same revision).
* Records per-call elapsed_ms and response bytes. With --record the fixture is
  written (counts + response_bytes + observed timing); with --check the live
  run must match counts and response bytes exactly (timing is only reported,
  and flagged when slower than 10x the recorded value).
"""
import hashlib
import json
import subprocess
import sys
import time
from pathlib import Path


class Client:
    def __init__(self, binary):
        self.p = subprocess.Popen([binary, "mcp"], stdin=subprocess.PIPE,
                                  stdout=subprocess.PIPE, text=True, bufsize=1)
        self.id = 0

    def call(self, name, arguments):
        self.id += 1
        req = {"jsonrpc": "2.0", "id": self.id, "method": "tools/call",
               "params": {"name": name, "arguments": arguments}}
        t0 = time.perf_counter()
        self.p.stdin.write(json.dumps(req) + "\n")
        self.p.stdin.flush()
        line = self.p.stdout.readline()
        ms = (time.perf_counter() - t0) * 1000.0
        assert line, "server closed stdout"
        resp = json.loads(line)
        result = resp["result"]
        text = result["content"][0]["text"]
        return result, text, ms

    def ok(self, name, arguments):
        result, text, ms = self.call(name, arguments)
        assert not result.get("isError"), text
        assert result["structuredContent"] == json.loads(text), "text and structuredContent disagree"
        return result["structuredContent"], len(text.encode("utf-8")), ms

    def err(self, name, arguments):
        result, text, _ = self.call(name, arguments)
        assert result.get("isError"), f"expected an error, got {text[:200]}"
        return text

    def close(self):
        self.p.stdin.close()
        self.p.wait(timeout=10)


def seg_axis(w):
    return ((w["axis"][0][0], w["axis"][0][1]), (w["axis"][1][0], w["axis"][1][1]))


def footprint_bbox(w):
    (ax, ay), (bx, by) = seg_axis(w)
    half = max(abs(w["left_mm"]), abs(w["right_mm"]))
    return (min(ax, bx) - half, min(ay, by) - half, max(ax, bx) + half, max(ay, by) + half)


def poly_bbox(poly):
    xs = [p[0] for p in poly]
    ys = [p[1] for p in poly]
    return (min(xs), min(ys), max(xs), max(ys))


def check(binary, drawing, record=None, check_file=None):
    c = Client(binary)
    metrics = []
    try:
        full, nbytes, ms = c.ok("cad_scene", {"path": drawing, "view": "full"})
        metrics.append({"query": "full", "bytes": nbytes, "elapsed_ms": round(ms, 2)})
        rev = full["revision"]
        walls = {w["id"]: w for w in full["walls"]}
        openings = {o["id"]: o for o in full["openings"]}
        rooms = {r["id"]: r for r in full["rooms"]}
        assert len(walls) == 146 and len(openings) == 40 and len(rooms) == 33

        host = next(o["host_wall_id"] for o in full["openings"] if o["host_wall_id"] and o["room_ids"])
        door = next(o for o in full["openings"] if o["host_wall_id"] == host and o["room_ids"])
        room_id = door["room_ids"][0]

        # ── object queries ────────────────────────────────────────────────
        for name, qid in (("wall", host), ("opening", door["id"]), ("room", room_id)):
            obj, nb, t = c.ok("cad_scene", {"path": drawing, "view": "object", "id": qid})
            metrics.append({"query": f"object:{name}", "bytes": nb, "elapsed_ms": round(t, 2)})
            assert obj["revision"] == rev, f"{name}: revision differs"
            assert obj["kind"] == name
            assert obj["object"]["id"] == qid
        w = c.ok("cad_scene", {"path": drawing, "view": "object", "id": host})[0]
        want_hosted = sorted(o["id"] for o in full["openings"] if o["host_wall_id"] == host)
        got_hosted = sorted(o["id"] for o in w["refs"]["openings"])
        assert got_hosted == want_hosted, (got_hosted, want_hosted)
        linked_rooms = set()
        for oid in want_hosted:
            linked_rooms.update(openings[oid]["room_ids"])
        assert sorted(r["id"] for r in w["refs"]["rooms"]) == sorted(linked_rooms)
        assert len(w["refs"]["footprint"]) == 4

        o = c.ok("cad_scene", {"path": drawing, "view": "object", "id": door["id"]})[0]
        assert o["refs"]["host_wall"]["id"] == host
        assert o["refs"]["left_room"]["id"] == door["left_room_id"]
        assert o["refs"]["right_room"]["id"] == door["right_room_id"]
        assert sorted(r["id"] for r in o["refs"]["rooms"]) == sorted(door["room_ids"])

        r = c.ok("cad_scene", {"path": drawing, "view": "object", "id": room_id})[0]
        want_open = sorted(x["id"] for x in full["openings"] if room_id in x["room_ids"])
        assert sorted(x["id"] for x in r["refs"]["openings"]) == want_open
        assert r["refs"]["walls"], "room must reference at least one wall"
        for tw in r["refs"]["walls"]:
            assert tw["id"] in walls, "room ref wall must exist in the same revision"
        text = c.err("cad_scene", {"path": drawing, "view": "object", "id": "wall-unknown"})
        assert "UNKNOWN_OBJECT" in text, text
        text = c.err("cad_scene", {"path": drawing, "view": "object"})
        assert "MISSING_ID" in text, text

        # ── range queries ─────────────────────────────────────────────────
        # whole drawing bbox → everything
        xs = [p[0] for room in full["rooms"] for p in room["polygon"]]
        ys = [p[1] for room in full["rooms"] for p in room["polygon"]]
        for wd in full["walls"]:
            (ax, ay), (bx, by) = seg_axis(wd)
            xs += [ax, bx]
            ys += [ay, by]
        big = [min(xs) - 10, min(ys) - 10, max(xs) + 10, max(ys) + 10]
        q, nb, t = c.ok("cad_scene", {"path": drawing, "view": "within", "bbox": big})
        metrics.append({"query": "within:all", "bytes": nb, "elapsed_ms": round(t, 2)})
        assert q["revision"] == rev
        assert q["counts"] == {"walls": 146, "openings": 40, "rooms": 33}, q["counts"]

        # small bbox around one door: opening + host wall + room
        cx, cy = door["center"]
        box = [cx - 200, cy - 200, cx + 200, cy + 200]
        q, nb, t = c.ok("cad_scene", {"path": drawing, "view": "within", "bbox": box})
        metrics.append({"query": "within:door", "bytes": nb, "elapsed_ms": round(t, 2)})
        got = {k: [x["id"] for x in q["items"][k]] for k in ("walls", "openings", "rooms")}
        assert door["id"] in got["openings"], got
        assert host in got["walls"], got
        assert any(rid in got["rooms"] for rid in door["room_ids"]), got
        # every returned item equals the full scene object of the same revision
        for kind, store in (("walls", walls), ("openings", openings), ("rooms", rooms)):
            for item in q["items"][kind]:
                assert item == store[item["id"]], f"{kind} item differs from full scene"
        # expected filter for openings and walls (bbox overlap) matches exactly
        want_open = sorted(o2["id"] for o2 in full["openings"]
                           if box[0] <= o2["center"][0] <= box[2] and box[1] <= o2["center"][1] <= box[3])
        assert sorted(got["openings"]) == want_open
        want_walls = sorted(w2["id"] for w2 in full["walls"] if (lambda b: not (b[2] < box[0] or box[2] < b[0] or b[3] < box[1] or box[3] < b[1]))(footprint_bbox(w2)))
        assert sorted(got["walls"]) == want_walls, (sorted(got["walls"]), want_walls)

        # near: opening center, radius 120 mm (door sits inside the wall
        # thickness; room boundaries are ~100 mm from the axis) → opening + its
        # rooms + its wall
        q, nb, t = c.ok("cad_scene", {"path": drawing, "view": "within", "near": {"x": cx, "y": cy, "radius_mm": 120}})
        metrics.append({"query": "near:door", "bytes": nb, "elapsed_ms": round(t, 2)})
        got = {k: [x["id"] for x in q["items"][k]] for k in ("walls", "openings", "rooms")}
        assert door["id"] in got["openings"]
        assert any(rid in got["rooms"] for rid in door["room_ids"]), got
        assert host in got["walls"], got
        assert q["query"]["near"]["radius_mm"] == 120
        # near a far-away point → nothing
        q, _, _ = c.ok("cad_scene", {"path": drawing, "view": "within", "near": {"x": min(xs) - 50000, "y": min(ys) - 50000, "radius_mm": 100}})
        assert q["counts"] == {"walls": 0, "openings": 0, "rooms": 0}, q["counts"]
        assert "MISSING_RANGE" in c.err("cad_scene", {"path": drawing, "view": "within"})
        assert "INVALID_BBOX" in c.err("cad_scene", {"path": drawing, "view": "within", "bbox": [10, 0, 0, 10]})

        # ── preview consistency: preview ids resolve in the same revision ──
        preview, nb, t = c.ok("cad_scene", {"path": drawing, "resize": {
            "base_revision": rev, "wall_id": host, "thickness_mm": walls[host]["left_mm"] + walls[host]["right_mm"] + 100}})
        metrics.append({"query": "resize:preview", "bytes": nb, "elapsed_ms": round(t, 2)})
        assert preview["revision"] == rev and preview["wall_before"]["id"] == host
        for item in preview["removed_rooms"]:
            assert item["id"] in rooms, "removed room must come from the same revision"
        for pair in preview["changed_openings"]:
            assert pair["before"]["id"] == pair["after"]["id"]
            assert pair["before"]["id"] in openings
        wobj = c.ok("cad_scene", {"path": drawing, "view": "object", "id": host})[0]
        assert wobj["object"] == walls[host]

        # ── metrics / regression fixture ─────────────────────────────────
        fixture = {
            "schema": "palpa.scene.query-regression/1",
            "source_sha256": full["source_sha256"],
            "revision": rev,
            "queries": metrics,
            "total_bytes": sum(m["bytes"] for m in metrics),
        }
        if record:
            Path(record).write_text(json.dumps(fixture, ensure_ascii=False, indent=1) + "\n")
            print("recorded", record)
        if check_file:
            want = json.loads(Path(check_file).read_text())
            assert want["revision"] == rev, "revision drifted from the recorded fixture"
            assert len(want["queries"]) == len(metrics)
            for a, b in zip(want["queries"], metrics):
                assert a["query"] == b["query"]
                assert a["bytes"] == b["bytes"], f"{a['query']}: bytes {b['bytes']} != recorded {a['bytes']}"
                if b["elapsed_ms"] > max(50.0, a["elapsed_ms"] * 10):
                    print(f"SLOW {b['query']}: {b['elapsed_ms']} ms vs recorded {a['elapsed_ms']} ms")
            print("fixture check PASS", check_file)
        print(json.dumps({"queries": len(metrics), "total_bytes": fixture["total_bytes"],
                          "max_ms": max(m["elapsed_ms"] for m in metrics)}))
        print("PASS", host, door["id"], room_id)
    finally:
        c.close()


if __name__ == "__main__":
    args = sys.argv[1:]
    record = check_file = None
    if "--record" in args:
        i = args.index("--record")
        record = args[i + 1]
        del args[i:i + 2]
    if "--check" in args:
        i = args.index("--check")
        check_file = args[i + 1]
        del args[i:i + 2]
    check(args[0], args[1], record, check_file)
