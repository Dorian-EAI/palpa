"""Exercise the MCP cad_edit wall-resize transaction end to end.

Usage: python3 tools/check-edit-mcp.py BINARY DRAWING

Checks: stale base revision refused, wrong confirmed preview refused, viewer
role denied, apply writes a NEW DWG (source unchanged), reopen verifies native
faces / base face lines / hosts / full scene, duplicate operation id replays
without rewriting, conflicting reuse of the id is refused, a fresh operation
cannot clobber the output, and the output re-reads through cad_scene with the
new wall faces.
"""
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile


def mcp_call(binary, name, arguments, role=None):
    request = {"jsonrpc": "2.0", "id": 1, "method": "tools/call",
               "params": {"name": name, "arguments": arguments}}
    cmd = [binary, "mcp"] + (["--role", role] if role else [])
    output = subprocess.check_output(cmd, text=True,
                                     input=json.dumps(request) + "\n", timeout=120)
    return json.loads(output)["result"]


def ok(result):
    assert not result.get("isError"), result["content"][0]["text"]
    return result["structuredContent"]


def err(result):
    assert result.get("isError"), "expected an error result"
    return result["content"][0]["text"]


def check(binary, drawing):
    source_sha = hashlib.sha256(Path(drawing).read_bytes()).hexdigest()
    summary = ok(mcp_call(binary, "cad_scene", {"path": drawing}))
    walls = ok(mcp_call(binary, "cad_scene", {"path": drawing, "view": "walls"}))
    full = ok(mcp_call(binary, "cad_scene", {"path": drawing, "view": "full"}))
    host = next(o["host_wall_id"] for o in full["openings"] if o["host_wall_id"] and o["room_ids"])
    wall = next(w for w in walls["items"] if w["id"] == host)
    thickness = wall["left_mm"] + wall["right_mm"] + 100
    base = walls["revision"]
    assert base == summary["revision"]

    preview = ok(mcp_call(binary, "cad_scene", {
        "path": drawing,
        "resize": {"base_revision": base, "wall_id": host, "thickness_mm": thickness},
    }))
    confirm = preview["after"]["revision"]
    assert preview["dry_run"] and preview["wall_after"]["left_mm"] == thickness / 2

    with tempfile.TemporaryDirectory() as root:
        out = str(Path(root) / "edited.dwg")
        base_args = {"path": drawing, "out": out, "op": "wall_resize", "wall": host,
                     "thickness_mm": thickness, "base_revision": base,
                     "confirm_preview": confirm, "operation_id": "check-1"}

        # viewer cannot edit; stale base and wrong preview are refused
        text = err(mcp_call(binary, "cad_edit", base_args, role="viewer"))
        assert "PERMISSION_DENIED" in text, text
        text = err(mcp_call(binary, "cad_edit", {**base_args, "base_revision": "stale"}))
        assert "REVISION_CONFLICT" in text, text
        text = err(mcp_call(binary, "cad_edit", {**base_args, "confirm_preview": "nope"}))
        assert "PREVIEW_MISMATCH" in text, text
        text = err(mcp_call(binary, "cad_edit", {**base_args, "out": drawing}))
        assert "OUTPUT_IS_SOURCE" in text, text
        assert not Path(out).exists(), "refusals must not create the output"

        applied = ok(mcp_call(binary, "cad_edit", base_args))
        assert applied["applied"] and not applied["replayed"], applied
        assert applied["verified"] == {"native_faces": True, "face_lines": True,
                                       "hosts_preserved": True, "scene_matches_preview": True}, applied
        assert applied["preview_revision"] == confirm
        assert applied["wall_after"]["left_mm"] == thickness / 2
        assert Path(out).is_file()
        assert hashlib.sha256(Path(drawing).read_bytes()).hexdigest() == source_sha, "source changed"
        assert Path(out + ".ops.json").is_file()
        out_bytes = Path(out).read_bytes()

        # duplicate: recorded result, no rewrite; conflict: refused
        replay = ok(mcp_call(binary, "cad_edit", base_args))
        assert replay["replayed"] is True and replay["out_sha256"] == applied["out_sha256"]
        assert Path(out).read_bytes() == out_bytes
        text = err(mcp_call(binary, "cad_edit", {**base_args, "thickness_mm": thickness + 50}))
        assert "OPERATION_CONFLICT" in text, text
        text = err(mcp_call(binary, "cad_edit", {**base_args, "operation_id": "check-2"}))
        assert "OUTPUT_EXISTS" in text, text
        assert Path(out).read_bytes() == out_bytes

        # reopened output reads back through cad_scene with the new faces
        reopened = ok(mcp_call(binary, "cad_scene", {"path": out, "view": "walls"}))
        w2 = next(w for w in reopened["items"] if w["handle"] == wall["handle"])
        assert w2["left_mm"] == thickness / 2 and w2["right_mm"] == thickness / 2, w2
        assert w2["axis"] == wall["axis"], "axis moved"
        after_full = ok(mcp_call(binary, "cad_scene", {"path": out, "view": "full"}))
        assert after_full["source_sha256"] != full["source_sha256"]
        assert hashlib.sha256(Path(out).read_bytes()).hexdigest() == applied["out_sha256"]

        print("PASS", wall["handle"], "thickness", thickness,
              "rooms", preview["before"]["rooms"], "->", preview["after"]["rooms"],
              "hosts", len(applied["hosts"]["before"]),
              "face_sides", applied["face_lines"]["matched_sides"])


if __name__ == "__main__":
    check(*sys.argv[1:])
