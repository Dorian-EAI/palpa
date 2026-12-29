//! Journaled wall-width edit transaction shared by the CLI and MCP.
//!
//! A transaction is identified by `operation_id` and pinned to the exact
//! preview the caller confirmed:
//!
//! * `base_revision` must equal the fresh scene revision of `source`
//!   (`REVISION_CONFLICT` otherwise);
//! * `confirm_preview` must equal the `after.revision` of a fresh preview of
//!   the same wall + thickness (`PREVIEW_MISMATCH` otherwise);
//! * a repeated `operation_id` with the same request returns the recorded
//!   result without touching the output (`replayed: true`); the same id with
//!   different parameters is `OPERATION_CONFLICT`;
//! * the output is a new file (never the source, never an existing file):
//!   the edit is applied in memory, written to a temp file, reopened and
//!   checked (native faces, base face lines, hosts, full scene vs the
//!   confirmed preview) before the temp file is renamed into place. Any
//!   failure leaves no output and no journal entry, and the source bytes are
//!   never modified.
use crate::scene_input::{scene_from_input, scene_from_path, SpaceInput, SCENE_TOL_MM};
use crate::wall;
use palpa_dwg::{wallgeom, writeback};
use palpa_schema::Registry;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub const JOURNAL_SCHEMA: &str = "palpa.edit.journal/1";

pub struct WallResizeRequest {
    pub source: PathBuf,
    pub out: PathBuf,
    /// Scene wall id (`wall-<source>-<handle>`) or the raw handle (`0xFF9E5`).
    pub wall: String,
    pub thickness_mm: f64,
    pub base_revision: String,
    pub confirm_preview: String,
    pub operation_id: String,
    pub schema_dir: PathBuf,
}

fn journal_path(out: &Path) -> PathBuf {
    let name = out
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "out".into());
    out.with_file_name(format!("{name}.ops.json"))
}

fn handle_hex(h: u64) -> String {
    format!("0x{h:X}")
}

fn approx(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

/// Apply one centred wall resize (`thickness/2` on both faces) and return the
/// transaction record. See module docs for the acceptance rules.
pub fn apply_wall_resize(req: &WallResizeRequest) -> Result<Value, String> {
    if req.operation_id.trim().is_empty() || req.operation_id.chars().any(|c| c.is_control()) {
        return Err("INVALID_OPERATION_ID: operation_id must be a non-empty printable string".into());
    }
    if !req.thickness_mm.is_finite() || req.thickness_mm <= 0.0 || req.thickness_mm > 10000.0 {
        return Err("INVALID_THICKNESS: thickness_mm must be > 0 and <= 10000".into());
    }
    if !req.source.is_file() {
        return Err(format!("SOURCE_MISSING: {}", req.source.display()));
    }
    let source_abs = std::fs::canonicalize(&req.source).map_err(|e| format!("SOURCE_MISSING: {e}"))?;
    let out_abs = if req.out.exists() {
        std::fs::canonicalize(&req.out).map_err(|e| format!("OUTPUT_INVALID: {e}"))?
    } else {
        let parent = req.out.parent().unwrap_or(Path::new("."));
        let parent = std::fs::canonicalize(parent).unwrap_or_else(|_| parent.to_path_buf());
        parent.join(req.out.file_name().ok_or("OUTPUT_INVALID: no file name")?)
    };
    if out_abs == source_abs {
        return Err("OUTPUT_IS_SOURCE: the output must be a new file, never the source drawing".into());
    }

    let jpath = journal_path(&req.out);
    let mut journal: Value = if jpath.exists() {
        let text = std::fs::read_to_string(&jpath).map_err(|e| format!("JOURNAL_READ: {e}"))?;
        let v: Value = serde_json::from_str(&text).map_err(|e| format!("JOURNAL_INVALID: {e}"))?;
        if v["schema"] != JOURNAL_SCHEMA {
            return Err("JOURNAL_INVALID: unknown journal schema".into());
        }
        v
    } else {
        json!({"schema": JOURNAL_SCHEMA, "ops": {}})
    };

    let source_bytes = std::fs::read(&source_abs).map_err(|e| format!("SOURCE_READ: {e}"))?;
    let source_sha = crate::sha256_hex(&source_bytes);
    let request_digest = crate::sha256_hex(
        json!({
            "source_sha256": source_sha,
            "wall": req.wall,
            "thickness_mm": req.thickness_mm,
            "base_revision": req.base_revision,
            "confirm_preview": req.confirm_preview,
            "operation_id": req.operation_id,
        })
        .to_string()
        .as_bytes(),
    );

    if let Some(rec) = journal["ops"].get(&req.operation_id) {
        if rec["request_digest"] != request_digest {
            return Err(
                "OPERATION_CONFLICT: operation_id already recorded with different parameters".into(),
            );
        }
        if !req.out.is_file() {
            return Err(format!(
                "OUTPUT_MISSING: journal records this operation but {} is absent",
                req.out.display()
            ));
        }
        let mut result = rec["result"].clone();
        result["replayed"] = json!(true);
        return Ok(result);
    }
    if req.out.exists() {
        return Err(format!(
            "OUTPUT_EXISTS: {} already exists and is not recorded in {}",
            req.out.display(),
            jpath.display()
        ));
    }

    let reg = Registry::load_dir(&req.schema_dir).map_err(|e| format!("SCHEMA_LOAD: {e}"))?;
    let snapshot = scene_from_path(&source_abs, &reg)?;
    if snapshot.source_sha256 != source_sha {
        return Err("REVISION_CONFLICT: drawing changed during read".into());
    }
    let base_rev = snapshot.scene["revision"].as_str().unwrap_or_default().to_string();
    if req.base_revision != base_rev {
        return Err("REVISION_CONFLICT: base_revision is stale; refresh cad_scene".into());
    }

    // Resolve the wall against the fresh scene: canonical id + handle.
    let walls_json = snapshot.scene["walls"].as_array().ok_or("BROKEN_SCENE")?;
    let resolved = walls_json.iter().find_map(|w| {
        let id = w["id"].as_str()?;
        let handle = w["handle"].as_str()?;
        (id == req.wall || handle.eq_ignore_ascii_case(&req.wall)).then(|| (id.to_string(), handle.to_string()))
    });
    let (wall_id, handle) = resolved.ok_or_else(|| format!("UNKNOWN_WALL: {}", req.wall))?;

    let preview = palpa_plan::scene::preview(
        &snapshot.source_sha256,
        &snapshot.space_revision,
        &snapshot.input.walls,
        &snapshot.input.openings,
        &snapshot.input.scene_skips(),
        &json!({"resize": {
            "base_revision": base_rev,
            "wall_id": wall_id,
            "thickness_mm": req.thickness_mm,
        }}),
    )?;
    let preview_after = preview["after"]["revision"].as_str().unwrap_or_default().to_string();
    if req.confirm_preview != preview_after {
        return Err(format!(
            "PREVIEW_MISMATCH: confirm_preview does not match a fresh preview (expected {preview_after})"
        ));
    }
    let wall_before = preview["wall_before"].clone();
    let wall_after = preview["wall_after"].clone();

    // Expected scene of the edited state, same digest convention as the preview.
    let idx = snapshot
        .input
        .walls
        .iter()
        .position(|w| w.handle.eq_ignore_ascii_case(&handle))
        .ok_or("UNKNOWN_WALL: wall missing from reconstruction input")?;
    let mut edited_walls = snapshot.input.walls.clone();
    let half = req.thickness_mm / 2.0;
    edited_walls[idx].left = half;
    edited_walls[idx].right = half;
    let edited_input = SpaceInput {
        walls: edited_walls,
        openings: snapshot.input.openings.clone(),
        skipped: snapshot.input.skipped.clone(),
    };
    let expected = scene_from_input(&snapshot.source_sha256, &snapshot.space_revision, &edited_input)?;
    if expected["revision"] != preview_after {
        return Err("PREVIEW_MISMATCH: expected scene digest differs from the preview".into());
    }

    // Apply in memory on a freshly loaded native document.
    let mut doc = writeback::load_doc(&source_abs)?;
    let blob = match writeback::read_entity_field_value(&doc, &handle, &req.schema_dir, "blob_raw")? {
        palpa_codec::Value::Bytes(b) => b,
        _ => return Err(format!("UNKNOWN_WALL: {handle} has no byte blob_raw")),
    };
    let before_geom = wallgeom::from_blob(&blob).ok_or_else(|| format!("UNKNOWN_WALL: {handle} blob decode failed"))?;
    let height = before_geom.height;
    let mut bridge = palpa_cad::bridge::from_acadrust(&doc);
    let report = wall::apply_wall_width(
        &mut doc,
        &mut bridge.drawing,
        &req.schema_dir,
        &handle,
        [half, half],
        height,
    )?;
    let face_move = report
        .face_lines
        .clone()
        .map_err(|e| format!("FACE_LINES_UNMATCHED: {e}"))?;
    if !face_move.moved || (face_move.native_entities == 0 && face_move.canvas_entities == 0) {
        return Err("FACE_LINES_UNMATCHED: no base wall face line was moved".into());
    }

    // Write to a temp sibling, reopen and verify, only then rename into place.
    if let Some(parent) = req.out.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| format!("OUTPUT_DIR: {e}"))?;
        }
    }
    let tmp = req.out.with_file_name(format!(
        ".{}.tmp-{}",
        req.out.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "out".into()),
        std::process::id()
    ));
    let _ = std::fs::remove_file(&tmp);
    let guard = TempGuard(tmp.clone());
    writeback::save_dwg(&doc, &tmp)?;
    let out_bytes = std::fs::read(&tmp).map_err(|e| format!("OUTPUT_READ: {e}"))?;

    verify_reopened(
        &tmp,
        &req.schema_dir,
        &reg,
        &handle,
        &wall_id,
        half,
        &before_geom,
        &face_move,
        &expected,
        &snapshot.scene,
    )?;

    // Rename temp -> out; on failure the temp file is removed by the guard.
    std::fs::rename(&tmp, &req.out).map_err(|e| format!("OUTPUT_WRITE: {e}"))?;
    guard.disarm();

    let out_sha = crate::sha256_hex(&out_bytes);
    let fm = &face_move;
    let result = json!({
        "operation_id": req.operation_id,
        "operation": "centered_wall_resize",
        "applied": true,
        "replayed": false,
        "dry_run": false,
        "requires_review": true,
        "source_sha256": source_sha,
        "out": req.out.display().to_string(),
        "out_sha256": out_sha,
        "bytes": out_bytes.len(),
        "base_revision": base_rev,
        "preview_revision": preview_after,
        "wall_before": wall_before,
        "wall_after": wall_after,
        "face_lines": {
            "moved": fm.moved,
            "matched_sides": fm.matched_sides(),
            "left": fm.left.as_ref().map(|s| json!({"from": s.from, "to": s.to,
                "handles": s.handles.iter().map(|h| handle_hex(*h)).collect::<Vec<_>>()})),
            "right": fm.right.as_ref().map(|s| json!({"from": s.from, "to": s.to,
                "handles": s.handles.iter().map(|h| handle_hex(*h)).collect::<Vec<_>>()})),
            "canvas_entities": fm.canvas_entities,
            "native_entities": fm.native_entities,
        },
        "native": {
            "changed_fields": report.changed_fields,
            "faces_mm": report.after.faces,
            "height_mm": report.after.height,
            "axis": [[report.after.start[0], report.after.start[1]], [report.after.end[0], report.after.end[1]]],
        },
        "hosts": {
            "wall_id": wall_id,
            "before": hosted_openings(&snapshot.scene, &handle),
            "after": hosted_openings(&expected, &handle),
        },
        "verified": {
            "native_faces": true,
            "face_lines": true,
            "hosts_preserved": true,
            "scene_matches_preview": true,
        },
        "journal": jpath.display().to_string(),
    });

    journal["ops"][&req.operation_id] = json!({
        "request_digest": request_digest,
        "source_sha256": result["source_sha256"],
        "wall": req.wall,
        "thickness_mm": req.thickness_mm,
        "base_revision": req.base_revision,
        "confirm_preview": req.confirm_preview,
        "result": result,
    });
    write_journal(&jpath, &journal)?;
    Ok(result)
}

/// Opening handles hosted by the wall whose handle is `wall_handle`
/// (scene ids embed the source digest, so match on the handle tail).
fn hosted_openings(scene: &Value, wall_handle: &str) -> Vec<String> {
    scene["openings"]
        .as_array()
        .map(|list| {
            list.iter()
                .filter(|o| {
                    o["host_wall_id"]
                        .as_str()
                        .and_then(|h| h.rsplit_once('-').map(|x| x.1))
                        == Some(wall_handle)
                })
                .filter_map(|o| o["handle"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

struct TempGuard(PathBuf);
impl TempGuard {
    fn disarm(mut self) {
        self.0 = PathBuf::new();
    }
}
impl Drop for TempGuard {
    fn drop(&mut self) {
        if !self.0.as_os_str().is_empty() {
            let _ = std::fs::remove_file(&self.0);
        }
    }
}

fn write_journal(path: &Path, journal: &Value) -> Result<(), String> {
    let tmp = path.with_file_name(format!(
        ".{}.tmp-{}",
        path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "journal".into()),
        std::process::id()
    ));
    std::fs::write(&tmp, serde_json::to_vec_pretty(journal).map_err(|e| e.to_string())?)
        .map_err(|e| format!("JOURNAL_WRITE: {e}"))?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("JOURNAL_WRITE: {e}")
    })
}

/// Reopen checks on the temp DWG: native blob faces/height/axis, measured base
/// face lines, hosted openings, and the full scene against the confirmed
/// preview's expected scene.
fn verify_reopened(
    tmp: &Path,
    schema_dir: &Path,
    reg: &Registry,
    handle: &str,
    wall_id: &str,
    half: f64,
    before_geom: &wallgeom::WallGeom,
    face_move: &wall::FaceMoveReport,
    expected: &Value,
    base_scene: &Value,
) -> Result<(), String> {
    let doc2 = writeback::load_doc(tmp).map_err(|e| format!("VERIFY_FAILED: reopen: {e}"))?;
    let blob2 = match writeback::read_entity_field_value(&doc2, handle, schema_dir, "blob_raw")
        .map_err(|e| format!("VERIFY_FAILED: native blob: {e}"))?
    {
        palpa_codec::Value::Bytes(b) => b,
        _ => return Err("VERIFY_FAILED: reopened blob_raw is not bytes".into()),
    };
    let g2 = wallgeom::from_blob(&blob2).ok_or("VERIFY_FAILED: reopened blob does not decode")?;
    if !approx(g2.faces[0], half, 1e-6) || !approx(g2.faces[1], half, 1e-6) {
        return Err(format!(
            "VERIFY_FAILED: native faces {:?} != [{half}, {half}]",
            g2.faces
        ));
    }
    if !approx(g2.height, before_geom.height, 1e-6) {
        return Err(format!(
            "VERIFY_FAILED: wall height changed {} -> {}",
            before_geom.height, g2.height
        ));
    }
    for i in 0..2 {
        if !approx(g2.start[i], before_geom.start[i], 1e-6) || !approx(g2.end[i], before_geom.end[i], 1e-6) {
            return Err("VERIFY_FAILED: wall axis moved".into());
        }
    }
    let bridge2 = palpa_cad::bridge::from_acadrust(&doc2);
    let (sx, sy) = (g2.start[0], g2.start[1]);
    let (ex, ey) = (g2.end[0], g2.end[1]);
    // Every base face line that was matched must be present and sit on the
    // requested face after reopening; sides without a base line are skipped.
    for h in face_move.handles() {
        if !doc2.entities().any(|e| e.common().handle.value() == h) {
            return Err(format!("VERIFY_FAILED: moved face line {h:#X} missing after reopen"));
        }
    }
    for (left_side, side) in [(true, &face_move.left), (false, &face_move.right)] {
        let Some(side) = side else { continue };
        let measured = wall::measure_side(&bridge2.drawing, (sx, sy), (ex, ey), left_side)
            .ok_or_else(|| format!("VERIFY_FAILED: reopened drawing lost the {} face line", if left_side { "left" } else { "right" }))?;
        let want = half;
        if !approx(measured, want, 0.5) {
            return Err(format!(
                "VERIFY_FAILED: reopened {} face line measures {measured}, expected {want}",
                if left_side { "left" } else { "right" }
            ));
        }
        let _ = side;
    }
    let reopened = scene_from_path(tmp, reg).map_err(|e| format!("VERIFY_FAILED: reopen scene: {e}"))?;
    // Scene ids embed the source digest, which necessarily differs for the
    // saved copy; compare the content behind the ids instead.
    let want = normalized_scene(expected);
    let got = normalized_scene(&reopened.scene);
    for key in ["walls", "openings", "rooms", "issues", "skipped"] {
        if got[key] != want[key] {
            return Err(format!(
                "VERIFY_FAILED: reopened {key} differ from the confirmed preview"
            ));
        }
    }
    if reopened.scene["tolerance_mm"] != json!(SCENE_TOL_MM.max(0.5)) {
        return Err("VERIFY_FAILED: unexpected tolerance".into());
    }
    let before_hosts = hosted_openings(base_scene, handle);
    let after_hosts = hosted_openings(&reopened.scene, handle);
    if before_hosts != after_hosts {
        return Err(format!(
            "VERIFY_FAILED: hosts of {wall_id} changed {before_hosts:?} -> {after_hosts:?}"
        ));
    }
    Ok(())
}

/// Strip source-scoped ids from a scene so a reopened copy (different file
/// digest) can be compared field-by-field with the confirmed preview.
fn normalized_scene(scene: &Value) -> Value {
    use std::collections::BTreeMap;
    let handle_tail = |v: &Value| -> Value {
        v.as_str()
            .map(|s| Value::String(s.rsplit_once('-').map(|x| x.1).unwrap_or(s).to_string()))
            .unwrap_or(Value::Null)
    };
    let rooms = scene["rooms"].as_array().cloned().unwrap_or_default();
    let ridx: BTreeMap<String, usize> = rooms
        .iter()
        .enumerate()
        .filter_map(|(i, r)| r["id"].as_str().map(|s| (s.to_string(), i)))
        .collect();
    let rref = |v: &Value| -> Value {
        v.as_str()
            .and_then(|s| ridx.get(s).copied())
            .map(|i| json!(i))
            .unwrap_or(Value::Null)
    };
    let walls: Vec<Value> = scene["walls"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|w| json!({"handle": w["handle"], "axis": w["axis"], "left_mm": w["left_mm"], "right_mm": w["right_mm"]}))
        .collect();
    let openings: Vec<Value> = scene["openings"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|o| {
            let mut refs: Vec<Value> = o["room_ids"].as_array().cloned().unwrap_or_default().iter().map(rref).collect();
            refs.sort_by_key(|v| v.as_u64().unwrap_or(u64::MAX));
            json!({
                "handle": o["handle"], "kind": o["kind"], "center": o["center"],
                "width_mm": o["width_mm"], "rotation_rad": o["rotation_rad"],
                "host": handle_tail(&o["host_wall_id"]), "host_assigned": o["host_assigned"],
                "rooms": refs, "left": rref(&o["left_room_id"]), "right": rref(&o["right_room_id"]),
            })
        })
        .collect();
    let rooms_n: Vec<Value> = rooms
        .iter()
        .map(|r| json!({"space_ref": r["space_ref"], "polygon": r["polygon"], "area_m2": r["area_m2"],
            "name": r["name"], "confirmed": r["confirmed"], "excluded": r["excluded"]}))
        .collect();
    json!({
        "walls": walls, "openings": openings, "rooms": rooms_n,
        "issues": scene["issues"], "skipped": scene["skipped"],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Option<PathBuf> {
        let p = writeback::workspace_root().join("out/exp_space/t1-src.dwg");
        p.is_file().then_some(p)
    }

    fn tmpdir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "palpa-edit-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    struct Ctx {
        src: PathBuf,
        schema_dir: PathBuf,
        base: String,
        wall_id: String,
        confirm: String,
        out: PathBuf,
    }

    fn context(tag: &str) -> Option<Ctx> {
        let src = sample()?;
        let dir = tmpdir(tag);
        let schema_dir = palpa_dwg::writeback::workspace_root().join("schema/classes");
        let reg = Registry::load_dir(&schema_dir).unwrap();
        let snap = scene_from_path(&src, &reg).unwrap();
        let base = snap.scene["revision"].as_str().unwrap().to_string();
        let target = snap.scene["walls"]
            .as_array()
            .unwrap()
            .iter()
            .find(|w| w["handle"] == "0xFF9E5")
            .cloned()
            .unwrap();
        let wall_id = target["id"].as_str().unwrap().to_string();
        let preview = palpa_plan::scene::preview(
            &snap.source_sha256,
            &snap.space_revision,
            &snap.input.walls,
            &snap.input.openings,
            &snap.input.scene_skips(),
            &json!({"resize": {"base_revision": base, "wall_id": wall_id, "thickness_mm": 300.0}}),
        )
        .unwrap();
        let confirm = preview["after"]["revision"].as_str().unwrap().to_string();
        Some(Ctx {
            src,
            schema_dir,
            base,
            wall_id,
            confirm,
            out: dir.join("edited.dwg"),
        })
    }

    impl Ctx {
        fn req(&self, operation_id: &str) -> WallResizeRequest {
            WallResizeRequest {
                source: self.src.clone(),
                out: self.out.clone(),
                wall: self.wall_id.clone(),
                thickness_mm: 300.0,
                base_revision: self.base.clone(),
                confirm_preview: self.confirm.clone(),
                operation_id: operation_id.into(),
                schema_dir: self.schema_dir.clone(),
            }
        }
    }

    #[test]
    fn journal_path_is_a_sibling() {
        assert_eq!(
            journal_path(Path::new("/a/b/w.dwg")),
            PathBuf::from("/a/b/w.dwg.ops.json")
        );
    }

    #[test]
    fn centered_wall_resize_is_journaled_idempotent_and_verified() {
        let Some(c) = context("tx") else {
            eprintln!("sample DWG absent; skipping");
            return;
        };
        let src_before = std::fs::read(&c.src).unwrap();

        // stale base revision is refused and writes nothing
        let stale = WallResizeRequest { base_revision: "old".into(), ..c.req("op-1") };
        let err = apply_wall_resize(&stale).unwrap_err();
        assert!(err.contains("REVISION_CONFLICT"), "{err}");
        assert!(!c.out.exists());

        // wrong confirmed preview is refused
        let wrong = WallResizeRequest { confirm_preview: "nope".into(), ..c.req("op-1") };
        let err = apply_wall_resize(&wrong).unwrap_err();
        assert!(err.contains("PREVIEW_MISMATCH"), "{err}");
        assert!(!c.out.exists());

        let req = c.req("op-1");
        let result = apply_wall_resize(&req).unwrap();
        assert_eq!(result["applied"], true);
        assert_eq!(result["replayed"], false);
        assert_eq!(result["verified"]["native_faces"], true);
        assert_eq!(result["verified"]["face_lines"], true);
        assert_eq!(result["verified"]["hosts_preserved"], true);
        assert_eq!(result["verified"]["scene_matches_preview"], true);
        assert_eq!(result["wall_after"]["left_mm"], 150.0);
        assert_eq!(result["wall_after"]["right_mm"], 150.0);
        assert!(c.out.is_file());
        let out_bytes = std::fs::read(&c.out).unwrap();
        assert!(!result["hosts"]["before"].as_array().unwrap().is_empty());

        // duplicate request: same result, output untouched (mtime and bytes)
        let mtime = std::fs::metadata(&c.out).unwrap().modified().unwrap();
        let replay = apply_wall_resize(&req).unwrap();
        assert_eq!(replay["replayed"], true);
        assert_eq!(replay["out_sha256"], result["out_sha256"]);
        assert_eq!(std::fs::metadata(&c.out).unwrap().modified().unwrap(), mtime);
        assert_eq!(std::fs::read(&c.out).unwrap(), out_bytes);

        // same operation id with different thickness: conflict, output untouched
        let conflict = WallResizeRequest { thickness_mm: 250.0, ..c.req("op-1") };
        let err = apply_wall_resize(&conflict).unwrap_err();
        assert!(err.contains("OPERATION_CONFLICT"), "{err}");
        assert_eq!(std::fs::read(&c.out).unwrap(), out_bytes);

        // a new operation cannot clobber an existing output file
        let other = c.req("op-2");
        let err = apply_wall_resize(&other).unwrap_err();
        assert!(err.contains("OUTPUT_EXISTS"), "{err}");

        // source untouched
        assert_eq!(std::fs::read(&c.src).unwrap(), src_before);
        let _ = std::fs::remove_dir_all(c.out.parent().unwrap());
    }

    #[test]
    fn unknown_wall_and_output_is_source_are_refused() {
        let Some(c) = context("tx2") else {
            eprintln!("sample DWG absent; skipping");
            return;
        };
        let unknown = WallResizeRequest { wall: "0xDEADBEEF".into(), ..c.req("op-u") };
        let err = apply_wall_resize(&unknown).unwrap_err();
        assert!(err.contains("UNKNOWN_WALL"), "{err}");
        let same = WallResizeRequest { out: c.src.clone(), ..c.req("op-u") };
        let err = apply_wall_resize(&same).unwrap_err();
        assert!(err.contains("OUTPUT_IS_SOURCE"), "{err}");
        assert!(!journal_path(&c.out).exists());
        let _ = std::fs::remove_dir_all(c.out.parent().unwrap());
    }
}
