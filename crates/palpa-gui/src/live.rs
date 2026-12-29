//! Live geometry / placement / save / planning bridge for the Palpa desktop GUI.
//!
//! Three stores are kept in step and never overwrite the user's source file:
//! 1. `TchObject` list (properties panel + parametric model);
//! 2. CADCraft `Drawing` (the canvas — redraws immediately with undo snapshots);
//! 3. acadrust `CadDocument` (native DWG database — modified existing `TCH_*`
//!    records carry re-encoded `raw_dwg_data` via `palpa_dwg::writeback`;
//!    edited/new parametric geometry is also emitted as standard CAD entities
//!    on layer `PALPA_TCH`, and new placements are standard CAD entities).
//!
//! Save always writes a **non-clobbering** new file (`*_palpa*.dwg` / `.dxf`)
//! and verifies it by reading the saved bytes back.

use acadrust::CadDocument;
use cadcraft_engine::Session;
use palpa_cad::doc::color::{Color, Rgb};
use palpa_cad::doc::{Circle as DocCircle, Drawing, EntityKind, Handle, Line as DocLine, Space};
use palpa_cad::geom::Vec3;
use palpa_codec::Value as CodecValue;
use palpa_dwg::wallgeom::WallGeom;
use palpa_dwg::writeback::{self, PatchReport};
use palpa_plan::{Band, Demand, Kind, Outcome, RoomReq};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::tianz::{column_point_entries, ColumnOutline, TchObject};
use crate::tianz_ui::{self, ColumnParams, OpeningParams, StairParams, WallParams};

/// Layer carrying Palpa-updated / newly placed TCH parametric geometry.
pub const LAYER_TCH: &str = "PALPA_TCH";

pub type Seg = ([f64; 2], [f64; 2]);

// ── Pure geometry builders ─────────────────────────────────────────────────

pub fn wall_segments(w: &WallGeom) -> Vec<Seg> {
    let (sx, sy) = (w.start[0], w.start[1]);
    let (ex, ey) = (w.end[0], w.end[1]);
    let dx = ex - sx;
    let dy = ey - sy;
    let len = (dx * dx + dy * dy).sqrt();
    if len < 1e-6 {
        return Vec::new();
    }
    let (ux, uy) = (dx / len, dy / len);
    let (nx, ny) = (-uy, ux);
    let o0 = w.faces[0];
    let o1 = -w.faces[1];
    let p = |s: [f64; 3], off: f64| [s[0] + nx * off, s[1] + ny * off];
    let a1 = p(w.start, o0);
    let b1 = p(w.end, o0);
    let a2 = p(w.start, o1);
    let b2 = p(w.end, o1);
    vec![(a1, b1), (a2, b2), (a1, a2), (b1, b2)]
}

pub fn opening_frame_segments(cx: f64, cy: f64, w: f64, depth: f64, rot: f64) -> Vec<Seg> {
    let (ux, uy) = (rot.cos(), rot.sin());
    let (nx, ny) = (-uy, ux);
    let hw = (w / 2.0).max(0.5);
    let hd = (depth / 2.0).max(0.5);
    let pt = |su: f64, sn: f64| [cx + ux * su + nx * sn, cy + uy * su + ny * sn];
    let p1 = pt(-hw, -hd);
    let p2 = pt(hw, -hd);
    let p3 = pt(hw, hd);
    let p4 = pt(-hw, hd);
    let m1 = pt(-hw, 0.0);
    let m2 = pt(hw, 0.0);
    vec![(p1, p2), (p2, p3), (p3, p4), (p4, p1), (m1, m2)]
}

pub fn outline_geometry(out: &ColumnOutline) -> (Vec<Seg>, Vec<(f64, f64, f64)>) {
    match out {
        ColumnOutline::Circle { cx, cy, r } => (Vec::new(), vec![(*cx, *cy, *r)]),
        ColumnOutline::Poly(pts) => {
            let mut segs = Vec::new();
            if pts.len() < 2 {
                return (segs, Vec::new());
            }
            for i in 0..pts.len() {
                let a = pts[i];
                let b = pts[(i + 1) % pts.len()];
                if (a.0 - b.0).hypot(a.1 - b.1) > 1e-6 {
                    segs.push(([a.0, a.1], [b.0, b.1]));
                }
            }
            (segs, Vec::new())
        }
    }
}

/// Draw geometry `(segments, circles)` for a TCH object (only modified or newly
/// placed objects get `PALPA_TCH` overlay geometry so unmodified TCH objects do
/// not pollute the saved DWG).
pub fn object_geometry(o: &TchObject) -> (Vec<Seg>, Vec<(f64, f64, f64)>) {
    match o.class.as_str() {
        "TCH_WALL" | "TCH_CURTAIN_WALL" => {
            let segs = o.wall.as_ref().map(wall_segments).unwrap_or_default();
            (segs, Vec::new())
        }
        "TCH_OPENING" => {
            if let Some((cx, cy)) = tianz_ui::opening_xy(o).or(o.anchor) {
                let w = tianz_ui::opening_width(o).unwrap_or(900.0);
                let depth = tianz_ui::field_f64(o, "depth")
                    .filter(|d| *d > 1.0)
                    .unwrap_or(200.0);
                let rot = tianz_ui::opening_rotation(o);
                return (opening_frame_segments(cx, cy, w, depth, rot), Vec::new());
            }
            (Vec::new(), Vec::new())
        }
        "TCH_COLUMN" => o.outline.as_ref().map(outline_geometry).unwrap_or_default(),
        "PALPA_STAIR" => {
            let segs = stair_plan_segments(
                field_or(o, "stair_height", 3000.0),
                field_or(o, "first", 10.0) as i32,
                field_or(o, "second", 10.0) as i32,
                field_or(o, "riser", 150.0),
                field_or(o, "tread", 270.0),
                field_or(o, "well", 2560.0),
                field_or(o, "flight", 1230.0),
                field_or(o, "gap", 100.0),
                o.anchor.unwrap_or((0.0, 0.0)),
                field_or(o, "dir_x", 1.0),
                field_or(o, "dir_y", 0.0),
            );
            (segs, Vec::new())
        }
        _ => (Vec::new(), Vec::new()),
    }
}

/// Should this object carry `PALPA_TCH` overlay geometry on canvas/in DWG?
pub fn needs_overlay(o: &TchObject) -> bool {
    if o.edit.base_faces_moved {
        return false;
    }
    o.modified || o.is_new
}

fn field_or(o: &TchObject, k: &str, dflt: f64) -> f64 {
    tianz_ui::field_f64(o, k).unwrap_or(dflt)
}

// ── Store sync ─────────────────────────────────────────────────────────────

pub fn sync_object_canvas(drawing: &mut Drawing, o: &mut TchObject) {
    for h in o.canvas_handles.drain(..) {
        drawing.remove_entity(Handle(h));
    }
    if !needs_overlay(o) {
        return;
    }
    drawing.ensure_layer(LAYER_TCH);
    if let Some(layer) = drawing.layer_mut(LAYER_TCH) {
        layer.color = Color::True(Rgb(0x52, 0x90, 0xDF));
        layer.on = true;
        layer.frozen = false;
    }
    let (segs, circles) = object_geometry(o);
    for (a, b) in &segs {
        if (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-6 {
            continue;
        }
        let kind = EntityKind::Line(DocLine {
            a: Vec3::new(a[0], a[1], 0.0),
            b: Vec3::new(b[0], b[1], 0.0),
        });
        if let Ok(h) = palpa_cad::add_model_entity(drawing, LAYER_TCH, kind) {
            o.canvas_handles.push(h.0);
        }
    }
    for (x, y, r) in circles {
        let kind = EntityKind::Circle(DocCircle {
            center: Vec3::new(x, y, 0.0),
            radius: r,
        });
        if let Ok(h) = palpa_cad::add_model_entity(drawing, LAYER_TCH, kind) {
            o.canvas_handles.push(h.0);
        }
    }
}

pub fn sync_object_native(doc: &mut CadDocument, o: &mut TchObject) {
    writeback::remove_entities(doc, &o.native_handles);
    o.native_handles.clear();
    if !needs_overlay(o) {
        return;
    }
    writeback::ensure_layer(doc, LAYER_TCH, Some(5));
    let (segs, circles) = object_geometry(o);
    o.native_handles.extend(writeback::add_lines(doc, LAYER_TCH, &segs));
    o.native_handles.extend(writeback::add_circles(doc, LAYER_TCH, &circles));
}

/// Transactional canvas edit: runs `f` on the live `Drawing`; only when `f`
/// returns `true` pushes an undo snapshot and bumps `revision` (CADCraft redraws
/// off `revision` / `Arc<Drawing>` pointer change). On `false` restores `doc`.
pub fn edit_drawing_tx(session: &mut Session, label: &str, f: impl FnOnce(&mut Drawing) -> bool) -> bool {
    let Ok(st) = session.state_mut() else {
        return false;
    };
    let before = st.doc.clone();
    let selection = st.selection.clone();
    let ok = {
        let d = std::sync::Arc::make_mut(&mut st.doc);
        f(d)
    };
    if ok {
        st.push_undo(cadcraft_engine::Snapshot {
            label: label.to_string(),
            doc: before,
            selection,
        });
        st.revision += 1;
        true
    } else {
        st.doc = before;
        false
    }
}

/// Build native schema-field overrides from `o`'s current editable model.
pub fn native_overrides_for(o: &TchObject) -> BTreeMap<String, CodecValue> {
    let mut ov = BTreeMap::new();
    match o.class.as_str() {
        "TCH_WALL" | "TCH_CURTAIN_WALL" => {
            if let Some((_, blob)) = current_blob_for_wall(o) {
                ov.insert("blob_raw".to_string(), CodecValue::Bytes(blob));
            }
        }
        "TCH_OPENING" => {
            if let Some(w) = tianz_ui::opening_width(o) {
                let key = if o.fields.contains_key("width") {
                    "width"
                } else {
                    "d150"
                };
                ov.insert(key.to_string(), CodecValue::Float(w));
            }
            if let Some(h) = tianz_ui::opening_height(o) {
                let key = if o.fields.contains_key("height") {
                    "height"
                } else {
                    "d160"
                };
                ov.insert(key.to_string(), CodecValue::Float(h));
            }
            if let Some(s) = tianz_ui::opening_sill(o) {
                let key = if o.fields.contains_key("insert_z") {
                    "insert_z"
                } else {
                    "d158"
                };
                ov.insert(key.to_string(), CodecValue::Float(s));
            }
            let kkey = if o.fields.contains_key("kind") {
                "kind"
            } else {
                "u174"
            };
            ov.insert(kkey.to_string(), CodecValue::Int(tianz_ui::opening_kind(o) as i64));
            // v9 insert point pt138 (x, y, sill) — keep x,y, update sill z.
            if let Some(arr) = o.fields.get("pt138").and_then(Value::as_array) {
                if arr.len() >= 3 {
                    if let (Some(x), Some(y)) = (arr[0].as_f64(), arr[1].as_f64()) {
                        if let Some(s) = tianz_ui::opening_sill(o) {
                            ov.insert("pt138".to_string(), CodecValue::Point3([x, y, s]));
                        }
                    }
                }
            }
        }
        "TCH_COLUMN" => {
            if let Some(h) = tianz_ui::field_f64(o, "d1d0") {
                ov.insert("d1d0".to_string(), CodecValue::Float(h));
            }
            for (name, p) in column_point_entries(&o.fields) {
                ov.insert(name, CodecValue::Point2(p));
            }
        }
        "TCH_RECTSTAIR" => {
            for (k, target) in [
                ("d138", CodecValue::Float(field_or(o, "d138", 150.0))),
                ("d140", CodecValue::Float(field_or(o, "d140", 270.0))),
                ("d148", CodecValue::Float(field_or(o, "d148", 1200.0))),
                ("d150", CodecValue::Float(field_or(o, "d150", 1200.0))),
            ] {
                if o.fields.contains_key(k) {
                    ov.insert(k.to_string(), target);
                }
            }
            if o.fields.contains_key("u178") {
                ov.insert("u178".to_string(), CodecValue::Int(field_or(o, "u178", 9.0) as i64));
            }
            if o.fields.contains_key("u179") {
                ov.insert("u179".to_string(), CodecValue::Int(field_or(o, "u179", 9.0) as i64));
            }
        }
        _ => {}
    }
    ov
}

fn current_blob_for_wall(o: &TchObject) -> Option<([f64; 2], Vec<u8>)> {
    let hex_s = o.fields.get("blob_raw")?.as_str()?;
    let hs = hex_s.trim_start_matches("0x");
    if hs.len() != 170 {
        return None;
    }
    let raw: Vec<u8> = (0..85)
        .map(|i| u8::from_str_radix(&hs[i * 2..i * 2 + 2], 16).ok())
        .collect::<Option<Vec<u8>>>()?;
    let w = o.wall.as_ref()?;
    let patched = palpa_dwg::wallgeom::set_wall_axis_height(
        &raw,
        (w.start[0], w.start[1]),
        (w.end[0], w.end[1]),
        w.height,
    )
    .ok()?;
    Some((w.faces, patched))
}

/// Apply native `raw_dwg_data` patch in `cad_doc` for an existing object.
pub fn patch_native_for_object(
    doc: &mut CadDocument,
    schema_dir: &Path,
    o: &TchObject,
) -> Result<Option<PatchReport>, String> {
    if o.is_new && o.edit.native_tch_handle.is_none() {
        return Ok(None);
    }
    let ov = native_overrides_for(o);
    if ov.is_empty() {
        return Ok(None);
    }
    let target = o.edit.native_tch_handle.as_deref().unwrap_or(&o.handle);
    writeback::patch_custom_entity(doc, target, schema_dir, &ov).map(Some)
}

// ── Layer commands (wired Tianzheng 图层控制 commands) ─────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayerCmd {
    AllOn,
    Restore,
    OffSelected,
    FreezeSelected,
    ThawSelected,
    /// 冻结其它：冻结除选中对象所在层以外的全部图层。
    FreezeOthers,
    /// 锁定其它：锁定除选中对象所在层以外的全部图层。
    LockOthers,
}

pub fn apply_layer_cmd(
    drawing: &mut Drawing,
    cad_doc: Option<&mut CadDocument>,
    selected_layer: Option<&str>,
    cmd: LayerCmd,
) -> Result<usize, String> {
    let target = match cmd {
        LayerCmd::OffSelected | LayerCmd::FreezeSelected | LayerCmd::ThawSelected => {
            let name = selected_layer
                .filter(|s| !s.is_empty())
                .ok_or("先选中一个对象（用于确定目标图层）")?;
            vec![name.to_string()]
        }
        LayerCmd::FreezeOthers | LayerCmd::LockOthers => {
            let keep = selected_layer
                .filter(|s| !s.is_empty())
                .ok_or("先选中一个对象（用于确定要保留的图层）")?;
            drawing
                .layers
                .iter()
                .filter(|l| !l.name.eq_ignore_ascii_case(keep) && l.name != "0" && l.name != "Defpoints")
                .map(|l| l.name.clone())
                .collect::<Vec<String>>()
        }
        LayerCmd::AllOn | LayerCmd::Restore => drawing
            .layers
            .iter()
            .map(|l| l.name.clone())
            .collect::<Vec<String>>(),
    };
    let mut count = 0usize;
    for name in &target {
        drawing.ensure_layer(name);
        if let Some(l) = drawing.layer_mut(name) {
            match cmd {
                LayerCmd::AllOn => l.on = true,
                LayerCmd::Restore => {
                    l.on = true;
                    l.frozen = false;
                }
                LayerCmd::OffSelected => l.on = false,
                LayerCmd::FreezeSelected => l.frozen = true,
                LayerCmd::ThawSelected => l.frozen = false,
                LayerCmd::FreezeOthers => l.frozen = true,
                LayerCmd::LockOthers => l.locked = true,
            }
            count += 1;
        }
    }
    if let Some(doc) = cad_doc {
        for name in &target {
            if let Some(l) = doc.layers.get_mut(name) {
                match cmd {
                    LayerCmd::AllOn => l.flags.off = false,
                    LayerCmd::Restore => {
                        l.flags.off = false;
                        l.flags.frozen = false;
                    }
                    LayerCmd::OffSelected => l.flags.off = true,
                    LayerCmd::FreezeSelected => l.flags.frozen = true,
                    LayerCmd::ThawSelected => l.flags.frozen = false,
                    LayerCmd::FreezeOthers => l.flags.frozen = true,
                    LayerCmd::LockOthers => l.flags.locked = true,
                }
            }
        }
    }
    Ok(count)
}

// ── Placement (新建构件画布取点) ───────────────────────────────────────────

#[derive(Clone, Debug)]
pub enum PlaceStep {
    /// Input accepted, more clicks needed (e.g. wall start point taken). Not a failure.
    Progress(String),
    /// Non-TCH standard geometry symbol placed; no TchObject appended.
    SymbolPlaced(Box<crate::symbols::SymInstance>, String),
    /// New object appended to `objects` at `index`.
    Placed { index: usize, message: String },
    /// Input rejected without changing geometry; message explains why.
    Rejected(String),
}

#[derive(Clone, Debug)]
pub enum PlaceJob {
    Wall {
        p: WallParams,
        start: Option<(f64, f64)>,
    },
    Opening {
        p: OpeningParams,
    },
    Column {
        p: ColumnParams,
    },
    Stair {
        p: StairParams,
        start: Option<(f64, f64)>,
    },
    Symbol(crate::symbols::SymPlace),
    /// Click-placed 2D generator (剖面局部构件 / 场地布置 / 曲线文字).
    Tool2d(crate::tools2d::ToolPlace),
}

impl PlaceJob {
    pub fn kind_label(&self) -> &'static str {
        match self {
            PlaceJob::Wall { .. } => "墙",
            PlaceJob::Opening { .. } => "门窗",
            PlaceJob::Column { .. } => "柱",
            PlaceJob::Stair { .. } => "楼梯",
            PlaceJob::Symbol(sp) => sp.kind.title(),
            PlaceJob::Tool2d(tp) => tp.spec.title,
        }
    }

    pub fn prompt_text(&self) -> String {
        match self {
            PlaceJob::Wall { start: None, p } => format!(
                "放置新墙（左宽 {:.0} / 右宽 {:.0}）：点击画布确定【起点】（Esc 或右键结束放置）",
                p.left, p.right
            ),
            PlaceJob::Wall {
                start: Some(s), ..
            } => format!(
                "放置新墙：已取起点 ({:.0}, {:.0})，请点击【终点】（右键/Esc 结束）",
                s.0, s.1
            ),
            PlaceJob::Opening { p } => format!(
                "放置新门窗（{} {:.0}×{:.0}）：点击墙附近自动吸附上墙，或点空白自由放置（Esc/右键结束）",
                if p.kind == 1 { "窗" } else { "门" }, p.width, p.height
            ),
            PlaceJob::Column { p } => format!(
                "放置新{}（{:.0}×{:.0}，高 {:.0}，转角 {:.0}°）：点击画布确定中心点（Esc/右键结束）",
                if p.shape == 1 { "圆柱" } else { "柱" },
                p.width, p.depth, p.height, p.angle
            ),
            PlaceJob::Stair { start: None, p } => format!(
                "放置双跑楼梯几何（{} 步 = {}+{}，踏步宽 {:.0}）：点击【起点】（Esc/右键退出）",
                p.first + p.second, p.first, p.second, p.tread
            ),
            PlaceJob::Stair { start: Some(s), .. } => format!(
                "放置双跑楼梯几何：已取起点 ({:.0}, {:.0})，请点击【一跑方向点】",
                s.0, s.1
            ),
            PlaceJob::Symbol(sp) => sp.prompt_text(),
            PlaceJob::Tool2d(tp) => tp.prompt_text(),
        }
    }

    /// Rubber-band preview geometry for current cursor world position.
    pub fn preview(
        &self,
        cursor: (f64, f64),
        objects: &[TchObject],
    ) -> (Vec<Seg>, Vec<(f64, f64, f64)>) {
        match self {
            PlaceJob::Wall { p, start: Some(s) } => {
                let w = WallGeom {
                    start: [s.0, s.1, 0.0],
                    end: [cursor.0, cursor.1, 0.0],
                    height: p.height,
                    faces: [p.left, p.right],
                    flags: 0,
                };
                (wall_segments(&w), Vec::new())
            }
            PlaceJob::Wall { .. } => (Vec::new(), Vec::new()),
            PlaceJob::Opening { p } => {
                let snap = opening_snap(cursor, objects);
                (
                    opening_frame_segments(snap.x, snap.y, p.width, snap.depth, snap.rot),
                    Vec::new(),
                )
            }
            PlaceJob::Column { p } => outline_geometry(&column_outline_for_params(p, cursor)),
            PlaceJob::Stair { start: Some(s), p } => {
                let segs = stair_plan_segments(p.height, p.first, p.second, p.riser, p.tread, p.well, p.flight, p.gap, *s, cursor.0 - s.0, cursor.1 - s.1);
                (segs, Vec::new())
            }
            PlaceJob::Stair { .. } => (Vec::new(), Vec::new()),
            PlaceJob::Symbol(sp) => sp.preview(cursor),
            PlaceJob::Tool2d(tp) => tp.preview(cursor),
        }
    }

    /// Process one left-click at model-space `(x, y)`. On success appends the
    /// new `TchObject` to `objects` and returns `(index, message)`. The job
    /// stays active so consecutive clicks keep placing (like Tianzheng).
    pub fn click(
        &mut self,
        world: (f64, f64),
        objects: &mut Vec<TchObject>,
        seq: &mut u64,
        drawing: &mut Drawing,
        mut cad_doc: Option<&mut CadDocument>,
    ) -> PlaceStep {
        *seq += 1;
        let handle = format!("NEW-{:03}", *seq);
        if let PlaceJob::Symbol(sp) = self {
            return sp.click(world, drawing, cad_doc);
        }
        if let PlaceJob::Tool2d(tp) = self {
            return tp.click(world, drawing, cad_doc);
        }
        if let PlaceJob::Opening { p } = self {
            if p.count > 1 {
                return click_opening_batch(p, world, objects, seq, drawing, cad_doc);
            }
        }
        let mut obj = match self {
            PlaceJob::Wall { p, start } => {
                if p.left + p.right <= 0.0 || p.height <= 0.0 {
                    return PlaceStep::Rejected("墙宽（左+右）和墙高必须大于 0".into());
                }
                match *start {
                    None => {
                        *start = Some(world);
                        return PlaceStep::Progress(format!(
                            "已取墙起点 ({:.0}, {:.0})，请继续点击墙终点",
                            world.0, world.1
                        ));
                    }
                    Some(s) => {
                        let len = (world.0 - s.0).hypot(world.1 - s.1);
                        if len < 50.0 {
                            return PlaceStep::Rejected("墙段长度不足 50mm，请重新点击终点（或右键退出）".into());
                        }
                        *start = None;
                        let mut fields = BTreeMap::new();
                        fields.insert("height".to_string(), json!(p.height));
                        let mut o = TchObject {
                            handle,
                            class: "TCH_WALL".into(),
                            layer: Some(LAYER_TCH.into()),
                            variant: None,
                            verified: false,
                            fields,
                            anchor: Some(((s.0 + world.0) / 2.0, (s.1 + world.1) / 2.0)),
                            wall: Some(WallGeom {
                                start: [s.0, s.1, 0.0],
                                end: [world.0, world.1, 0.0],
                                height: p.height,
                                faces: [p.left, p.right],
                                flags: 0,
                            }),
                            modified: false,
                            is_new: true,
                            canvas_handles: Vec::new(),
                            native_handles: Vec::new(),
                            outline: None,
                            edit: crate::tianz::EditState::default(),
                        };
                        o.fields.insert("left".into(), json!(p.left));
                        o.fields.insert("right".into(), json!(p.right));
                        o
                    }
                }
            }
            PlaceJob::Opening { p } => {
                if p.kind > 1 {
                    return PlaceStep::Rejected("画布放置暂支持普通门（0）与普通窗（1）；电梯门/墙洞未映射 kind".into());
                }
                if p.width <= 0.0 || p.height <= 0.0 {
                    return PlaceStep::Rejected("门窗宽/高必须大于 0".into());
                }
                let snap = opening_snap(world, objects);
                let mut fields = BTreeMap::new();
                fields.insert("width".to_string(), json!(p.width));
                fields.insert("height".to_string(), json!(p.height));
                fields.insert("insert_z".to_string(), json!(p.sill));
                fields.insert("kind".to_string(), json!(p.kind as i64));
                fields.insert("depth".to_string(), json!(snap.depth));
                fields.insert("rotation".to_string(), json!(snap.rot));
                fields.insert("insert_x".to_string(), json!(snap.x));
                fields.insert("insert_y".to_string(), json!(snap.y));
                if !p.number.trim().is_empty() {
                    fields.insert("palpa_number".to_string(), json!(p.number.trim()));
                }
                TchObject {
                    handle,
                    class: "TCH_OPENING".into(),
                    layer: Some(if p.kind == 1 { "WINDOW" } else { "DOOR" }.into()),
                    variant: None,
                    verified: false,
                    fields,
                    anchor: Some((snap.x, snap.y)),
                    wall: None,
                    modified: false,
                    is_new: true,
                    canvas_handles: Vec::new(),
                    native_handles: Vec::new(),
                    outline: None,
                    edit: crate::tianz::EditState::default(),
                }
            }
            PlaceJob::Column { p } => {
                if p.width <= 0.0 || p.depth <= 0.0 || p.height <= 0.0 {
                    return PlaceStep::Rejected("柱截面宽高与柱高必须大于 0".into());
                }
                let outline = column_outline_for_params(p, world);
                let mut fields = BTreeMap::new();
                fields.insert("d1d0".to_string(), json!(p.height));
                fields.insert("insert_x".to_string(), json!(world.0));
                fields.insert("insert_y".to_string(), json!(world.1));
                fields.insert("insert_z".to_string(), json!(0.0));
                fields.insert("d1d8".to_string(), json!(if p.shape == 1 { 2 } else { 0 }));
                TchObject {
                    handle,
                    class: "TCH_COLUMN".into(),
                    layer: Some("COLUMN".into()),
                    variant: None,
                    verified: false,
                    fields,
                    anchor: Some(world),
                    wall: None,
                    modified: false,
                    is_new: true,
                    canvas_handles: Vec::new(),
                    native_handles: Vec::new(),
                    outline: Some(outline),
                    edit: crate::tianz::EditState { applied_angle_deg: p.angle, ..Default::default() },
                }
            }
            PlaceJob::Symbol(_) | PlaceJob::Tool2d(_) => unreachable!("handled at click() entry"),
            PlaceJob::Stair { p, start } => {
                if p.first <= 0 || p.second < 0 || p.tread <= 0.0 || p.flight <= 0.0 {
                    return PlaceStep::Rejected("楼梯步数/踏步宽/梯段宽参数非法".into());
                }
                let (sx, sy) = match *start {
                    None => {
                        *start = Some(world);
                        return PlaceStep::Progress(format!(
                            "已取楼梯起点 ({:.0}, {:.0})，请点击一跑方向点确定上行方向",
                            world.0, world.1
                        ));
                    }
                    Some(s) => (s.0, s.1),
                };
                let (dx, dy) = (world.0 - sx, world.1 - sy);
                let len = dx.hypot(dy);
                if len < 300.0 {
                    return PlaceStep::Rejected("方向距离太近（<300mm），请重新点方向点或 Esc 退出".into());
                }
                *start = None;
                let mut o = TchObject {
                    handle: handle.clone(),
                    class: "PALPA_STAIR".into(),
                    layer: Some("STAIR".into()),
                    variant: None,
                    verified: true,
                    fields: BTreeMap::new(),
                    anchor: Some((sx, sy)),
                    wall: None,
                    modified: false,
                    is_new: true,
                    canvas_handles: Vec::new(),
                    native_handles: Vec::new(),
                    outline: None,
                    edit: crate::tianz::EditState::default(),
                };
                for (k, v) in [
                    ("stair_height", p.height), ("riser", p.riser), ("tread", p.tread),
                    ("well", p.well), ("flight", p.flight), ("gap", p.gap),
                ] {
                    o.fields.insert(k.to_string(), json!(v));
                }
                o.fields.insert("first".into(), json!(p.first as i64));
                o.fields.insert("second".into(), json!(p.second as i64));
                o.fields.insert("dir_x".into(), json!(dx / len));
                o.fields.insert("dir_y".into(), json!(dy / len));
                o
            }
        };

        // Sync overlay geometry onto the caller's Drawing (already inside a
        // transaction where the caller wraps this call). We draw directly into
        // `drawing` here and record handles on `obj`.
        sync_object_canvas(drawing, &mut obj);
        if let Some(doc) = cad_doc.as_deref_mut() {
            sync_object_native(doc, &mut obj);
        }
        let msg = if obj.class == "PALPA_STAIR" {
            format!(
                "已放置双跑楼梯平面几何（一跑 {} 步、二跑 {} 步、梯段宽/踏步宽按参数生成标准线段到图层 {}；非原生 TCH_RECTSTAIR 实例，参数在右栏特性可见）。继续点下一组起点或 Esc/右键结束",
                tianz_ui::field_f64(&obj, "first").unwrap_or(10.0),
                tianz_ui::field_f64(&obj, "second").unwrap_or(10.0),
                obj.layer.as_deref().unwrap_or("STAIR")
            )
        } else {
            format!(
                "已放置新建{} {}（标准几何图层 {}，非原生 TCH 类记录）。可继续点击放置，Esc/右键结束",
                obj_class_cn(&obj.class),
                obj.handle,
                obj.layer.as_deref().unwrap_or(LAYER_TCH)
            )
        };
        objects.push(obj);
        PlaceStep::Placed {
            index: objects.len() - 1,
            message: msg,
        }
    }
}

fn obj_class_cn(class: &str) -> &'static str {
    match class {
        "TCH_WALL" => "墙",
        "TCH_OPENING" => "门窗",
        "TCH_COLUMN" => "柱",
        "PALPA_STAIR" => "双跑楼梯几何",
        _ => "构件",
    }
}

fn column_outline_for_params(p: &ColumnParams, center: (f64, f64)) -> ColumnOutline {
    if p.shape == 1 {
        return ColumnOutline::Circle {
            cx: center.0,
            cy: center.1,
            r: p.width / 2.0,
        };
    }
    let (hw, hd) = (p.width / 2.0, p.depth / 2.0);
    let a = p.angle.to_radians();
    let (ca, sa) = (a.cos(), a.sin());
    let rot = |x: f64, y: f64| (center.0 + x * ca - y * sa, center.1 + x * sa + y * ca);
    ColumnOutline::Poly(vec![
        rot(-hw, -hd),
        rot(hw, -hd),
        rot(hw, hd),
        rot(-hw, hd),
    ])
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OpeningSnap {
    pub x: f64,
    pub y: f64,
    pub rot: f64,
    pub depth: f64,
    pub snapped_wall: bool,
}

/// Snap a point `(x, y)` to the nearest wall axis if within `faces sum + 300` mm,
/// inheriting the wall's angle and thickness; else place freely with depth 200.
pub fn opening_snap(p: (f64, f64), objects: &[TchObject]) -> OpeningSnap {
    let mut best: Option<OpeningSnap> = None;
    let mut best_dist = f64::MAX;
    for o in objects {
        if !matches!(o.class.as_str(), "TCH_WALL" | "TCH_CURTAIN_WALL") {
            continue;
        }
        let Some(w) = &o.wall else { continue };
        let (sx, sy) = (w.start[0], w.start[1]);
        let (ex, ey) = (w.end[0], w.end[1]);
        let dx = ex - sx;
        let dy = ey - sy;
        let l2 = dx * dx + dy * dy;
        if l2 < 1e-9 {
            continue;
        }
        let t = (((p.0 - sx) * dx + (p.1 - sy) * dy) / l2).clamp(0.0, 1.0);
        let qx = sx + t * dx;
        let qy = sy + t * dy;
        let d = (p.0 - qx).hypot(p.1 - qy);
        let max_snap = (w.faces[0] + w.faces[1]).max(200.0) + 300.0;
        if d < max_snap && d < best_dist {
            best_dist = d;
            best = Some(OpeningSnap {
                x: qx,
                y: qy,
                rot: dy.atan2(dx),
                depth: (w.faces[0] + w.faces[1]).max(100.0),
                snapped_wall: true,
            });
        }
    }
    best.unwrap_or(OpeningSnap {
        x: p.0,
        y: p.1,
        rot: 0.0,
        depth: 200.0,
        snapped_wall: false,
    })
}

// ── Non-clobbering save helpers ────────────────────────────────────────────

/// Choose a new file path that does **not** exist on disk yet (appends `_1`,
/// `_2`, …). Never overwrites the source file or any existing user file.
pub fn non_clobber_path(source: Option<&Path>, ext: &str, tag: &str) -> PathBuf {
    let dir = std::env::var("PALPA_GUI_SAVE_DIR")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .filter(|d| d.is_dir() || std::fs::create_dir_all(d).is_ok())
        .or_else(|| {
            source
                .and_then(Path::parent)
                .map(Path::to_path_buf)
                .filter(|d| is_writable_dir(d))
        })
        .or_else(|| {
            std::env::var("HOME")
                .ok()
                .map(|h| PathBuf::from(h).join("Desktop"))
                .filter(|d| is_writable_dir(d))
        })
        .unwrap_or_else(std::env::temp_dir);
    let stem = source
        .and_then(|p| p.file_stem())
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "drawing".to_string());
    for i in 0..10_000 {
        let name = if i == 0 {
            format!("{stem}_palpa{tag}.{ext}")
        } else {
            format!("{stem}_palpa{tag}_{i}.{ext}")
        };
        let cand = dir.join(name);
        if !cand.exists() {
            return cand;
        }
    }
    dir.join(format!("{stem}_palpa{tag}_{}.{ext}", std::process::id()))
}

fn is_writable_dir(d: &Path) -> bool {
    d.is_dir()
}

/// Write `cad_doc` to a new non-clobbering DWG and verify by re-reading it from
/// disk. Also writes `<dwg stem>.changes.json` audit manifest.
#[allow(dead_code)] // kept for callers/tests preferring the auto non-clobber path
pub fn save_native_dwg_verified(
    doc: &CadDocument,
    source: Option<&Path>,
    log: &[Value],
) -> Result<(PathBuf, u64, PathBuf), String> {
    let path = non_clobber_path(source, "dwg", "");
    save_native_dwg_to(doc, source, &path, log)
}

/// Write `cad_doc` to an explicit `target` path and verify by re-reading it
/// from disk. `target` must not exist yet (Palpa never overwrites a file).
/// Also writes `<stem>.changes.json` next to it.
pub fn save_native_dwg_to(
    doc: &CadDocument,
    source: Option<&Path>,
    target: &Path,
    log: &[Value],
) -> Result<(PathBuf, u64, PathBuf), String> {
    if target.exists() {
        return Err(format!("目标文件已存在，拒绝覆盖：{}", target.display()));
    }
    writeback::save_dwg(doc, target)?;
    let bytes = std::fs::metadata(target)
        .map(|m| m.len())
        .map_err(|e| format!("读取刚写出的 DWG 失败：{e}"))?;
    if bytes == 0 {
        return Err("写出的 DWG 为 0 字节".into());
    }
    // Roundtrip-open verification from disk.
    writeback::load_doc(target)?;
    let manifest_path = target.with_extension("changes.json");
    let manifest = json!({
        "schema": 1,
        "source": source.and_then(|p| p.file_name()).map(|s| s.to_string_lossy().into_owned()),
        "output_dwg": target.file_name().map(|s| s.to_string_lossy().into_owned()),
        "verified_reload": true,
        "note": "原生 TCH 修改写入重编码的自定义对象记录；画布/新建构件写入 PALPA_TCH 等图层的标准几何实体。源文件未被修改。",
        "events": log,
    });
    let text = serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?;
    std::fs::write(&manifest_path, text).map_err(|e| format!("写修改清单失败：{e}"))?;
    Ok((target.to_path_buf(), bytes, manifest_path))
}

/// Export the canvas `Drawing` as a new non-clobbering ASCII DXF and verify it
/// by parsing the written bytes back.
pub fn export_drawing_dxf(
    drawing: &Drawing,
    source: Option<&Path>,
    tag: &str,
) -> Result<(PathBuf, u64), String> {
    let path = non_clobber_path(source, "dxf", tag);
    export_drawing_dxf_to(drawing, &path)
}

/// Export the canvas `Drawing` as ASCII DXF to an explicit `target` (must not
/// exist) and verify by parsing the written bytes back.
pub fn export_drawing_dxf_to(drawing: &Drawing, target: &Path) -> Result<(PathBuf, u64), String> {
    if target.exists() {
        return Err(format!("目标文件已存在，拒绝覆盖：{}", target.display()));
    }
    let written = palpa_cad::dxf::write(drawing, target)?;
    let disk = std::fs::read(target).map_err(|e| format!("读取刚写出的 DXF 失败：{e}"))?;
    palpa_cad::dxf::read(&disk, "verify.dxf")?;
    let _ = written;
    Ok((target.to_path_buf(), disk.len() as u64))
}

// ── Canvas-only entity accounting ─────────────────────────────────────────

/// Model-space entities of the live canvas `Drawing` that are **not** mirrored
/// in the native `cad_doc` (no entity with that handle) and **not** tracked as
/// Palpa overlay geometry (`objects[*].canvas_handles` / `sym_instances[*].canvas_handles`).
///
/// These exist only on the canvas — typically drawn with CADCraft's own
/// `LINE` / `CIRCLE` / … commands — and are therefore absent from a「另存 DWG」
/// copy (which writes `cad_doc`). They *are* included in「导出 DXF」.
///
/// Limitation: an entity that CADCraft edited in place keeps its handle (so it
/// is not counted here although its geometry changed only on the canvas).
///
/// Returns `(total, per-layer counts sorted by count desc)`.
pub fn uncaptured_canvas_entities(
    drawing: &Drawing,
    cad_doc: &CadDocument,
    objects: &[TchObject],
    sym_instances: &[crate::symbols::SymInstance],
) -> (usize, Vec<(String, usize)>) {
    use std::collections::{HashMap, HashSet};
    let Some(store) = drawing.space(&Space::Model) else {
        return (0, Vec::new());
    };
    let mut known: HashSet<u64> = cad_doc
        .entities()
        .map(|e| e.common().handle.value())
        .collect();
    for o in objects {
        known.extend(o.canvas_handles.iter().copied());
    }
    for s in sym_instances {
        known.extend(s.canvas_handles.iter().copied());
    }
    let mut by: HashMap<String, usize> = HashMap::new();
    for e in store.iter() {
        if !known.contains(&e.handle.0) {
            *by.entry(e.common.layer.clone()).or_default() += 1;
        }
    }
    let total: usize = by.values().sum();
    let mut rows: Vec<(String, usize)> = by.into_iter().collect();
    rows.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    (total, rows)
}

// ── Planning (`palpa-plan` + `palpa-cad::scheme`) integrated into GUI ──────

#[derive(Clone, Debug)]
pub struct PlanForm {
    pub length_mm: f64,
    pub depth_mm: f64,
    pub corridor_w: f64,
    pub clearance_mm: f64,
    pub window_start_mm: f64,
    pub window_end_mm: f64,
    pub n_rooms: usize,
    pub min_width_mm: f64,
    pub door_mm: f64,
    pub door_margin_mm: f64,
    pub partition_mm: f64,
    pub step_mm: f64,
}

impl Default for PlanForm {
    fn default() -> Self {
        Self {
            length_mm: 9000.0,
            depth_mm: 6000.0,
            corridor_w: 1200.0,
            clearance_mm: 900.0,
            window_start_mm: 1500.0,
            window_end_mm: 7500.0,
            n_rooms: 3,
            min_width_mm: 2400.0,
            door_mm: 900.0,
            door_margin_mm: 0.0,
            partition_mm: 100.0,
            step_mm: 100.0,
        }
    }
}

impl PlanForm {
    pub fn to_demand_band(&self) -> (Demand, Band) {
        let x0 = 0.0;
        let x1 = self.length_mm.max(100.0);
        let south_y = 0.0;
        let ws = (x0 + self.window_start_mm).clamp(x0, x1);
        let we = (x0 + self.window_end_mm).clamp(x0, x1);
        let window = if we > ws {
            vec![(ws, we)]
        } else {
            Vec::new()
        };
        let n = self.n_rooms.clamp(1, 12);
        let rooms: Vec<RoomReq> = (0..n)
            .map(|i| RoomReq {
                id: format!("R{}", i + 1),
                kind: if i % 2 == 0 { Kind::Program } else { Kind::Discussion },
                min_width_mm: self.min_width_mm,
                prefer_window: true,
            })
            .collect();
        let demand = Demand {
            rooms,
            partition_mm: self.partition_mm,
            door_mm: self.door_mm,
            door_margin_mm: self.door_margin_mm,
            step_mm: self.step_mm.max(1.0),
        };
        let band = Band {
            x0,
            x1,
            south_y,
            depth_mm: self.depth_mm,
            clearance_mm: self.clearance_mm,
            window,
            corridor_y: (south_y - self.corridor_w, south_y),
            entry_x: x0,
            obstacles: Vec::new(),
        };
        (demand, band)
    }
}

pub fn scheme_panels(
    demand: &Demand,
    band: &Band,
    outcome: &Outcome,
) -> Vec<palpa_cad::scheme::Panel> {
    use palpa_cad::scheme::{BlockedDoor, Panel, RectMark, RoomMark};

    let gap = (band.x1 - band.x0) + 3_000.0;
    let mut baseline_notes = Vec::new();
    let mut blocked = Vec::new();
    match outcome {
        Outcome::Feasible(_) => baseline_notes.push("基准：空排布带".to_string()),
        Outcome::Infeasible(issues)
        | Outcome::Unsupported(issues)
        | Outcome::ValidationFailed(issues) => {
            for issue in issues {
                baseline_notes.push(issue.code.to_string());
                if let (Some(required), Some(available), Some(deficit)) =
                    (issue.required_mm, issue.available_mm, issue.deficit_mm)
                {
                    baseline_notes.push(format!(
                        "required {required:.0} · available {available:.0} · deficit {deficit:.0} mm"
                    ));
                }
                baseline_notes.push(issue.formula.clone());
                baseline_notes.push(issue.suggestion.clone());
                if let Some(list) = issue.evidence["blocked_doors"].as_array() {
                    for door in list {
                        if let Some(x) = door["door_center_x"].as_f64() {
                            blocked.push(BlockedDoor {
                                x,
                                label: format!("{} 不可达", door["room"].as_str().unwrap_or("?")),
                            });
                        }
                    }
                }
            }
        }
        Outcome::Unknown {
            explored,
            total,
            reason,
            ..
        } => {
            baseline_notes.push("unknown".into());
            baseline_notes.push(format!("{explored} / {total} 布局已评估（{reason}）"));
        }
    }

    let mut panels = vec![Panel {
        label: "基准".into(),
        band: (band.x0, band.x1),
        south_y: band.south_y,
        depth_mm: band.depth_mm,
        windows: band.window.clone(),
        corridor: Some(band.corridor_y),
        entry_x: Some(band.entry_x),
        obstacles: band
            .obstacles
            .iter()
            .map(|o| RectMark {
                x0: o.x0,
                y0: o.y0,
                x1: o.x1,
                y1: o.y1,
                label: o.id.clone(),
            })
            .collect(),
        locks: Vec::new(),
        rooms: Vec::new(),
        blocked_doors: blocked,
        notes: baseline_notes,
    }];

    if let Outcome::Feasible(candidates) = outcome {
        for (i, candidate) in candidates.iter().take(5).enumerate() {
            let dx = (i as f64 + 1.0) * gap;
            panels.push(Panel {
                label: format!("#{} {}", i + 1, candidate.order.join(" ")),
                band: (band.x0 + dx, band.x1 + dx),
                south_y: band.south_y,
                depth_mm: band.depth_mm,
                windows: band.window.iter().map(|(a, b)| (a + dx, b + dx)).collect(),
                corridor: Some(band.corridor_y),
                entry_x: Some(band.entry_x + dx),
                obstacles: Vec::new(),
                locks: Vec::new(),
                rooms: candidate
                    .rooms
                    .iter()
                    .map(|room| RoomMark {
                        id: room.id.clone(),
                        x0: room.x0 + dx,
                        x1: room.x1 + dx,
                        area_m2: room.net_area_m2,
                        window_mm: room.window_mm,
                        door_x: room.door_x + dx,
                        door_mm: demand.door_mm,
                        door_reachable: room.door_reachable,
                        blocked_by: room.blocked_by.clone(),
                    })
                    .collect(),
                blocked_doors: Vec::new(),
                notes: vec![
                    format!(
                        "净 {:.2} m² · 隔墙 {:.2} m² · 效率 {:.1} %",
                        candidate.net_area_m2,
                        candidate.partition_area_m2,
                        candidate.efficiency * 100.0
                    ),
                    format!(
                        "偏好 {}/{} · 门净宽 {:.0} mm",
                        candidate.preferences_met,
                        candidate.preferences_total,
                        demand.door_mm
                    ),
                ],
            });
        }
    }
    panels
}

pub struct PlanRun {
    pub outcome: Outcome,
    /// Full comparison drawing (baseline + top candidates side by side) for DXF export.
    pub drawing: Drawing,
    /// Single-panel preview drawing (best candidate when feasible, else baseline)
    /// for a crisp, readable in-app canvas tab.
    pub preview_drawing: Drawing,
    pub summary: String,
    pub room_count: usize,
    pub panel_count: usize,
}

/// Compute a `View` height that fits BOTH width and height inside a viewport of
/// given aspect (`width / height`), with `margin` multiplier.
pub fn fit_view_height(width: f64, height: f64, aspect: f64, margin: f64) -> f64 {
    let a = if aspect.is_finite() && aspect > 0.05 { aspect } else { 1.0 };
    (height.max(1.0)).max(width.max(1.0) / a) * margin.max(1.0)
}

pub fn run_plan(form: &PlanForm) -> Result<PlanRun, String> {
    let (demand, band) = form.to_demand_band();
    let outcome = palpa_plan::solve(&demand, &band);
    let summary = match &outcome {
        Outcome::Feasible(cs) => {
            let best = &cs[0];
            format!(
                "Feasible：{} 案可行（显示前 {} 案）。首选：净面积 {:.2} m²，效率 {:.1}%，顺序 {}，门净宽 {:.0} mm",
                cs.len(),
                cs.len().min(5),
                best.net_area_m2,
                best.efficiency * 100.0,
                best.order.join(" "),
                demand.door_mm
            )
        }
        Outcome::Infeasible(issues) => {
            let codes: Vec<String> = issues
                .iter()
                .map(|i| {
                    format!(
                        "{}（{}）",
                        i.code,
                        i.formula.chars().take(60).collect::<String>()
                    )
                })
                .collect();
            format!("Infeasible 无解：{}", codes.join("；"))
        }
        Outcome::Unsupported(issues) => format!(
            "Unsupported：{}",
            issues.iter().map(|i| i.code).collect::<Vec<_>>().join(", ")
        ),
        Outcome::ValidationFailed(issues) => format!(
            "ValidationFailed（求解与复核不一致）：{}",
            issues.iter().map(|i| i.code).collect::<Vec<_>>().join(", ")
        ),
        Outcome::Unknown {
            explored,
            total,
            reason,
            ..
        } => format!("Unknown：已探索 {explored}/{total}（{reason}），不作无解断言"),
    };
    let room_count = match &outcome {
        Outcome::Feasible(cs) => cs.first().map(|c| c.rooms.len()).unwrap_or(0),
        _ => 0,
    };
    let panels = scheme_panels(&demand, &band, &outcome);
    let panel_count = panels.len();
    let (drawing, _rep) = palpa_cad::scheme::build(&panels)?;
    let preview_panel = panels.get(1).or_else(|| panels.first());
    let (preview_drawing, _) = match preview_panel {
        Some(p) => palpa_cad::scheme::build(std::slice::from_ref(p))?,
        None => palpa_cad::scheme::build(&panels)?,
    };
    Ok(PlanRun {
        outcome,
        drawing,
        preview_drawing,
        summary,
        room_count,
        panel_count,
    })
}


fn click_opening_batch(
    p: &OpeningParams,
    world: (f64, f64),
    objects: &mut Vec<TchObject>,
    seq: &mut u64,
    drawing: &mut Drawing,
    mut cad_doc: Option<&mut CadDocument>,
) -> PlaceStep {
    if p.kind > 1 {
        return PlaceStep::Rejected("画布放置暂支持普通门（0）与普通窗（1）".into());
    }
    if p.width <= 0.0 || p.height <= 0.0 {
        return PlaceStep::Rejected("门窗宽/高必须大于 0".into());
    }
    let count = p.count.clamp(1, 50);
    let pitch = p.width + p.distance.max(0.0);
    let first_idx = objects.len();
    let base_snap = opening_snap(world, objects);
    let (ux, uy) = (base_snap.rot.cos(), base_snap.rot.sin());
    for i in 0..count {
        *seq += 1;
        let ix = base_snap.x + ux * (i as f64 * pitch);
        let iy = base_snap.y + uy * (i as f64 * pitch);
        let h = format!("NEW-{:03}", *seq);
        let mut fields = BTreeMap::new();
        fields.insert("width".to_string(), json!(p.width));
        fields.insert("height".to_string(), json!(p.height));
        fields.insert("insert_z".to_string(), json!(p.sill));
        fields.insert("kind".to_string(), json!(p.kind as i64));
        fields.insert("depth".to_string(), json!(base_snap.depth));
        fields.insert("rotation".to_string(), json!(base_snap.rot));
        fields.insert("insert_x".to_string(), json!(ix));
        fields.insert("insert_y".to_string(), json!(iy));
        if !p.number.trim().is_empty() {
            fields.insert("palpa_number".to_string(), json!(format!("{}-{}", p.number.trim(), i + 1)));
        }
        let mut o = TchObject {
            handle: h,
            class: "TCH_OPENING".into(),
            layer: Some(if p.kind == 1 { "WINDOW" } else { "DOOR" }.into()),
            variant: None,
            verified: false,
            fields,
            anchor: Some((ix, iy)),
            wall: None,
            modified: false,
            is_new: true,
            canvas_handles: Vec::new(),
            native_handles: Vec::new(),
            outline: None,
            edit: crate::tianz::EditState::default(),
        };
        sync_object_canvas(drawing, &mut o);
        if let Some(doc) = cad_doc.as_deref_mut() {
            sync_object_native(doc, &mut o);
        }
        objects.push(o);
    }
    let (fx, fy) = objects[first_idx].anchor.unwrap_or(world);
    PlaceStep::Placed {
        index: first_idx,
        message: format!(
            "已沿墙方向按净距 {:.0} 连续布置 {} 个{} {:.0}×{:.0}（首个在 ({:.0}, {:.0})）",
            p.distance, count, if p.kind == 1 { "窗" } else { "门" }, p.width, p.height, fx, fy
        ),
    }
}

pub fn transform_drawing_entities(
    drawing: &mut Drawing,
    handles: &[u64],
    f: &dyn Fn(f64, f64) -> Option<(f64, f64)>,
) -> usize {
    let Some(store) = drawing.space_mut(&palpa_cad::doc::Space::Model) else {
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

fn model_segments(drawing: &Drawing) -> Vec<(f64, f64, f64, f64, u64)> {
    let mut out = Vec::new();
    let Some(store) = drawing.space(&palpa_cad::doc::Space::Model) else {
        return out;
    };
    for e in store.iter() {
        if e.common.layer.eq_ignore_ascii_case(LAYER_TCH) {
            continue;
        }
        let h = e.handle.0;
        match &e.kind {
            EntityKind::Line(ln) => {
                out.push((ln.a.x, ln.a.y, ln.b.x, ln.b.y, h));
            }
            EntityKind::LwPolyline(pl) => {
                let n = pl.vertices.len();
                if n < 2 {
                    continue;
                }
                let cnt = if pl.closed { n } else { n - 1 };
                for i in 0..cnt {
                    let a = pl.vertices[i].p;
                    let b = pl.vertices[(i + 1) % n].p;
                    out.push((a.x, a.y, b.x, b.y, h));
                }
            }
            _ => {}
        }
    }
    out
}

fn dominant_side_cluster(
    segs: &[(f64, f64, f64, f64, u64)],
    sx: f64, sy: f64, ex: f64, ey: f64, positive: bool,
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
    for &(x1, y1, x2, y2, h) in segs {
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

pub fn measure_wall_faces(
    drawing: &Drawing,
    start: (f64, f64),
    end: (f64, f64),
) -> Option<[f64; 2]> {
    let segs = model_segments(drawing);
    let pos = dominant_side_cluster(&segs, start.0, start.1, end.0, end.1, true)?;
    let neg = dominant_side_cluster(&segs, start.0, start.1, end.0, end.1, false)?;
    Some([pos.0, -neg.0])
}

pub fn move_wall_face_lines(
    drawing: &mut Drawing,
    cad_doc: Option<&mut CadDocument>,
    o: &mut TchObject,
    new_left: f64,
    new_right: f64,
) -> Result<String, String> {
    let Some(w) = o.wall.as_ref() else {
        return Err("非墙体对象，无轴线".into());
    };
    let (sx, sy) = (w.start[0], w.start[1]);
    let (ex, ey) = (w.end[0], w.end[1]);
    let segs = model_segments(drawing);
    let pos = dominant_side_cluster(&segs, sx, sy, ex, ey, true);
    let neg = dominant_side_cluster(&segs, sx, sy, ex, ey, false);
    let (Some((pos_off, pos_hs)), Some((neg_off, neg_hs))) = (pos, neg) else {
        return Err("画布模型空间未匹配到该墙两侧面线，改用叠加线显示".into());
    };

    let dx = ex - sx;
    let dy = ey - sy;
    let l = (dx * dx + dy * dy).sqrt().max(1e-6);
    let (ux, uy) = (dx / l, dy / l);
    let (nx, ny) = (-uy, ux);
    let d_pos = new_left - pos_off;
    let d_neg = (-new_right) - neg_off;

    let mut handles: Vec<u64> = pos_hs.iter().chain(neg_hs.iter()).copied().collect();
    handles.sort_unstable();
    handles.dedup();

    let f = move |x: f64, y: f64| -> Option<(f64, f64)> {
        let off = (x - sx) * nx + (y - sy) * ny;
        let t = (x - sx) * ux + (y - sy) * uy;
        if t < -250.0 || t > l + 250.0 {
            return None;
        }
        if (off - pos_off).abs() <= 6.0 && d_pos.abs() > 1e-9 {
            return Some((x + nx * d_pos, y + ny * d_pos));
        }
        if (off - neg_off).abs() <= 6.0 && d_neg.abs() > 1e-9 {
            return Some((x + nx * d_neg, y + ny * d_neg));
        }
        None
    };

    let n_canvas = transform_drawing_entities(drawing, &handles, &f);
    let mut n_native = 0;
    if let Some(doc) = cad_doc {
        n_native = writeback::transform_native_geometry(doc, &handles, &f);
    }
    if n_canvas == 0 && n_native == 0 {
        return Err("两侧面线顶点位移数为 0".into());
    }
    o.edit.measured_faces = Some([new_left, new_right]);
    if let Some(wm) = o.wall.as_mut() {
        wm.faces = [new_left, new_right];
    }
    Ok(format!(
        "原地平移底图墙面线：左 {pos_off:.1}→{new_left:.1}（移动 {d_pos:+.1}mm），右 {:.1}→{new_right:.1}；画布改 {n_canvas} 个图元、原生 DWG 改 {n_native} 个图元",
        -neg_off
    ))
}

/// Build field overrides for cloning a template to a newly placed object so
/// the native instance lands at the NEW object's coordinates/size, never the
/// template's position. Returns Err when geometry cannot be represented safely
/// (caller falls back to standard CAD geometry instead of a misplaced native clone).
pub fn build_clone_overrides(
    doc: &CadDocument,
    schema_dir: &Path,
    template_handle_hex: &str,
    new_obj: &TchObject,
) -> Result<BTreeMap<String, CodecValue>, String> {
    let mut ov = native_overrides_for(new_obj);
    match new_obj.class.as_str() {
        "TCH_WALL" | "TCH_CURTAIN_WALL" => {
            let w = new_obj.wall.as_ref().ok_or_else(|| "新建墙缺少轴线几何".to_string())?;
            let base_blob = match writeback::read_entity_field_value(doc, template_handle_hex, schema_dir, "blob_raw")? {
                CodecValue::Bytes(b) => b,
                _ => return Err("模板 blob_raw 非字节类型".into()),
            };
            let nb = palpa_dwg::wallgeom::set_wall_axis_height(
                &base_blob,
                (w.start[0], w.start[1]),
                (w.end[0], w.end[1]),
                w.height,
            )?;
            ov.insert("blob_raw".to_string(), CodecValue::Bytes(nb));
        }
        "TCH_OPENING" => {
            let (cx, cy) = new_obj.anchor.ok_or_else(|| "新建门窗缺少插入点".to_string())?;
            let rot = tianz_ui::field_f64(new_obj, "rotation").unwrap_or(0.0);
            let sill = tianz_ui::opening_sill(new_obj).unwrap_or(0.0);
            // Position keys on template: v9 uses pt138, standard v5 uses insert_x/insert_y (or pt138).
            let has_pt138 = writeback::read_entity_field_value(doc, template_handle_hex, schema_dir, "pt138").is_ok();
            if has_pt138 {
                ov.insert("pt138".to_string(), CodecValue::Point3([cx, cy, sill]));
            }
            for (k, v) in [("insert_x", cx), ("insert_y", cy)] {
                if writeback::read_entity_field_value(doc, template_handle_hex, schema_dir, k).is_ok() {
                    ov.insert(k.to_string(), CodecValue::Float(v));
                }
            }
            for rk in ["rotation", "d168"] {
                if writeback::read_entity_field_value(doc, template_handle_hex, schema_dir, rk).is_ok() {
                    ov.insert(rk.to_string(), CodecValue::Float(rot));
                }
            }
        }
        "TCH_COLUMN" => {
            // Safe native clone requires matching flat outline vertex slots.
            let out_pts = match &new_obj.outline {
                Some(crate::tianz::ColumnOutline::Poly(pts)) => pts.clone(),
                Some(crate::tianz::ColumnOutline::Circle { cx, cy, r }) => {
                    // Circle outline in schema is two diameter endpoints (or center/radius slots).
                    vec![(*cx - *r, *cy), (*cx + *r, *cy)]
                }
                None => return Err("新建柱缺少截面轮廓，拒绝生成位置/截面不确定的原生实例".into()),
            };
            // Read template outline field entries from template's own decoded fields.
            let tpl_field_names = template_flat_point_keys(doc, template_handle_hex, schema_dir)?;
            if tpl_field_names.len() != out_pts.len() {
                return Err(format!(
                    "新建柱轮廓顶点数 {} 与原生模板截面槽位数 {} 不匹配，为避免位置/截面失配仅生成标准几何",
                    out_pts.len(), tpl_field_names.len()
                ));
            }
            for (k, (px, py)) in tpl_field_names.into_iter().zip(out_pts.iter()) {
                ov.insert(k, CodecValue::Point2([*px, *py]));
            }
        }
        _ => {}
    }
    Ok(ov)
}

fn template_flat_point_keys(
    doc: &CadDocument,
    handle_hex: &str,
    schema_dir: &Path,
) -> Result<Vec<String>, String> {
    let n_raw = writeback::read_entity_field_value(doc, handle_hex, schema_dir, "n_outline")?;
    let n = match n_raw {
        CodecValue::Float(f) => f as usize,
        CodecValue::Int(i) => i as usize,
        _ => 0,
    };
    if n == 0 || n > 64 {
        return Err("模板 n_outline 无法读取".into());
    }
    // Probe candidate keys o{n}_pt{i} for i in 1..=n.
    let mut keys = Vec::new();
    for i in 1..=n {
        let k = format!("o{n}_pt{i}");
        if writeback::read_entity_field_value(doc, handle_hex, schema_dir, &k).is_ok() {
            keys.push(k);
        }
    }
    Ok(keys)
}

pub fn try_clone_native_for_new(
    doc: &mut CadDocument,
    schema_dir: &Path,
    template_handle_hex: &str,
    new_obj: &mut TchObject,
    target_layer: Option<&str>,
) -> Result<writeback::CloneReport, String> {
    let ov = build_clone_overrides(doc, schema_dir, template_handle_hex, new_obj)?;
    if ov.is_empty() {
        return Err("无有效原生字段覆盖，拒绝空克隆".into());
    }
    let orig_wall = new_obj.wall.clone();
    let orig_anchor = new_obj.anchor;
    let orig_outline = new_obj.outline.clone();
    let rep = writeback::clone_custom_entity(doc, template_handle_hex, schema_dir, &ov, target_layer)?;

    // Backfill full native field table from the newly created native record itself.
    let u_raw: Option<(Vec<u8>, i64, acadrust::DxfVersion)> = doc
        .get_entity(acadrust::Handle::new(rep.new_handle))
        .and_then(|e| match e {
            acadrust::EntityType::Unknown(u) => u.raw_dwg_data.as_ref().map(|r| {
                (r.clone(), u.dwg_handle_bits, u.dwg_source_version.unwrap_or(doc.version))
            }),
            _ => None,
        });
    if let Some((raw, hbits, ver)) = u_raw {
        if let Some(at) = palpa_dwg::filer::layout(&raw, hbits, ver, true) {
            let m = palpa_dwg::filer::main_stream(&raw, at);
            let t = palpa_dwg::filer::text_stream(&raw, at);
            if let Ok(reg) = palpa_schema::Registry::load_dir(schema_dir) {
                let opts = palpa_codec::DecodeOptions::new(palpa_dwg::version_code(ver));
                if let Ok(vb) = writeback::verified_body_schema(&reg, &rep.class, &m, &t, &opts) {
                    let mut fmap = crate::tianz::fields_map(&vb.decoded);
                    for (k, v) in &new_obj.fields {
                        if !fmap.contains_key(k) {
                            fmap.insert(k.clone(), v.clone());
                        }
                    }
                    new_obj.fields = fmap;
                }
            }
        }
    }
    // Keep the session's intended placement geometry on the model (must match what was encoded).
    if orig_wall.is_some() {
        new_obj.wall = orig_wall;
    }
    new_obj.anchor = orig_anchor;
    if orig_outline.is_some() {
        new_obj.outline = orig_outline;
    }
    Ok(rep)
}

pub fn stair_plan_segments(
    height: f64,
    first: i32,
    second: i32,
    riser: f64,
    tread: f64,
    well: f64,
    flight: f64,
    gap: f64,
    origin: (f64, f64),
    dir_x: f64,
    dir_y: f64,
) -> Vec<Seg> {
    let dl = (dir_x * dir_x + dir_y * dir_y).sqrt();
    let (ux, uy) = if dl > 1e-6 { (dir_x / dl, dir_y / dl) } else { (1.0, 0.0) };
    let (nx, ny) = (-uy, ux);
    let total_w = if well > 2.0 * flight { well } else { 2.0 * flight + gap };
    let half_w = total_w / 2.0;
    let fw = if flight > 0.0 { flight.min(half_w) } else { (total_w - gap) / 2.0 };
    let f1 = first.max(1) as usize;
    let f2 = second.max(0) as usize;
    let n_per_flight = (f1.max(f2) as f64).max(1.0);
    let flight_len = (n_per_flight * tread.max(50.0)).max(600.0);
    let platform_len = (tread * 2.0).clamp(600.0, 1500.0);

    let p = |u: f64, v: f64| -> [f64; 2] { [origin.0 + ux * u + nx * v, origin.1 + uy * u + ny * v] };
    let mut segs = Vec::new();
    let va_lo = -half_w;
    let va_hi = -half_w + fw;
    let vb_lo = half_w - fw;
    let vb_hi = half_w;

    for v in [va_lo, va_hi, vb_lo, vb_hi] {
        segs.push((p(0.0, v), p(flight_len, v)));
    }
    segs.push((p(flight_len, va_lo), p(flight_len, vb_hi)));
    segs.push((p(flight_len + platform_len, va_lo), p(flight_len + platform_len, vb_hi)));
    segs.push((p(0.0, va_lo), p(0.0, va_hi)));
    segs.push((p(0.0, vb_lo), p(0.0, vb_hi)));
    segs.push((p(flight_len + platform_len, vb_lo), p(flight_len + platform_len, vb_hi)));

    for i in 1..=f1 {
        let u = i as f64 * tread;
        if u <= flight_len + 1.0 {
            segs.push((p(u, va_lo), p(u, va_hi)));
        }
    }
    for i in 1..=f2 {
        let u = flight_len - i as f64 * tread;
        if u >= 0.0 {
            segs.push((p(u, vb_lo), p(u, vb_hi)));
        }
    }

    let bu = flight_len * 0.42;
    segs.push((p(bu - 300.0, va_lo), p(bu + 300.0, va_hi)));
    segs.push((p(bu + 300.0, vb_lo), p(bu - 300.0, vb_hi)));

    let v_a_mid = (va_lo + va_hi) / 2.0;
    let v_b_mid = (vb_lo + vb_hi) / 2.0;
    let arrow = |segs: &mut Vec<Seg>, u0: f64, u1: f64, v: f64| {
        segs.push((p(u0, v), p(u1, v)));
        let hd = 180.0_f64.min((u1 - u0).abs() * 0.2);
        let sgn = if u1 >= u0 { 1.0 } else { -1.0 };
        segs.push((p(u1, v), p(u1 - sgn * hd, v + 110.0)));
        segs.push((p(u1, v), p(u1 - sgn * hd, v - 110.0)));
    };
    arrow(&mut segs, 150.0, (f1 as f64 * tread * 0.5).min(flight_len * 0.35).max(300.0), v_a_mid);
    arrow(&mut segs, flight_len - 150.0, (flight_len - (f2.max(1) as f64) * tread * 0.5).max(flight_len * 0.55), v_b_mid);
    let _ = (height, riser);
    segs
}

#[cfg(test)]
mod tests {
    use super::*;
    use palpa_cad::doc::Space;

    fn sample_wall_obj() -> TchObject {
        TchObject {
            handle: "0x100".into(),
            class: "TCH_WALL".into(),
            layer: Some("0".into()),
            variant: None,
            verified: true,
            fields: BTreeMap::new(),
            anchor: Some((500.0, 0.0)),
            wall: Some(WallGeom {
                start: [0.0, 0.0, 0.0],
                end: [1000.0, 0.0, 0.0],
                height: 3000.0,
                faces: [100.0, 120.0],
                flags: 0,
            }),
            modified: false,
            is_new: false,
            canvas_handles: Vec::new(),
            native_handles: Vec::new(),
            outline: None,
            edit: crate::tianz::EditState::default(),
        }
    }

    #[test]
    fn unmodified_objects_do_not_pollute_canvas_and_modified_ones_redraw_cleanly() {
        let mut d = palpa_cad::new_drawing();
        let mut o = sample_wall_obj();
        sync_object_canvas(&mut d, &mut o);
        assert_eq!(o.canvas_handles.len(), 0, "unmodified wall adds no overlay");

        o.modified = true;
        sync_object_canvas(&mut d, &mut o);
        assert_eq!(o.canvas_handles.len(), 4, "wall draws 2 faces + 2 caps");
        // Change left face and re-sync: old handles removed, still 4 entities.
        let old_handles = o.canvas_handles.clone();
        o.wall.as_mut().unwrap().faces = [300.0, 120.0];
        sync_object_canvas(&mut d, &mut o);
        assert_eq!(o.canvas_handles.len(), 4);
        for h in &old_handles {
            assert!(d.space(&Space::Model).unwrap().get(Handle(*h)).is_none(), "old overlay entity removed");
        }
        let (segs, _) = object_geometry(&o);
        // Left face should be at y = +300 (normal (-dy,dx) = (0,1)).
        assert!(segs.iter().any(|(a, b)| (a[1] - 300.0).abs() < 1e-6 && (b[1] - 300.0).abs() < 1e-6));
    }

    #[test]
    fn place_wall_two_clicks_and_opening_snaps_to_wall() {
        let mut d = palpa_cad::new_drawing();
        let mut objs = vec![sample_wall_obj()];
        let mut seq = 0u64;
        let mut job = PlaceJob::Wall {
            p: WallParams {
                left: 100.0,
                right: 100.0,
                ..Default::default()
            },
            start: None,
        };
        let r1 = job.click((2000.0, 0.0), &mut objs, &mut seq, &mut d, None);
        assert!(matches!(r1, PlaceStep::Progress(_)), "first click progress: {r1:?}");
        assert_eq!(objs.len(), 1, "no new object yet on first wall click");
        let r2 = job.click((6000.0, 0.0), &mut objs, &mut seq, &mut d, None);
        let idx = match r2 {
            PlaceStep::Placed { index, .. } => index,
            other => panic!("expected Placed, got {other:?}"),
        };
        assert_eq!(idx, objs.len() - 1);
        assert_eq!(objs.len(), 2);
        assert!(objs[idx].is_new);
        assert_eq!(objs[idx].canvas_handles.len(), 4);

        // Opening snaps onto wall at y=0 with rotation 0 and wall thickness 200.
        let mut ojob = PlaceJob::Opening {
            p: OpeningParams {
                kind: 1,
                width: 1200.0,
                height: 1500.0,
                sill: 900.0,
                ..Default::default()
            },
        };
        let oidx = match ojob.click((3000.0, 60.0), &mut objs, &mut seq, &mut d, None) {
            PlaceStep::Placed { index, .. } => index,
            other => panic!("expected opening Placed, got {other:?}"),
        };
        let oo = &objs[oidx];
        assert!((oo.anchor.unwrap().1).abs() < 1e-6, "snapped onto wall axis");
        assert_eq!(tianz_ui::opening_kind(oo), 1.0);
        assert_eq!(tianz_ui::opening_sill(oo), Some(900.0));
        let (osegs, _) = object_geometry(oo);
        assert!(!osegs.is_empty());

        // Column placement: rectangle 600x800 rotated 90 deg -> spans 800x600.
        let mut cjob = PlaceJob::Column {
            p: ColumnParams {
                shape: 0,
                width: 600.0,
                depth: 800.0,
                angle: 90.0,
                ..Default::default()
            },
        };
        let cidx = match cjob.click((5000.0, 5000.0), &mut objs, &mut seq, &mut d, None) {
            PlaceStep::Placed { index, .. } => index,
            other => panic!("expected column Placed, got {other:?}"),
        };
        let (cw, cd) = objs[cidx].outline.as_ref().unwrap().bbox();
        assert!((cw - 800.0).abs() < 1e-6 && (cd - 600.0).abs() < 1e-6, "rotated column bbox ({cw}, {cd})");
    }

    #[test]
    fn layer_commands_mutate_canvas_and_native_layers() {
        let mut d = palpa_cad::new_drawing();
        d.ensure_layer("WALL");
        d.ensure_layer("FUR");
        let mut doc = writeback::load_doc(&palpa_dwg::writeback::workspace_root().join("out/exp_space/t1-src.dwg")).ok();
        let n = apply_layer_cmd(&mut d, doc.as_mut(), Some("WALL"), LayerCmd::OffSelected).unwrap();
        assert_eq!(n, 1);
        assert!(!d.layer("WALL").unwrap().on);
        apply_layer_cmd(&mut d, doc.as_mut(), None, LayerCmd::AllOn).unwrap();
        assert!(d.layer("WALL").unwrap().on);
        apply_layer_cmd(&mut d, doc.as_mut(), Some("WALL"), LayerCmd::FreezeSelected).unwrap();
        assert!(d.layer("WALL").unwrap().frozen);
        apply_layer_cmd(&mut d, doc.as_mut(), None, LayerCmd::Restore).unwrap();
        assert!(!d.layer("WALL").unwrap().frozen);
    }

    #[test]
    fn native_overrides_types_match_codec_expectations() {
        let mut o = TchObject {
            handle: "0x200".into(),
            class: "TCH_OPENING".into(),
            layer: None,
            variant: None,
            verified: true,
            fields: BTreeMap::from([
                ("width".into(), json!(900.0)),
                ("height".into(), json!(2100.0)),
                ("insert_z".into(), json!(0.0)),
                ("kind".into(), json!(0)),
            ]),
            anchor: Some((100.0, 200.0)),
            wall: None,
            modified: true,
            is_new: false,
            canvas_handles: Vec::new(),
            native_handles: Vec::new(),
            outline: None,
            edit: crate::tianz::EditState::default(),
        };
        o.fields.insert("width".into(), json!(1200.0));
        o.fields.insert("insert_z".into(), json!(50.0));
        let ov = native_overrides_for(&o);
        assert_eq!(ov.get("width"), Some(&CodecValue::Float(1200.0)));
        assert_eq!(ov.get("insert_z"), Some(&CodecValue::Float(50.0)));
        assert_eq!(ov.get("kind"), Some(&CodecValue::Int(0)));
    }

    #[test]
    fn end_to_end_apply_place_save_reload_for_wall_column_and_v9_opening() {
        let base_dir = std::env::temp_dir().join(format!(
            "palpa-live-e2e-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&base_dir).unwrap();

        // ── Case A: t1-src.dwg — modify existing native wall + column ──
        let src_a = base_dir.join("t1-src.dwg");
        let root = writeback::workspace_root();
        let real_a = root.join("out/exp_space/t1-src.dwg");
        std::fs::copy(&real_a, &src_a).unwrap();
        let orig_len = std::fs::metadata(&src_a).unwrap().len();

        let (drawing_a, cad_a) = crate::open_any(&src_a).unwrap();
        let mut cad_doc = cad_a.expect("DWG native doc");
        let mut session = Session::empty();
        session.open_drawing(drawing_a, "t1", Some(src_a.display().to_string()));
        let mut objs = crate::tianz::load(&src_a).unwrap();
        assert!(objs.len() >= 250);

        let wi = objs.iter().position(|o| o.class == "TCH_WALL" && o.wall.is_some()).unwrap();
        let mut wp = tianz_ui::WallParams::from_selection(Some(&objs[wi]));
        wp.left = 180.0;
        wp.right = 140.0;
        wp.height = 3600.0;
        tianz_ui::apply_dialog(&tianz_ui::ActiveDialog::Wall(wp), &mut objs[wi]).unwrap();

        let ci = objs.iter().position(|o| o.class == "TCH_COLUMN" && o.outline.is_some()).unwrap();
        let mut cp = tianz_ui::ColumnParams::from_selection(Some(&objs[ci]));
        cp.width = if cp.shape == 1 { 500.0 } else { cp.width * 1.25 };
        cp.depth = if cp.shape == 1 { cp.width } else { 500.0 };
        cp.height = 3800.0;
        let (exp_w, exp_d) = (cp.width, cp.depth);
        tianz_ui::apply_dialog(&tianz_ui::ActiveDialog::Column(cp), &mut objs[ci]).unwrap();

        for idx in [wi, ci] {
            edit_drawing_tx(&mut session, "apply", |d| {
                sync_object_canvas(d, &mut objs[idx]);
                true
            });
            sync_object_native(&mut cad_doc, &mut objs[idx]);
            let rep = patch_native_for_object(&mut cad_doc, &crate::tianz::schema_dir(), &objs[idx])
                .unwrap();
            assert!(rep.is_some_and(|r| !r.changed.is_empty()), "native patch applied for {idx}");
        }
        assert!(!objs[wi].canvas_handles.is_empty());
        assert!(!objs[ci].canvas_handles.is_empty());

        let (out_path, _, manifest) = save_native_dwg_verified(&cad_doc, Some(&src_a), &[]).unwrap();
        assert_ne!(out_path, src_a);
        assert_eq!(std::fs::metadata(&src_a).unwrap().len(), orig_len, "original untouched");
        assert!(manifest.exists());
        let (out_path2, _, _) = save_native_dwg_verified(&cad_doc, Some(&src_a), &[]).unwrap();
        assert_ne!(out_path2, out_path, "second save never overwrites first");

        let after = palpa_dwg::filer::bodies(&out_path, None).unwrap();
        let before = palpa_dwg::filer::bodies(&src_a, None).unwrap();
        assert_eq!(after.len(), before.len());
        let reg = palpa_schema::Registry::load_dir(&crate::tianz::schema_dir()).unwrap();
        let opts = palpa_codec::DecodeOptions::new(1027);

        let wb = after.iter().find(|b| b.handle == objs[wi].handle).unwrap();
        let vbw = writeback::verified_body_schema(&reg, "TCH_WALL", &wb.main, &wb.text, &opts).unwrap();
        let blob = match vbw.decoded.field("blob_raw") {
            Some(CodecValue::Bytes(b)) => b.clone(),
            _ => panic!("blob"),
        };
        let wg = palpa_dwg::wallgeom::from_blob(&blob).unwrap();
        assert_eq!(wg.faces, [100.0, 100.0], "unconfirmed face scalars preserved untouched (not width truth)");
        assert!((wg.height - 3600.0).abs() < 1e-6, "wall height 3600 persisted natively");
        assert!((wg.height - 3600.0).abs() < 1e-6);

        let cb = after.iter().find(|b| b.handle == objs[ci].handle).unwrap();
        let vbc = writeback::verified_body_schema(&reg, "TCH_COLUMN", &cb.main, &cb.text, &opts).unwrap();
        assert!((vbc.decoded.field("d1d0").and_then(|v| v.as_f64()).unwrap() - 3800.0).abs() < 1e-6);
        // Verify column outline span from decoded o*_pt* fields on disk.
        let mut cfields = BTreeMap::new();
        for f in &vbc.decoded.fields {
            cfields.insert(f.name.clone(), f.value.to_json());
        }
        let entries = crate::tianz::column_point_entries(&cfields);
        let xs: Vec<f64> = entries.iter().map(|(_, p)| p[0]).collect();
        let ys: Vec<f64> = entries.iter().map(|(_, p)| p[1]).collect();
        let span_w = xs.iter().cloned().fold(f64::MIN, f64::max) - xs.iter().cloned().fold(f64::MAX, f64::min);
        let span_d = ys.iter().cloned().fold(f64::MIN, f64::max) - ys.iter().cloned().fold(f64::MAX, f64::min);
        if cp_depth_non_circle(&objs[ci]) {
            assert!((span_w - exp_w).abs() < 1e-4, "column width on disk {span_w} vs {exp_w}");
        } else {
            let mut max_d = 0.0_f64;
            for i in 0..entries.len() {
                for j in (i+1)..entries.len() {
                    max_d = max_d.max((entries[i].1[0]-entries[j].1[0]).hypot(entries[i].1[1]-entries[j].1[1]));
                }
            }
            assert!((max_d - exp_w).abs() < 1e-4, "circle diameter on disk {max_d} vs {exp_w}");
        }
        if cp_depth_non_circle(&objs[ci]) {
            assert!((span_d - exp_d).abs() < 1e-4, "column depth on disk {span_d} vs {exp_d}");
        }

        // ── Case B: space-base.dwg (v9 layout) — load TCH_OPENING in GUI & write natively ──
        let real_b = root.join("out/exp_space/space-base.dwg");
        if real_b.exists() {
            let src_b = base_dir.join("space-base.dwg");
            std::fs::copy(&real_b, &src_b).unwrap();
            let mut objs_b = crate::tianz::load(&src_b).unwrap();
            let oi = objs_b.iter().position(|o| o.class == "TCH_OPENING").expect("v9 TCH_OPENING decoded in GUI load");
            let open_count = objs_b.iter().filter(|o| o.class == "TCH_OPENING").count();
            assert!(open_count >= 30, "GUI tianz::load must decode v9 TCH_OPENING bodies, got {open_count}");
            assert!(tianz_ui::opening_width(&objs_b[oi]).is_some(), "v9 width mapped");

            let mut native_b = palpa_dwg::writeback::load_doc(&src_b).unwrap();
            let mut op = tianz_ui::OpeningParams::from_selection(Some(&objs_b[oi]));
            let new_w = op.width + 125.0;
            op.width = new_w;
            op.sill = op.sill + 75.0;
            op.kind = 1;
            let new_sill = op.sill;
            tianz_ui::apply_dialog(&tianz_ui::ActiveDialog::Opening(op), &mut objs_b[oi]).unwrap();

            let (d_b, _) = crate::open_any(&src_b).unwrap();
            let mut session_b = Session::empty();
            session_b.open_drawing(d_b, "b", None);
            edit_drawing_tx(&mut session_b, "apply op", |d| {
                sync_object_canvas(d, &mut objs_b[oi]);
                true
            });
            sync_object_native(&mut native_b, &mut objs_b[oi]);
            let rep = patch_native_for_object(&mut native_b, &crate::tianz::schema_dir(), &objs_b[oi]).unwrap();
            assert!(rep.is_some_and(|r| !r.changed.is_empty()), "v9 native patch applied");

            let (out_b, _, _) = save_native_dwg_verified(&native_b, Some(&src_b), &[]).unwrap();
            let after_b = palpa_dwg::filer::bodies(&out_b, None).unwrap();
            let ob = after_b.iter().find(|b| b.handle == objs_b[oi].handle).unwrap();
            let vbo = writeback::verified_body_schema(&reg, "TCH_OPENING", &ob.main, &ob.text, &opts).unwrap();
            let got_w = vbo.decoded.field("d150").or_else(|| vbo.decoded.field("width")).and_then(|v| v.as_f64()).unwrap();
            assert!((got_w - new_w).abs() < 1e-6, "v9 opening width persisted {got_w} vs {new_w}");
            let got_sill = vbo.decoded.field("d158").or_else(|| vbo.decoded.field("insert_z")).and_then(|v| v.as_f64()).unwrap();
            assert!((got_sill - new_sill).abs() < 1e-6, "v9 sill persisted {got_sill} vs {new_sill}");
            assert_eq!(vbo.decoded.field("u174").or_else(|| vbo.decoded.field("kind")).and_then(|v| v.as_i64()), Some(1));
        }

        let _ = std::fs::remove_dir_all(&base_dir);
    }

    fn cp_depth_non_circle(o: &TchObject) -> bool {
        tianz_ui::field_f64(o, "d1d8") != Some(2.0)
    }

    #[test]
    fn non_clobber_never_picks_existing_path_and_default_plan_solves_and_exports() {
        let tmp = std::env::temp_dir();
        let fake_src = tmp.join("nonexistent_palpa_src.dwg");
        let p1 = non_clobber_path(Some(&fake_src), "dxf", "_unit_test");
        assert!(!p1.exists());
        assert_ne!(p1, fake_src);

        let form = PlanForm::default();
        let run = run_plan(&form).expect("default plan runs");
        assert!(
            matches!(run.outcome, Outcome::Feasible(_)),
            "default form should produce feasible plan, got: {}",
            run.summary
        );
        assert!(run.room_count == form.n_rooms);
        assert!(run.panel_count >= 2);
        // Single-panel preview is narrower than full comparison (fit-friendly).
        let pb = palpa_cad::preview::model_extents(&run.preview_drawing);
        let fb = palpa_cad::preview::model_extents(&run.drawing);
        assert!(pb.width() < fb.width(), "preview panel narrower than multi-panel export");
        let vh = fit_view_height(pb.width(), pb.height(), 0.65, 1.2);
        assert!(vh * 0.65 >= pb.width(), "fitted height covers full width on narrow canvas");
        let out = non_clobber_path(Some(&fake_src), "dxf", "_plan_unit");
        let bytes = palpa_cad::dxf::write(&run.drawing, &out).unwrap();
        assert!(!bytes.is_empty() && out.exists());
        let _ = std::fs::remove_file(&out);
    }

    #[test]
    fn wall_face_stretch_moves_target_cluster_only_without_overlay() {
        // Synthetic deterministic canvas: two face lines at +120 / -120, plus a parallel neighbor at +350.
        let mut d = palpa_cad::new_drawing();
        d.ensure_layer("0");
        let add_line = |d: &mut Drawing, y: f64, x1: f64, x2: f64| -> u64 {
            let kind = EntityKind::Line(DocLine { a: Vec3::new(x1, y, 0.0), b: Vec3::new(x2, y, 0.0) });
            palpa_cad::add_model_entity(d, "0", kind).unwrap().0
        };
        let h_pos = add_line(&mut d, 120.0, -100.0, 4100.0);
        let h_neg = add_line(&mut d, -120.0, -100.0, 4100.0);
        let h_far = add_line(&mut d, 350.0, -100.0, 4100.0);
        let n_before = d.space(&palpa_cad::doc::Space::Model).unwrap().len();

        let mut o = TchObject {
            handle: "SYN-1".into(), class: "TCH_WALL".into(), layer: Some("0".into()), variant: None,
            verified: true, fields: BTreeMap::new(), anchor: Some((2000.0, 0.0)),
            wall: Some(WallGeom { start: [0.0, 0.0, 0.0], end: [4000.0, 0.0, 0.0], height: 3000.0, faces: [120.0, 120.0], flags: 0 }),
            modified: true, is_new: false, canvas_handles: Vec::new(), native_handles: Vec::new(),
            outline: None, edit: crate::tianz::EditState::default(),
        };
        let mf = measure_wall_faces(&d, (0.0, 0.0), (4000.0, 0.0)).unwrap();
        assert!((mf[0] - 120.0).abs() < 1e-6 && (mf[1] - 120.0).abs() < 1e-6, "mf={mf:?}");

        let msg = move_wall_face_lines(&mut d, None, &mut o, 180.0, 150.0).unwrap();
        assert!(msg.contains("原地平移"), "{msg}");
        o.edit.base_faces_moved = true;
        sync_object_canvas(&mut d, &mut o);
        assert!(o.canvas_handles.is_empty(), "no overlay lines drawn after in-place move");
        assert_eq!(d.space(&palpa_cad::doc::Space::Model).unwrap().len(), n_before, "entity count unchanged");

        let get_y = |h: u64| -> f64 {
            let e = d.space(&palpa_cad::doc::Space::Model).unwrap().get(palpa_cad::doc::Handle(h)).unwrap();
            match &e.kind { EntityKind::Line(ln) => ln.a.y, _ => f64::NAN }
        };
        assert!((get_y(h_pos) - 180.0).abs() < 1e-6, "left line moved to +180, got {}", get_y(h_pos));
        assert!((get_y(h_neg) - (-150.0)).abs() < 1e-6, "right line moved to -150, got {}", get_y(h_neg));
        assert!((get_y(h_far) - 350.0).abs() < 1e-9, "far neighbor line at +350 untouched, got {}", get_y(h_far));

        // Also check real sample measurability rate.
        let ws = writeback::workspace_root();
        let real = ws.join("out/exp_space/t1-src.dwg");
        if real.exists() {
            let (rd, _) = crate::open_any(&real).unwrap();
            let objs = crate::tianz::load(&real).unwrap();
            let measurable = objs.iter().filter(|o| o.wall.as_ref().and_then(|w| measure_wall_faces(&rd, (w.start[0], w.start[1]), (w.end[0], w.end[1]))).is_some()).count();
            assert!(measurable >= 10, "real drawing measurable walls count >=10, got {measurable}");
        }
    }

    #[test]
    fn placed_native_clone_then_second_edit_still_patches_native_on_disk() {
        let ws = writeback::workspace_root();
        let real = ws.join("out/exp_space/t1-src.dwg");
        if !real.exists() { return; }
        let tmp = std::env::temp_dir().join(format!("palpa-newclone-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&tmp);
        let src = tmp.join("src.dwg");
        std::fs::copy(&real, &src).unwrap();

        let (drawing, cad) = crate::open_any(&src).unwrap();
        let mut cad_doc = cad.unwrap();
        let mut session = Session::empty();
        session.open_drawing(drawing, "t1", None);
        let mut objs = crate::tianz::load(&src).unwrap();
        let schema_dir = crate::tianz::schema_dir();

        // Place a new native wall via PlaceJob at a free location near an existing wall's axis coords.
        let (bx, by) = objs.iter().find_map(|o| o.wall.as_ref().map(|w| (w.end[0], w.end[1]))).unwrap();
        let mut job = PlaceJob::Wall {
            p: tianz_ui::WallParams { left: 150.0, right: 150.0, height: 3000.0, ..Default::default() },
            start: None,
        };
        let mut seq = 0u64;
        for pt in [(bx + 5000.0, by + 5000.0), (bx + 9000.0, by + 5000.0)] {
            edit_drawing_tx(&mut session, "放置新墙", |d| {
                let step = job.click(pt, &mut objs, &mut seq, d, Some(&mut cad_doc));
                matches!(step, PlaceStep::Placed { .. })
            });
        }
        let idx = objs.len() - 1;
        assert!(objs[idx].is_new && objs[idx].edit.native_tch_handle.is_none());

        // Clone into native TCH_WALL instance in model space (mirrors PalpaWindow hook).
        let tpls = writeback::find_native_templates(&cad_doc, "TCH_WALL", 12);
        assert!(!tpls.is_empty());
        let mut rep_opt = None;
        for t in &tpls {
            if let Ok(r) = try_clone_native_for_new(&mut cad_doc, &schema_dir, t, &mut objs[idx], None) {
                rep_opt = Some(r);
                break;
            }
        }
        let rep = rep_opt.expect("native clone for placed wall must succeed");
        objs[idx].edit.native_tch_handle = Some(rep.new_handle_hex.clone());
        objs[idx].handle = rep.new_handle_hex.clone();
        objs[idx].is_new = true;

        // Second edit on the NEWLY created native TCH object: change wall height to 4100 and move start/end.
        let mut wp2 = tianz_ui::WallParams::from_selection(Some(&objs[idx]));
        wp2.height = 4100.0;
        tianz_ui::apply_dialog(&tianz_ui::ActiveDialog::Wall(wp2), &mut objs[idx]).unwrap();
        let r2 = patch_native_for_object(&mut cad_doc, &schema_dir, &objs[idx]).unwrap().expect("patch cloned native");
        assert!(!r2.changed.is_empty(), "second edit patches cloned native record");

        // Save to disk and verify the new native TCH_WALL record carries height 4100 at the placed axis.
        let (out_path, _, _) = save_native_dwg_verified(&cad_doc, Some(&src), &[]).unwrap();
        let bodies = palpa_dwg::filer::bodies(&out_path, None).unwrap();
        let new_h_dec = u64::from_str_radix(rep.new_handle_hex.trim_start_matches("0x"), 16).unwrap();
        let nb = bodies.iter().find(|b| u64::from_str_radix(b.handle.trim_start_matches("0x"), 16).ok() == Some(new_h_dec))
            .expect("new cloned TCH_WALL present in saved DWG filer bodies");
        assert_eq!(nb.class, "TCH_WALL");
        let reg = palpa_schema::Registry::load_dir(&schema_dir).unwrap();
        let vb = writeback::verified_body_schema(&reg, "TCH_WALL", &nb.main, &nb.text, &palpa_codec::DecodeOptions::new(1027)).unwrap();
        let bbytes = match vb.decoded.field("blob_raw") { Some(CodecValue::Bytes(b)) => b.clone(), _ => panic!("blob") };
        let g = palpa_dwg::wallgeom::from_blob(&bbytes).unwrap();
        assert!((g.height - 4100.0).abs() < 1e-6, "second native edit height 4100 persisted, got {}", g.height);
        assert!(((g.end[0] - g.start[0]).hypot(g.end[1] - g.start[1]) - 4000.0).abs() < 1e-3, "wall axis length 4000 preserved");
        let exp_sx = bx + 5000.0;
        assert!((g.start[0] - exp_sx).abs() < 1e-3 && (g.start[1] - (by + 5000.0)).abs() < 1e-3,
            "cloned native wall axis at placed coords ({},{}) expected ({},{})", g.start[0], g.start[1], exp_sx, by + 5000.0);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn multi_opening_spacing_and_stair_geometry_and_rotation() {
        let mut objs: Vec<TchObject> = Vec::new();
        // Existing wall along x from (0,0) to (12000,0) so opening snaps to y=0.
        let mut wall = sample_wall_obj();
        wall.wall = Some(WallGeom { start: [0.0, 0.0, 0.0], end: [12000.0, 0.0, 0.0], height: 3000.0, faces: [120.0, 120.0], flags: 0 });
        objs.push(wall);
        let mut d = palpa_cad::new_drawing();
        let mut seq = 0u64;
        let mut job = PlaceJob::Opening {
            p: tianz_ui::OpeningParams { kind: 0, width: 900.0, height: 2100.0, sill: 0.0, distance: 200.0, count: 3, number: "M1".into(), ..Default::default() },
        };
        let r = job.click((3000.0, 30.0), &mut objs, &mut seq, &mut d, None);
        assert!(matches!(r, PlaceStep::Placed { .. }));
        assert_eq!(objs.len(), 4, "1 wall + 3 batch openings");
        let xs: Vec<f64> = objs[1..].iter().map(|o| o.anchor.unwrap().0).collect();
        assert!((xs[1] - xs[0] - 1100.0).abs() < 1e-6, "pitch = width 900 + net distance 200 = 1100, got {xs:?}");
        assert!((xs[2] - xs[1] - 1100.0).abs() < 1e-6);
        assert_eq!(objs[1].fields.get("palpa_number").and_then(|v| v.as_str()), Some("M1-1"));
        assert_eq!(objs[3].fields.get("palpa_number").and_then(|v| v.as_str()), Some("M1-3"));

        // Stair two-click placement produces double-flight geometry.
        let mut sjob = PlaceJob::Stair {
            p: tianz_ui::StairParams::default(),
            start: None,
        };
        let r1 = sjob.click((50000.0, 50000.0), &mut objs, &mut seq, &mut d, None);
        assert!(matches!(r1, PlaceStep::Progress(_)));
        let r2 = sjob.click((50000.0, 53000.0), &mut objs, &mut seq, &mut d, None);
        assert!(matches!(r2, PlaceStep::Placed { .. }));
        let st = objs.last().unwrap();
        assert_eq!(st.class, "PALPA_STAIR");
        let (ssegs, _) = object_geometry(st);
        assert!(ssegs.len() >= 20, "double-flight stair has plenty of tread/edge segments, got {}", ssegs.len());

        // Column rotation on apply: 600x900 rect rotated by 90 deg swaps bbox w/d.
        let mut col = sample_wall_obj();
        col.class = "TCH_COLUMN".into();
        col.wall = None;
        col.fields.insert("d1d0".into(), json!(3000.0));
        col.fields.insert("d1d8".into(), json!(0.0));
        col.outline = Some(ColumnOutline::Poly(vec![(-300.0, -450.0), (300.0, -450.0), (300.0, 450.0), (-300.0, 450.0)]));
        let mut cp = tianz_ui::ColumnParams::from_selection(Some(&col));
        cp.angle = 90.0;
        tianz_ui::apply_dialog(&tianz_ui::ActiveDialog::Column(cp), &mut col).unwrap();
        let (bw, bd) = col.outline.as_ref().unwrap().bbox();
        assert!((bw - 900.0).abs() < 1e-3 && (bd - 600.0).abs() < 1e-3, "90° rotation swaps bbox to (900,600), got ({bw},{bd})");
    }


    #[test]
    fn gui_loads_14_native_rooms_with_area_and_quick_edits_room_text_dim_and_block() {
        let ws = writeback::workspace_root();
        let schema_dir = crate::tianz::schema_dir();

        // ── A. space-base.dwg native rooms via GUI tianz::load & property_groups ──
        let real_sp = ws.join("out/exp_space/space-base.dwg");
        if real_sp.exists() {
            let tmp = std::env::temp_dir().join(format!("palpa-rooms-gui-{}", std::process::id()));
            let _ = std::fs::create_dir_all(&tmp);
            let src_sp = tmp.join("space.dwg");
            std::fs::copy(&real_sp, &src_sp).unwrap();
            let objs = crate::tianz::load(&src_sp).unwrap();
            let rooms: Vec<&crate::tianz::TchObject> = objs.iter().filter(|o| o.class == "TCH_SPACE").collect();
            assert_eq!(rooms.len(), 14, "GUI tianz::load must surface all 14 native rooms");
            for r in &rooms {
                assert!(r.verified);
                assert!(crate::tianz::space_area_m2(r).is_some_and(|a| a > 0.5));
                let pg = tianz_ui::property_groups(r);
                let flat: Vec<&(String, String)> = pg.iter().flat_map(|(_, rows)| rows.iter()).collect();
                assert!(flat.iter().any(|(k, _)| k == "房间名称"), "property panel has room name field: {flat:?}");
                assert!(flat.iter().any(|(k, _)| k == "轮廓实算净面积"), "property panel shows computed area");
            }
            let non_empty_names = rooms.iter().filter(|r| tianz_ui::json_text_of(r.fields.get("s158")).is_some_and(|s| !s.is_empty())).count();
            assert!(non_empty_names >= 12, ">=12 rooms have non-empty names, got {non_empty_names}");
            // Native rename of a named room + save non-clobbering copy + disk verify.
            let mut native_doc = palpa_dwg::writeback::load_doc(&src_sp).unwrap();
            let r_named = rooms.iter().find(|r| tianz_ui::json_text_of(r.fields.get("s158")).is_some_and(|s| !s.is_empty())).unwrap();
            let r0_h = r_named.handle.clone();
            let mut ov = BTreeMap::new();
            ov.insert("s158".to_string(), palpa_codec::Value::Text { text: "起居室PLUS".into(), raw: vec![] });
            palpa_dwg::writeback::patch_custom_entity(&mut native_doc, &r0_h, &schema_dir, &ov).unwrap();
            let (out_p, _, _) = save_native_dwg_verified(&native_doc, Some(&src_sp), &[]).unwrap();
            let rb = palpa_dwg::filer::bodies(&out_p, None).unwrap();
            let reg = palpa_schema::Registry::load_dir(&schema_dir).unwrap();
            let b_after = rb.iter().find(|b| b.handle == r0_h).unwrap();
            let vb = palpa_dwg::writeback::verified_body_schema(&reg, "TCH_SPACE", &b_after.main, &b_after.text, &palpa_codec::DecodeOptions::new(1027)).unwrap();
            let got_name = match vb.decoded.field("s158") { Some(palpa_codec::Value::Text { text, .. }) => text.clone(), _ => String::new() };
            assert_eq!(got_name, "起居室PLUS");
            let _ = std::fs::remove_dir_all(&tmp);
        }

        // ── B. TCH_DIMENSION2 measured values edit & TCH_BLOCK_INSERT rotation edit ──
        let real_t1 = ws.join("out/exp_space/t1-src.dwg");
        if real_t1.exists() {
            let mut doc = palpa_dwg::writeback::load_doc(&real_t1).unwrap();
            let reg = palpa_schema::Registry::load_dir(&schema_dir).unwrap();
            let bodies = palpa_dwg::filer::bodies(&real_t1, None).unwrap();
            let opts = palpa_codec::DecodeOptions::new(1027);
            let dim_b = bodies.iter().find(|b| b.class == "TCH_DIMENSION2").unwrap();
            let vb = palpa_dwg::writeback::verified_body_schema(&reg, "TCH_DIMENSION2", &dim_b.main, &dim_b.text, &opts).unwrap();
            let old_vals = match vb.decoded.field("values") { Some(palpa_codec::Value::Array(a)) => a.clone(), _ => panic!("values array") };
            let new_val0 = 4321.0;
            let mut new_arr = old_vals.clone();
            new_arr[0] = palpa_codec::Value::Float(new_val0);
            let mut ov_d = BTreeMap::new();
            ov_d.insert("values".to_string(), palpa_codec::Value::Array(new_arr));
            palpa_dwg::writeback::patch_custom_entity(&mut doc, &dim_b.handle, &schema_dir, &ov_d).expect("dimension values patch must verify");

            let blk_b = bodies.iter().find(|b| b.class == "TCH_BLOCK_INSERT").unwrap();
            let mut ov_b = BTreeMap::new();
            ov_b.insert("rotation".to_string(), palpa_codec::Value::Float(std::f64::consts::FRAC_PI_2));
            palpa_dwg::writeback::patch_custom_entity(&mut doc, &blk_b.handle, &schema_dir, &ov_b).expect("block rotation patch must verify");

            let tmp = std::env::temp_dir().join(format!("palpa-dimb-{}.dwg", std::process::id()));
            palpa_dwg::writeback::save_dwg(&doc, &tmp).unwrap();
            let after = palpa_dwg::filer::bodies(&tmp, None).unwrap();
            let adb = after.iter().find(|b| b.handle == dim_b.handle).unwrap();
            let vbd = palpa_dwg::writeback::verified_body_schema(&reg, "TCH_DIMENSION2", &adb.main, &adb.text, &opts).unwrap();
            match vbd.decoded.field("values") {
                Some(palpa_codec::Value::Array(a)) => assert!((a[0].as_f64().unwrap() - new_val0).abs() < 1e-6, "dimension value persisted on disk"),
                _ => panic!("values after"),
            }
            let abb = after.iter().find(|b| b.handle == blk_b.handle).unwrap();
            let vbb = palpa_dwg::writeback::verified_body_schema(&reg, "TCH_BLOCK_INSERT", &abb.main, &abb.text, &opts).unwrap();
            let rot = vbb.decoded.field("rotation").and_then(|v| v.as_f64()).unwrap();
            assert!((rot - std::f64::consts::FRAC_PI_2).abs() < 1e-9, "block rotation persisted on disk");
            let _ = std::fs::remove_file(&tmp);
        }
    }

    #[test]
    fn uncaptured_canvas_entities_lists_drawing_only_entities_by_layer() {
        let mut d = palpa_cad::new_drawing();
        let h1 = palpa_cad::add_model_entity(
            &mut d,
            "0",
            palpa_cad::doc::EntityKind::Line(DocLine { a: Vec3::new(0.0, 0.0, 0.0), b: Vec3::new(10.0, 0.0, 0.0) }),
        )
        .unwrap();
        let h2 = palpa_cad::add_model_entity(
            &mut d,
            "MY_LAYER",
            palpa_cad::doc::EntityKind::Line(DocLine { a: Vec3::new(0.0, 0.0, 0.0), b: Vec3::new(0.0, 10.0, 0.0) }),
        )
        .unwrap();
        // Empty native document: both canvas lines are canvas-only.
        let cad = CadDocument::default();
        let (n, rows) = uncaptured_canvas_entities(&d, &cad, &[], &[]);
        assert_eq!(n, 2);
        assert_eq!(rows.len(), 2, "grouped by layer: {rows:?}");

        // A native entity with a mirrored handle accounts for that canvas entity.
        let mut cad2 = CadDocument::default();
        let mut nl = acadrust::Line::from_coords(0.0, 0.0, 0.0, 10.0, 0.0, 0.0);
        nl.common.handle = acadrust::Handle::new(h1.0);
        cad2.add_entity(acadrust::EntityType::Line(nl)).unwrap();
        let (n2, rows2) = uncaptured_canvas_entities(&d, &cad2, &[], &[]);
        assert_eq!(n2, 1, "mirrored handle no longer counts: {rows2:?}");
        assert_eq!(rows2[0], ("MY_LAYER".to_string(), 1));
        let _ = h2;
    }
}
