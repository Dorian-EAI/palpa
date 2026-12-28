//! Architectural 2D symbols & grid generator (standard CAD geometry: LINE / CIRCLE / TEXT).
//!
//! These commands create **standard CAD entities** on well-known layers (`AXIS`,
//! `AXIS_LABEL`, `PALPA_SYM`), drawn immediately on the canvas and mirrored into
//! `cad_doc` so a saved DWG carries them too. They do NOT pretend to be binary
//! native `TCH_*` custom-class instances.

use palpa_cad::doc::{Circle as DocCircle, EntityKind, Line as DocLine, Text as DocText};
use palpa_cad::doc::{Drawing, Handle};
use palpa_cad::geom::Vec3;
use palpa_dwg::writeback;
use std::collections::BTreeMap;

pub const LAYER_AXIS: &str = "AXIS";
pub const LAYER_AXIS_LABEL: &str = "AXIS_LABEL";
pub const LAYER_SYM: &str = "PALPA_SYM";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SymbolKind {
    Grid,
    SingleAxis,
    DrawingName,
    Elevation,
    NorthThumb,
    Symmetry,
    Rupture,
    Section,
    IndexPointer,
    Insight,
}

impl SymbolKind {
    pub fn title(self) -> &'static str {
        match self {
            Self::Grid => "绘制轴网",
            Self::SingleAxis => "单轴绘制",
            Self::DrawingName => "图名标注",
            Self::Elevation => "标高标注",
            Self::NorthThumb => "画指北针",
            Self::Symmetry => "画对称轴",
            Self::Rupture => "加折断线",
            Self::Section => "剖切符号",
            Self::IndexPointer => "指向索引",
            Self::Insight => "内视符号",
        }
    }

    /// 1 click or 2 clicks on canvas.
    pub fn clicks(self) -> u8 {
        match self {
            Self::SingleAxis | Self::Symmetry | Self::Rupture | Self::Section => 2,
            _ => 1,
        }
    }

    /// Whether a small parameter dialog adds value before placing.
    pub fn wants_param_dialog(self) -> bool {
        !matches!(self, Self::Symmetry | Self::Rupture)
    }
}

#[derive(Clone, Debug)]
pub struct SymParams {
    /// 开间间距列表 (mm), supports `3*3600` repeats.
    pub spans_x: String,
    /// 进深间距列表 (mm).
    pub spans_y: String,
    /// X 向起始轴号 (e.g. "1").
    pub x_start: String,
    /// Y 向起始轴号 (e.g. "A").
    pub y_start: String,
    /// 轴线出头长度 mm.
    pub ext: f64,
    /// 轴号圆/索引圆半径 mm.
    pub r: f64,
    /// 基准字高 mm.
    pub h: f64,
    /// 图名文字.
    pub title: String,
    /// 比例文字.
    pub scale: String,
    /// 标高值 (m).
    pub val: f64,
    /// 主编号.
    pub code: String,
    /// 副编号 (索引下半圆/页码).
    pub sub_code: String,
    /// 指北针旋转角 (°).
    pub rot_deg: f64,
}

impl Default for SymParams {
    fn default() -> Self {
        Self {
            spans_x: "3600,3600,3600".into(),
            spans_y: "4200,4800,4200".into(),
            x_start: "1".into(),
            y_start: "A".into(),
            ext: 1200.0,
            r: 400.0,
            h: 300.0,
            title: "一层平面图".into(),
            scale: "1:100".into(),
            val: 0.0,
            code: "1".into(),
            sub_code: "01".into(),
            rot_deg: 0.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Prim {
    Line([f64; 2], [f64; 2]),
    Circle(f64, f64, f64),
    Text { x: f64, y: f64, h: f64, value: String },
    CenterText { cx: f64, cy: f64, h: f64, value: String },
    /// Left/baseline text rotated by `rot` radians around its insertion point.
    RotText { x: f64, y: f64, h: f64, rot: f64, value: String },
}

#[derive(Clone, Debug)]
pub struct SymInstance {
    pub kind: String,
    pub anchor: (f64, f64),
    pub canvas_handles: Vec<u64>,
    pub native_handles: Vec<u64>,
    /// Handle of the main numeric text (for 标高改值), if any.
    pub label_ch: Option<u64>,
    pub label_nh: Option<u64>,
    pub text_value: String,
}

/// Parse span lists like `"3600,3600,4200"` or `"3*3600, 4200"`.
pub fn parse_spans(s: &str) -> Result<Vec<f64>, String> {
    let mut out = Vec::new();
    let norm = s.replace('，', ",").replace(';', ",");
    for part in norm.split(',') {
        let p = part.trim();
        if p.is_empty() {
            continue;
        }
        if let Some((mul, val)) = p.split_once('*') {
            let m: usize = mul.trim().parse().map_err(|_| format!("重复次数无效: `{mul}`"))?;
            let v: f64 = val.trim().parse().map_err(|_| format!("间距无效: `{val}`"))?;
            if m == 0 || m > 100 || v <= 0.0 {
                return Err(format!("间距段 `{p}` 的倍数或数值不合法"));
            }
            for _ in 0..m {
                out.push(v);
            }
        } else {
            let v: f64 = p.parse().map_err(|_| format!("间距无效: `{p}`"))?;
            if v <= 0.0 {
                return Err(format!("间距必须大于 0: `{p}`"));
            }
            out.push(v);
        }
    }
    if out.is_empty() || out.len() > 200 {
        return Err("间距列表为空或超过 200 跨".into());
    }
    Ok(out)
}

/// Numeric axis labels starting from `start` (integer string, default 1).
pub fn numeric_labels(start: &str, count: usize) -> Vec<String> {
    let s0: i64 = start.trim().parse().unwrap_or(1);
    (0..count).map(|i| (s0 + i as i64).to_string()).collect()
}

/// Alphabetic axis labels skipping I, O, Z (GB/T 50001 建筑轴号惯例).
pub fn alpha_labels(start: &str, count: usize) -> Vec<String> {
    let alphabet: Vec<char> = "ABCDEFGHJKLMNPQRSTUVWXY".chars().collect(); // 23 letters, skip I, O, Z
    let first = start.trim().chars().next().map(|c| c.to_ascii_uppercase()).unwrap_or('A');
    let start_idx = alphabet.iter().position(|c| *c == first).unwrap_or(0);
    let mut out = Vec::new();
    for i in 0..count {
        let idx = start_idx + i;
        let s = if idx < alphabet.len() {
            alphabet[idx].to_string()
        } else {
            // Wrap into two-letter labels AA, AB... skipping I/O/Z letters in second slot.
            let first_idx = (idx / alphabet.len()) % alphabet.len();
            let second_idx = idx % alphabet.len();
            format!("{}{}", alphabet[first_idx], alphabet[second_idx])
        };
        out.push(s);
    }
    out
}

fn fmt_signed_m(v: f64) -> String {
    if v.abs() < 1e-9 {
        format!("{:.3}", 0.0)
    } else {
        format!("{v:.3}")
    }
}

/// Pure geometry generator: returns `(anchor, Vec<(layer, Prim)>)`.
pub fn generate(
    kind: SymbolKind,
    p: &SymParams,
    a: (f64, f64),
    b: (f64, f64),
) -> Result<((f64, f64), Vec<(String, Prim)>), String> {
    let ls = LAYER_SYM.to_string();
    let mut out: Vec<(String, Prim)> = Vec::new();
    match kind {
        SymbolKind::Grid => {
            let sx = parse_spans(&p.spans_x)?;
            let sy = parse_spans(&p.spans_y)?;
            let mut xs = vec![a.0];
            for w in &sx {
                xs.push(xs.last().copied().unwrap_or(a.0) + w);
            }
            let mut ys = vec![a.1];
            for w in &sy {
                ys.push(ys.last().copied().unwrap_or(a.1) + w);
            }
            let (xmin, xmax) = (a.0, *xs.last().unwrap());
            let (ymin, ymax) = (a.1, *ys.last().unwrap());
            let ext = p.ext.max(0.0);
            let r = p.r.max(50.0);
            let th = p.h.max(50.0);
            for &x in &xs {
                out.push((LAYER_AXIS.into(), Prim::Line([x, ymin - ext], [x, ymax + ext])));
            }
            for &y in &ys {
                out.push((LAYER_AXIS.into(), Prim::Line([xmin - ext, y], [xmax + ext, y])));
            }
            let xl = numeric_labels(&p.x_start, xs.len());
            for (i, &x) in xs.iter().enumerate() {
                for yc in [ymin - ext - r, ymax + ext + r] {
                    out.push((LAYER_AXIS_LABEL.into(), Prim::Circle(x, yc, r)));
                    out.push((LAYER_AXIS_LABEL.into(), Prim::CenterText {
                        cx: x,
                        cy: yc,
                        h: th,
                        value: xl[i].clone(),
                    }));
                }
            }
            let yl = alpha_labels(&p.y_start, ys.len());
            for (i, &y) in ys.iter().enumerate() {
                for xc in [xmin - ext - r, xmax + ext + r] {
                    out.push((LAYER_AXIS_LABEL.into(), Prim::Circle(xc, y, r)));
                    out.push((LAYER_AXIS_LABEL.into(), Prim::CenterText {
                        cx: xc,
                        cy: y,
                        h: th,
                        value: yl[i].clone(),
                    }));
                }
            }
            let _ = ls;
            return Ok(((xmin, ymin), out));
        }
        SymbolKind::SingleAxis => {
            let dx = b.0 - a.0;
            let dy = b.1 - a.1;
            let len = dx.hypot(dy);
            if len < 100.0 {
                return Err("轴线长度不足 100mm".into());
            }
            let (ux, uy) = (dx / len, dy / len);
            let end = (b.0 + ux * p.ext.max(300.0), b.1 + uy * p.ext.max(300.0));
            out.push((LAYER_AXIS.into(), Prim::Line([a.0, a.1], [b.0, b.1])));
            let r = p.r.max(50.0);
            let th = p.h.max(50.0);
            let cc = (end.0 + ux * r, end.1 + uy * r);
            out.push((LAYER_AXIS_LABEL.into(), Prim::Line([end.0, end.1], [cc.0, cc.1])));
            out.push((LAYER_AXIS_LABEL.into(), Prim::Circle(cc.0, cc.1, r)));
            let lbl = if p.code.trim().is_empty() { "1".into() } else { p.code.trim().to_string() };
            out.push((LAYER_AXIS_LABEL.into(), Prim::CenterText {
                cx: cc.0,
                cy: cc.1,
                h: th,
                value: lbl,
            }));
            return Ok((a, out));
        }
        SymbolKind::DrawingName => {
            let th = p.h.max(100.0);
            let t = if p.title.trim().is_empty() { "平面图" } else { p.title.trim() };
            let sc = p.scale.trim();
            let tw = (t.chars().count() as f64) * th * 1.4;
            out.push((ls.clone(), Prim::Text { x: a.0 - tw / 2.0, y: a.1, h: th * 1.4, value: t.to_string() }));
            if !sc.is_empty() {
                let sw = sc.len() as f64 * th * 0.6;
                out.push((ls.clone(), Prim::Text { x: a.0 - sw / 2.0, y: a.1 - th * 2.2, h: th, value: sc.to_string() }));
            }
            let half = (tw / 2.0 + 600.0).max(1500.0);
            let ly = a.1 - th * (if sc.is_empty() { 1.2 } else { 3.2 });
            out.push((ls.clone(), Prim::Line([a.0 - half, ly], [a.0 + half, ly])));
            out.push((ls.clone(), Prim::Line([a.0 - half, ly - 120.0], [a.0 + half, ly - 120.0])));
            return Ok((a, out));
        }
        SymbolKind::Elevation => {
            let s = p.h.max(100.0); // triangle half-base size in mm (250..300 typical)
            let h_tri = s * 1.7320508;
            let top_y = a.1 + h_tri;
            // Inverted isosceles right-ish triangle with apex at (a.x, a.y).
            out.push((ls.clone(), Prim::Line([a.0, a.1], [a.0 - s, top_y])));
            out.push((ls.clone(), Prim::Line([a.0 - s, top_y], [a.0 + s, top_y])));
            out.push((ls.clone(), Prim::Line([a.0 + s, top_y], [a.0, a.1])));
            // Horizontal leader line for value text.
            out.push((ls.clone(), Prim::Line([a.0 - s, top_y], [a.0 + s * 7.0, top_y])));
            let txt = fmt_signed_m(p.val);
            out.push((ls.clone(), Prim::Text {
                x: a.0 + s * 0.8,
                y: top_y + s * 0.55,
                h: s * 0.95,
                value: txt,
            }));
            return Ok((a, out));
        }
        SymbolKind::NorthThumb => {
            let r = p.r.max(200.0);
            let rot = p.rot_deg.to_radians();
            let (cs, sn) = (rot.cos(), rot.sin());
            let rp = |dx: f64, dy: f64| -> [f64; 2] { [a.0 + dx * cs - dy * sn, a.1 + dx * sn + dy * cs] };
            out.push((ls.clone(), Prim::Circle(a.0, a.1, r)));
            let t1 = rp(0.0, r * 0.85);
            let t2 = rp(-r * 0.3, -r * 0.65);
            let t3 = rp(r * 0.3, -r * 0.65);
            out.push((ls.clone(), Prim::Line(t1, t2)));
            out.push((ls.clone(), Prim::Line(t2, t3)));
            out.push((ls.clone(), Prim::Line(t3, t1)));
            // Crosshair vertical line.
            let c1 = rp(0.0, -r);
            let c2 = rp(0.0, r * 0.85);
            out.push((ls.clone(), Prim::Line(c1, c2)));
            out.push((ls.clone(), Prim::Text {
                x: a.0 - p.h * 0.4,
                y: a.1 + r + p.h * 0.4,
                h: p.h.max(200.0),
                value: "N".into(),
            }));
            return Ok((a, out));
        }
        SymbolKind::Symmetry => {
            let dx = b.0 - a.0;
            let dy = b.1 - a.1;
            let len = dx.hypot(dy);
            if len < 100.0 {
                return Err("对称轴长度不足 100mm".into());
            }
            let (ux, uy) = (dx / len, dy / len);
            let (nx, ny) = (-uy, ux);
            // Chain-line pattern along segment: long dash 500, gap 150, dot 60, gap 150.
            let mut t = 0.0;
            while t < len {
                let t_end = (t + 500.0).min(len);
                out.push((ls.clone(), Prim::Line([a.0 + ux * t, a.1 + uy * t], [a.0 + ux * t_end, a.1 + uy * t_end])));
                t = t_end + 150.0;
                if t < len {
                    let t_dot = (t + 60.0).min(len);
                    out.push((ls.clone(), Prim::Line([a.0 + ux * t, a.1 + uy * t], [a.0 + ux * t_dot, a.1 + uy * t_dot])));
                    t = t_dot + 150.0;
                }
            }
            // Two parallel short bars at each end (perpendicular to axis).
            let bar_half = p.h.max(100.0) * 1.5;
            for end_t in [-400.0, -150.0, len + 150.0, len + 400.0] {
                let cx = a.0 + ux * end_t;
                let cy = a.1 + uy * end_t;
                out.push((ls.clone(), Prim::Line([cx - nx * bar_half, cy - ny * bar_half], [cx + nx * bar_half, cy + ny * bar_half])));
            }
            return Ok((((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0), out));
        }
        SymbolKind::Rupture => {
            let dx = b.0 - a.0;
            let dy = b.1 - a.1;
            let len = dx.hypot(dy);
            if len < 200.0 {
                return Err("折断线长度不足 200mm".into());
            }
            let (ux, uy) = (dx / len, dy / len);
            let (nx, ny) = (-uy, ux);
            let half = (len * 0.12).min(600.0).max(150.0);
            let mid = len / 2.0;
            let p_at = |t: f64, o: f64| -> [f64; 2] { [a.0 + ux * t + nx * o, a.1 + uy * t + ny * o] };
            // Left straight -> up-jog -> across -> down-jog -> right straight (Z-break).
            let pts = [
                p_at(0.0, 0.0),
                p_at(mid - half, 0.0),
                p_at(mid - half * 0.3, 300.0),
                p_at(mid + half * 0.3, -300.0),
                p_at(mid + half, 0.0),
                p_at(len, 0.0),
            ];
            for w in pts.windows(2) {
                out.push((ls.clone(), Prim::Line(w[0], w[1])));
            }
            return Ok((((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0), out));
        }
        SymbolKind::Section => {
            let dx = b.0 - a.0;
            let dy = b.1 - a.1;
            let len = dx.hypot(dy);
            if len < 100.0 {
                return Err("剖切线长度不足 100mm".into());
            }
            let (ux, uy) = (dx / len, dy / len);
            // Direction normal (looking direction of section arrows).
            let (nx, ny) = (-uy, ux);
            let cut_l = p.r.max(200.0) * 2.5;
            for (px, py) in [(a.0, a.1), (b.0, b.1)] {
                // Heavy position stroke (drawn as two close parallel segments for weight).
                for off in [-20.0, 20.0] {
                    out.push((ls.clone(), Prim::Line(
                        [px - ux * cut_l * 0.5 + nx * off, py - uy * cut_l * 0.5 + ny * off],
                        [px + ux * cut_l * 0.5 + nx * off, py + uy * cut_l * 0.5 + ny * off],
                    )));
                }
                // Direction arrow leg from position stroke end outward.
                let sx = px - ux * (cut_l * 0.5 + 800.0);
                let sy = py - uy * (cut_l * 0.5 + 800.0);
                out.push((ls.clone(), Prim::Line([px - ux * cut_l * 0.5, py - uy * cut_l * 0.5], [sx, sy])));
                let code = p.code.trim();
                let lbl = if code.is_empty() { "1" } else { code };
                out.push((ls.clone(), Prim::Text {
                    x: sx - p.h * 0.3,
                    y: sy - p.h * 0.4,
                    h: p.h.max(100.0),
                    value: lbl.to_string(),
                }));
            }
            let _ = (nx, ny);
            return Ok((((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0), out));
        }
        SymbolKind::IndexPointer => {
            let r = p.r.max(200.0);
            let th = (r * 0.55).min(p.h.max(100.0) * 1.4);
            out.push((ls.clone(), Prim::Circle(a.0, a.1, r)));
            out.push((ls.clone(), Prim::Line([a.0 - r, a.1], [a.0 + r, a.1])));
            let up = if p.code.trim().is_empty() { "1" } else { p.code.trim() };
            let dn = if p.sub_code.trim().is_empty() { "-" } else { p.sub_code.trim() };
            out.push((ls.clone(), Prim::Text { x: a.0 - th * 0.3 * up.len() as f64, y: a.1 + r * 0.22, h: th, value: up.into() }));
            out.push((ls.clone(), Prim::Text { x: a.0 - th * 0.3 * dn.len() as f64, y: a.1 - r * 0.68, h: th, value: dn.into() }));
            return Ok((a, out));
        }
        SymbolKind::Insight => {
            let r = p.r.max(200.0);
            out.push((ls.clone(), Prim::Circle(a.0, a.1, r)));
            // Viewing corner flag (L-shape pointing NE) inside circle.
            out.push((ls.clone(), Prim::Line([a.0 - r * 0.5, a.1 - r * 0.2], [a.0 - r * 0.5, a.1 + r * 0.55])));
            out.push((ls.clone(), Prim::Line([a.0 - r * 0.5, a.1 + r * 0.55], [a.0 + r * 0.55, a.1 + r * 0.55])));
            let code = if p.code.trim().is_empty() { "A" } else { p.code.trim() };
            out.push((ls.clone(), Prim::Text {
                x: a.0 - p.h * 0.35,
                y: a.1 - r * 0.65,
                h: p.h.max(100.0),
                value: code.into(),
            }));
            return Ok((a, out));
        }
    }
}

/// Write generated primitives into `Drawing` (model space) and optional `cad_doc`.
/// Returns the tracked `SymInstance` with all handles (and main numeric text handle).
pub fn emit(
    drawing: &mut Drawing,
    mut cad_doc: Option<&mut acadrust::CadDocument>,
    kind_label: &str,
    anchor: (f64, f64),
    prims: &[(String, Prim)],
) -> SymInstance {
    let mut canvas_handles = Vec::new();
    let mut native_handles = Vec::new();
    let mut label_ch = None;
    let mut label_nh = None;
    let mut text_value = String::new();
    let mut text_seen = false;

    // Group Line/Circle/Text by layer for native batch writeback.
    let mut lines_by_layer: BTreeMap<String, Vec<([f64; 2], [f64; 2])>> = BTreeMap::new();
    let mut circles_by_layer: BTreeMap<String, Vec<(f64, f64, f64)>> = BTreeMap::new();
    let mut texts_by_layer: BTreeMap<String, Vec<(f64, f64, f64, String)>> = BTreeMap::new();
    let mut center_texts_by_layer: BTreeMap<String, Vec<(f64, f64, f64, String)>> = BTreeMap::new();
    let mut rot_texts_by_layer: BTreeMap<String, Vec<(f64, f64, f64, f64, String)>> = BTreeMap::new();

    for (layer, p) in prims {
        drawing.ensure_layer(layer);
        if let Some(l) = drawing.layer_mut(layer) {
            l.on = true;
            l.frozen = false;
        }
        match p {
            Prim::Line(a, b) => {
                if (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-6 {
                    continue;
                }
                let kind = EntityKind::Line(DocLine { a: Vec3::new(a[0], a[1], 0.0), b: Vec3::new(b[0], b[1], 0.0) });
                if let Ok(h) = palpa_cad::add_model_entity(drawing, layer, kind) {
                    canvas_handles.push(h.0);
                }
                lines_by_layer.entry(layer.clone()).or_default().push((*a, *b));
            }
            Prim::Circle(cx, cy, r) => {
                let kind = EntityKind::Circle(DocCircle { center: Vec3::new(*cx, *cy, 0.0), radius: *r });
                if let Ok(h) = palpa_cad::add_model_entity(drawing, layer, kind) {
                    canvas_handles.push(h.0);
                }
                circles_by_layer.entry(layer.clone()).or_default().push((*cx, *cy, *r));
            }
            Prim::CenterText { cx, cy, h, value } => {
                use palpa_cad::doc::{HAlign, VAlign};
                let kind = EntityKind::Text(DocText {
                    insert: Vec3::new(*cx, *cy, 0.0),
                    align_pt: Some(Vec3::new(*cx, *cy, 0.0)),
                    height: *h,
                    value: value.clone(),
                    rotation: 0.0,
                    width_factor: 1.0,
                    oblique: 0.0,
                    style: "Standard".to_string(),
                    halign: HAlign::Center,
                    valign: VAlign::Middle,
                });
                if let Ok(hd) = palpa_cad::add_model_entity(drawing, layer, kind) {
                    canvas_handles.push(hd.0);
                }
                center_texts_by_layer.entry(layer.clone()).or_default().push((*cx, *cy, *h, value.clone()));
            }
            Prim::Text { x, y, h, value } => {
                let is_main_label = !text_seen;
                text_seen = true;
                if is_main_label {
                    text_value = value.clone();
                }
                let kind = EntityKind::Text(DocText {
                    insert: Vec3::new(*x, *y, 0.0),
                    align_pt: None,
                    height: *h,
                    value: value.clone(),
                    rotation: 0.0,
                    width_factor: 1.0,
                    oblique: 0.0,
                    style: "Standard".to_string(),
                    halign: Default::default(),
                    valign: Default::default(),
                });
                let ch = palpa_cad::add_model_entity(drawing, layer, kind).ok().map(|hh| hh.0);
                if let Some(c) = ch {
                    canvas_handles.push(c);
                    if kind_label == "标高标注" && is_main_label {
                        label_ch = Some(c);
                    }
                }
                if is_main_label {
                    text_value = value.clone();
                }
                texts_by_layer.entry(layer.clone()).or_default().push((*x, *y, *h, value.clone()));
            }
            Prim::RotText { x, y, h, rot, value } => {
                let kind = EntityKind::Text(DocText {
                    insert: Vec3::new(*x, *y, 0.0),
                    align_pt: None,
                    height: *h,
                    value: value.clone(),
                    rotation: *rot,
                    width_factor: 1.0,
                    oblique: 0.0,
                    style: "Standard".to_string(),
                    halign: Default::default(),
                    valign: Default::default(),
                });
                if let Ok(hd) = palpa_cad::add_model_entity(drawing, layer, kind) {
                    canvas_handles.push(hd.0);
                }
                rot_texts_by_layer.entry(layer.clone()).or_default().push((*x, *y, *h, *rot, value.clone()));
            }
        }
    }

    // Track which native handle belongs to main label text (first text in first batch order).
    let main_text_key = prims.iter().find_map(|(l, p)| match p {
        Prim::Text { x, y, .. } if kind_label == "标高标注" => Some((l.clone(), *x, *y)),
        _ => None,
    });

    if let Some(doc) = cad_doc.as_deref_mut() {
        for (layer, tlist) in &center_texts_by_layer {
            let refs: Vec<(f64, f64, f64, &str)> = tlist.iter().map(|(x, y, h, s)| (*x, *y, *h, s.as_str())).collect();
            native_handles.extend(writeback::add_centered_texts(doc, layer, &refs));
        }
        for (layer, segs) in &lines_by_layer {
            native_handles.extend(writeback::add_lines(doc, layer, segs));
        }
        for (layer, circs) in &circles_by_layer {
            native_handles.extend(writeback::add_circles(doc, layer, circs));
        }
        for (layer, tlist) in &rot_texts_by_layer {
            let refs: Vec<(f64, f64, f64, f64, &str)> = tlist.iter().map(|(x, y, h, r, s)| (*x, *y, *h, *r, s.as_str())).collect();
            native_handles.extend(writeback::add_rotated_texts(doc, layer, &refs));
        }
        for (layer, tlist) in &texts_by_layer {
            let refs: Vec<(f64, f64, f64, &str)> = tlist.iter().map(|(x, y, h, s)| (*x, *y, *h, s.as_str())).collect();
            let added = writeback::add_texts(doc, layer, &refs);
            for (h, (_, _, _, _)) in added.iter().zip(tlist.iter()) {
                native_handles.push(*h);
            }
            if let Some((mlayer, mx, _)) = &main_text_key {
                if layer == mlayer {
                    for (hh, (tx, _, _, _)) in added.iter().zip(tlist.iter()) {
                        if (tx - mx).abs() < 1e-6 {
                            label_nh = Some(*hh);
                            break;
                        }
                    }
                }
            }
        }
        let _ = Handle(0);
    }

    SymInstance {
        kind: kind_label.to_string(),
        anchor,
        canvas_handles,
        native_handles,
        label_ch,
        label_nh,
        text_value,
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spans_and_axis_labels_follow_conventions() {
        assert_eq!(parse_spans("3*3600, 4200，1800").unwrap(), vec![3600.0, 3600.0, 3600.0, 4200.0, 1800.0]);
        assert!(parse_spans("0,100").is_err());
        assert_eq!(numeric_labels("3", 4), vec!["3", "4", "5", "6"]);
        // Skip I, O, Z.
        assert_eq!(alpha_labels("A", 10), vec!["A", "B", "C", "D", "E", "F", "G", "H", "J", "K"]);
    }

    #[test]
    fn grid_and_symbols_generate_and_write_to_dwg_on_disk() {
        let (anchor, grid_prims) = generate(SymbolKind::Grid, &SymParams::default(), (0.0, 0.0), (0.0, 0.0)).unwrap();
        assert_eq!(anchor, (0.0, 0.0));
        // 4 X-axis lines (3 spans), 4 Y-axis lines (3 spans) -> 8 axis lines.
        let n_axis_lines = grid_prims.iter().filter(|(l, p)| l == LAYER_AXIS && matches!(p, Prim::Line(..))).count();
        assert_eq!(n_axis_lines, 8);
        // Axis labels: top & bottom 4 each = 8 circles + 8 texts; left & right 4 each = 8 circles + 8 texts.
        let n_circles = grid_prims.iter().filter(|(l, p)| l == LAYER_AXIS_LABEL && matches!(p, Prim::Circle(..))).count();
        assert_eq!(n_circles, 16);
        let has_alpha = grid_prims.iter().any(|(_, p)| matches!(p, Prim::Text { value, .. } | Prim::CenterText { value, .. } if value == "C"));
        assert!(has_alpha);

        let mut d = palpa_cad::new_drawing();
        let mut doc = acadrust::CadDocument::default();
        let inst = emit(&mut d, Some(&mut doc), "绘制轴网", anchor, &grid_prims);
        assert_eq!(inst.canvas_handles.len(), grid_prims.len());
        assert_eq!(inst.native_handles.len(), grid_prims.len(), "every prim written to cad_doc");

        // Also test elevation + drawing name + rupture & write DWG to disk to verify TEXT persistence.
        let (_a1, elev_prims) = generate(SymbolKind::Elevation, &SymParams { val: 3.3, ..Default::default() }, (100.0, 200.0), (0.0, 0.0)).unwrap();
        let _e_inst = emit(&mut d, Some(&mut doc), "标高标注", (100.0, 200.0), &elev_prims);
        let tmp = std::env::temp_dir().join(format!("palpa-sym-test-{}.dwg", std::process::id()));
        writeback::save_dwg(&doc, &tmp).unwrap();
        let re = writeback::load_doc(&tmp).unwrap();
        let mut texts = Vec::new();
        for e in re.entities() {
            if let acadrust::EntityType::Text(t) = e {
                texts.push((t.common.layer.clone(), t.value.clone(), t.height));
            }
        }
        assert!(texts.iter().any(|(_, v, _)| v == "3.300"), "3.300 elevation text persisted in DWG: {texts:?}");
        assert!(texts.iter().any(|(l, v, _)| l == LAYER_AXIS_LABEL && v == "A"), "axis label on AXIS_LABEL layer persisted");
        let _ = std::fs::remove_file(&tmp);
    }
}

/// Placement job driven on canvas by `live::PlaceJob::Symbol`.
#[derive(Clone, Debug)]
pub struct SymPlace {
    pub kind: SymbolKind,
    pub p: SymParams,
    pub start: Option<(f64, f64)>,
}

impl SymPlace {
    pub fn new(kind: SymbolKind, p: SymParams) -> Self {
        Self { kind, p, start: None }
    }

    pub fn prompt_text(&self) -> String {
        if self.kind.clicks() == 2 {
            if let Some(s) = self.start {
                format!(
                    "{}：已取起点 ({:.0}, {:.0})，请点击【终点】（Esc/右键退出，可连续放置）",
                    self.kind.title(), s.0, s.1
                )
            } else {
                format!("{}：点击画布确定【起点】（Esc/右键退出）", self.kind.title())
            }
        } else {
            format!("{}：点击画布确定【插入点】（Esc/右键退出，可连续放置）", self.kind.title())
        }
    }

    pub fn preview(&self, cursor: (f64, f64)) -> (Vec<([f64; 2], [f64; 2])>, Vec<(f64, f64, f64)>) {
        let a = self.start.unwrap_or(cursor);
        let b = if self.kind.clicks() == 2 { cursor } else { cursor };
        if let Ok((_, prims)) = generate(self.kind, &self.p, a, b) {
            let segs = prims.into_iter().filter_map(|(_, p)| match p {
                Prim::Line(u, v) => Some((u, v)),
                _ => None,
            }).collect();
            return (segs, Vec::new());
        }
        (Vec::new(), Vec::new())
    }

    pub fn click(
        &mut self,
        world: (f64, f64),
        drawing: &mut Drawing,
        cad_doc: Option<&mut acadrust::CadDocument>,
    ) -> crate::live::PlaceStep {
        if self.kind.clicks() == 2 {
            let Some(a) = self.start else {
                self.start = Some(world);
                return crate::live::PlaceStep::Progress(format!(
                    "已取{}起点 ({:.0}, {:.0})，请点击终点",
                    self.kind.title(), world.0, world.1
                ));
            };
            self.start = None;
            return self.finish(a, world, drawing, cad_doc);
        }
        self.finish(world, world, drawing, cad_doc)
    }

    fn finish(
        &self,
        a: (f64, f64),
        b: (f64, f64),
        drawing: &mut Drawing,
        cad_doc: Option<&mut acadrust::CadDocument>,
    ) -> crate::live::PlaceStep {
        match generate(self.kind, &self.p, a, b) {
            Ok((anchor, prims)) => {
                let n = prims.len();
                let had_native = cad_doc.is_some();
                let inst = emit(drawing, cad_doc, self.kind.title(), anchor, &prims);
                crate::live::PlaceStep::SymbolPlaced(
                    Box::new(inst),
                    format!("已生成「{}」标准几何（{} 个图元写入画布{}），可继续点击放置，Esc/右键退出", self.kind.title(), n, if had_native { "与待保存 DWG" } else { "" }),
                )
            }
            Err(e) => crate::live::PlaceStep::Rejected(e),
        }
    }
}
