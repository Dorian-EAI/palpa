//! Stable identities across scene versions (P1 data).
//!
//! Scene ids are source-scoped: `wall-<source sha>-<handle>` and
//! `room-<source sha>-<boundary digest>` change whenever the file is saved
//! under a new digest or a boundary moves by one bit. This module keeps a
//! small JSON *ledger* of stable ids that survives those changes:
//!
//! * walls / openings — identified by their DWG handle (`wall#0xFF9E5`,
//!   `opening#0xFF9CD`), which survives save-as and edits;
//! * rooms — `room#<n>` assigned once. Exact boundary digest keeps the id
//!   (order-free); a unique 1:1 overlap with IoU >= 0.8 is a *reshape* and
//!   keeps the id and its human name, but drops `confirmed` (the boundary it
//!   confirmed no longer exists); split (1→N), merge (N→1) and low-IoU or
//!   many-to-many matches create NEW ids with `parents` and `needs_review`,
//!   and carry **no** human confirmations.
//!
//! Deliberately a JSON document first: the handoff says to validate the
//! mapping before introducing SQLite or a `.palpa` container.
use crate::scene::{
    grid_area, overlap_area, poly_area, poly_bbox, poly_of, room_digest, CONFIDENT_IOU, MATCH_SHARE,
};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};

pub const LEDGER_SCHEMA: &str = "palpa.lineage/1";
pub const REPORT_SCHEMA: &str = "palpa.lineage.report/1";

fn err(msg: impl Into<String>) -> String {
    msg.into()
}

fn poly_json(poly: &[(f64, f64)]) -> Value {
    json!(poly)
}

fn wall_id(handle: &str) -> String {
    format!("wall#{handle}")
}

fn opening_id(handle: &str) -> String {
    format!("opening#{handle}")
}

fn norm_wall(w: &Value) -> Value {
    json!({"axis": w["axis"], "left_mm": w["left_mm"], "right_mm": w["right_mm"]})
}

fn norm_opening(o: &Value) -> Value {
    json!({
        "kind": o["kind"], "center": o["center"], "width_mm": o["width_mm"],
        "rotation_rad": o["rotation_rad"],
        "host": o["host_wall_id"].as_str().and_then(|s| s.rsplit_once('-').map(|x| x.1)).map(wall_id),
    })
}

/// First-generation ledger from a scene (`palpa space --scene-out` scene.json
/// or `cad_scene view=full`): every object gets its stable id.
pub fn init(scene: &Value) -> Result<Value, String> {
    if scene["schema"] != "palpa.scene/1" {
        return Err(err("lineage: scene must be palpa.scene/1"));
    }
    let walls: Vec<Value> = scene["walls"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|w| {
                    let h = w["handle"].as_str()?;
                    let mut n = norm_wall(w);
                    n["id"] = json!(wall_id(h));
                    n["handle"] = json!(h);
                    n["active"] = json!(true);
                    Some(n)
                })
                .collect()
        })
        .unwrap_or_default();
    let openings: Vec<Value> = scene["openings"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|o| {
                    let h = o["handle"].as_str()?;
                    let mut n = norm_opening(o);
                    n["id"] = json!(opening_id(h));
                    n["handle"] = json!(h);
                    n["active"] = json!(true);
                    Some(n)
                })
                .collect()
        })
        .unwrap_or_default();
    let mut rooms = Vec::new();
    let mut seq = 0u64;
    for r in scene["rooms"].as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
        seq += 1;
        let poly = poly_of(r);
        rooms.push(json!({
            "id": format!("room#{seq}"), "seq": seq,
            "boundary": room_digest(&poly), "polygon": poly_json(&poly),
            "space_ref": r["space_ref"], "area_m2": r["area_m2"],
            "name": r["name"], "confirmed": r["confirmed"], "excluded": r["excluded"],
            "active": true, "needs_review": false, "parents": [],
        }));
    }
    Ok(json!({
        "schema": LEDGER_SCHEMA,
        "generation": 1,
        "next_room_seq": seq + 1,
        "source_sha256": scene["source_sha256"],
        "scene_revision": scene["revision"],
        "walls": walls,
        "openings": openings,
        "rooms": rooms,
    }))
}

fn iou(ov: f64, a: f64, b: f64) -> f64 {
    ov / (a + b - ov).max(1.0)
}

/// Map a new scene onto an existing ledger. Returns `(new_ledger, report)`;
/// the input ledger is not modified. Refuses malformed ledgers.
pub fn map(ledger: &Value, scene: &Value) -> Result<(Value, Value), String> {
    if ledger["schema"] != LEDGER_SCHEMA {
        return Err(err("lineage: ledger must be palpa.lineage/1"));
    }
    if scene["schema"] != "palpa.scene/1" {
        return Err(err("lineage: scene must be palpa.scene/1"));
    }
    let generation = ledger["generation"].as_u64().unwrap_or(1) + 1;
    let mut next_seq = ledger["next_room_seq"].as_u64().unwrap_or(1).max(1);

    // ── Walls / openings: identity by handle ──────────────────────────────
    let mut walls_prev: BTreeMap<String, Value> = BTreeMap::new();
    for w in ledger["walls"].as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
        if let Some(id) = w["id"].as_str() {
            walls_prev.insert(id.to_string(), w.clone());
        }
    }
    let mut walls_new: Vec<Value> = Vec::new();
    let mut seen_walls: BTreeSet<String> = BTreeSet::new();
    let (mut w_unchanged, mut w_changed, mut w_added) = (Vec::new(), Vec::new(), Vec::new());
    for w in scene["walls"].as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
        let Some(h) = w["handle"].as_str() else { continue };
        let id = wall_id(h);
        seen_walls.insert(id.clone());
        let mut n = norm_wall(w);
        n["id"] = json!(id);
        n["handle"] = json!(h);
        n["active"] = json!(true);
        match walls_prev.get(&id) {
            Some(prev) => {
                let fields: Vec<&str> = ["axis", "left_mm", "right_mm"]
                    .into_iter()
                    .filter(|k| prev[*k] != n[*k])
                    .collect();
                if fields.is_empty() {
                    w_unchanged.push(json!(id));
                } else {
                    w_changed.push(json!({"id": id, "changed": fields}));
                }
            }
            None => w_added.push(json!(id)),
        }
        walls_new.push(n);
    }
    let mut w_retired = Vec::new();
    for (id, prev) in &walls_prev {
        if prev["active"] == true && !seen_walls.contains(id) {
            let mut p = prev.clone();
            p["active"] = json!(false);
            walls_new.push(p);
            w_retired.push(json!(id));
        } else if prev["active"] != true && !seen_walls.contains(id) {
            walls_new.push(prev.clone());
        }
    }

    let mut openings_prev: BTreeMap<String, Value> = BTreeMap::new();
    for o in ledger["openings"].as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
        if let Some(id) = o["id"].as_str() {
            openings_prev.insert(id.to_string(), o.clone());
        }
    }
    let mut openings_new: Vec<Value> = Vec::new();
    let mut seen_openings: BTreeSet<String> = BTreeSet::new();
    let (mut o_unchanged, mut o_changed, mut o_added) = (Vec::new(), Vec::new(), Vec::new());
    for o in scene["openings"].as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
        let Some(h) = o["handle"].as_str() else { continue };
        let id = opening_id(h);
        seen_openings.insert(id.clone());
        let mut n = norm_opening(o);
        n["id"] = json!(id);
        n["handle"] = json!(h);
        n["active"] = json!(true);
        match openings_prev.get(&id) {
            Some(prev) => {
                let fields: Vec<&str> = ["kind", "center", "width_mm", "rotation_rad", "host"]
                    .into_iter()
                    .filter(|k| prev[*k] != n[*k])
                    .collect();
                if fields.is_empty() {
                    o_unchanged.push(json!(id));
                } else {
                    o_changed.push(json!({"id": id, "changed": fields}));
                }
            }
            None => o_added.push(json!(id)),
        }
        openings_new.push(n);
    }
    let mut o_retired = Vec::new();
    for (id, prev) in &openings_prev {
        if prev["active"] == true && !seen_openings.contains(id) {
            let mut p = prev.clone();
            p["active"] = json!(false);
            openings_new.push(p);
            o_retired.push(json!(id));
        } else if prev["active"] != true && !seen_openings.contains(id) {
            openings_new.push(prev.clone());
        }
    }

    // ── Rooms: digest → exact; overlap graph → reshape / split / merge ────
    let mut rooms_new: Vec<Value> = Vec::new();
    let mut next_rooms: Vec<(Value, Vec<(f64, f64)>, f64, String)> = Vec::new(); // (scene room, poly, area, digest)
    for r in scene["rooms"].as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
        let poly = poly_of(r);
        let area = poly_area(&poly);
        let d = room_digest(&poly);
        next_rooms.push((r.clone(), poly, area, d));
    }
    let prev_active: Vec<Value> = ledger["rooms"]
        .as_array()
        .map(|a| a.iter().filter(|r| r["active"] == true).cloned().collect())
        .unwrap_or_default();
    let prev_retired: Vec<Value> = ledger["rooms"]
        .as_array()
        .map(|a| a.iter().filter(|r| r["active"] != true).cloned().collect())
        .unwrap_or_default();
    rooms_new.extend(prev_retired);

    let n_prev = prev_active.len();
    let n_next = next_rooms.len();
    let mut prev_used = vec![false; n_prev];
    let mut next_used = vec![false; n_next];

    let (mut r_unchanged, mut r_reshaped, mut r_split, mut r_merged, mut r_ambiguous, mut r_added, mut r_retired) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let (mut carried, mut dropped) = (0u32, 0u32);

    // 1) exact boundary digest (order-free)
    let mut by_digest: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, p) in prev_active.iter().enumerate() {
        if let Some(d) = p["boundary"].as_str() {
            by_digest.entry(d.to_string()).or_default().push(i);
        }
    }
    for (j, (r, poly, area, d)) in next_rooms.iter().enumerate() {
        let Some(cands) = by_digest.get(d) else { continue };
        let Some(&i) = cands.iter().find(|&&i| !prev_used[i]) else { continue };
        prev_used[i] = true;
        next_used[j] = true;
        let p = &prev_active[i];
        let id = p["id"].as_str().unwrap_or_default().to_string();
        let name = if r["name"].as_str().is_some_and(|s| !s.is_empty()) {
            r["name"].clone()
        } else {
            p["name"].clone()
        };
        let confirmed = p["confirmed"] == true || r["confirmed"] == true;
        let excluded = p["excluded"] == true || r["excluded"] == true;
        if p["confirmed"] == true {
            carried += 1;
        }
        rooms_new.push(json!({
            "id": id, "seq": p["seq"], "boundary": d, "polygon": poly_json(poly), "space_ref": r["space_ref"],
            "area_m2": r["area_m2"].clone(),
            "name": name, "confirmed": confirmed, "excluded": excluded,
            "active": true, "needs_review": p["needs_review"] == true, "parents": p["parents"],
        }));
        r_unchanged.push(json!({
            "id": id, "prev_space_ref": p["space_ref"], "next_space_ref": r["space_ref"],
            "area_m2": area,
        }));
    }

    // 2) overlap graph among the rest
    let mut adj_prev: Vec<Vec<usize>> = vec![Vec::new(); n_prev];
    let mut adj_next: Vec<Vec<usize>> = vec![Vec::new(); n_next];
    let mut ov_area: HashMap<(usize, usize), f64> = HashMap::new();
    for i in 0..n_prev {
        if prev_used[i] {
            continue;
        }
        let pp = poly_of(&prev_active[i]);
        let (px0, py0, px1, py1) = poly_bbox(&pp);
        let pa = grid_area(&pp).max(1.0);
        for j in 0..n_next {
            if next_used[j] {
                continue;
            }
            let np = &next_rooms[j].1;
            let (nx0, ny0, nx1, ny1) = poly_bbox(np);
            if px1 <= nx0 || nx1 <= px0 || py1 <= ny0 || ny1 <= py0 {
                continue;
            }
            let ov = overlap_area(&pp, np);
            if ov > 0.0 && ov / pa >= MATCH_SHARE && ov / next_rooms[j].2.max(1.0) >= MATCH_SHARE {
                adj_prev[i].push(j);
                adj_next[j].push(i);
                ov_area.insert((i, j), ov);
            }
        }
    }

    let alloc_id = |next_seq: &mut u64| -> (String, u64) {
        let s = *next_seq;
        *next_seq += 1;
        (format!("room#{s}"), s)
    };

    // Connected components of the bipartite overlap graph.
    let mut vis_prev = vec![false; n_prev];
    let mut vis_next = vec![false; n_next];
    for start in 0..n_prev {
        if prev_used[start] || vis_prev[start] || adj_prev[start].is_empty() {
            continue;
        }
        let mut comp_prev = Vec::new();
        let mut comp_next = Vec::new();
        let mut stack_p = vec![start];
        vis_prev[start] = true;
        while let Some(i) = stack_p.pop() {
            comp_prev.push(i);
            for &j in &adj_prev[i] {
                if !vis_next[j] {
                    vis_next[j] = true;
                    comp_next.push(j);
                    for &i2 in &adj_next[j] {
                        if !vis_prev[i2] {
                            vis_prev[i2] = true;
                            stack_p.push(i2);
                        }
                    }
                }
            }
        }
        comp_prev.sort_unstable();
        comp_next.sort_unstable();
        let prev_names: Vec<String> = comp_prev
            .iter()
            .map(|&i| prev_active[i]["id"].as_str().unwrap_or_default().to_string())
            .collect();
        match (comp_prev.len(), comp_next.len()) {
            (1, 1) => {
                let (i, j) = (comp_prev[0], comp_next[0]);
                let p = &prev_active[i];
                let (r, poly, area, d) = &next_rooms[j];
                let pa = grid_area(&poly_of(p)).max(1.0);
                let ov = ov_area.get(&(i, j)).copied().unwrap_or(0.0);
                let iou = iou(ov, pa, *area);
                // Same bidirectional seam-step rule as scene::classify_rooms:
                // a 1:1 pair that both loses and gains > 0.01 m² is ambiguous.
                let seam_step = (pa - ov) > 1e4 && (*area - ov) > 1e4;
                prev_used[i] = true;
                next_used[j] = true;
                if iou >= CONFIDENT_IOU && !seam_step {
                    // unambiguous reshape: keep the id and the name, drop boundary confirmation
                    let id = p["id"].as_str().unwrap_or_default().to_string();
                    let name = if r["name"].as_str().is_some_and(|s| !s.is_empty()) {
                        r["name"].clone()
                    } else {
                        p["name"].clone()
                    };
                    let confirmed_dropped = p["confirmed"] == true;
                    if confirmed_dropped {
                        dropped += 1;
                    }
                    let excluded = p["excluded"] == true || r["excluded"] == true;
                    rooms_new.push(json!({
                        "id": id, "seq": p["seq"], "boundary": d, "polygon": poly_json(poly), "space_ref": r["space_ref"],
                        "area_m2": r["area_m2"].clone(),
                        "name": name, "confirmed": false, "excluded": excluded,
                        "active": true, "needs_review": false, "parents": p["parents"],
                    }));
                    r_reshaped.push(json!({
                        "id": id, "prev_space_ref": p["space_ref"], "next_space_ref": r["space_ref"],
                        "iou": (iou * 1000.0).round() / 1000.0,
                        "area_before_m2": p["area_m2"], "area_after_m2": area,
                        "name_carried": name.as_str().is_some_and(|s| !s.is_empty()),
                        "confirmed_dropped": confirmed_dropped,
                    }));
                } else {
                    // 1:1 but low overlap: ambiguous, new id, nothing inherited
                    let (new_id, seq) = alloc_id(&mut next_seq);
                    if p["name"].as_str().is_some_and(|s| !s.is_empty()) {
                        dropped += 1;
                    }
                    let mut p_ret = p.clone();
                    p_ret["active"] = json!(false);
                    rooms_new.push(p_ret);
                    rooms_new.push(json!({
                        "id": new_id, "seq": seq, "boundary": d, "polygon": poly_json(poly), "space_ref": r["space_ref"],
                        "area_m2": r["area_m2"].clone(),
                        "name": r["name"], "confirmed": r["confirmed"], "excluded": r["excluded"],
                        "active": true, "needs_review": true, "parents": prev_names,
                    }));
                    r_ambiguous.push(json!({
                        "kind": if seam_step { "bidirectional_seam_step" } else { "one_to_one_low_iou" }, "prev": prev_names,
                        "next": [new_id], "candidates": [{"prev": p["id"], "next_space_ref": r["space_ref"], "iou": (iou * 1000.0).round() / 1000.0}],
                        "needs_review": true,
                    }));
                }
            }
            (1, k) => {
                // split: children get new ids, no inherited confirmations
                let i = comp_prev[0];
                let p = &prev_active[i];
                prev_used[i] = true;
                let mut p_ret = p.clone();
                p_ret["active"] = json!(false);
                rooms_new.push(p_ret);
                let mut children = Vec::new();
                for &j in &comp_next {
                    next_used[j] = true;
                    let (r, poly, area, d) = &next_rooms[j];
                    let (new_id, seq) = alloc_id(&mut next_seq);
                    rooms_new.push(json!({
                        "id": new_id, "seq": seq, "boundary": d, "polygon": poly_json(poly), "space_ref": r["space_ref"],
                        "area_m2": r["area_m2"].clone(),
                        "name": r["name"], "confirmed": r["confirmed"], "excluded": r["excluded"],
                        "active": true, "needs_review": true, "parents": prev_names,
                    }));
                    r_split.push(json!({
                        "parents": prev_names, "child": new_id, "next_space_ref": r["space_ref"],
                        "area_m2": area, "needs_review": true,
                    }));
                    children.push(new_id);
                }
                if p["name"].as_str().is_some_and(|s| !s.is_empty()) || p["confirmed"] == true {
                    dropped += 1;
                }
                r_split.push(json!({"parents": prev_names, "children": children, "k": k}));
            }
            (k, 1) => {
                // merge: one new room, parents recorded, no inherited confirmations
                let j = comp_next[0];
                next_used[j] = true;
                let mut parents = Vec::new();
                for &i in &comp_prev {
                    prev_used[i] = true;
                    parents.push(prev_active[i]["id"].clone());
                    let mut p_ret = prev_active[i].clone();
                    p_ret["active"] = json!(false);
                    rooms_new.push(p_ret);
                }
                let (r, poly, area, d) = &next_rooms[j];
                let (new_id, seq) = alloc_id(&mut next_seq);
                rooms_new.push(json!({
                    "id": new_id, "seq": seq, "boundary": d, "polygon": poly_json(poly), "space_ref": r["space_ref"],
                    "area_m2": r["area_m2"].clone(),
                    "name": r["name"], "confirmed": r["confirmed"], "excluded": r["excluded"],
                    "active": true, "needs_review": true, "parents": parents,
                }));
                let dropped_here = comp_prev
                    .iter()
                    .filter(|&&i| {
                        prev_active[i]["name"].as_str().is_some_and(|s| !s.is_empty())
                            || prev_active[i]["confirmed"] == true
                    })
                    .count();
                dropped += dropped_here as u32;
                r_merged.push(json!({
                    "parents": parents, "next": new_id, "next_space_ref": r["space_ref"],
                    "area_m2": area, "k": k, "needs_review": true,
                }));
            }
            _ => {
                // many-to-many: whole cluster is ambiguous
                let mut new_ids = Vec::new();
                for &j in &comp_next {
                    next_used[j] = true;
                    let (r, poly, _area, d) = &next_rooms[j];
                    let (new_id, seq) = alloc_id(&mut next_seq);
                    rooms_new.push(json!({
                        "id": new_id, "seq": seq, "boundary": d, "polygon": poly_json(poly), "space_ref": r["space_ref"],
                        "area_m2": r["area_m2"].clone(),
                        "name": r["name"], "confirmed": r["confirmed"], "excluded": r["excluded"],
                        "active": true, "needs_review": true, "parents": prev_names,
                    }));
                    new_ids.push(new_id);
                }
                for &i in &comp_prev {
                    prev_used[i] = true;
                    let mut p_ret = prev_active[i].clone();
                    p_ret["active"] = json!(false);
                    rooms_new.push(p_ret);
                }
                dropped += 1;
                r_ambiguous.push(json!({
                    "kind": "many_to_many", "prev": prev_names, "next": new_ids,
                    "needs_review": true,
                }));
            }
        }
    }

    // 3) leftovers: retired prev, added next
    for (i, p) in prev_active.iter().enumerate() {
        if prev_used[i] {
            continue;
        }
        let mut p2 = p.clone();
        p2["active"] = json!(false);
        rooms_new.push(p2);
        r_retired.push(json!({
            "id": p["id"], "space_ref": p["space_ref"], "area_m2": p["area_m2"],
            "name": p["name"],
        }));
    }
    for (j, (r, poly, area, d)) in next_rooms.iter().enumerate() {
        if next_used[j] {
            continue;
        }
        let (new_id, seq) = alloc_id(&mut next_seq);
        rooms_new.push(json!({
            "id": new_id, "seq": seq, "boundary": d, "polygon": poly_json(poly), "space_ref": r["space_ref"],
            "area_m2": r["area_m2"].clone(),
            "name": r["name"], "confirmed": r["confirmed"], "excluded": r["excluded"],
            "active": true, "needs_review": false, "parents": [],
        }));
        r_added.push(json!({"id": new_id, "space_ref": r["space_ref"], "area_m2": area}));
    }

    // Keep ledger rooms in sequence order (retired ones included).
    rooms_new.sort_by_key(|r| r["seq"].as_u64().unwrap_or(u64::MAX));
    let new_ledger = json!({
        "schema": LEDGER_SCHEMA,
        "generation": generation,
        "next_room_seq": next_seq,
        "source_sha256": scene["source_sha256"],
        "scene_revision": scene["revision"],
        "walls": walls_new,
        "openings": openings_new,
        "rooms": rooms_new,
    });
    let report = json!({
        "schema": REPORT_SCHEMA,
        "generation": generation,
        "source_sha256": scene["source_sha256"],
        "scene_revision": scene["revision"],
        "counts": {
            "walls_unchanged": w_unchanged.len(), "walls_changed": w_changed.len(),
            "walls_added": w_added.len(), "walls_retired": w_retired.len(),
            "openings_unchanged": o_unchanged.len(), "openings_changed": o_changed.len(),
            "openings_added": o_added.len(), "openings_retired": o_retired.len(),
            "rooms_unchanged": r_unchanged.len(), "rooms_reshaped": r_reshaped.len(),
            "rooms_split": r_split.iter().filter(|v| v.get("children").is_some()).count(),
            "rooms_split_children": r_split.iter().filter(|v| v.get("child").is_some()).count(),
            "rooms_merged": r_merged.len(), "rooms_ambiguous": r_ambiguous.len(),
            "rooms_added": r_added.len(), "rooms_retired": r_retired.len(),
            "confirmations_carried": carried, "confirmations_dropped": dropped,
            "needs_review": rooms_new.iter().filter(|r| r["needs_review"] == true && r["active"] == true).count(),
        },
        "walls": {"unchanged": w_unchanged, "changed": w_changed, "added": w_added, "retired": w_retired},
        "openings": {"unchanged": o_unchanged, "changed": o_changed, "added": o_added, "retired": o_retired},
        "rooms": {
            "unchanged": r_unchanged, "reshaped": r_reshaped,
            "split": r_split, "merged": r_merged, "ambiguous": r_ambiguous,
            "added": r_added, "retired": r_retired,
        },
        "warnings": [
            "split/merge/ambiguous rooms never inherit names or boundary confirmations; only exact-digest or unambiguous 1:1 (IoU >= 0.8) rooms carry them"
        ],
    });
    Ok((new_ledger, report))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn wall(handle: &str, axis: Value) -> Value {
        json!({"id": format!("wall-src-{handle}"), "handle": handle, "axis": axis, "left_mm": 100.0, "right_mm": 100.0})
    }
    fn opening(handle: &str, host: &str) -> Value {
        json!({"id": format!("opening-src-{handle}"), "handle": handle, "kind": "door",
            "center": [100.0, 0.0], "width_mm": 900.0, "rotation_rad": 0.0,
            "host_wall_id": format!("wall-src-{host}"), "room_ids": []})
    }
    fn room(id: &str, ref_: &str, poly: Value, area: f64) -> Value {
        json!({"id": format!("room-src-{id}"), "space_ref": ref_, "polygon": poly, "area_m2": area,
            "name": "", "confirmed": false, "excluded": false})
    }
    fn scene(src: &str, rev: &str, rooms: Vec<Value>, walls: Vec<Value>, openings: Vec<Value>) -> Value {
        json!({"schema": "palpa.scene/1", "source_sha256": src, "revision": rev,
            "walls": walls, "openings": openings, "rooms": rooms})
    }
    fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Value {
        json!([[x0, y0], [x1, y0], [x1, y1], [x0, y1]])
    }
    #[test]
    fn reorder_and_save_as_keep_ids_and_carry_names() {
        let w = vec![wall("0xA", json!([[0, 0], [4000, 0]])), wall("0xB", json!([[4000, 0], [4000, 3000]]))];
        let o = vec![opening("0xD", "0xA")];
        let r1 = room("r1", "room#1", rect(0.0, 0.0, 1000.0, 1000.0), 1.0);
        let r2 = room("r2", "room#2", rect(2000.0, 0.0, 3000.0, 1000.0), 1.0);
        let s1 = scene("sha1", "rev1", vec![r1, r2], w.clone(), o.clone());
        let l1 = init(&s1).unwrap();
        // human attributes live in the ledger
        let mut l1n = l1.clone();
        for r in l1n["rooms"].as_array_mut().unwrap() {
            if r["id"] == "room#1" {
                r["name"] = json!("客厅");
                r["confirmed"] = json!(true);
            }
        }
        // same polygons, reordered room list, different source digest (save-as)
        let s2 = scene(
            "sha2",
            "rev2",
            vec![
                room("r2", "room#1", rect(2000.0, 0.0, 3000.0, 1000.0), 1.0),
                room("r1", "room#2", rect(0.0, 0.0, 1000.0, 1000.0), 1.0),
            ],
            w.clone(),
            o.clone(),
        );
        let (l2, rep) = map(&l1n, &s2).unwrap();
        assert_eq!(rep["counts"]["rooms_unchanged"], 2);
        assert_eq!(rep["counts"]["rooms_added"], 0);
        assert_eq!(rep["counts"]["rooms_retired"], 0);
        assert_eq!(rep["counts"]["confirmations_carried"], 1);
        let c = l2["rooms"].as_array().unwrap().iter().find(|r| r["id"] == "room#1").unwrap();
        assert_eq!(c["name"], "客厅");
        assert_eq!(c["confirmed"], true);
        assert_eq!(c["space_ref"], "room#2", "space_ref follows the new order");
        assert_eq!(rep["counts"]["walls_unchanged"], 2);
        assert_eq!(rep["counts"]["openings_unchanged"], 1);
    }

    #[test]
    fn split_merge_and_low_iou_never_inherit_confirmations() {
        let w = vec![wall("0xA", json!([[0, 0], [4000, 0]]))];
        let mut l = init(&scene(
            "sha1",
            "rev1",
            vec![
                room("a", "room#1", rect(0.0, 0.0, 4000.0, 3000.0), 12.0),
                room("b", "room#2", rect(10000.0, 0.0, 12000.0, 2000.0), 4.0),
                room("c", "room#3", rect(12000.0, 0.0, 14000.0, 2000.0), 4.0),
                room("d", "room#4", rect(20000.0, 0.0, 22000.0, 2000.0), 4.0),
            ],
            w.clone(),
            vec![],
        ))
        .unwrap();
        for r in l["rooms"].as_array_mut().unwrap() {
            r["name"] = json!(format!("N-{}", r["id"].as_str().unwrap()));
            r["confirmed"] = json!(true);
        }
        // A splits in two; B+C merge into one; D reshaped with IoU 4/6 = 0.67
        let s2 = scene(
            "sha2",
            "rev2",
            vec![
                room("a1", "room#1", rect(0.0, 0.0, 2000.0, 3000.0), 6.0),
                room("a2", "room#2", rect(2000.0, 0.0, 4000.0, 3000.0), 6.0),
                room("m", "room#3", rect(10000.0, 0.0, 14000.0, 2000.0), 8.0),
                room("d2", "room#4", rect(20000.0, 0.0, 23000.0, 2000.0), 6.0),
            ],
            w,
            vec![],
        );
        let (l2, rep) = map(&l, &s2).unwrap();
        let c = &rep["counts"];
        assert_eq!(c["rooms_split"], 1);
        assert_eq!(c["rooms_split_children"], 2);
        assert_eq!(c["rooms_merged"], 1);
        assert_eq!(c["rooms_ambiguous"], 1);
        assert_eq!(c["rooms_unchanged"], 0);
        assert_eq!(c["confirmations_carried"], 0);
        assert!(c["confirmations_dropped"].as_u64().unwrap() >= 4);
        // every new room is a fresh id with parents and needs_review, no names
        for r in l2["rooms"].as_array().unwrap().iter().filter(|r| r["active"] == true) {
            assert!(r["id"].as_str().unwrap().parse::<u64>().is_err(), "new ids are room#N: {}", r["id"]);
            assert_eq!(r["needs_review"], true, "{r}");
            assert_eq!(r["confirmed"], false, "{r}");
            assert_eq!(r["name"], "", "{r}");
            assert!(!r["parents"].as_array().unwrap().is_empty(), "{r}");
        }
        // old rooms retired, lineage kept
        let retired: Vec<&Value> = l2["rooms"].as_array().unwrap().iter().filter(|r| r["active"] != true).collect();
        assert_eq!(retired.len(), 4);
        // split report names both children and the parent
        let split: Vec<&Value> = rep["rooms"]["split"].as_array().unwrap().iter().filter(|v| v.get("children").is_some()).collect();
        assert_eq!(split.len(), 1);
        assert_eq!(split[0]["parents"], json!(["room#1"]));
        assert_eq!(split[0]["children"].as_array().unwrap().len(), 2);
        // ambiguous keeps candidate list and a new id
        assert_eq!(rep["rooms"]["ambiguous"][0]["kind"], "one_to_one_low_iou");
        assert_eq!(rep["rooms"]["ambiguous"][0]["prev"], json!(["room#4"]));
        assert!(rep["rooms"]["ambiguous"][0]["next"][0].as_str().unwrap().starts_with("room#"));
    }

    #[test]
    fn reshape_keeps_id_and_name_but_drops_boundary_confirmation() {
        let w = vec![wall("0xA", json!([[0, 0], [4000, 0]]))];
        let mut l = init(&scene(
            "sha1",
            "rev1",
            vec![room("a", "room#1", rect(0.0, 0.0, 4000.0, 3000.0), 12.0)],
            w.clone(),
            vec![],
        ))
        .unwrap();
        l["rooms"][0]["name"] = json!("卧室");
        l["rooms"][0]["confirmed"] = json!(true);
        // shrink 200 mm on one side: 4000x2800 vs 4000x3000 → IoU 0.933
        let s2 = scene("sha2", "rev2", vec![room("a2", "room#1", rect(0.0, 0.0, 4000.0, 2800.0), 11.2)], w, vec![]);
        let (l2, rep) = map(&l, &s2).unwrap();
        assert_eq!(rep["counts"]["rooms_reshaped"], 1);
        assert_eq!(rep["counts"]["rooms_added"], 0);
        assert_eq!(rep["counts"]["confirmations_carried"], 0);
        assert_eq!(rep["counts"]["confirmations_dropped"], 1);
        let r = &l2["rooms"][0];
        assert_eq!(r["id"], "room#1");
        assert_eq!(r["name"], "卧室", "name carried on unambiguous reshape");
        assert_eq!(r["confirmed"], false, "boundary confirmation dropped");
        assert_eq!(r["needs_review"], false);
        assert_eq!(rep["rooms"]["reshaped"][0]["confirmed_dropped"], true);
        // walls and openings unchanged
        assert_eq!(rep["counts"]["walls_unchanged"], 1);
    }

    #[test]
    fn wall_edit_is_changed_not_replaced_and_handle_identity_survives_retire() {
        let l = init(&scene("sha1", "rev1", vec![], vec![wall("0xA", json!([[0, 0], [4000, 0]]))], vec![])).unwrap();
        // same handle, thicker faces
        let s2 = scene(
            "sha2",
            "rev2",
            vec![],
            vec![json!({"id": "wall-sha2-0xA", "handle": "0xA", "axis": [[0, 0], [4000, 0]], "left_mm": 150.0, "right_mm": 150.0})],
            vec![],
        );
        let (l2, rep) = map(&l, &s2).unwrap();
        assert_eq!(rep["counts"]["walls_changed"], 1);
        assert_eq!(rep["walls"]["changed"][0]["id"], "wall#0xA");
        assert_eq!(l2["walls"][0]["left_mm"], 150.0);
        // wall disappears → retired, still in the ledger; reappearing keeps the same id
        let s3 = scene("sha3", "rev3", vec![], vec![], vec![]);
        let (l3, rep3) = map(&l2, &s3).unwrap();
        assert_eq!(rep3["counts"]["walls_retired"], 1);
        assert_eq!(l3["walls"][0]["active"], false);
        let s4 = scene(
            "sha4",
            "rev4",
            vec![],
            vec![json!({"id": "wall-sha4-0xA", "handle": "0xA", "axis": [[0, 0], [4000, 0]], "left_mm": 150.0, "right_mm": 150.0})],
            vec![],
        );
        let (l4, rep4) = map(&l3, &s4).unwrap();
        assert_eq!(rep4["counts"]["walls_added"], 0);
        assert_eq!(l4["walls"].as_array().unwrap().len(), 1);
        assert_eq!(l4["walls"][0]["id"], "wall#0xA");
    }

    #[test]
    fn bidirectional_seam_step_never_carries_a_confirmation() {
        let w = vec![wall("0xA", json!([[0, 0], [4000, 0]]))];
        let mut l = init(&scene(
            "sha1",
            "rev1",
            vec![room("a", "room#1", json!([[0,0],[4000,0],[4000,2800],[3800,2800],[3800,3000],[0,3000]]), 11.96)],
            w.clone(),
            vec![],
        ))
        .unwrap();
        l["rooms"][0]["name"] = json!("书房");
        l["rooms"][0]["confirmed"] = json!(true);
        // NE 200x200 cutout moves to NW: IoU ≈ 0.997, but both lost and gained 0.04 m².
        let s2 = scene(
            "sha2",
            "rev2",
            vec![room("a2", "room#1", json!([[0,0],[4000,0],[4000,3000],[200,3000],[200,2800],[0,2800]]), 11.96)],
            w,
            vec![],
        );
        let (l2, rep) = map(&l, &s2).unwrap();
        assert_eq!(rep["counts"]["rooms_reshaped"], 0);
        assert_eq!(rep["counts"]["rooms_ambiguous"], 1);
        assert_eq!(rep["rooms"]["ambiguous"][0]["kind"], "bidirectional_seam_step");
        assert_eq!(rep["counts"]["confirmations_dropped"], 1);
        let r = l2["rooms"].as_array().unwrap().iter().find(|r| r["active"] == true).unwrap();
        assert_ne!(r["id"], "room#1", "ambiguous pair gets a new id");
        assert_eq!(r["needs_review"], true);
        assert_eq!(r["name"], "");
        assert_eq!(r["confirmed"], false);
        assert_eq!(r["parents"], json!(["room#1"]));
        // scene classification agrees
        let cls = crate::scene::classify_rooms(&scene_from_l1(&l), &s2, "wall-s-0xA").unwrap();
        assert_eq!(cls["summary"]["removed_rooms"], 1);
        assert_eq!(cls["removed"][0]["classification"], "boundary_change");
        assert_eq!(cls["removed"][0]["pending_confirmation"], true);
    }

    /// Build a scene-like object carrying the polygon of a ledger for classification checks.
    fn scene_from_l1(l: &Value) -> Value {
        let walls: Vec<Value> = l["walls"].as_array().unwrap().iter().map(|w| json!({
            "id": format!("wall-s-{}", w["handle"].as_str().unwrap_or("")),
            "handle": w["handle"], "axis": w["axis"], "left_mm": w["left_mm"], "right_mm": w["right_mm"],
        })).collect();
        let rooms: Vec<Value> = l["rooms"].as_array().unwrap().iter().filter(|r| r["active"] == true).map(|r| json!({
            "id": format!("room-s-{}", r["id"].as_str().unwrap_or("")),
            "space_ref": r["space_ref"], "area_m2": r["area_m2"], "polygon": r["polygon"],
        })).collect();
        json!({"walls": walls, "openings": [], "rooms": rooms})
    }

}
