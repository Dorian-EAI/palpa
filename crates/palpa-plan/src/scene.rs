//! Source-scoped, read-only architectural scene shared by CLI and MCP.
use crate::space::{self, Opening, Reconstruction, Wall};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Boundary digest of a room polygon: ignores start vertex, winding and a
/// repeated closing point; exact float bits, so any geometric change changes it.
pub fn room_digest(poly: &[(f64, f64)]) -> String {
    let mut pts: Vec<_> = poly
        .iter()
        .map(|&(x, y)| (x.to_bits(), y.to_bits()))
        .collect();
    if pts.len() > 1 && pts.first() == pts.last() {
        pts.pop();
    }
    let n = pts.len();
    let first = pts.iter().min();
    let ring = pts
        .iter()
        .enumerate()
        .filter(|(_, p)| Some(*p) == first)
        .flat_map(|(i, _)| {
            [1, n - 1].map(|step| (0..n).map(|j| pts[(i + j * step) % n]).collect::<Vec<_>>())
        })
        .min()
        .unwrap_or_default();
    digest(&serde_json::to_vec(&ring).unwrap())
}

// Ignore polygon start vertex and winding. Never use area rank as identity.
fn room_id(source: &str, poly: &[(f64, f64)]) -> String {
    format!("room-{source}-{}", room_digest(poly))
}

pub fn build(
    source: &str,
    space_revision: &str,
    tol: f64,
    walls: &[Wall],
    openings: &[Opening],
    rec: &Reconstruction,
    skipped: &[Value],
) -> Result<Value, String> {
    if !tol.is_finite() || tol <= 0. {
        return Err("INVALID_TOLERANCE".into());
    }
    let wid = |h: &str| format!("wall-{source}-{h}");
    let oid = |h: &str| format!("opening-{source}-{h}");
    let ids: Vec<_> = rec
        .rooms
        .iter()
        .map(|r| room_id(source, &r.polygon))
        .collect();
    let rooms: Vec<_> = rec
        .rooms
        .iter()
        .enumerate()
        .map(|(i, r)| {
            json!({
                "id":ids[i],
                "space_ref":format!("room#{}",i+1),
                "polygon":r.polygon,
                "area_m2":r.area_m2,
                "name":r.name,
                "confirmed":r.confirmed,
                "excluded":r.excluded
            })
        })
        .collect();
    let walls: Vec<_> = walls
        .iter()
        .map(|w| {
            json!({
                "id":wid(&w.handle),
                "handle":w.handle,
                "axis":[w.a,w.b],
                "left_mm":w.left,
                "right_mm":w.right
            })
        })
        .collect();
    let rotations: BTreeMap<_, _> = openings.iter().map(|o| (&o.handle, o.rotation)).collect();
    let mut openings_out = Vec::new();
    for d in &rec.doors {
        let side = |idx: Option<usize>| {
            idx.map(|i| ids.get(i).ok_or("BROKEN_ROOM_REFERENCE"))
                .transpose()
        };
        let (l, r) = (side(d.rooms.0)?, side(d.rooms.1)?);
        let linked: BTreeSet<_> = [l, r].into_iter().flatten().collect();
        openings_out.push(json!({
            "id":oid(&d.handle),
            "handle":d.handle,
            "kind":if d.kind==0{"door"}else{"window"},
            "center":d.center,
            "width_mm":d.width,
            "rotation_rad":rotations.get(&d.handle).ok_or("UNKNOWN_OPENING")?,
            "host_wall_id":d.wall.as_deref().map(wid),
            "host_assigned":d.host_assigned,
            "room_ids":linked,
            "left_room_id":l,
            "right_room_id":r
        }));
    }
    let mut seen = BTreeSet::new();
    for obj in walls.iter().chain(&rooms).chain(&openings_out) {
        if !seen.insert(obj["id"].as_str().unwrap()) {
            return Err("DUPLICATE_SCENE_ID".into());
        }
    }
    if openings_out.len() != openings.len()
        || openings_out
            .iter()
            .filter_map(|d| d["host_wall_id"].as_str())
            .any(|h| !seen.contains(h))
    {
        return Err("BROKEN_OPENING_REFERENCE".into());
    }
    let issues: Vec<_> = rec
        .issues
        .iter()
        .map(|i| json!({"code":i.code,"source_refs":i.refs,"bbox":i.bbox,"detail":i.detail}))
        .collect();
    let mut scene = json!({
        "schema":"palpa.scene/1",
        "source_sha256":source,
        "space_revision":space_revision,
        "tolerance_mm":tol.max(0.5),
        "coordinates":{"frame":"dwg_model",
        "length":"mm",
        "area":"m2",
        "y":"up"},
        "walls":walls,
        "openings":openings_out,
        "rooms":rooms,
        "issues":issues,
        "skipped":skipped,
        "status":"reconstructed"
    });
    scene["revision"] = json!(digest(&serde_json::to_vec(&scene).unwrap()));
    Ok(scene)
}

/// Simulate a centred wall resize on the unpatched source. Reconstruct the
/// whole graph because a wall junction may change distant connected faces.
pub fn preview(
    source: &str,
    space_revision: &str,
    walls: &[Wall],
    openings: &[Opening],
    skipped: &[Value],
    args: &Value,
) -> Result<Value, String> {
    let snapshot = |ws: &[Wall]| {
        build(
            source,
            space_revision,
            2.,
            ws,
            openings,
            &space::reconstruct(ws, openings, 2.),
            skipped,
        )
    };
    let before = snapshot(walls)?;
    let summary = |s: &Value| {
        json!({
            "revision":s["revision"],
            "walls":s["walls"].as_array().unwrap().len(),
            "openings":s["openings"].as_array().unwrap().len(),
            "rooms":s["rooms"].as_array().unwrap().len(),
            "issues":s["issues"].as_array().unwrap().len(),
            "skipped":skipped.len()
        })
    };
    if args.get("resize").is_none() {
        return match args
            .get("view")
            .and_then(Value::as_str)
            .unwrap_or("summary")
        {
            "summary" => Ok(summary(&before)),
            "full" => Ok(before),
            k @ ("walls" | "rooms" | "openings" | "issues" | "skipped") => {
                Ok(json!({"revision":before["revision"],"items":before[k]}))
            }
            "object" => {
                let id = args
                    .get("id")
                    .and_then(Value::as_str)
                    .ok_or("MISSING_ID: view=object needs `id`")?;
                query_object(&before, id)
            }
            "within" => query_within(&before, args),
            _ => Err("INVALID_VIEW".into()),
        };
    }
    let op = &args["resize"];
    if op.get("base_revision") != Some(&before["revision"]) {
        return Err("REVISION_CONFLICT: refresh cad_scene".into());
    }
    let width = op["thickness_mm"]
        .as_f64()
        .filter(|x| x.is_finite() && *x > 0. && *x <= 10000.)
        .ok_or("INVALID_THICKNESS")?;
    let id = op["wall_id"].as_str().ok_or("MISSING_WALL_ID")?;
    let i = before["walls"]
        .as_array()
        .unwrap()
        .iter()
        .position(|w| w["id"] == id)
        .ok_or("UNKNOWN_WALL")?;
    let mut edited = walls.to_vec();
    edited[i].left = width / 2.;
    edited[i].right = width / 2.;
    let after = snapshot(&edited)?;
    let index = |s: &Value, key: &str| {
        s[key]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| (v["id"].as_str().unwrap().to_owned(), v.clone()))
            .collect::<BTreeMap<_, _>>()
    };
    let old = index(&before, "rooms");
    let new = index(&after, "rooms");
    let removed: Vec<_> = old
        .values()
        .filter(|r| !new.contains_key(r["id"].as_str().unwrap()))
        .collect();
    let added: Vec<_> = new
        .values()
        .filter(|r| !old.contains_key(r["id"].as_str().unwrap()))
        .collect();
    let changed: Vec<_> = before["openings"]
        .as_array()
        .unwrap()
        .iter()
        .zip(after["openings"].as_array().unwrap())
        .filter(|(a, b)| a != b)
        .map(|(a, b)| json!({"before":a,"after":b}))
        .collect();
    let issue_delta = |a: &Value, b: &Value| {
        let known: BTreeSet<_> = b["issues"]
            .as_array()
            .unwrap()
            .iter()
            .map(Value::to_string)
            .collect();
        a["issues"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|v| !known.contains(&v.to_string()))
            .cloned()
            .collect::<Vec<_>>()
    };
    Ok(json!({
        "revision": before["revision"], "dry_run":true,
        "operation":"centered_wall_resize","validation":"geometry_only",
        "requires_review":true,"room_count_changed":old.len()!=new.len(),
        "before":summary(&before),"after":summary(&after),
        "wall_before":before["walls"][i],"wall_after":after["walls"][i],
        "removed_rooms":removed,"added_rooms":added,"changed_openings":changed,
        "issues_added":issue_delta(&after,&before),"issues_removed":issue_delta(&before,&after)
    }))
}

/// A room boundary pair from the before/after scenes counts as the same room
/// reshaped only when the two polygons overlap at least this share of each.
pub(crate) const MATCH_SHARE: f64 = 0.15;
/// Below this IoU a 1:1 boundary change is still reported but flagged.
pub(crate) const CONFIDENT_IOU: f64 = 0.8;
/// A 1:1 reshape that BOTH loses and gains more than 0.01 m² has a local
/// step/notch (e.g. a thickened wall meeting a neighbouring face); keep it for
/// human confirmation instead of silently accepting it as a clean shift.
const SEAM_STEP_M2: f64 = 0.01;
/// Rooms whose nearest boundary point is farther than this from the wall axis
/// are "distant": a resize must not touch them at all.
pub const DISTANT_WALL_MM: f64 = 1500.0;

pub(crate) fn poly_of(room: &Value) -> Vec<(f64, f64)> {
    room["polygon"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|p| Some((p[0].as_f64()?, p[1].as_f64()?)))
                .collect()
        })
        .unwrap_or_default()
}

pub(crate) fn poly_area(p: &[(f64, f64)]) -> f64 {
    let n = p.len();
    if n < 3 {
        return 0.0;
    }
    let mut s = 0.0;
    for i in 0..n {
        let (x1, y1) = p[i];
        let (x2, y2) = p[(i + 1) % n];
        s += x1 * y2 - x2 * y1;
    }
    s.abs() / 2.0
}

pub(crate) fn poly_bbox(p: &[(f64, f64)]) -> (f64, f64, f64, f64) {
    let mut b = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for &(x, y) in p {
        b.0 = b.0.min(x);
        b.1 = b.1.min(y);
        b.2 = b.2.max(x);
        b.3 = b.3.max(y);
    }
    b
}

pub(crate) fn point_in_poly(x: f64, y: f64, p: &[(f64, f64)]) -> bool {
    let n = p.len();
    let mut inside = false;
    let mut j = n - 1;
    for i in 0..n {
        let (xi, yi) = p[i];
        let (xj, yj) = p[j];
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Deterministic grid estimate of the intersection area of two polygons.
pub(crate) fn overlap_area(a: &[(f64, f64)], b: &[(f64, f64)]) -> f64 {
    let (ax0, ay0, ax1, ay1) = poly_bbox(a);
    let (bx0, by0, bx1, by1) = poly_bbox(b);
    let (x0, y0, x1, y1) = (ax0.max(bx0), ay0.max(by0), ax1.min(bx1), ay1.min(by1));
    if x1 <= x0 || y1 <= y0 {
        return 0.0;
    }
    let step = ((x1 - x0).max(y1 - y0) / 240.0).max(5.0);
    let nx = (((x1 - x0) / step).ceil() as usize).max(1);
    let ny = (((y1 - y0) / step).ceil() as usize).max(1);
    let mut n = 0usize;
    for i in 0..nx {
        let x = x0 + (i as f64 + 0.5) * (x1 - x0) / nx as f64;
        for j in 0..ny {
            let y = y0 + (j as f64 + 0.5) * (y1 - y0) / ny as f64;
            if point_in_poly(x, y, a) && point_in_poly(x, y, b) {
                n += 1;
            }
        }
    }
    n as f64 * ((x1 - x0) / nx as f64) * ((y1 - y0) / ny as f64)
}

/// Deterministic grid area estimate using the same sampling density as
/// `overlap_area`, so `lost = area - overlap` and `gained` stay consistent and
/// non-negative.
pub(crate) fn grid_area(poly: &[(f64, f64)]) -> f64 {
    let (x0, y0, x1, y1) = poly_bbox(poly);
    if x1 <= x0 || y1 <= y0 {
        return 0.0;
    }
    let step = ((x1 - x0).max(y1 - y0) / 240.0).max(5.0);
    let nx = (((x1 - x0) / step).ceil() as usize).max(1);
    let ny = (((y1 - y0) / step).ceil() as usize).max(1);
    let mut n = 0usize;
    for i in 0..nx {
        let x = x0 + (i as f64 + 0.5) * (x1 - x0) / nx as f64;
        for j in 0..ny {
            let y = y0 + (j as f64 + 0.5) * (y1 - y0) / ny as f64;
            if point_in_poly(x, y, poly) {
                n += 1;
            }
        }
    }
    n as f64 * ((x1 - x0) / nx as f64) * ((y1 - y0) / ny as f64)
}

fn dist_point_seg(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l2 = dx * dx + dy * dy;
    if l2 <= 0.0 {
        return (p.0 - a.0).hypot(p.1 - a.1);
    }
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / l2).clamp(0.0, 1.0);
    (p.0 - (a.0 + t * dx)).hypot(p.1 - (a.1 + t * dy))
}

fn wall_axis(scene: &Value, wall_id: &str) -> Option<((f64, f64), (f64, f64))> {
    let w = scene["walls"]
        .as_array()?
        .iter()
        .find(|w| w["id"].as_str() == Some(wall_id))?;
    let a = (w["axis"][0][0].as_f64()?, w["axis"][0][1].as_f64()?);
    let b = (w["axis"][1][0].as_f64()?, w["axis"][1][1].as_f64()?);
    Some((a, b))
}

fn dist_to_wall(poly: &[(f64, f64)], a: (f64, f64), b: (f64, f64)) -> f64 {
    poly.iter()
        .map(|&p| dist_point_seg(p, a, b))
        .fold(f64::INFINITY, f64::min)
}

/// Classify the room boundary changes between `before` and `after` scenes for
/// one wall resize. Boundary identity is exact (polygon digest), so any
/// reshape yields a new id; this groups removed/added rooms into
/// `boundary_change` (1:1), `split` (1→N), `merge` (N→1) and unmatched
/// cases, flags every ambiguous or low-confidence case with
/// `pending_confirmation`, and reports rooms far from the wall as anomalies.
pub fn classify_rooms(before: &Value, after: &Value, wall_id: &str) -> Result<Value, String> {
    let (a, b) = wall_axis(before, wall_id).ok_or("UNKNOWN_WALL")?;
    let old: Vec<Value> = before["rooms"].as_array().cloned().unwrap_or_default();
    let new: Vec<Value> = after["rooms"].as_array().cloned().unwrap_or_default();
    let old_ids: BTreeSet<&str> = old.iter().filter_map(|r| r["id"].as_str()).collect();
    let new_ids: BTreeSet<&str> = new.iter().filter_map(|r| r["id"].as_str()).collect();
    let removed: Vec<&Value> = old
        .iter()
        .filter(|r| !new_ids.contains(r["id"].as_str().unwrap_or("")))
        .collect();
    let added: Vec<&Value> = new
        .iter()
        .filter(|r| !old_ids.contains(r["id"].as_str().unwrap_or("")))
        .collect();
    let unchanged: Vec<Value> = old
        .iter()
        .filter(|r| new_ids.contains(r["id"].as_str().unwrap_or("")))
        .map(|r| json!({"id": r["id"], "space_ref": r["space_ref"], "area_m2": r["area_m2"]}))
        .collect();

    let poly_cache = |rooms: &[&Value]| -> Vec<Vec<(f64, f64)>> { rooms.iter().map(|r| poly_of(r)).collect() };
    let old_polys = poly_cache(&removed);
    let new_polys = poly_cache(&added);
    let old_areas: Vec<f64> = old_polys.iter().map(|p| grid_area(p)).collect();
    let new_areas: Vec<f64> = new_polys.iter().map(|p| grid_area(p)).collect();

    // Pairwise overlap (only where the bounding boxes intersect).
    let mut pairs: Vec<(usize, usize, f64)> = Vec::new();
    for (i, op) in old_polys.iter().enumerate() {
        let ob = poly_bbox(op);
        for (j, np) in new_polys.iter().enumerate() {
            let nb = poly_bbox(np);
            if ob.2 <= nb.0 || nb.2 <= ob.0 || ob.3 <= nb.1 || nb.3 <= ob.1 {
                continue;
            }
            let ov = overlap_area(op, np);
            if ov > 0.0 {
                pairs.push((i, j, ov));
            }
        }
    }
    let matched = |ov: f64, old_area: f64, new_area: f64| -> bool {
        ov / old_area.max(1.0) >= MATCH_SHARE && ov / new_area.max(1.0) >= MATCH_SHARE
    };
    // Bidirectional boundary change (both lost and gained area) ⇒ potential seam step.
    let mut pair_ov: BTreeMap<(usize, usize), f64> = BTreeMap::new();
    let mut pair_pending: BTreeMap<(usize, usize), bool> = BTreeMap::new();
    for &(i, j, ov) in &pairs {
        pair_ov.insert((i, j), ov);
        let lost = old_areas[i] - ov;
        let gained = new_areas[j] - ov;
        pair_pending.insert((i, j), lost > SEAM_STEP_M2 * 1e4 && gained > SEAM_STEP_M2 * 1e4);
    }
    let pair_info = |i: usize, j: usize, ov: f64| -> Value {
        let old_area = old_areas[i];
        let new_area = new_areas[j];
        let iou = ov / (old_area + new_area - ov).max(1.0);
        json!({
            "id": added[j]["id"], "space_ref": added[j]["space_ref"],
            "area_m2": added[j]["area_m2"],
            "overlap_m2": (ov / 1e4).round() / 100.0,
            "overlap_frac_old": ((ov / old_area.max(1.0)) * 1000.0).round() / 1000.0,
            "overlap_frac_new": ((ov / new_area.max(1.0)) * 1000.0).round() / 1000.0,
            "iou": (iou * 1000.0).round() / 1000.0,
        })
    };

    let mut removed_out = Vec::new();
    let mut removed_matches: Vec<Vec<usize>> = vec![Vec::new(); removed.len()];
    let mut removed_iou: Vec<BTreeMap<usize, f64>> = vec![BTreeMap::new(); removed.len()];
    for (i, r) in removed.iter().enumerate() {
        let ms: Vec<(usize, f64)> = pairs
            .iter()
            .filter(|(pi, pj, ov)| *pi == i && matched(*ov, old_areas[i], new_areas[*pj]))
            .map(|(_, pj, ov)| (*pj, *ov))
            .collect();
        let mut matches = Vec::new();
        for (j, ov) in &ms {
            matches.push(pair_info(i, *j, *ov));
            removed_iou[i].insert(*j, ov / (old_areas[i] + new_areas[*j] - ov).max(1.0));
        }
        removed_matches[i] = ms.iter().map(|(j, _)| *j).collect();
        let (classification, pending) = match ms.len() {
            0 => ("vanished", true),
            1 => {
                let iou = removed_iou[i].values().next().copied().unwrap_or(0.0);
                let j = removed_matches[i][0];
                ("boundary_change", iou < CONFIDENT_IOU || pair_pending.get(&(i, j)) == Some(&true))
            }
            _ => ("split", true),
        };
        let d = dist_to_wall(&old_polys[i], a, b);
        let (x0, y0, x1, y1) = poly_bbox(&old_polys[i]);
        let lost_m2 = ((old_areas[i] - ms.iter().map(|(_, ov)| *ov).sum::<f64>()).max(0.0) / 1e6 * 1000.0).round() / 1000.0;
        let gained_m2 = (ms.iter().map(|(j, ov)| (new_areas[*j] - ov).max(0.0)).sum::<f64>() / 1e6 * 1000.0).round() / 1000.0;
        removed_out.push(json!({
            "id": r["id"], "space_ref": r["space_ref"], "area_m2": r["area_m2"],
            "bbox": [x0, y0, x1, y1], "distance_to_wall_mm": (d * 10.0).round() / 10.0,
            "classification": classification, "pending_confirmation": pending,
            "lost_m2": lost_m2, "gained_m2": gained_m2,
            "matches": matches,
        }));
    }

    // A removed room whose single match is shared with another removed room is
    // one half of a merge, not a plain 1:1 reshape.
    for i in 0..removed_out.len() {
        if removed_matches[i].len() == 1 {
            let j = removed_matches[i][0];
            let sharers = removed_matches.iter().filter(|m| m.contains(&j)).count();
            if sharers > 1 {
                removed_out[i]["classification"] = json!("merge_part");
                removed_out[i]["pending_confirmation"] = json!(true);
            }
        }
    }

    let mut added_out = Vec::new();
    let mut anomalies: Vec<Value> = Vec::new();
    for (j, r) in added.iter().enumerate() {
        let ms: Vec<(usize, f64)> = pairs
            .iter()
            .filter(|(pi, pj, ov)| *pj == j && matched(*ov, old_areas[*pi], new_areas[j]))
            .map(|(pi, _, ov)| (*pi, *ov))
            .collect();
        let mut matches = Vec::new();
        let mut ious = Vec::new();
        for (i, ov) in &ms {
            let mut info = pair_info(*i, j, *ov);
            info["id"] = removed[*i]["id"].clone();
            info["space_ref"] = removed[*i]["space_ref"].clone();
            info["area_m2"] = removed[*i]["area_m2"].clone();
            matches.push(info);
            ious.push(removed_iou[*i].get(&j).copied().unwrap_or(0.0));
        }
        let (classification, pending) = match ms.len() {
            0 => ("new_unmatched", true),
            1 => {
                let i = ms[0].0;
                let iou = ious[0];
                if removed_matches[i].len() > 1 {
                    ("split_child", true)
                } else {
                    let seam = pair_pending.get(&(i, j)) == Some(&true);
                    ("boundary_change", iou < CONFIDENT_IOU || seam)
                }
            }
            _ => ("merge", true),
        };
        let d = dist_to_wall(&new_polys[j], a, b);
        let (x0, y0, x1, y1) = poly_bbox(&new_polys[j]);
        if d > DISTANT_WALL_MM {
            anomalies.push(json!({
                "kind": "distant_room_changed", "side": "added", "id": r["id"],
                "space_ref": r["space_ref"], "distance_to_wall_mm": (d * 10.0).round() / 10.0,
                "bbox": [x0, y0, x1, y1],
            }));
        }
        added_out.push(json!({
            "id": r["id"], "space_ref": r["space_ref"], "area_m2": r["area_m2"],
            "bbox": [x0, y0, x1, y1], "distance_to_wall_mm": (d * 10.0).round() / 10.0,
            "classification": classification, "pending_confirmation": pending,
            "matches": matches,
        }));
    }
    for (i, r) in removed.iter().enumerate() {
        let d = dist_to_wall(&old_polys[i], a, b);
        if d > DISTANT_WALL_MM {
            let (x0, y0, x1, y1) = poly_bbox(&old_polys[i]);
            anomalies.push(json!({
                "kind": "distant_room_changed", "side": "removed", "id": r["id"],
                "space_ref": r["space_ref"], "distance_to_wall_mm": (d * 10.0).round() / 10.0,
                "bbox": [x0, y0, x1, y1],
            }));
        }
    }
    let count = |key: &str, want: &str| {
        removed_out
            .iter()
            .chain(added_out.iter())
            .filter(|r| r[key] == want)
            .count()
    };
    let pending = removed_out
        .iter()
        .chain(added_out.iter())
        .filter(|r| r["pending_confirmation"] == true)
        .count();
    Ok(json!({
        "schema": "palpa.scene.review.classification/1",
        "wall_id": wall_id,
        "summary": {
            "unchanged_rooms": unchanged.len(),
            "removed_rooms": removed.len(),
            "added_rooms": added.len(),
            "boundary_change": count("classification", "boundary_change"),
            "split": count("classification", "split"),
            "split_child": count("classification", "split_child"),
            "merge": count("classification", "merge"),
            "merge_part": count("classification", "merge_part"),
            "vanished": count("classification", "vanished"),
            "new_unmatched": count("classification", "new_unmatched"),
            "pending_confirmation": pending,
            "anomalies": anomalies.len(),
        },
        "removed": removed_out,
        "added": added_out,
        "unchanged": unchanged,
        "anomalies": anomalies,
        "requires_review": true,
    }))
}

// ── Object / range queries (same revision, same ids as the scene) ─────────

fn seg_seg_dist(a: (f64, f64), b: (f64, f64), c: (f64, f64), d: (f64, f64)) -> f64 {
    let cross = |o: (f64, f64), p: (f64, f64), q: (f64, f64)| -> f64 {
        (p.0 - o.0) * (q.1 - o.1) - (p.1 - o.1) * (q.0 - o.0)
    };
    let d1 = cross(a, b, c);
    let d2 = cross(a, b, d);
    let d3 = cross(c, d, a);
    let d4 = cross(c, d, b);
    if ((d1 > 0.0 && d2 < 0.0) || (d1 < 0.0 && d2 > 0.0))
        && ((d3 > 0.0 && d4 < 0.0) || (d3 < 0.0 && d4 > 0.0))
    {
        return 0.0;
    }
    dist_point_seg(a, c, d)
        .min(dist_point_seg(b, c, d))
        .min(dist_point_seg(c, a, b))
        .min(dist_point_seg(d, a, b))
}

fn seg_box_hit(a: (f64, f64), b: (f64, f64), x0: f64, y0: f64, x1: f64, y1: f64) -> bool {
    let inside = |p: (f64, f64)| p.0 >= x0 && p.0 <= x1 && p.1 >= y0 && p.1 <= y1;
    if inside(a) || inside(b) {
        return true;
    }
    let c = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)];
    (0..4).any(|i| seg_seg_dist(a, b, c[i], c[(i + 1) % 4]) == 0.0)
}

fn poly_box_hit(poly: &[(f64, f64)], x0: f64, y0: f64, x1: f64, y1: f64) -> bool {
    let (px0, py0, px1, py1) = poly_bbox(poly);
    if px1 < x0 || x1 < px0 || py1 < y0 || y1 < py0 {
        return false;
    }
    if poly.iter().any(|&(x, y)| x >= x0 && x <= x1 && y >= y0 && y <= y1) {
        return true;
    }
    if point_in_poly((x0 + x1) / 2.0, (y0 + y1) / 2.0, poly)
        || [(x0, y0), (x1, y0), (x1, y1), (x0, y1)]
            .iter()
            .any(|&(x, y)| point_in_poly(x, y, poly))
    {
        return true;
    }
    let n = poly.len();
    (0..n).any(|i| seg_box_hit(poly[i], poly[(i + 1) % n], x0, y0, x1, y1))
}

fn dist_point_poly_edges(p: (f64, f64), poly: &[(f64, f64)]) -> f64 {
    let n = poly.len();
    (0..n)
        .map(|i| dist_point_seg(p, poly[i], poly[(i + 1) % n]))
        .fold(f64::INFINITY, f64::min)
}

fn wall_footprint(w: &Value) -> Option<Vec<(f64, f64)>> {
    let ax = w["axis"].as_array()?;
    let a = (ax.first()?[0].as_f64()?, ax.first()?[1].as_f64()?);
    let b = (ax.get(1)?[0].as_f64()?, ax.get(1)?[1].as_f64()?);
    let left = w["left_mm"].as_f64()?;
    let right = w["right_mm"].as_f64()?;
    let len = (b.0 - a.0).hypot(b.1 - a.1);
    if len <= 0.0 {
        return None;
    }
    let (nx, ny) = (-(b.1 - a.1) / len, (b.0 - a.0) / len);
    Some(vec![
        (a.0 + nx * left, a.1 + ny * left),
        (b.0 + nx * left, b.1 + ny * left),
        (b.0 - nx * right, b.1 - ny * right),
        (a.0 - nx * right, a.1 - ny * right),
    ])
}

fn find_by_id<'a>(list: &'a Value, id: &str) -> Option<&'a Value> {
    list.as_array()?.iter().find(|v| v["id"].as_str() == Some(id))
}

/// Object query: one wall / opening / room by scene id, plus its references.
/// Ids are the scene ids of the same `revision`; every reference is resolved
/// against that same scene (never a different version).
pub fn query_object(scene: &Value, id: &str) -> Result<Value, String> {
    let walls = &scene["walls"];
    let openings = &scene["openings"];
    let rooms = &scene["rooms"];
    let rev = scene["revision"].clone();
    if let Some(w) = find_by_id(walls, id) {
        let hosted: Vec<&Value> = openings
            .as_array()
            .map(|a| a.iter().filter(|o| o["host_wall_id"].as_str() == Some(id)).collect())
            .unwrap_or_default();
        let mut room_ids: Vec<Value> = Vec::new();
        for o in &hosted {
            if let Some(list) = o["room_ids"].as_array() {
                for r in list {
                    if !room_ids.contains(r) {
                        room_ids.push(r.clone());
                    }
                }
            }
        }
        let room_objs: Vec<Value> = room_ids
            .iter()
            .filter_map(|rid| find_by_id(rooms, rid.as_str()?).cloned())
            .collect();
        return Ok(json!({
            "revision": rev,
            "kind": "wall",
            "object": w,
            "refs": {
                "footprint": wall_footprint(w),
                "openings": hosted,
                "rooms": room_objs,
            }
        }));
    }
    if let Some(o) = find_by_id(openings, id) {
        let host = o["host_wall_id"].as_str().and_then(|h| find_by_id(walls, h));
        let resolve = |v: &Value| v.as_str().and_then(|rid| find_by_id(rooms, rid).cloned());
        let mut room_objs = Vec::new();
        if let Some(list) = o["room_ids"].as_array() {
            for r in list {
                if let Some(obj) = resolve(r) {
                    if !room_objs.contains(&obj) {
                        room_objs.push(obj);
                    }
                }
            }
        }
        return Ok(json!({
            "revision": rev,
            "kind": "opening",
            "object": o,
            "refs": {
                "host_wall": host,
                "left_room": resolve(&o["left_room_id"]),
                "right_room": resolve(&o["right_room_id"]),
                "rooms": room_objs,
            }
        }));
    }
    if let Some(r) = find_by_id(rooms, id) {
        let poly = poly_of(r);
        let (x0, y0, x1, y1) = poly_bbox(&poly);
        let touching: Vec<&Value> = walls
            .as_array()
            .map(|a| {
                a.iter()
                    .filter(|w| {
                        let ax = &w["axis"];
                        let (Some(a0), Some(a1)) = (
                            ax[0][0].as_f64().zip(ax[0][1].as_f64()),
                            ax[1][0].as_f64().zip(ax[1][1].as_f64()),
                        ) else {
                            return false;
                        };
                        let (a0, a1) = ((a0.0, a0.1), (a1.0, a1.1));
                        let half = w["left_mm"].as_f64().unwrap_or(0.0).abs().max(w["right_mm"].as_f64().unwrap_or(0.0).abs());
                        // cheap reject by expanded bbox
                        let (wx0, wy0, wx1, wy1) = (a0.0.min(a1.0) - half, a0.1.min(a1.1) - half, a0.0.max(a1.0) + half, a0.1.max(a1.1) + half);
                        if wx1 < x0 - 60.0 || x1 + 60.0 < wx0 || wy1 < y0 - 60.0 || y1 + 60.0 < wy0 {
                            return false;
                        }
                        let n = poly.len();
                        (0..n).any(|i| seg_seg_dist(a0, a1, poly[i], poly[(i + 1) % n]) <= half + 30.0)
                    })
                    .collect()
            })
            .unwrap_or_default();
        let linked: Vec<&Value> = openings
            .as_array()
            .map(|a| {
                a.iter()
                    .filter(|o| o["room_ids"].as_array().is_some_and(|l| l.iter().any(|v| v.as_str() == Some(id))))
                    .collect()
            })
            .unwrap_or_default();
        return Ok(json!({
            "revision": rev,
            "kind": "room",
            "object": r,
            "refs": {
                "openings": linked,
                "walls": touching,
                "walls_note": "walls whose axis passes within max(left,right)+30 mm of the room boundary",
            }
        }));
    }
    Err(format!("UNKNOWN_OBJECT: {id}"))
}

/// Range query: objects intersecting a model-space bbox `[x0,y0,x1,y1]` or a
/// circle `near: {x, y, radius_mm}`. Every item is the same object (same id)
/// the full scene carries for this revision.
pub fn query_within(scene: &Value, args: &Value) -> Result<Value, String> {
    let rev = scene["revision"].clone();
    let (x0, y0, x1, y1, near) = if let Some(b) = args.get("bbox") {
        let a = b.as_array().filter(|a| a.len() == 4).ok_or("INVALID_BBOX: expected [x0,y0,x1,y1]")?;
        let v: Vec<f64> = a.iter().filter_map(Value::as_f64).collect();
        if v.len() != 4 || v.iter().any(|x| !x.is_finite()) {
            return Err("INVALID_BBOX: expected four finite numbers".into());
        }
        if v[2] <= v[0] || v[3] <= v[1] {
            return Err("INVALID_BBOX: need x1 > x0 and y1 > y0".into());
        }
        (v[0], v[1], v[2], v[3], None)
    } else if let Some(n) = args.get("near") {
        let x = n["x"].as_f64().filter(|v| v.is_finite()).ok_or("INVALID_NEAR: x")?;
        let y = n["y"].as_f64().filter(|v| v.is_finite()).ok_or("INVALID_NEAR: y")?;
        let r = n["radius_mm"].as_f64().filter(|v| v.is_finite() && *v > 0.0).ok_or("INVALID_NEAR: radius_mm")?;
        (x - r, y - r, x + r, y + r, Some((x, y, r)))
    } else {
        return Err("MISSING_RANGE: provide `bbox` [x0,y0,x1,y1] or `near` {x,y,radius_mm}".into());
    };
    let walls: Vec<&Value> = scene["walls"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|w| {
                    let ax = &w["axis"];
                    let (Some(a0), Some(a1)) = (
                        ax[0][0].as_f64().zip(ax[0][1].as_f64()),
                        ax[1][0].as_f64().zip(ax[1][1].as_f64()),
                    ) else {
                        return false;
                    };
                    let (a0, a1) = ((a0.0, a0.1), (a1.0, a1.1));
                    let half = w["left_mm"].as_f64().unwrap_or(0.0).abs().max(w["right_mm"].as_f64().unwrap_or(0.0).abs());
                    match near {
                        Some((cx, cy, r)) => dist_point_seg((cx, cy), a0, a1) <= r + half,
                        None => wall_footprint(w).map(|p| poly_box_hit(&p, x0, y0, x1, y1)).unwrap_or(false),
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    let openings: Vec<&Value> = scene["openings"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|o| {
                    let (Some(cx), Some(cy)) = (o["center"][0].as_f64(), o["center"][1].as_f64()) else {
                        return false;
                    };
                    match near {
                        Some((x, y, r)) => (cx - x).hypot(cy - y) <= r,
                        None => cx >= x0 && cx <= x1 && cy >= y0 && cy <= y1,
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    let rooms: Vec<&Value> = scene["rooms"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|r| {
                    let poly = poly_of(r);
                    match near {
                        Some((x, y, rad)) => {
                            point_in_poly(x, y, &poly) || dist_point_poly_edges((x, y), &poly) <= rad
                        }
                        None => poly_box_hit(&poly, x0, y0, x1, y1),
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    let mut query = json!({"bbox": [x0, y0, x1, y1]});
    if let Some((x, y, r)) = near {
        query["near"] = json!({"x": x, "y": y, "radius_mm": r});
    }
    Ok(json!({
        "revision": rev,
        "query": query,
        "counts": {"walls": walls.len(), "openings": openings.len(), "rooms": rooms.len()},
        "items": {"walls": walls, "openings": openings, "rooms": rooms},
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn room_identity_ignores_order_but_not_boundary_or_source() {
        let a = (0., 0.);
        let b = (1., 0.);
        let c = (1., 1.);
        let id = room_id("a", &[a, b, c]);
        assert_eq!(id, room_id("a", &[b, a, c, b]));
        assert_ne!(id, room_id("b", &[a, b, c]));
        assert_ne!(id, room_id("a", &[a, b, (2., 2.)]));
    }
    fn query_scene() -> Value {
        json!({
            "schema":"palpa.scene/1","revision":"rev-q","source_sha256":"s",
            "walls":[
                {"id":"wall-s-0x1","handle":"0x1","axis":[[0,0],[4000,0]],"left_mm":100.0,"right_mm":100.0},
                {"id":"wall-s-0x2","handle":"0x2","axis":[[0,0],[0,3000]],"left_mm":100.0,"right_mm":100.0},
                {"id":"wall-s-0x3","handle":"0x3","axis":[[9000,0],[9000,3000]],"left_mm":100.0,"right_mm":100.0}
            ],
            "openings":[
                {"id":"opening-s-0xD","handle":"0xD","kind":"door","center":[2000,0],"width_mm":900.0,
                 "rotation_rad":0.0,"host_wall_id":"wall-s-0x1","host_assigned":false,
                 "room_ids":["room-s-A"],"left_room_id":"room-s-A","right_room_id":null}
            ],
            "rooms":[
                {"id":"room-s-A","space_ref":"room#1","polygon":[[0,0],[4000,0],[4000,3000],[0,3000]],"area_m2":12.0},
                {"id":"room-s-B","space_ref":"room#2","polygon":[[9000,0],[11000,0],[11000,3000],[9000,3000]],"area_m2":6.0}
            ]
        })
    }

    #[test]
    fn object_query_resolves_references_in_the_same_revision() {
        let sc = query_scene();
        let w = query_object(&sc, "wall-s-0x1").unwrap();
        assert_eq!(w["revision"], "rev-q");
        assert_eq!(w["kind"], "wall");
        assert_eq!(w["refs"]["openings"].as_array().unwrap().len(), 1);
        assert_eq!(w["refs"]["openings"][0]["id"], "opening-s-0xD");
        assert_eq!(w["refs"]["rooms"][0]["id"], "room-s-A");
        assert_eq!(w["refs"]["footprint"].as_array().unwrap().len(), 4);
        // the other wall has no openings
        let w2 = query_object(&sc, "wall-s-0x3").unwrap();
        assert!(w2["refs"]["openings"].as_array().unwrap().is_empty());
        let o = query_object(&sc, "opening-s-0xD").unwrap();
        assert_eq!(o["kind"], "opening");
        assert_eq!(o["refs"]["host_wall"]["id"], "wall-s-0x1");
        assert_eq!(o["refs"]["left_room"]["id"], "room-s-A");
        assert!(o["refs"]["right_room"].is_null());
        let r = query_object(&sc, "room-s-A").unwrap();
        assert_eq!(r["kind"], "room");
        assert_eq!(r["refs"]["openings"][0]["id"], "opening-s-0xD");
        let wall_ids: Vec<&str> = r["refs"]["walls"].as_array().unwrap().iter().filter_map(|w| w["id"].as_str()).collect();
        assert!(wall_ids.contains(&"wall-s-0x1"), "south wall touches the room: {wall_ids:?}");
        assert!(!wall_ids.contains(&"wall-s-0x3"), "far wall must not touch the room: {wall_ids:?}");
        let err = query_object(&sc, "wall-s-nope").unwrap_err();
        assert!(err.contains("UNKNOWN_OBJECT"), "{err}");
    }

    #[test]
    fn range_query_matches_bbox_and_near_with_same_ids() {
        let sc = query_scene();
        let q = query_within(&sc, &json!({"bbox": [-500, -500, 4500, 3500]})).unwrap();
        assert_eq!(q["revision"], "rev-q");
        let ids = |k: &str| -> Vec<String> {
            q["items"][k].as_array().unwrap().iter().filter_map(|v| v["id"].as_str().map(str::to_string)).collect()
        };
        assert_eq!(ids("walls"), vec!["wall-s-0x1", "wall-s-0x2"]);
        assert_eq!(ids("openings"), vec!["opening-s-0xD"]);
        assert_eq!(ids("rooms"), vec!["room-s-A"]);
        assert_eq!(q["counts"]["rooms"], 1);
        // near the door at (2000,0) radius 100 → opening + wall + room
        let n = query_within(&sc, &json!({"near": {"x": 2000.0, "y": 0.0, "radius_mm": 100.0}})).unwrap();
        let nids = |k: &str| -> Vec<String> {
            n["items"][k].as_array().unwrap().iter().filter_map(|v| v["id"].as_str().map(str::to_string)).collect()
        };
        assert!(nids("openings").contains(&"opening-s-0xD".to_string()));
        assert!(nids("walls").contains(&"wall-s-0x1".to_string()));
        assert!(nids("rooms").contains(&"room-s-A".to_string()));
        assert!(!nids("rooms").contains(&"room-s-B".to_string()));
        // the far wall at x=9000 is outside both ranges
        assert!(!ids("walls").contains(&"wall-s-0x3".to_string()));
        assert!(query_within(&sc, &json!({})).unwrap_err().contains("MISSING_RANGE"));
        assert!(query_within(&sc, &json!({"bbox": [10, 0, 0, 10]})).unwrap_err().contains("INVALID_BBOX"));
        assert!(query_within(&sc, &json!({"near": {"x": 0, "y": 0, "radius_mm": 0}})).unwrap_err().contains("INVALID_NEAR"));
    }

    #[test]
    fn classify_groups_split_merge_and_flags_distant_changes() {
        let wall = json!({"id":"wall-s-0x1","handle":"0x1","axis":[[0,0],[4000,0]],"left_mm":100.0,"right_mm":100.0});
        let before = json!({"walls":[wall.clone()], "rooms":[
            {"id":"A","space_ref":"room#1","polygon":[[0,0],[4000,0],[4000,3000],[0,3000]],"area_m2":12.0},
            {"id":"B","space_ref":"room#2","polygon":[[10000,0],[12000,0],[12000,2000],[10000,2000]],"area_m2":4.0},
            {"id":"C","space_ref":"room#3","polygon":[[12000,0],[14000,0],[14000,2000],[12000,2000]],"area_m2":4.0},
            {"id":"D","space_ref":"room#4","polygon":[[50000,50000],[52000,50000],[52000,52000],[50000,52000]],"area_m2":4.0},
            {"id":"K","space_ref":"room#5","polygon":[[20000,0],[22000,0],[22000,2000],[20000,2000]],"area_m2":4.0}
        ]});
        let after = json!({"walls":[wall], "rooms":[
            {"id":"A1","space_ref":"room#1","polygon":[[0,0],[2000,0],[2000,3000],[0,3000]],"area_m2":6.0},
            {"id":"A2","space_ref":"room#2","polygon":[[2000,0],[4000,0],[4000,3000],[2000,3000]],"area_m2":6.0},
            {"id":"M","space_ref":"room#3","polygon":[[10000,0],[14000,0],[14000,2000],[10000,2000]],"area_m2":8.0},
            {"id":"D2","space_ref":"room#4","polygon":[[50000,50000],[53000,50000],[53000,52000],[50000,52000]],"area_m2":6.0},
            {"id":"K","space_ref":"room#5","polygon":[[20000,0],[22000,0],[22000,2000],[20000,2000]],"area_m2":4.0}
        ]});
        let c = classify_rooms(&before, &after, "wall-s-0x1").unwrap();
        let s = &c["summary"];
        assert_eq!(s["unchanged_rooms"], 1);
        assert_eq!(s["split"], 1);
        assert_eq!(s["split_child"], 2);
        assert_eq!(s["merge"], 1);
        assert_eq!(s["merge_part"], 2);
        assert_eq!(s["boundary_change"], 2, "D->D2 counts on both sides");
        // B, C, M and D, D2 all sit farther than DISTANT_WALL_MM from this wall.
        assert_eq!(s["anomalies"], 5, "every changed room far from the wall is flagged");
        let ids: Vec<&str> = c["anomalies"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|a| a["id"].as_str())
            .collect();
        assert!(ids.contains(&"D") && ids.contains(&"D2"));
        for r in c["removed"].as_array().unwrap() {
            match r["id"].as_str().unwrap() {
                "A" => {
                    assert_eq!(r["classification"], "split");
                    assert_eq!(r["pending_confirmation"], true);
                }
                "B" | "C" => {
                    assert_eq!(r["classification"], "merge_part");
                    assert_eq!(r["pending_confirmation"], true);
                }
                "D" => {
                    assert_eq!(r["classification"], "boundary_change");
                    assert_eq!(r["pending_confirmation"], true, "IoU 0.67 < 0.8");
                }
                other => panic!("unexpected removed {other}"),
            }
        }
        let m = c["added"].as_array().unwrap().iter().find(|r| r["id"] == "M").unwrap();
        assert_eq!(m["classification"], "merge");
        assert_eq!(m["pending_confirmation"], true);
        assert_eq!(m["matches"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn resize_recomputes_rooms_and_refuses_stale_base() {
        let corners = [(0., 0.), (4000., 0.), (4000., 3000.), (0., 3000.)];
        let walls: Vec<_> = (0..4)
            .map(|i| Wall {
                a: corners[i],
                b: corners[(i + 1) % 4],
                left: 100.,
                right: 100.,
                handle: i.to_string(),
            })
            .collect();
        let door = Opening {
            center: (2000., 0.),
            width: 900.,
            rotation: 0.,
            kind: 0,
            handle: "D".into(),
        };
        let run = |args| {
            preview(
                "src",
                "rev",
                &walls,
                std::slice::from_ref(&door),
                &[],
                &args,
            )
        };
        let scene = run(json!({"view":"full"})).unwrap();
        let mut args = json!({"resize":{"wall_id":scene["walls"][0]["id"],"base_revision":scene["revision"],"thickness_mm":400}});
        let result = run(args.clone()).unwrap();
        assert_eq!(result["dry_run"], true);
        assert_ne!(result["after"]["revision"], scene["revision"]);
        assert_eq!(result["changed_openings"].as_array().unwrap().len(), 1);
        assert!(result["added_rooms"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| (v["area_m2"].as_f64().unwrap() - 10.26).abs() < 1e-6));
        assert_eq!(run(json!({})).unwrap()["revision"], scene["revision"]);
        args["resize"]["base_revision"] = json!("old");
        assert!(run(args).unwrap_err().contains("REVISION_CONFLICT"));
    }
}
