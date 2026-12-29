//! Source-scoped, read-only architectural scene shared by CLI and MCP.
use crate::space::{self, Opening, Reconstruction, Wall};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

// Ignore polygon start vertex and winding. Never use area rank as identity.
fn room_id(source: &str, poly: &[(f64, f64)]) -> String {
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
    format!(
        "room-{source}-{}",
        digest(&serde_json::to_vec(&ring).unwrap())
    )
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
