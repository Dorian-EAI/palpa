"""Exercise real DWG → bundle → MCP dry-run without changing the drawing."""
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile


def check(binary, drawing):
    def call(**args):
        request = {"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                   "params": {"name": "cad_scene", "arguments": {"path": drawing, **args}}}
        output = subprocess.check_output([binary, "mcp"], text=True,
                                         input=json.dumps(request) + "\n", timeout=60)
        return json.loads(output)["result"]

    source = hashlib.sha256(Path(drawing).read_bytes()).hexdigest()
    with tempfile.TemporaryDirectory() as root:
        directory = Path(root) / "bundle"
        subprocess.run([binary, "space", drawing, "--scene-out", directory],
                       stdout=subprocess.DEVNULL, check=True, timeout=60)
        validator = Path(__file__).with_name("check-scene.mjs")
        subprocess.run(["node", validator, directory], check=True)
        scene = json.loads((directory / "scene.json").read_text())
        assert scene["source_sha256"] == source
        assert call(view="full")["structuredContent"] == scene
        walls = call(view="walls")["structuredContent"]
        host = next(o["host_wall_id"] for o in scene["openings"] if o["host_wall_id"] and o["room_ids"])
        wall = next(w for w in walls["items"] if w["id"] == host)
        op = {"base_revision": walls["revision"], "wall_id": host,
              "thickness_mm": wall["left_mm"] + wall["right_mm"] + 100}
        delta = call(resize=op)["structuredContent"]
        assert delta["dry_run"] and delta["wall_before"] == wall
        assert delta["wall_after"]["left_mm"] == op["thickness_mm"] / 2
        assert delta["after"]["revision"] != scene["revision"]
        assert call()["structuredContent"]["revision"] == scene["revision"]
        op["base_revision"] = delta["after"]["revision"]
        rejected = call(resize=op)
        assert rejected["isError"] and "REVISION_CONFLICT" in rejected["content"][0]["text"]
        assert hashlib.sha256(Path(drawing).read_bytes()).hexdigest() == source
        print("PASS", wall["handle"], {k: len(delta[k]) for k in
              ("removed_rooms", "added_rooms", "changed_openings", "issues_added", "issues_removed")})
        with (directory / "floor.svg").open("ab") as out:
            out.write(b" ")
        bad = subprocess.run(["node", validator, directory], capture_output=True)
        assert bad.returncode and b"byte count mismatch" in bad.stderr


if __name__ == "__main__":
    check(*sys.argv[1:])
