//! Geometry review bundle for one wall resize: classification JSON, an old/new
//! boundary overlay SVG (machine ids only, no free text from the drawing) and
//! a human-readable report skeleton.
use serde_json::Value;
use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs;
use std::io::Write as _;
use std::path::Path;

const MARGIN: f64 = 900.0;
const FONT: f64 = 230.0;
const LEGEND_H: f64 = 1000.0;

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn poly_of(room: &Value) -> Vec<(f64, f64)> {
    room["polygon"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|p| Some((p[0].as_f64()?, p[1].as_f64()?)))
                .collect()
        })
        .unwrap_or_default()
}

fn centroid(poly: &[(f64, f64)]) -> (f64, f64) {
    if poly.is_empty() {
        return (0.0, 0.0);
    }
    let (sx, sy) = poly.iter().fold((0.0, 0.0), |a, p| (a.0 + p.0, a.1 + p.1));
    (sx / poly.len() as f64, sy / poly.len() as f64)
}

fn wall_faces_poly(axis: &Value, left: f64, right: f64) -> Vec<(f64, f64)> {
    let (x, y) = (axis[0][0].as_f64().unwrap_or(0.0), axis[0][1].as_f64().unwrap_or(0.0));
    let (u, v) = (axis[1][0].as_f64().unwrap_or(0.0), axis[1][1].as_f64().unwrap_or(0.0));
    let len = (u - x).hypot(v - y).max(1e-9);
    let (nx, ny) = ((y - v) / len, (u - x) / len);
    vec![
        (x + nx * left, y + ny * left),
        (u + nx * left, v + ny * left),
        (u - nx * right, v - ny * right),
        (x - nx * right, y - ny * right),
    ]
}

fn short_id(id: &str) -> String {
    id.rsplit_once('-').map(|x| x.1.to_string()).unwrap_or_else(|| id.to_string())
}

fn points_attr(poly: &[(f64, f64)], x0: f64, y1: f64) -> String {
    poly.iter()
        .map(|(x, y)| format!("{:.1},{:.1}", x - x0 + MARGIN, y1 - y + MARGIN))
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn write(
    dir: &Path,
    before: &Value,
    after: &Value,
    wall_id: &str,
    thickness_mm: f64,
    review: &Value,
) -> Result<(), String> {
    if let Some(parent) = dir.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
    }
    fs::create_dir(dir).map_err(|e| format!("create review dir {}: {e}", dir.display()))?;
    let wall_before = before["walls"]
        .as_array()
        .and_then(|w| w.iter().find(|w| w["id"].as_str() == Some(wall_id)))
        .cloned()
        .ok_or("UNKNOWN_WALL")?;
    let wall_after = after["walls"]
        .as_array()
        .and_then(|w| w.iter().find(|w| w["id"].as_str() == Some(wall_id)))
        .cloned()
        .ok_or("UNKNOWN_WALL")?;
    let svg = overlay_svg(before, after, &wall_before, &wall_after, wall_id, thickness_mm, review)?;
    let md = report_md(review, &wall_before, &wall_after, thickness_mm);
    let result = (|| -> std::io::Result<()> {
        let mut f = fs::File::create_new(dir.join("overlay.svg"))?;
        f.write_all(svg.as_bytes())?;
        f.sync_all()?;
        let mut f = fs::File::create_new(dir.join("review.json"))?;
        f.write_all(serde_json::to_vec_pretty(review).unwrap().as_slice())?;
        f.sync_all()?;
        let mut f = fs::File::create_new(dir.join("review.md"))?;
        f.write_all(md.as_bytes())?;
        f.sync_all()
    })();
    result.map_err(|e| format!("write review bundle: {e}"))
}

fn overlay_svg(
    before: &Value,
    after: &Value,
    wall_before: &Value,
    wall_after: &Value,
    wall_id: &str,
    thickness_mm: f64,
    review: &Value,
) -> Result<String, String> {
    // View: changed rooms + wall old/new footprints + margin.
    let mut bx = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut grow = |poly: &[(f64, f64)]| {
        for &(x, y) in poly {
            if !x.is_finite() || !y.is_finite() {
                continue;
            }
            bx.0 = bx.0.min(x);
            bx.1 = bx.1.min(y);
            bx.2 = bx.2.max(x);
            bx.3 = bx.3.max(y);
        }
    };
    let cls = &review["classification"];
    let removed_ids: BTreeSet<&str> = cls["removed"]
        .as_array()
        .map(|a| a.iter().filter_map(|r| r["id"].as_str()).collect())
        .unwrap_or_default();
    let added_ids: BTreeSet<&str> = cls["added"]
        .as_array()
        .map(|a| a.iter().filter_map(|r| r["id"].as_str()).collect())
        .unwrap_or_default();
    for r in before["rooms"].as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
        if removed_ids.contains(r["id"].as_str().unwrap_or("")) {
            grow(&poly_of(r));
        }
    }
    for r in after["rooms"].as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
        if added_ids.contains(r["id"].as_str().unwrap_or("")) {
            grow(&poly_of(r));
        }
    }
    let lb = wall_before["left_mm"].as_f64().unwrap_or(0.0);
    let rb = wall_before["right_mm"].as_f64().unwrap_or(0.0);
    let la = wall_after["left_mm"].as_f64().unwrap_or(0.0);
    let ra = wall_after["right_mm"].as_f64().unwrap_or(0.0);
    grow(&wall_faces_poly(&wall_before["axis"], lb, rb));
    grow(&wall_faces_poly(&wall_after["axis"], la, ra));
    if !bx.0.is_finite() {
        return Err("empty review view".into());
    }
    let (x0, y1) = (bx.0, bx.3);
    // Reserve a top band for the legend so it never covers the drawing.
    let (w, h) = (bx.2 - bx.0 + 2.0 * MARGIN, bx.3 - bx.1 + 2.0 * MARGIN + LEGEND_H);
    let sx = |x: f64| x - x0 + MARGIN;
    let sy = |y: f64| y1 - y + MARGIN + LEGEND_H;

    let mut body = String::new();
    // Unchanged rooms inside the view: light outline.
    for r in before["rooms"].as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
        if removed_ids.contains(r["id"].as_str().unwrap_or("")) {
            continue;
        }
        let poly = poly_of(r);
        let (cx, cy) = centroid(&poly);
        if cx < bx.0 - 400.0 || cx > bx.2 + 400.0 || cy < bx.1 - 400.0 || cy > bx.3 + 400.0 {
            continue;
        }
        let _ = writeln!(
            body,
            r##"<polygon class="unchanged" data-scene-id="{}" points="{}" fill="none" stroke="#94a3b8" stroke-width="18" stroke-opacity="0.55"/>"##,
            esc(r["id"].as_str().unwrap_or("")),
            points_attr(&poly, x0, y1)
        );
    }
    // Old boundaries (removed rooms).
    for item in cls["removed"].as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
        let id = item["id"].as_str().unwrap_or("");
        let Some(r) = before["rooms"].as_array().and_then(|a| a.iter().find(|r| r["id"].as_str() == Some(id))) else {
            continue;
        };
        let poly = poly_of(r);
        let pending = item["pending_confirmation"] == true;
        let kind = item["classification"].as_str().unwrap_or("");
        let dash = match kind {
            "boundary_change" => "",
            "split" => r##" stroke-dasharray="160 90""##,
            _ => r##" stroke-dasharray="60 70""##,
        };
        let ring = if pending {
            format!(
                r##"<polygon points="{}" fill="none" stroke="#f59e0b" stroke-width="90" stroke-opacity="0.55"/>"##,
                points_attr(&poly, x0, y1)
            )
        } else {
            String::new()
        };
        let _ = writeln!(
            body,
            r##"{}<polygon class="old" data-scene-id="{}" data-classification="{}" data-pending="{}" points="{}" fill="#dc2626" fill-opacity="0.10" stroke="#dc2626" stroke-width="34"{}/>"##,
            ring,
            esc(id),
            esc(kind),
            pending,
            points_attr(&poly, x0, y1),
            dash
        );
        let (cx, cy) = centroid(&poly);
        let _ = writeln!(
            body,
            r##"<text x="{:.1}" y="{:.1}" font-family="sans-serif" font-size="{FONT}" fill="#991b1b">旧 {} · {:.2} m²{}</text>"##,
            sx(cx),
            sy(cy) - FONT * 0.9,
            esc(item["space_ref"].as_str().unwrap_or("")),
            item["area_m2"].as_f64().unwrap_or(0.0),
            if pending { " ⚠待确认" } else { "" }
        );
    }
    // New boundaries (added rooms).
    for item in cls["added"].as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
        let id = item["id"].as_str().unwrap_or("");
        let Some(r) = after["rooms"].as_array().and_then(|a| a.iter().find(|r| r["id"].as_str() == Some(id))) else {
            continue;
        };
        let poly = poly_of(r);
        let pending = item["pending_confirmation"] == true;
        let kind = item["classification"].as_str().unwrap_or("");
        let dash = match kind {
            "boundary_change" => "",
            "split_child" => r##" stroke-dasharray="160 90""##,
            "merge" => r##" stroke-dasharray="90 60 20 60""##,
            _ => r##" stroke-dasharray="60 70""##,
        };
        let ring = if pending {
            format!(
                r##"<polygon points="{}" fill="none" stroke="#f59e0b" stroke-width="90" stroke-opacity="0.55"/>"##,
                points_attr(&poly, x0, y1)
            )
        } else {
            String::new()
        };
        let _ = writeln!(
            body,
            r##"{}<polygon class="new" data-scene-id="{}" data-classification="{}" data-pending="{}" points="{}" fill="#2563eb" fill-opacity="0.10" stroke="#2563eb" stroke-width="34"{}/>"##,
            ring,
            esc(id),
            esc(kind),
            pending,
            points_attr(&poly, x0, y1),
            dash
        );
        let (cx, cy) = centroid(&poly);
        let _ = writeln!(
            body,
            r##"<text x="{:.1}" y="{:.1}" font-family="sans-serif" font-size="{FONT}" fill="#1e40af">新 {} · {:.2} m²{}</text>"##,
            sx(cx),
            sy(cy) + FONT * 1.1,
            esc(item["space_ref"].as_str().unwrap_or("")),
            item["area_m2"].as_f64().unwrap_or(0.0),
            if pending { " ⚠待确认" } else { "" }
        );
    }
    // Wall: old faces dashed, new faces solid, axis.
    let axis = &wall_before["axis"];
    let (ax0, ay0) = (axis[0][0].as_f64().unwrap_or(0.0), axis[0][1].as_f64().unwrap_or(0.0));
    let (ax1, ay1) = (axis[1][0].as_f64().unwrap_or(0.0), axis[1][1].as_f64().unwrap_or(0.0));
    let old_poly = wall_faces_poly(axis, lb, rb);
    let new_poly = wall_faces_poly(axis, la, ra);
    let _ = writeln!(
        body,
        r##"<polygon class="wall-old" points="{}" fill="none" stroke="#475569" stroke-width="24" stroke-dasharray="70 50"/>"##,
        points_attr(&old_poly, x0, y1)
    );
    let _ = writeln!(
        body,
        r##"<polygon class="wall-new" points="{}" fill="#ea580c" fill-opacity="0.22" stroke="#ea580c" stroke-width="44"/>"##,
        points_attr(&new_poly, x0, y1)
    );
    let _ = writeln!(
        body,
        r##"<line class="wall-axis" x1="{:.1}" y1="{:.1}" x2="{:.1}" y2="{:.1}" stroke="#111827" stroke-width="20" stroke-dasharray="120 60"/>"##,
        sx(ax0),
        sy(ay0),
        sx(ax1),
        sy(ay1)
    );
    let mid = ((ax0 + ax1) / 2.0, (ay0 + ay1) / 2.0);
    let _ = writeln!(
        body,
        r##"<text x="{:.1}" y="{:.1}" font-family="sans-serif" font-size="{FONT}" font-weight="bold" fill="#9a3412">{} · 墙厚 {:.0}→{:.0} mm（{:.0}/{:.0} → {:.0}/{:.0}）</text>"##,
        sx(mid.0) + 200.0,
        sy(mid.1) - 260.0,
        esc(&short_id(wall_id)),
        lb + rb,
        thickness_mm,
        lb,
        rb,
        la,
        ra
    );

    // Legend (screen space, top-left).
    let summary = &cls["summary"];
    let legend = format!(
        concat!(
            r##"<g font-family="sans-serif" font-size="210" fill="#0f172a">"##,
            r##"<rect x="40" y="40" width="2050" height="900" fill="#ffffff" fill-opacity="0.88" stroke="#cbd5e1" stroke-width="10"/>"##,
            r##"<text x="90" y="290" font-size="260" font-weight="bold">墙厚变更几何复核 · 新旧边界叠图</text>"##,
            r##"<text x="90" y="520">旧边界（红实线=边界变化 / 红虚线=分裂 / 红点线=消失）　新边界（蓝实线=边界变化 / 蓝虚线=分裂子房 / 蓝点线=合并/未匹配）</text>"##,
            r##"<text x="90" y="740">橙圈=待人工确认　橙框=加厚后墙面　灰虚线=加厚前墙面　黑虚线=墙轴线　灰细线=未变化房间</text>"##,
            r##"<text x="90" y="880">不变 {} · 移除 {} · 新增 {} · 边界变化 {} · 分裂 {} · 合并 {} · 待确认 {} · 异常 {}</text>"##,
            r##"</g>"##
        ),
        summary["unchanged_rooms"], summary["removed_rooms"], summary["added_rooms"],
        summary["boundary_change"], summary["split"], summary["merge"],
        summary["pending_confirmation"], summary["anomalies"]
    );

    Ok(format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w:.1} {h:.1}" width="{w:.0}" height="{h:.0}"><rect width="100%" height="100%" fill="#f8fafc"/>{}{legend}</svg>"##,
        body
    ))
}

fn report_md(review: &Value, wall_before: &Value, wall_after: &Value, thickness_mm: f64) -> String {
    let cls = &review["classification"];
    let s = &cls["summary"];
    let mut out = String::new();
    let _ = writeln!(
        out,
        "# 墙厚变更几何复核 — {}\n\n墙厚 {:.0} → {:.0} mm（左 {:.0} → {:.0} / 右 {:.0} → {:.0}），叠图见 `overlay.svg`，机器数据见 `review.json`。\n",
        wall_after["handle"].as_str().unwrap_or(""),
        wall_before["left_mm"].as_f64().unwrap_or(0.0) + wall_before["right_mm"].as_f64().unwrap_or(0.0),
        thickness_mm,
        wall_before["left_mm"].as_f64().unwrap_or(0.0),
        wall_after["left_mm"].as_f64().unwrap_or(0.0),
        wall_before["right_mm"].as_f64().unwrap_or(0.0),
        wall_after["right_mm"].as_f64().unwrap_or(0.0),
    );
    let _ = writeln!(
        out,
        "不变 {} · 移除 {} · 新增 {} · 边界变化 {} · 分裂 {}（子房 {}）· 合并 {} · 消失 {} · 未匹配 {} · 待确认 {} · 异常 {}\n",
        s["unchanged_rooms"], s["removed_rooms"], s["added_rooms"], s["boundary_change"],
        s["split"], s["split_child"], s["merge"], s["vanished"], s["new_unmatched"],
        s["pending_confirmation"], s["anomalies"]
    );
    let _ = writeln!(out, "## 旧边界（移除的房间）\n\n| 旧房间 | 面积 m² | 距墙 mm | 分类 | 待确认 | 匹配新房间 |\n|---|---|---|---|---|---|");
    for item in cls["removed"].as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
        let m = item["matches"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|m| format!("{} (IoU {:.2})", m["space_ref"].as_str().unwrap_or(""), m["iou"].as_f64().unwrap_or(0.0)))
                    .collect::<Vec<_>>()
                    .join("；")
            })
            .unwrap_or_default();
        let _ = writeln!(
            out,
            "| {} | {:.2} | {:.0} | {} | {} | {} |",
            item["space_ref"].as_str().unwrap_or(""),
            item["area_m2"].as_f64().unwrap_or(0.0),
            item["distance_to_wall_mm"].as_f64().unwrap_or(0.0),
            item["classification"].as_str().unwrap_or(""),
            if item["pending_confirmation"] == true { "是" } else { "否" },
            m
        );
    }
    let _ = writeln!(out, "\n## 新边界（新增的房间）\n\n| 新房间 | 面积 m² | 距墙 mm | 分类 | 待确认 | 匹配旧房间 |\n|---|---|---|---|---|---|");
    for item in cls["added"].as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
        let m = item["matches"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|m| format!("{} (IoU {:.2})", m["space_ref"].as_str().unwrap_or(""), m["iou"].as_f64().unwrap_or(0.0)))
                    .collect::<Vec<_>>()
                    .join("；")
            })
            .unwrap_or_default();
        let _ = writeln!(
            out,
            "| {} | {:.2} | {:.0} | {} | {} | {} |",
            item["space_ref"].as_str().unwrap_or(""),
            item["area_m2"].as_f64().unwrap_or(0.0),
            item["distance_to_wall_mm"].as_f64().unwrap_or(0.0),
            item["classification"].as_str().unwrap_or(""),
            if item["pending_confirmation"] == true { "是" } else { "否" },
            m
        );
    }
    let _ = writeln!(out, "\n## 异常\n");
    let anomalies = cls["anomalies"].as_array().cloned().unwrap_or_default();
    if anomalies.is_empty() {
        let _ = writeln!(out, "无：距墙轴线 > {} mm 的房间没有任何变化。", palpa_plan::scene::DISTANT_WALL_MM);
    } else {
        for a in anomalies {
            let _ = writeln!(out, "- {} {} ({}) 距墙 {:.0} mm", a["kind"].as_str().unwrap_or(""), a["space_ref"].as_str().unwrap_or(""), a["side"].as_str().unwrap_or(""), a["distance_to_wall_mm"].as_f64().unwrap_or(0.0));
        }
    }
    let _ = writeln!(out, "\n> 自动分类仅按多边形重叠估计（栅格采样）给出，歧义项保持「待确认」；以原图与人工标注为准。");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn overlay_marks_old_new_and_pending() {
        let before = json!({
            "walls": [{"id": "wall-s-0x1", "handle": "0x1", "axis": [[0, 0], [4000, 0]], "left_mm": 100.0, "right_mm": 100.0}],
            "rooms": [{"id": "room-s-old", "space_ref": "room#1", "polygon": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]], "area_m2": 12.0}]
        });
        let after = json!({
            "walls": [{"id": "wall-s-0x1", "handle": "0x1", "axis": [[0, 0], [4000, 0]], "left_mm": 150.0, "right_mm": 150.0}],
            "rooms": [{"id": "room-s-new", "space_ref": "room#1", "polygon": [[0, 0], [4000, 0], [4000, 2900], [0, 2900]], "area_m2": 11.6}]
        });
        let cls = palpa_plan::scene::classify_rooms(&before, &after, "wall-s-0x1").unwrap();
        let review = json!({"classification": cls, "requires_review": true});
        let dir = std::env::temp_dir().join(format!("palpa-review-test-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        write(&dir, &before, &after, "wall-s-0x1", 300.0, &review).unwrap();
        let svg = fs::read_to_string(dir.join("overlay.svg")).unwrap();
        assert!(svg.contains("class=\"old\"") && svg.contains("class=\"new\"") && svg.contains("class=\"wall-new\""));
        assert!(svg.contains("data-scene-id=\"room-s-old\"") && svg.contains("data-scene-id=\"room-s-new\""));
        assert!(dir.join("review.md").exists());
        fs::remove_dir_all(dir).unwrap();
    }
}
