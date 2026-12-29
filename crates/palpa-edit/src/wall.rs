//! Wall width write-back shared by the GUI dialog and the file transaction.
//!
//! One operation: write the verified `TDbWall.faces` scalars (blob `0x45` /
//! `0x4d`) plus the wall height into the native `TCH_WALL` blob through the
//! self-verifying patcher, then move the two base wall face LINEs in place on
//! the canvas drawing and in the native document. The GUI calls it with the
//! user's own left/right widths (eccentric walls stay eccentric); the MCP/CLI
//! transaction calls it centred (`thickness/2`, `thickness/2`), which is the
//! exact geometry its preview showed.
use palpa_cad::doc::{Drawing, EntityKind, Handle, Space};
use palpa_codec::Value as CodecValue;
use palpa_dwg::{wallgeom, writeback};
use std::collections::BTreeMap;
use std::path::Path;

/// Canvas overlay layer owned by Palpa; its lines are never wall faces.
pub const LAYER_TCH: &str = "PALPA_TCH";

#[derive(Clone, Copy, Debug)]
pub struct Seg {
    pub a: (f64, f64),
    pub b: (f64, f64),
    pub handle: u64,
}

/// Model-space LINE / LwPolyline segments, excluding the `PALPA_TCH` overlay.
pub fn model_segments(drawing: &Drawing) -> Vec<Seg> {
    let mut out = Vec::new();
    let Some(store) = drawing.space(&Space::Model) else {
        return out;
    };
    for e in store.iter() {
        if e.common.layer.eq_ignore_ascii_case(LAYER_TCH) {
            continue;
        }
        let h = e.handle.0;
        match &e.kind {
            EntityKind::Line(ln) => out.push(Seg {
                a: (ln.a.x, ln.a.y),
                b: (ln.b.x, ln.b.y),
                handle: h,
            }),
            EntityKind::LwPolyline(pl) => {
                let n = pl.vertices.len();
                if n < 2 {
                    continue;
                }
                let cnt = if pl.closed { n } else { n - 1 };
                for i in 0..cnt {
                    let a = pl.vertices[i].p;
                    let b = pl.vertices[(i + 1) % n].p;
                    out.push(Seg {
                        a: (a.x, a.y),
                        b: (b.x, b.y),
                        handle: h,
                    });
                }
            }
            _ => {}
        }
    }
    out
}

/// Collinear segments on one side of the wall axis, clustered by offset
/// (5 mm bins, the bin closest to the axis wins ties).
pub fn dominant_side_cluster(
    segs: &[Seg],
    sx: f64,
    sy: f64,
    ex: f64,
    ey: f64,
    positive: bool,
) -> Option<(f64, Vec<u64>)> {
    let dx = ex - sx;
    let dy = ey - sy;
    let l = (dx * dx + dy * dy).sqrt();
    if l < 50.0 {
        return None;
    }
    let (ux, uy) = (dx / l, dy / l);
    let (nx, ny) = (-uy, ux);
    let mut cand: Vec<(f64, u64)> = Vec::new();
    for s in segs {
        let (x1, y1, x2, y2, h) = (s.a.0, s.a.1, s.b.0, s.b.1, s.handle);
        let (ldx, ldy) = (x2 - x1, y2 - y1);
        let ll = (ldx * ldx + ldy * ldy).sqrt();
        if ll < 40.0 || (ldx * uy - ldy * ux).abs() / ll > 0.012 {
            continue;
        }
        let mx = (x1 + x2) / 2.0;
        let my = (y1 + y2) / 2.0;
        let off = (mx - sx) * nx + (my - sy) * ny;
        if (positive && off <= 10.0) || (!positive && off >= -10.0) {
            continue;
        }
        if off.abs() > 600.0 {
            continue;
        }
        let t1 = (x1 - sx) * ux + (y1 - sy) * uy;
        let t2 = (x2 - sx) * ux + (y2 - sy) * uy;
        let ov = l.min(t1.max(t2)) - 0.0_f64.max(t1.min(t2));
        if ov > 0.45 * l.min(ll) {
            cand.push((off, h));
        }
    }
    if cand.is_empty() {
        return None;
    }
    let mut votes: std::collections::HashMap<i64, usize> = std::collections::HashMap::new();
    for (off, _) in &cand {
        *votes.entry((off / 5.0).round() as i64).or_insert(0) += 1;
    }
    let (&best_bin, _) = votes.iter().max_by(|(a_bin, a_v), (b_bin, b_v)| {
        a_v.cmp(b_v).then_with(|| {
            // Tie-breaker: smaller |offset| (closer to wall axis) wins.
            (b_bin.abs() as i64).cmp(&(a_bin.abs() as i64))
        })
    })?;
    let center = best_bin as f64 * 5.0;
    let mut hs: Vec<u64> = cand
        .iter()
        .filter(|(o, _)| (o - center).abs() <= 5.0)
        .map(|(_, h)| *h)
        .collect();
    hs.sort_unstable();
    hs.dedup();
    if hs.is_empty() {
        return None;
    }
    let mut sum = 0.0;
    for h in &hs {
        let vals: Vec<f64> = cand.iter().filter(|(_, ch)| ch == h).map(|(o, _)| *o).collect();
        sum += vals.iter().sum::<f64>() / vals.len().max(1) as f64;
    }
    Some((sum / hs.len() as f64, hs))
}

/// Measured offset of one side's face cluster (left = positive normal side,
/// right = negative). `None` when the drawing has no base line on that side.
pub fn measure_side(drawing: &Drawing, start: (f64, f64), end: (f64, f64), left: bool) -> Option<f64> {
    let segs = model_segments(drawing);
    let (off, _) = dominant_side_cluster(&segs, start.0, start.1, end.0, end.1, left)?;
    Some(if left { off } else { -off })
}

/// Measured left/right face offsets of a wall from the drawn base lines.
pub fn measure_wall_faces(drawing: &Drawing, start: (f64, f64), end: (f64, f64)) -> Option<[f64; 2]> {
    let segs = model_segments(drawing);
    let pos = dominant_side_cluster(&segs, start.0, start.1, end.0, end.1, true)?;
    let neg = dominant_side_cluster(&segs, start.0, start.1, end.0, end.1, false)?;
    Some([pos.0, -neg.0])
}

/// Apply a point transform `(x, y) -> Option<(nx, ny)>` to canvas entities.
pub fn transform_drawing_entities(
    drawing: &mut Drawing,
    handles: &[u64],
    f: &dyn Fn(f64, f64) -> Option<(f64, f64)>,
) -> usize {
    let Some(store) = drawing.space_mut(&Space::Model) else {
        return 0;
    };
    let mut n = 0;
    for h in handles {
        store.modify(Handle(*h), |ent| match &mut ent.kind {
            EntityKind::Line(ln) => {
                if let Some((x1, y1)) = f(ln.a.x, ln.a.y) {
                    ln.a.x = x1;
                    ln.a.y = y1;
                }
                if let Some((x2, y2)) = f(ln.b.x, ln.b.y) {
                    ln.b.x = x2;
                    ln.b.y = y2;
                }
                n += 1;
            }
            EntityKind::LwPolyline(pl) => {
                for v in &mut pl.vertices {
                    if let Some((nx, ny)) = f(v.p.x, v.p.y) {
                        v.p.x = nx;
                        v.p.y = ny;
                    }
                }
                n += 1;
            }
            EntityKind::Text(t) => {
                if let Some((nx, ny)) = f(t.insert.x, t.insert.y) {
                    t.insert.x = nx;
                    t.insert.y = ny;
                    n += 1;
                }
            }
            _ => {}
        });
    }
    n
}

#[derive(Clone, Debug, PartialEq)]
pub struct SideMove {
    /// Measured offset of the matched face cluster before the move.
    pub from: f64,
    /// Requested face offset after the move.
    pub to: f64,
    pub handles: Vec<u64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FaceMoveReport {
    /// Left face cluster; `None` when the base drawing has no line on that side.
    pub left: Option<SideMove>,
    /// Right face cluster; `None` when the base drawing has no line on that side.
    pub right: Option<SideMove>,
    pub native_entities: usize,
    pub canvas_entities: usize,
    /// False when the requested faces equal the measured ones (nothing moved).
    pub moved: bool,
}

impl FaceMoveReport {
    pub fn handles(&self) -> Vec<u64> {
        let mut hs: Vec<u64> = self
            .left
            .iter()
            .chain(self.right.iter())
            .flat_map(|s| s.handles.iter().copied())
            .collect();
        hs.sort_unstable();
        hs.dedup();
        hs
    }
    pub fn matched_sides(&self) -> usize {
        self.left.is_some() as usize + self.right.is_some() as usize
    }
}

/// Move the base wall face lines from the measured offsets to
/// `new_left` / `new_right` on both the canvas drawing and the native DWG.
/// Only the sides that actually have a base line are moved; a side without
/// one is reported as `None` rather than invented.
pub fn move_wall_face_lines(
    drawing: &mut Drawing,
    cad_doc: Option<&mut acadrust::CadDocument>,
    start: (f64, f64),
    end: (f64, f64),
    new_left: f64,
    new_right: f64,
) -> Result<FaceMoveReport, String> {
    let (sx, sy) = start;
    let (ex, ey) = end;
    let segs = model_segments(drawing);
    let pos = dominant_side_cluster(&segs, sx, sy, ex, ey, true);
    let neg = dominant_side_cluster(&segs, sx, sy, ex, ey, false);
    if pos.is_none() && neg.is_none() {
        return Err("画布模型空间未匹配到该墙两侧面线，改用叠加线显示".into());
    }

    let dx = ex - sx;
    let dy = ey - sy;
    let l = (dx * dx + dy * dy).sqrt().max(1e-6);
    let (ux, uy) = (dx / l, dy / l);
    let (nx, ny) = (-uy, ux);

    // A LINE is only moved when both endpoints lie within this wall's span; a
    // shared line running past the wall would drag a neighbour's face too, so
    // that side is left alone. An LwPolyline (e.g. a room outline) moves its
    // whole collinear run at the matched offset so the ring never skews.
    let movable = |hs: Vec<u64>| -> Vec<u64> {
        let Some(store) = drawing.space(&Space::Model) else {
            return Vec::new();
        };
        hs.into_iter()
            .filter(|h| match store.get(Handle(*h)).map(|e| &e.kind) {
                Some(EntityKind::Line(ln)) => {
                    let ta = (ln.a.x - sx) * ux + (ln.a.y - sy) * uy;
                    let tb = (ln.b.x - sx) * ux + (ln.b.y - sy) * uy;
                    ta >= -250.0 && ta <= l + 250.0 && tb >= -250.0 && tb <= l + 250.0
                }
                Some(EntityKind::LwPolyline(_)) => true,
                _ => false,
            })
            .collect()
    };
    let pos = pos.and_then(|(off, hs)| {
        let hs = movable(hs);
        (!hs.is_empty()).then_some((off, hs))
    });
    let neg = neg.and_then(|(off, hs)| {
        let hs = movable(hs);
        (!hs.is_empty()).then_some((off, hs))
    });
    if pos.is_none() && neg.is_none() {
        return Err("该墙两侧面线均跨墙共享，未移动底图线".into());
    }
    let pos_off = pos.as_ref().map(|p| p.0);
    let neg_off = neg.as_ref().map(|n| n.0);
    let d_pos = pos_off.map(|o| new_left - o);
    let d_neg = neg_off.map(|o| (-new_right) - o);
    let move_pos = d_pos.is_some_and(|d| d.abs() > 1e-9);
    let move_neg = d_neg.is_some_and(|d| d.abs() > 1e-9);
    let moved = move_pos || move_neg;

    let mut handles: Vec<u64> = Vec::new();
    if let Some((_, hs)) = &pos {
        handles.extend(hs.iter().copied());
    }
    if let Some((_, hs)) = &neg {
        handles.extend(hs.iter().copied());
    }
    handles.sort_unstable();
    handles.dedup();

    let f = move |x: f64, y: f64| -> Option<(f64, f64)> {
        let off = (x - sx) * nx + (y - sy) * ny;
        if let (Some(o), Some(d)) = (pos_off, d_pos) {
            if move_pos && (off - o).abs() <= 6.0 {
                return Some((x + nx * d, y + ny * d));
            }
        }
        if let (Some(o), Some(d)) = (neg_off, d_neg) {
            if move_neg && (off - o).abs() <= 6.0 {
                return Some((x + nx * d, y + ny * d));
            }
        }
        None
    };

    let n_canvas = if moved {
        transform_drawing_entities(drawing, &handles, &f)
    } else {
        0
    };
    let mut n_native = 0;
    if let Some(doc) = cad_doc {
        if moved {
            n_native = writeback::transform_native_geometry(doc, &handles, &f);
        }
    }
    if moved && n_canvas == 0 && n_native == 0 {
        return Err("面线顶点位移数为 0".into());
    }
    Ok(FaceMoveReport {
        left: pos.map(|(off, hs)| SideMove {
            from: off,
            to: new_left,
            handles: hs,
        }),
        right: neg.map(|(off, hs)| SideMove {
            from: -off,
            to: new_right,
            handles: hs,
        }),
        native_entities: n_native,
        canvas_entities: n_canvas,
        moved,
    })
}

/// Outcome of one shared wall-width write-back.
#[derive(Clone, Debug)]
pub struct WallWidthReport {
    pub handle: String,
    pub before: wallgeom::WallGeom,
    pub after: wallgeom::WallGeom,
    pub blob: Vec<u8>,
    /// `0x…` lowercase hex of `blob`, ready for `fields["blob_raw"]`.
    pub blob_hex: String,
    /// Schema fields the self-verifying patcher actually rewrote.
    pub changed_fields: Vec<String>,
    /// Face-line move on the drawing + native doc; `Err` keeps the native blob
    /// patch but tells the caller the base lines were not matched.
    pub face_lines: Result<FaceMoveReport, String>,
}

/// The single wall-width operation shared by the GUI dialog and `cad_edit`.
///
/// * `new_faces` = `[左侧宽, 右侧宽]` in mm, non-negative, sum > 0.
/// * `new_height` = 墙高 in mm, > 0.
/// The native blob's face scalars, height and the two base face lines move
/// together; a failed self-check leaves `doc` untouched.
pub fn apply_wall_width(
    doc: &mut acadrust::CadDocument,
    drawing: &mut Drawing,
    schema_dir: &Path,
    handle: &str,
    new_faces: [f64; 2],
    new_height: f64,
) -> Result<WallWidthReport, String> {
    if !new_faces[0].is_finite() || !new_faces[1].is_finite() || new_faces[0] < 0.0 || new_faces[1] < 0.0 {
        return Err("左宽/右宽必须是非负有限数".into());
    }
    if new_faces[0] + new_faces[1] <= 0.0 {
        return Err("墙宽（左宽 + 右宽）必须大于 0".into());
    }
    if !new_height.is_finite() || new_height <= 0.0 {
        return Err("墙高必须大于 0".into());
    }
    let blob = match writeback::read_entity_field_value(doc, handle, schema_dir, "blob_raw")? {
        CodecValue::Bytes(b) => b,
        _ => return Err(format!("{handle} 的 blob_raw 不是字节类型")),
    };
    let before = wallgeom::from_blob(&blob).ok_or_else(|| format!("{handle} 的墙 blob 解码失败"))?;
    let new_blob = wallgeom::set_wall_faces_height(&blob, new_faces, new_height)?;
    let after = wallgeom::from_blob(&new_blob).ok_or("新墙 blob 解码失败")?;
    let mut ov: BTreeMap<String, CodecValue> = BTreeMap::new();
    ov.insert("blob_raw".to_string(), CodecValue::Bytes(new_blob.clone()));
    let rep = writeback::patch_custom_entity(doc, handle, schema_dir, &ov)?;
    let start = (before.start[0], before.start[1]);
    let end = (before.end[0], before.end[1]);
    let same_faces = (before.faces[0] - new_faces[0]).abs() <= 1e-9
        && (before.faces[1] - new_faces[1]).abs() <= 1e-9;
    let face_lines = if same_faces {
        let segs = model_segments(drawing);
        let side = |positive: bool, to: f64| {
            dominant_side_cluster(&segs, start.0, start.1, end.0, end.1, positive)
                .map(|(off, hs)| SideMove {
                    from: if positive { off } else { -off },
                    to,
                    handles: hs,
                })
        };
        let (left, right) = (side(true, new_faces[0]), side(false, new_faces[1]));
        if left.is_none() && right.is_none() {
            Err("画布模型空间未匹配到该墙两侧面线，改用叠加线显示".into())
        } else {
            Ok(FaceMoveReport {
                left,
                right,
                native_entities: 0,
                canvas_entities: 0,
                moved: false,
            })
        }
    } else {
        move_wall_face_lines(drawing, Some(doc), start, end, new_faces[0], new_faces[1])
    };
    Ok(WallWidthReport {
        handle: handle.to_string(),
        before,
        after,
        blob_hex: hex_encode(&new_blob),
        blob: new_blob,
        changed_fields: rep.changed,
        face_lines,
    })
}

pub fn hex_encode(b: &[u8]) -> String {
    let mut s = String::with_capacity(2 + b.len() * 2);
    s.push_str("0x");
    for byte in b {
        s.push_str(&format!("{byte:02x}"));
    }
    s
}
