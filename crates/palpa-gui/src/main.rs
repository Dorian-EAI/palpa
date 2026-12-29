//! Palpa desktop window — parametric interaction over the CADCraft canvas and
//! the native DWG document.
//!
//! - left outer panel: `Palpa` — save/export buttons, `[命令面板]` (21 categories,
//!   428 catalog commands, wired ones in accent color) and `[规划排房]` (solves
//!   `palpa-plan` and opens scheme tabs + exports DXF);
//! - right outer panel: `特性` — Chinese field names + edit/delete actions;
//! - bottom outer bar: `命令:` line — accepts catalog aliases / Chinese labels
//!   and forwards other input to CADCraft's command line;
//! - inside: full CADCraft chrome (`self.editor.ui`) with its native theme.

mod filedlg;
mod forward;
mod ops2d;
mod symbols;
mod tools2d;
mod triage;
mod live;
mod tianz;
mod tianz_ui;

use cadcraft_engine::Session;
use cadcraft_ui_egui::CadApp;
use std::collections::HashMap;
use eframe::egui;
use live::{LayerCmd, PlaceJob, PlaceStep};
use tianz_ui::{ACCENT, DIALOG_BG, INK, PANEL_BG, TEXT, TEXT_WEAK};


fn tianz_ui_room_area(o: &tianz::TchObject) -> Option<f64> {
    tianz::space_area_m2(o)
}

/// Band + evidence link for the planning tab: a native `TCH_SPACE` room becomes
/// the band's bounding box, and its handle/name are kept so the solved plan can
/// point back at the source object (PRD F6).
fn plan_seed(o: &tianz::TchObject, index: usize) -> Option<PlanSource> {
    plan_seed_from(&o.class, &o.handle, &o.fields, index)
}

fn plan_seed_from(
    class: &str,
    handle: &str,
    fields: &std::collections::BTreeMap<String, serde_json::Value>,
    index: usize,
) -> Option<PlanSource> {
    if class != "TCH_SPACE" {
        return None;
    }
    let pts = tianz::space_polygon_of(fields);
    if pts.len() < 3 {
        return None;
    }
    let (mut x0, mut x1) = (f64::INFINITY, f64::NEG_INFINITY);
    let (mut y0, mut y1) = (f64::INFINITY, f64::NEG_INFINITY);
    for (x, y) in &pts {
        x0 = x0.min(*x);
        x1 = x1.max(*x);
        y0 = y0.min(*y);
        y1 = y1.max(*y);
    }
    if !(x1 > x0 && y1 > y0) {
        return None;
    }
    // PRD v1.3 第五批 P0: only an axis-aligned rectangle may become a band. An
    // L-shaped room's bounding box is not its boundary, so it must not be
    // delivered as a confirmed rectangle.
    let area_m2 = tianz::polygon_area_mm2(&pts) / 1e6;
    let bbox_m2 = (x1 - x0) * (y1 - y0) / 1e6;
    if bbox_m2 > 0.0 && (bbox_m2 - area_m2).abs() > bbox_m2 * 1e-3 {
        return None;
    }
    let label = tianz_ui::json_text_of(fields.get("s158"))
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "TCH_SPACE".to_string());
    Some(PlanSource {
        object: index,
        handle: handle.to_string(),
        label,
        area_m2,
        x0,
        y0,
        x1,
        y1,
    })
}

fn nqe_draw(
    ui: &mut egui::Ui,
    qe: &mut NativeQeState,
    o: &tianz::TchObject,
    submit: &mut bool,
) {
    // Determine if this object supports quick native field edits.
    let supports_text = o.class == "TCH_TEXT" && o.fields.contains_key("text_str");
    let supports_room = o.class == "TCH_SPACE" && o.fields.contains_key("s158");
    let supports_block = o.class == "TCH_BLOCK_INSERT" && o.fields.contains_key("rotation");
    let supports_dim = o.class == "TCH_DIMENSION2"
        && (o.fields.contains_key("values") || o.fields.contains_key("list170"));
    if !(supports_text || supports_room || supports_block || supports_dim) {
        return;
    }
    // Sync prefill when switching selected object.
    if qe.key != o.handle {
        qe.key = o.handle.clone();
        qe.text = tianz_ui::json_text_of(o.fields.get(if supports_room { "s158" } else { "text_str" })).unwrap_or_default();
        qe.angle_deg = tianz_ui::field_f64(o, "rotation").unwrap_or(0.0).to_degrees();
        qe.scale = tianz_ui::field_f64(o, "scale_x").unwrap_or(1.0);
        if let Some(arr) = o.fields.get("insert_pt").and_then(|v| v.as_array()) {
            qe.px = arr.first().and_then(|v| v.as_f64()).unwrap_or(0.0);
            qe.py = arr.get(1).and_then(|v| v.as_f64()).unwrap_or(0.0);
        }
        let vk = if o.fields.contains_key("values") { "values" } else { "list170" };
        qe.dim_val = o.fields.get(vk).and_then(|v| v.as_array()).and_then(|a| a.first()).and_then(|v| v.as_f64()).unwrap_or(0.0);
    }

    egui::CollapsingHeader::new(
        egui::RichText::new("原生字段改写（写原生 TCH 位流）").color(ACCENT).strong(),
    )
    .default_open(true)
    .show(ui, |ui| {
        let can_native = !o.is_new || o.edit.native_tch_handle.is_some();
        if !can_native {
            ui.label(egui::RichText::new("标准几何对象无原生 TCH 位流").small().color(TEXT_WEAK));
            return;
        }
        if supports_text {
            ui.label("文字内容（text_str）");
            ui.text_edit_singleline(&mut qe.text);
            ui.label(egui::RichText::new("改写 TCH_TEXT 原生文字（另存 DWG 后用天正打开生效）").small().color(TEXT_WEAK));
            if tianz_ui::primary_button(ui, "写入原生文字内容", true) {
                *submit = true;
            }
        } else if supports_room {
            ui.label("房间名称（s158）");
            ui.text_edit_singleline(&mut qe.text);
            if tianz_ui::primary_button(ui, "改写原生房间名称", true) {
                *submit = true;
            }
        } else if supports_block {
            row_drag(ui, "旋转角 (°)", &mut qe.angle_deg, 5.0, -3600.0..=3600.0);
            row_drag(ui, "插入点 X", &mut qe.px, 100.0, -1e9..=1e9);
            row_drag(ui, "插入点 Y", &mut qe.py, 100.0, -1e9..=1e9);
            if o.fields.contains_key("scale_x") {
                row_drag(ui, "缩放 X", &mut qe.scale, 0.05, -100.0..=100.0);
            }
            if tianz_ui::primary_button(ui, "写入原生图块变换", true) {
                *submit = true;
            }
        } else if supports_dim {
            row_drag(ui, "首段标注值 (mm)", &mut qe.dim_val, 10.0, -1e6..=1e6);
            ui.label(egui::RichText::new("改写原生数值数组首项（若天正开启关联重测，重生成后按几何重算）").small().color(TEXT_WEAK));
            if tianz_ui::primary_button(ui, "写入原生标注数值", true) {
                *submit = true;
            }
        }
    });
}

/// Role of a session tab for Palpa's per-document state (P0-B):
/// each tab owns its own object list, native document, selection and logs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum DocKind {
    /// File-backed DWG with native TCH decoding (`cad_doc` is `Some`).
    SourceDwg,
    /// Canvas-only tab (DXF source, engine tab without a file, …).
    #[default]
    Canvas,
    /// Plan preview tab created by 规划排房 (derived from the planning result).
    PlanPreview,
}

/// Snapshot of everything that belongs to one tab while another tab is active.
/// Per-tab scene review (P1): wall-thickness preview overlay drawn on the
/// canvas (PALPA_PREVIEW* layers, never written to DWG) plus the changed
/// rooms and scene issues for localization.
#[derive(Clone, Default)]
struct SceneReviewState {
    wall_handle: String,
    /// 0 = current thickness + 100 mm.
    thickness_mm: f64,
    preview: Option<serde_json::Value>,
    classification: Option<serde_json::Value>,
    revision: String,
    issues: Vec<serde_json::Value>,
    overlay_handles: Vec<u64>,
    status: String,
}

struct DocStash {
    kind: DocKind,
    objects: Vec<tianz::TchObject>,
    cad_doc: Option<acadrust::CadDocument>,
    source_path: Option<std::path::PathBuf>,
    change_log: Vec<serde_json::Value>,
    native_patch_count: usize,
    selected: Option<usize>,
    sym_instances: Vec<crate::symbols::SymInstance>,
    room_accum: Option<Vec<(usize, f64, String)>>,
    mono_backup: Option<Vec<(String, palpa_cad::doc::color::Color)>>,
    native_qe: NativeQeState,
    undo_native: Vec<JournalSlot>,
    redo_native: Vec<JournalSlot>,
    scene_review: SceneReviewState,
}

/// Signature of every planning parameter that feeds `palpa_plan::solve`.
/// If it differs from the signature of the last successful solve the solved
/// plan is stale and must not be exported (P0-D).
fn plan_params_sig(f: &live::PlanForm) -> String {
    format!(
        "{:.2}|{:.2}|{:.2}|{:.2}|{:.2}|{:.2}|{}|{:.2}|{:.2}|{:.2}|{:.2}|{:.2}",
        f.length_mm,
        f.depth_mm,
        f.corridor_w,
        f.clearance_mm,
        f.window_start_mm,
        f.window_end_mm,
        f.n_rooms,
        f.min_width_mm,
        f.door_mm,
        f.door_margin_mm,
        f.partition_mm,
        f.step_mm
    )
}

/// Whether the 导出方案 DXF action is allowed: a solved drawing exists **and**
/// it was computed from the parameters currently shown.
fn plan_export_allowed(has_drawing: bool, stale: bool) -> bool {
    has_drawing && !stale
}

/// Resolve the drawing the window starts with:
/// - explicit path that exists → that file (never replaced by the sample);
/// - explicit path that does not exist → `Err` (never silently show the sample);
/// - no argument → bundled/located sample drawing, flagged as sample.
fn resolve_startup_path(
    arg: Option<std::path::PathBuf>,
) -> Result<(std::path::PathBuf, bool), String> {
    match arg {
        Some(p) => {
            if p.is_file() {
                Ok((p, false))
            } else {
                Err(format!(
                    "找不到图纸文件：{}（不存在或不是普通文件）。用法：palpa-gui <图纸.dwg|.dxf>（不带参数才打开样图）",
                    p.display()
                ))
            }
        }
        None => match tianz::default_sample_dwg() {
            Some(p) => Ok((p, true)),
            None => Err(
                "未指定图纸路径，且没有找到样图 out/exp_space/t1-src.dwg。请运行：palpa-gui <图纸.dwg|.dxf>"
                    .into(),
            ),
        },
    }
}

/// Native (non-canvas) state of one tab captured for undo/redo (P0-C).
struct NativeSnap {
    objects: Vec<tianz::TchObject>,
    cad_doc: Option<acadrust::CadDocument>,
    change_log: Vec<serde_json::Value>,
    native_patch_count: usize,
    sym_instances: Vec<crate::symbols::SymInstance>,
}

/// One slot of the native undo/redo journal (parallel to CADCraft's stacks).
enum JournalSlot {
    /// Native state at the undo end of that step — Undo restores it / Redo re-applies it.
    Snap(NativeSnap),
    /// Engine-side step (CADCraft's own command): native state untouched.
    Engine,
    /// Snapshot dropped by the memory cap: this step cannot restore native
    /// state; the user is warned when walking over it.
    Evicted,
}

/// Max live `NativeSnap`s kept per tab; older ones become `Evicted`.
const NATIVE_UNDO_CAP: usize = 32;

/// A CADCraft close request taken over from the engine (`closing.rs` prompt):
/// Palpa shows its own save / discard / cancel modal instead.
struct PendingClose {
    closing: cadcraft_ui_egui::closing::Closing,
    title: String,
}

#[derive(Clone, Copy, Debug)]
enum CloseAction {
    Save,
    Discard,
    Cancel,
}

/// Canvas edit transaction with native-state journalling (P0-C).
/// Same arguments as `live::edit_drawing_tx(&mut self.editor.session, label, |d| …)`,
/// but the native state before the edit is stored next to the CADCraft undo
/// snapshot, so Undo/Redo restores `objects`, `cad_doc` and `change_log` too.
macro_rules! palpa_tx {
    ($self:ident, $label:expr, $f:expr) => {{
        $self.sync_undo_state();
        let snap = $self.capture_native_snap();
        let before_len = $self.undo_stack_len();
        let ok = live::edit_drawing_tx(&mut $self.editor.session, $label, $f);
        $self.record_edit_undo(ok, before_len, snap);
        ok
    }};
}

struct PalpaWindow {
    editor: CadApp,
    objects: Vec<tianz::TchObject>,
    categories: Vec<tianz_ui::Category>,
    open_category: Option<usize>,
    selected: Option<usize>,
    filter: String,
    dialog: Option<tianz_ui::ActiveDialog>,
    dialog_rect: Option<egui::Rect>,
    status: String,
    command_input: String,
    cmd_history: Vec<String>,
    show_history: bool,
    frames: u32,
    // Live native DWG + save state
    source_path: Option<std::path::PathBuf>,
    cad_doc: Option<acadrust::CadDocument>,
    change_log: Vec<serde_json::Value>,
    native_patch_count: usize,
    confirm_delete: Option<String>,
    // Placement
    place_job: Option<PlaceJob>,
    place_seq: u64,
    // Planning tab
    left_tab: usize,
    plan_form: live::PlanForm,
    plan_drawing: Option<palpa_cad::doc::Drawing>,
    plan_summary: String,
    plan_run_count: usize,
    /// PRD F6 evidence link: which source room the solving band came from, so
    /// the plan can be traced back to the drawing object.
    plan_source: Option<PlanSource>,
    demo_done: bool,
    pending_view: Option<(f64, f64, f64, f64, u8)>,
    // Round 7 additions: rooms, symbols, native quick edit
    sym_dlg: Option<(tianz_ui::SymTool, crate::symbols::SymParams)>,
    sym_instances: Vec<crate::symbols::SymInstance>,
    room_win: bool,
    room_accum: Option<Vec<(usize, f64, String)>>,
    mono_backup: Option<Vec<(String, palpa_cad::doc::color::Color)>>,
    native_qe: NativeQeState,
    /// Small numeric prompt used by selection-based 2D tools (e.g. 统一字高).
    ask: Option<AskState>,
    /// Parameter window for click-placed 2D generators (`tools2d`).
    tool_dlg: Option<(&'static crate::tools2d::ToolSpec, crate::tools2d::ToolParams)>,
    /// Simple information window for UI/help commands (`tianz_ui::WiredCommand::Ui`).
    info_win: Option<(&'static str, String)>,
    /// Session annotation scale denominator (当前比例 1:N).
    annot_scale: f64,
    // ── Multi-document state (P0-B) ─────────────────────────────────────────
    /// `DocState.uid` of the session tab whose data the document fields hold.
    active_uid: u64,
    /// What the active tab is (source DWG / canvas / plan preview).
    active_kind: DocKind,
    /// Saved state of inactive tabs, keyed by `DocState.uid` so closing or
    /// reordering tabs never shifts it.
    doc_stash: HashMap<u64, DocStash>,
    /// Tab uid whose drawing the plan band's source room belongs to.
    plan_source_uid: Option<u64>,
    /// Signature of the parameters of the last successful solve (P0-D).
    plan_solved_sig: Option<String>,
    /// Last solved plan no longer matches the form / a solve failed:
    /// kept for viewing only, never exportable.
    plan_stale: bool,
    /// Native open/save requests recorded by `filedlg::FileBridge`.
    file_bridge: crate::filedlg::FileBridge,
    /// Native-state journal parallel to the active tab's CADCraft undo stack.
    undo_native: Vec<JournalSlot>,
    /// Native-state journal parallel to the active tab's CADCraft redo stack.
    redo_native: Vec<JournalSlot>,
    /// CADCraft close request taken over from the engine; our own modal asks
    /// 保存副本并关闭 / 不保存并关闭 / 取消.
    pending_close: Option<PendingClose>,
    /// Tab uid of the latest plan preview (gets a "（过期）" title suffix when stale).
    plan_preview_uid: Option<u64>,
    /// 精简布局：收起 CADCraft 自带工具集/图层特性面板并收窄外栏.
    compact: bool,
    compact_properties: bool,
    /// `PALPA_GUI_LAYOUT_PROBE` already printed.
    layout_probe_done: bool,
    /// 场景复核页签：墙厚预演叠图与问题定位（按页签保存）。
    scene_review: SceneReviewState,
}

#[derive(Clone, Debug)]
enum AskAction {
    TextHeight,
    RedLineBack,
    FilletRoad,
    SetScale,
}

#[derive(Clone, Debug)]
struct AskState {
    title: String,
    label: String,
    unit: String,
    value: f64,
    min: f64,
    max: f64,
    step: f64,
    action: AskAction,
}

/// Evidence link from a solved plan back to the source room (PRD F6): which
/// `TCH_SPACE` object the band was taken from, and where it sits.
#[derive(Clone)]
struct PlanSource {
    object: usize,
    handle: String,
    label: String,
    area_m2: f64,
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

#[derive(Default)]
struct NativeQeState {
    key: String,
    text: String,
    angle_deg: f64,
    scale: f64,
    dim_val: f64,
    px: f64,
    py: f64,
}

impl eframe::App for PalpaWindow {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.editor.logic(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.frames == 1 {
            if let Ok(st) = self.editor.session.state() {
                let d = &st.doc;
                for o in &mut self.objects {
                    if let Some(w) = &o.wall {
                        if o.edit.measured_faces.is_none() {
                            o.edit.measured_faces = live::measure_wall_faces(d, (w.start[0], w.start[1]), (w.end[0], w.end[1]));
                        }
                    }
                }
            }
            install_cjk_fonts(&ctx);
            ctx.request_repaint();
        }
        if self.frames == 3 && !self.demo_done {
            self.demo_done = true;
            self.run_demo_hook(&ctx);
        }
        self.frames = self.frames.saturating_add(1);
        // A tab may have been switched by the engine since the last frame.
        self.sync_active_tab();
        self.sync_undo_state();
        // Take over CADCraft's close prompt before editor.ui draws it.
        self.take_close_prompt();
        if ctx.input(|i| i.key_pressed(egui::Key::F2)) {
            self.show_history = !self.show_history;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if self.place_job.is_some() {
                self.place_job = None;
                self.status = "已退出放置模式".into();
            } else {
                self.dialog = None;
            }
            if self.editor.session.running.is_some() {
                self.editor.session.cancel();
                self.status = "已取消当前 CAD 命令（Esc）".into();
            }
            if self.room_accum.is_some() {
                self.finish_room_accum();
            }
        }

        self.left_panel(ui);
        if !self.compact || self.compact_properties {
            self.right_panel(ui);
        }
        self.command_bar(ui);
        self.editor.ui(ui);
        // The file-tab bar and the File menu live inside the CADCraft UI: a
        // click there may have switched tabs or requested open/save this frame.
        self.sync_active_tab();
        self.process_file_requests();
        // CADCraft handles its own Undo/Redo (Ctrl+Z, menu, command line) inside
        // `editor.ui`: bring the native state along with the canvas it restored.
        self.sync_undo_state();
        if !self.layout_probe_done && std::env::var("PALPA_GUI_LAYOUT_PROBE").is_ok() {
            if let Some(xf) = self.editor.canvas.xf {
                let total = ctx.content_rect().width().max(1.0);
                eprintln!(
                    "LAYOUT-PROBE canvas={:.0} total={:.0} ratio={:.3} compact={}",
                    xf.rect.width(),
                    total,
                    xf.rect.width() / total,
                    self.compact
                );
                self.layout_probe_done = true;
            }
        }
        // Re-apply framing view for a few frames after editor.ui so CADCraft's
        // tab-switch view restore cannot clobber a freshly opened tab's framing.
        if let Some((cx, cy, w, h, mut left)) = self.pending_view.take() {
            let aspect = self
                .editor
                .canvas
                .xf
                .map(|xf| ((xf.rect.width() / xf.rect.height()) as f64).max(0.2))
                .unwrap_or(1.3);
            let height = live::fit_view_height(w, h, aspect, 1.25);
            let v = cadcraft_engine::View {
                center: palpa_cad::geom::Vec2::new(cx, cy),
                height,
            };
            if let Ok(st) = self.editor.session.state_mut() {
                st.set_view_quiet(v);
            }
            left = left.saturating_sub(1);
            if left > 0 {
                self.pending_view = Some((cx, cy, w, h, left));
                ctx.request_repaint();
            }
        }

        self.canvas_click_or_place(&ctx);
        self.draw_overlay(ui);
        let selected = self.selected;
        let frame = tianz_ui::show_dialog(
            &ctx,
            &mut self.dialog,
            &mut self.objects,
            selected,
            &mut self.status,
        );
        self.dialog_rect = frame.rect;
        if let Some(d) = frame.apply_request {
            // Snapshot the native state BEFORE `apply_dialog` touches `objects[i]`
            // so Undo restores the state before the whole dialog apply (P0-C).
            let pre = self.capture_native_snap();
            let res = match selected {
                Some(i) if i < self.objects.len() => {
                    tianz_ui::apply_dialog(&d, &mut self.objects[i])
                }
                _ => Err("先选择对象（右侧「特性」列表或画布点选）再应用".to_string()),
            };
            match res {
                Ok(msg) => {
                    self.status = msg;
                    self.after_object_edited_with_pre(selected, Some(pre));
                }
                Err(err) => self.status = format!("未应用：{err}"),
            }
        }
        if let Some(d) = frame.place_dialog {
            self.start_place_from_dialog(d);
        }
        self.history_window(&ctx);
        self.sym_dialog_window(&ctx);
        self.room_window(&ctx);
        self.ask_window(&ctx);
        self.tool_dialog_window(&ctx);
        self.info_window(&ctx);
        self.close_prompt_window(&ctx);
    }
}

/// Closed polygon edges from a scene room polygon (`[[x,y], ...]`).
fn poly_edges(poly: &serde_json::Value) -> Vec<((f64, f64), (f64, f64))> {
    let pts: Vec<(f64, f64)> = poly
        .as_array()
        .map(|a| a.iter().filter_map(|p| Some((p[0].as_f64()?, p[1].as_f64()?))).collect())
        .unwrap_or_default();
    let n = pts.len();
    if n < 2 {
        return Vec::new();
    }
    (0..n).map(|i| (pts[i], pts[(i + 1) % n])).collect()
}

/// Wall footprint corners from its axis + left/right face offsets.
fn wall_footprint_poly(axis: &serde_json::Value, left: f64, right: f64) -> Vec<(f64, f64)> {
    let (Some(x), Some(y)) = (axis[0][0].as_f64(), axis[0][1].as_f64()) else { return Vec::new() };
    let (Some(u), Some(v)) = (axis[1][0].as_f64(), axis[1][1].as_f64()) else { return Vec::new() };
    let len = (u - x).hypot(v - y);
    if len <= 0.0 {
        return Vec::new();
    }
    let (nx, ny) = (-(v - y) / len, (u - x) / len);
    vec![
        (x + nx * left, y + ny * left),
        (u + nx * left, v + ny * left),
        (u - nx * right, v - ny * right),
        (x - nx * right, y - ny * right),
    ]
}

impl PalpaWindow {
    /// Optional screenshot/regression hook (`PALPA_GUI_DEMO`):
    /// `apply_wall` | `place_wall` | `plan`. Only runs when explicitly set.
    fn run_demo_hook(&mut self, _ctx: &egui::Context) {
        let Ok(kind) = std::env::var("PALPA_GUI_DEMO") else {
            return;
        };
        match kind.as_str() {
            "scene_show" => {
                // Leave the preview overlay on screen for a screenshot.
                if let Some(i) = self.objects.iter().position(|o| o.handle.eq_ignore_ascii_case("0xFF9E5")) {
                    self.selected = Some(i);
                }
                self.left_tab = 2;
                self.scene_review.wall_handle = "0xFF9E5".into();
                self.scene_review.thickness_mm = 300.0;
                self.run_scene_preview();
            }
            "scene_check" => {
                // P1: wall-thickness preview overlay + issue list through the
                // same scene/revision ids the MCP serves.
                if let Some(i) = self.objects.iter().position(|o| o.handle.eq_ignore_ascii_case("0xFF9E5")) {
                    self.selected = Some(i);
                }
                self.left_tab = 2;
                self.scene_review.wall_handle = "0xFF9E5".into();
                self.scene_review.thickness_mm = 300.0;
                self.run_scene_preview();
                let preview_ok = self.scene_review.preview.is_some() && self.scene_review.classification.is_some();
                let (removed, added, pending) = match &self.scene_review.classification {
                    Some(c) => (
                        c["summary"]["removed_rooms"].as_u64().unwrap_or(0),
                        c["summary"]["added_rooms"].as_u64().unwrap_or(0),
                        c["summary"]["pending_confirmation"].as_u64().unwrap_or(0),
                    ),
                    None => (0, 0, 0),
                };
                let handles = self.scene_review.overlay_handles.clone();
                let in_drawing = handles
                    .iter()
                    .filter(|h| {
                        self.editor
                            .session
                            .state()
                            .ok()
                            .and_then(|st| st.doc.space(&palpa_cad::doc::Space::Model).map(|s| s.get(palpa_cad::doc::Handle(**h)).is_some()))
                            .unwrap_or(false)
                    })
                    .count();
                let base_rev = self.scene_review.revision.clone();
                let preview_after = self
                    .scene_review
                    .preview
                    .as_ref()
                    .and_then(|p| p["after"]["revision"].as_str().map(str::to_string))
                    .unwrap_or_default();
                let issues = self.scene_review.issues.len();
                let preview_ok = preview_ok && !base_rev.is_empty() && !preview_after.is_empty();
                self.clear_scene_preview();
                let cleared = self.scene_review.overlay_handles.is_empty()
                    && handles.iter().all(|h| {
                        self.editor
                            .session
                            .state()
                            .ok()
                            .and_then(|st| st.doc.space(&palpa_cad::doc::Space::Model).map(|s| s.get(palpa_cad::doc::Handle(*h)).is_none()))
                            .unwrap_or(false)
                    });
                let ok = preview_ok && removed == 5 && added == 5 && pending == 2 && !handles.is_empty() && in_drawing == handles.len() && cleared && issues > 0;
                let msg = format!(
                    "SCENE-CHECK preview_ok={preview_ok} removed={removed} added={added} pending={pending} overlay_entities={} in_drawing={in_drawing} issues={issues} cleared={cleared} rev={} after={} -> {}",
                    handles.len(),
                    &base_rev[..base_rev.len().min(8)],
                    &preview_after[..preview_after.len().min(8)],
                    if ok { "PASS" } else { "FAIL" }
                );
                eprintln!("{msg}");
                self.status = msg.clone();
                self.push_history(msg);
            }
            "apply_wall" => {
                let idx = self
                    .objects
                    .iter()
                    .position(|o| o.class == "TCH_WALL" && o.wall.is_some() && o.edit.measured_faces.is_some())
                    .or_else(|| self.objects.iter().position(|o| o.wall.is_some()));
                if let Some(i) = idx {
                    self.selected = Some(i);
                    let mut p = tianz_ui::WallParams::from_selection(Some(&self.objects[i]));
                    p.left = 260.0;
                    p.right = 260.0;
                    p.height = 3600.0;
                    if let Ok(msg) = tianz_ui::apply_dialog(&tianz_ui::ActiveDialog::Wall(p), &mut self.objects[i]) {
                        self.status = msg;
                        self.after_object_edited(Some(i));
                    }
                    // Frame the edited wall locally so the redrawn face lines are clearly visible.
                    if let Some(w) = self.objects[i].wall.as_ref() {
                        let cx = (w.start[0] + w.end[0]) / 2.0;
                        let cy = (w.start[1] + w.end[1]) / 2.0;
                        let seg_l = (w.end[0] - w.start[0]).hypot(w.end[1] - w.start[1]).max(800.0);
                        self.pending_view = Some((cx, cy, (seg_l * 1.8).max(2400.0), (seg_l * 1.4).max(2000.0), 12));
                    }
                    self.status = format!("{}（已原地拉开底图面线，右栏特性同步更新）", self.status);
                }
            }
            "place_wall" => {
                // Anchor near an existing wall so new geometry lands in view.
                let base = self
                    .objects
                    .iter()
                    .find_map(|o| o.wall.as_ref().map(|w| (w.end[0], w.end[1])))
                    .unwrap_or((0.0, 0.0));
                let p = tianz_ui::WallParams {
                    left: 150.0,
                    right: 150.0,
                    height: 3000.0,
                    ..Default::default()
                };
                let mut job = PlaceJob::Wall { p, start: None };
                let pts = [(base.0 + 800.0, base.1 + 800.0), (base.0 + 4800.0, base.1 + 800.0)];
                for pt in pts {
                    let mut step = PlaceStep::Rejected("none".into());
                    palpa_tx!(self, "放置新构件", |d| {
                        step = job.click(pt, &mut self.objects, &mut self.place_seq, d, self.cad_doc.as_mut());
                        matches!(step, PlaceStep::Placed { .. })
                    });
                    if let PlaceStep::Placed { index, message } = step {
                        self.selected = Some(index);
                        self.status = message;
                    }
                }
                // Leave job active with start point of a third wall for preview screenshot.
                if let PlaceJob::Wall { start, .. } = &mut job {
                    *start = Some((base.0 + 800.0, base.1 + 2800.0));
                }
                self.place_job = Some(job);
            }
            "plan" => {
                self.left_tab = 1;
                self.run_plan_now();
            }
            "place_stair" => {
                let base = self
                    .objects
                    .iter()
                    .find_map(|o| o.wall.as_ref().map(|w| (w.start[0], w.start[1])))
                    .unwrap_or((0.0, 0.0));
                let p = tianz_ui::StairParams::default();
                let mut job = PlaceJob::Stair { p, start: None };
                let pts = [(base.0 + 1500.0, base.1 - 9000.0), (base.0 + 1500.0, base.1 - 4000.0)];
                for pt in pts {
                    let mut step = PlaceStep::Rejected("none".into());
                    palpa_tx!(self, "放置楼梯几何", |d| {
                        step = job.click(pt, &mut self.objects, &mut self.place_seq, d, self.cad_doc.as_mut());
                        matches!(step, PlaceStep::Placed { .. })
                    });
                    if let PlaceStep::Placed { index, message } = step {
                        self.selected = Some(index);
                        self.status = message;
                    }
                }
                self.pending_view = Some((base.0 + 1500.0 + 1200.0, base.1 - 6000.0, 7000.0, 7000.0, 12));
            }
            "rooms_space_base" => {
                let p = std::path::PathBuf::from("/Users/dorian/Documents/troe_projects2/tianz/out/exp_space/space-base.dwg");
                if p.exists() {
                    self.open_dwg_in_new_tab(&p);
                    if let Some(i) = self.objects.iter().position(|o| o.class == "TCH_SPACE" && tianz_ui::json_text_of(o.fields.get("s158")).is_some_and(|s| s == "餐厅"))
                        .or_else(|| self.objects.iter().position(|o| o.class == "TCH_SPACE"))
                    {
                        self.selected = Some(i);
                        self.status = format!("已加载 {} 个原生 TCH_SPACE 房间；右侧可改写原生房间名称，画布面积表已实算", self.objects.iter().filter(|o| o.class == "TCH_SPACE").count());
                        if let Some(a) = self.objects[i].anchor {
                            self.pending_view = Some((a.0, a.1, 24000.0, 20000.0, 15));
                        }
                    }
                    self.room_win = true;
                }
            }
            "draw_grid_sym" => {
                // Place a clean axis grid + elevations + drawing name into model space and frame it.
                let origin = (0.0, 0.0);
                let p = crate::symbols::SymParams {
                    spans_x: "3600,4200,3600".into(),
                    spans_y: "4200,4200".into(),
                    r: 380.0, h: 320.0, ext: 1200.0, ..Default::default()
                };
                let mut all_prims = Vec::new();
                if let Ok((_, pr)) = crate::symbols::generate(crate::symbols::SymbolKind::Grid, &p, origin, origin) {
                    all_prims.extend(pr);
                }
                if let Ok((_, pr)) = crate::symbols::generate(crate::symbols::SymbolKind::Elevation, &crate::symbols::SymParams { val: 3.3, h: 240.0, ..Default::default() }, (origin.0 + 6000.0, origin.1 + 3000.0), origin) {
                    all_prims.extend(pr);
                }
                if let Ok((_, pr)) = crate::symbols::generate(crate::symbols::SymbolKind::Elevation, &crate::symbols::SymParams { val: 0.0, h: 240.0, ..Default::default() }, (origin.0 + 6000.0, origin.1 + 1000.0), origin) {
                    all_prims.extend(pr);
                }
                if let Ok((_, pr)) = crate::symbols::generate(crate::symbols::SymbolKind::DrawingName, &crate::symbols::SymParams { title: "一层平面示意图".into(), scale: "1:100".into(), h: 380.0, ..Default::default() }, (origin.0 + 5400.0, origin.1 - 3200.0), origin) {
                    all_prims.extend(pr);
                }
                palpa_tx!(self, "生成轴网与建筑符号", |d| {
                    let inst = crate::symbols::emit(d, self.cad_doc.as_mut(), "轴网与符号组合", origin, &all_prims);
                    let n = inst.canvas_handles.len();
                    self.sym_instances.push(inst);
                    self.status = format!("已生成完整轴网（含数字/字母轴号圆与文字，跳 I/O/Z）、2 个标高符号和图名标注：共 {n} 个标准图元（AXIS / AXIS_LABEL / PALPA_SYM 图层，已同步写入待保存 DWG）");
                    true
                });
                // Also demonstrate renumber operation safety (no-op order stays consistent).
                self.pending_view = Some((origin.0 + 6000.0, origin.1 + 3000.0, 22000.0, 17000.0, 15));
            }
            "forward_cat" => {
                self.filter.clear();
                // Open 尺寸标注 and 工具 categories if present.
                self.open_category = self.categories.iter().position(|c| c.name == "尺寸标注");
                self.status = "左栏 ▌ 为原生/参数框接入（蓝紫亮色），↗ 为内置 CAD 等价转发（浅紫），灰色为未接入（点击查看原因）".into();
                // Demonstrate forwarding by starting QDIM on engine, then cancel so canvas is clean for screenshot.
                let _ = self.editor.cmdline("QDIM");
                self.status = format!("演示转发验证：已调用 QDIM → CADCraft running={}（截图前已取消复位）", self.editor.session.running.is_some());
                self.editor.session.cancel();
            }
            "plan_stale" => {
                self.left_tab = 1;
                self.run_plan_now();
                // Change a parameter after solving: the shown plan must be
                // flagged stale and 导出方案 DXF disabled until re-solved.
                self.plan_form.length_mm += 500.0;
            }
            "tab_switch_check" => {
                let a_uid = self.active_uid;
                let a_objs = self.objects.len();
                let a_path = self.source_path.clone();
                let b = std::path::PathBuf::from(
                    "/Users/dorian/Documents/troe_projects2/tianz/out/exp_space/space-base.dwg",
                );
                self.open_dwg_in_new_tab(&b);
                let b_uid = self.active_uid;
                let b_objs = self.objects.len();
                let b_path = self.source_path.clone();
                let open_ok =
                    b_uid != a_uid && b_path.as_deref() == Some(b.as_path()) && b_objs > 0;
                // Back to tab A: its own objects / native doc must come back.
                let ok_back = if let Some(i) =
                    self.editor.session.docs.iter().position(|d| d.uid == a_uid)
                {
                    self.editor.session.active = i;
                    self.sync_active_tab();
                    self.active_uid == a_uid
                        && self.objects.len() == a_objs
                        && self.source_path == a_path
                        && self.cad_doc.is_some()
                } else {
                    false
                };
                // Forward to tab B again: the stashed state must return.
                let ok_fwd = if let Some(i) =
                    self.editor.session.docs.iter().position(|d| d.uid == b_uid)
                {
                    self.editor.session.active = i;
                    self.sync_active_tab();
                    self.active_uid == b_uid
                        && self.objects.len() == b_objs
                        && self.source_path == b_path
                } else {
                    false
                };
                let msg = format!(
                    "TAB-SWITCH-CHECK A({a_objs} objects) B({b_objs} objects) open_ok={open_ok} back_ok={ok_back} fwd_ok={ok_fwd} -> {}",
                    if open_ok && ok_back && ok_fwd { "PASS" } else { "FAIL" }
                );
                eprintln!("{msg}");
                self.status = msg.clone();
                self.push_history(msg);
            }
            "undo_check" => {
                // P0-C: dialog-apply edit on a wall, then Undo, then Redo; the
                // native state (objects + cad_doc) must follow each step.
                let Some(i) = self
                    .objects
                    .iter()
                    .position(|o| o.class == "TCH_WALL" && o.wall.is_some())
                else {
                    eprintln!("UNDO-CHECK FAIL: startup drawing has no wall");
                    return;
                };
                let sel = Some(i);
                let before_fields = serde_json::to_value(&self.objects[i].fields).unwrap();
                let before_doc = self.cad_doc.clone();
                let mut p = tianz_ui::WallParams::from_selection(Some(&self.objects[i]));
                p.left = 260.0;
                p.right = 260.0;
                p.height = 3600.0;
                let pre = self.capture_native_snap();
                let applied = tianz_ui::apply_dialog(&tianz_ui::ActiveDialog::Wall(p), &mut self.objects[i]).is_ok();
                if applied {
                    self.status = "墙体参数已应用（undo_check）".into();
                    self.after_object_edited_with_pre(sel, Some(pre));
                }
                let after_fields = serde_json::to_value(&self.objects[i].fields).unwrap();
                let after_doc = self.cad_doc.clone();
                let changed = applied && before_fields != after_fields;
                // Undo: drawing + objects + cad_doc go back to the pre-edit state.
                let undo = self.editor.session.undo().ok().flatten();
                self.sync_undo_state();
                let undo_ok = undo.is_some()
                    && serde_json::to_value(&self.objects[i].fields).unwrap() == before_fields
                    && self.cad_doc == before_doc;
                // Disk check (T3): saving the undone document and decoding the
                // DWG again must give the original wall faces, not 260/3600.
                let mut disk_undo_ok = false;
                if undo_ok {
                    let tmp = std::env::temp_dir()
                        .join(format!("palpa_undo_check_{}.dwg", std::process::id()));
                    let _ = std::fs::remove_file(&tmp);
                    if let Some(doc) = self.cad_doc.as_ref() {
                        if live::save_native_dwg_to(doc, None, &tmp, &[]).is_ok() {
                            if let Ok(list) = tianz::load(&tmp) {
                                let h = self.objects[i].handle.clone();
                                let w0 = self.objects[i].wall.as_ref().map(|w| w.faces);
                                disk_undo_ok = list
                                    .iter()
                                    .any(|o| o.handle == h && o.wall.as_ref().map(|w| w.faces) == w0);
                            }
                            let _ = std::fs::remove_file(&tmp);
                        }
                    }
                }
                // Redo: everything back to the post-edit state.
                let redo = self.editor.session.redo().ok().flatten();
                self.sync_undo_state();
                let redo_ok = redo.is_some()
                    && serde_json::to_value(&self.objects[i].fields).unwrap() == after_fields
                    && self.cad_doc == after_doc;
                let msg = format!(
                    "UNDO-CHECK applied={applied} changed={changed} undo_ok={undo_ok} disk_undo_ok={disk_undo_ok} redo_ok={redo_ok} -> {}",
                    if applied && changed && undo_ok && disk_undo_ok && redo_ok { "PASS" } else { "FAIL" }
                );
                eprintln!("{msg}");
                self.status = msg.clone();
                self.push_history(msg);
            }
            "close_cancel_check" | "close_discard_check" => {
                // GUI-UX-ROUND3 §8: automated verification of the Cancel and
                // Discard branches of our own close-prompt takeover.
                let discard = kind == "close_discard_check";
                let Some(i) = self.objects.iter().position(|o| o.class == "TCH_WALL" && o.wall.is_some()) else {
                    eprintln!("CLOSE-{}-CHECK FAIL: no wall", if discard { "DISCARD" } else { "CANCEL" });
                    return;
                };
                let mut p = tianz_ui::WallParams::from_selection(Some(&self.objects[i]));
                p.left = 280.0;
                p.right = 280.0;
                p.height = 3300.0;
                let pre = self.capture_native_snap();
                let applied = tianz_ui::apply_dialog(&tianz_ui::ActiveDialog::Wall(p), &mut self.objects[i]).is_ok();
                if applied {
                    self.after_object_edited_with_pre(Some(i), Some(pre));
                }
                let active = self.editor.session.active;
                let dirty = self.editor.session.docs.get(active).is_some_and(|d| d.is_dirty());
                let title = self.editor.session.docs.get(active).map(|d| d.title.clone()).unwrap_or_default();
                self.editor.request_close(Some(active));
                let prompt = self.editor.close_prompt().map(str::to_string);
                self.take_close_prompt();
                let pending_ok = self.pending_close.is_some() && self.editor.closing.is_none();
                self.handle_close_action(if discard { CloseAction::Discard } else { CloseAction::Cancel });
                let docs_after = self.editor.session.docs.len();
                let ok = applied
                    && dirty
                    && prompt.as_deref() == Some(title.as_str())
                    && pending_ok
                    && self.pending_close.is_none()
                    && self.editor.closing.is_none()
                    && if discard { docs_after == 0 } else { docs_after == 1 };
                let tag = if discard { "CLOSE-DISCARD-CHECK" } else { "CLOSE-CANCEL-CHECK" };
                let msg = format!(
                    "{tag} dirty={dirty} pending_ok={pending_ok} docs_after={docs_after} -> {}",
                    if ok { "PASS" } else { "FAIL" }
                );
                eprintln!("{msg}");
                self.status = msg.clone();
                self.push_history(msg);
            }
            "close_check" => {
                // Close-prompt takeover: dirty the tab with a real Palpa edit,
                // request close, take the engine prompt, save a DWG copy to a
                // temp path; the tab must close and the copy must decode with
                // the edited wall faces.
                let Some(i) = self
                    .objects
                    .iter()
                    .position(|o| o.class == "TCH_WALL" && o.wall.is_some())
                else {
                    eprintln!("CLOSE-CHECK FAIL: startup drawing has no wall");
                    return;
                };
                let sel = Some(i);
                let wall_handle = self.objects[i].handle.clone();
                let mut p = tianz_ui::WallParams::from_selection(Some(&self.objects[i]));
                p.left = 280.0;
                p.right = 280.0;
                p.height = 3300.0;
                let pre = self.capture_native_snap();
                let applied = tianz_ui::apply_dialog(&tianz_ui::ActiveDialog::Wall(p), &mut self.objects[i]).is_ok();
                if applied {
                    self.after_object_edited_with_pre(sel, Some(pre));
                }
                let want_h = self.objects[i].wall.as_ref().map(|w| w.height).unwrap_or(0.0);
                let active = self.editor.session.active;
                let dirty = self.editor.session.docs.get(active).is_some_and(|d| d.is_dirty());
                let title = self.editor.session.docs.get(active).map(|d| d.title.clone()).unwrap_or_default();
                self.editor.request_close(Some(active));
                let prompt = self.editor.close_prompt().map(str::to_string);
                self.take_close_prompt();
                let pending_ok = self.pending_close.is_some() && self.editor.closing.is_none();
                let Some(pc) = self.pending_close.take() else {
                    eprintln!("CLOSE-CHECK FAIL: engine prompt was not taken over (prompt={prompt:?})");
                    return;
                };
                let tmp = std::env::temp_dir().join(format!("palpa_close_check_{}.dwg", std::process::id()));
                let _ = std::fs::remove_file(&tmp);
                let _ = std::fs::remove_file(tmp.with_extension("changes.json"));
                self.close_with_save_to(pc, tmp.clone());
                let saved_ok = tmp.exists();
                // The edited wall height (3300 mm, 0x3d) must decode back from the
                // saved copy under the same handle; the original was 3000.
                let reloaded_faces = tianz::load(&tmp)
                    .map(|l| {
                        l.iter().any(|o| {
                            o.handle == wall_handle
                                && o.class == "TCH_WALL"
                                && o.wall
                                    .as_ref()
                                    .is_some_and(|w| (w.height - want_h).abs() < 0.6 && want_h > 3001.0)
                        })
                    })
                    .unwrap_or(false);
                let docs_after = self.editor.session.docs.len();
                let _ = std::fs::remove_file(&tmp);
                let _ = std::fs::remove_file(tmp.with_extension("changes.json"));
                let ok = applied
                    && dirty
                    && prompt.as_deref() == Some(title.as_str())
                    && pending_ok
                    && saved_ok
                    && reloaded_faces
                    && docs_after == 0;
                let msg = format!(
                    "CLOSE-CHECK applied={applied} dirty={dirty} prompt_ok={} pending_ok={pending_ok} saved_ok={saved_ok} reloaded_faces={reloaded_faces} docs_after={docs_after} -> {}",
                    prompt.as_deref() == Some(title.as_str()),
                    if ok { "PASS" } else { "FAIL" }
                );
                eprintln!("{msg}");
                self.status = msg.clone();
                self.push_history(msg);
            }
            _ => {}
        }
    }

    // ── Room tools (TCH_SPACE native rooms) ────────────────────────────────

    fn room_list_rows(&self) -> Vec<(usize, String, String, f64, usize, Option<(f64, f64)>)> {
        let mut rows = Vec::new();
        for (i, o) in self.objects.iter().enumerate() {
            if o.class != "TCH_SPACE" {
                continue;
            }
            if let Some(a) = tianz_ui_room_area(o) {
                let no = tianz_ui::json_text_of(o.fields.get("s150")).unwrap_or_else(|| "—".into());
                let nm = tianz_ui::json_text_of(o.fields.get("s158")).unwrap_or_else(|| "未命名".into());
                let nv = tianz::space_polygon_of(&o.fields).len();
                rows.push((i, no, nm, a, nv, o.anchor));
            }
        }
        rows
    }

    fn generate_room_outlines(&mut self) {
        let sel_is_room = self.selected.filter(|i| self.objects.get(*i).is_some_and(|o| o.class == "TCH_SPACE"));
        let mut segs: Vec<([f64; 2], [f64; 2])> = Vec::new();
        let mut n_rooms = 0usize;
        for (i, o) in self.objects.iter().enumerate() {
            if o.class != "TCH_SPACE" {
                continue;
            }
            if let Some(si) = sel_is_room {
                if i != si {
                    continue;
                }
            }
            let pts = tianz::space_polygon_of(&o.fields);
            if pts.len() < 3 {
                continue;
            }
            n_rooms += 1;
            for k in 0..pts.len() {
                let a = pts[k];
                let b = pts[(k + 1) % pts.len()];
                if (a.0 - b.0).hypot(a.1 - b.1) > 1e-6 {
                    segs.push(([a.0, a.1], [b.0, b.1]));
                }
            }
        }
        if segs.is_empty() {
            self.status = "房间轮廓：当前图未检出可闭合的原生 TCH_SPACE 房间边界（t1-src.dwg 无房间对象；space-base.dwg 有 14 个原生房间）".into();
            self.push_history(self.status.clone());
            return;
        }
        let n_seg = segs.len();
        palpa_tx!(self, "生成房间轮廓", |d| {
            d.ensure_layer("ROOM_POLY");
            for (a, b) in &segs {
                let kind = palpa_cad::doc::EntityKind::Line(palpa_cad::doc::Line {
                    a: palpa_cad::geom::Vec3::new(a[0], a[1], 0.0),
                    b: palpa_cad::geom::Vec3::new(b[0], b[1], 0.0),
                });
                let _ = palpa_cad::add_model_entity(d, "ROOM_POLY", kind);
            }
            true
        });
        if let Some(doc) = self.cad_doc.as_mut() {
            palpa_dwg::writeback::add_lines(doc, "ROOM_POLY", &segs);
        }
        self.status = format!("已生成 {} 个原生房间的 {} 段边界线到图层 ROOM_POLY（画布已显示并写入待保存 DWG）", n_rooms, n_seg);
        self.push_history(self.status.clone());
    }

    fn accumulate_selected_room(&mut self) {
        let Some(sel) = self.selected else { return };
        let Some(o) = self.objects.get(sel) else { return };
        let Some(area) = tianz_ui_room_area(o) else {
            if self.room_accum.is_some() {
                self.status = "面积累加中：请点击原生房间对象（TCH_SPACE，可在右侧列表筛选 `TCH_SPACE` 点选）".into();
            }
            return;
        };
        let Some(list) = self.room_accum.as_mut() else { return };
        if !list.iter().any(|(i, _, _)| *i == sel) {
            let nm = tianz_ui::json_text_of(o.fields.get("s158")).unwrap_or_else(|| "未命名".into());
            list.push((sel, area, nm));
        }
        let count = list.len();
        let sum: f64 = list.iter().map(|(_, a, _)| *a).sum();
        self.status = format!("面积累加中：已计 {} 间，累计面积 {:.2} m²（继续点选其它房间；Esc 或再次点击「面积累加」结束）", count, sum);
    }

    fn finish_room_accum(&mut self) {
        if let Some(list) = self.room_accum.take() {
            let sum: f64 = list.iter().map(|(_, a, _)| *a).sum();
            let names: Vec<&str> = list.iter().take(8).map(|(_, _, n)| n.as_str()).collect();
            self.status = format!(
                "面积累加结果：共 {} 间，合计 {:.2} m²（{}）",
                list.len(),
                sum,
                names.join("、")
            );
            self.push_history(self.status.clone());
        }
    }

    // ── Axis label & view tools ──────────────────────────────────────────

    fn toggle_axis_label_layer(&mut self) {
        let cur_on = self
            .editor
            .session
            .doc()
            .ok()
            .and_then(|d| d.layer(crate::symbols::LAYER_AXIS_LABEL))
            .map(|l| l.on);
        let Some(cur_on) = cur_on else {
            self.status = "当前画布还没有 AXIS_LABEL 图层（先用「绘制轴网 TRectAxis」或「单轴绘制 TSingleAxis」生成带轴号的轴网）".into();
            return;
        };
        let new_on = !cur_on;
        palpa_tx!(self, "轴号显隐", |d| {
            if let Some(l) = d.layer_mut(crate::symbols::LAYER_AXIS_LABEL) {
                l.on = new_on;
            }
            true
        });
        if let Some(doc) = self.cad_doc.as_mut() {
            if let Some(l) = doc.layers.get_mut(crate::symbols::LAYER_AXIS_LABEL) {
                l.flags.off = !new_on;
            }
        }
        self.status = format!("轴号显隐：AXIS_LABEL 图层已{}", if new_on { "显示（打开）" } else { "隐藏（关闭）" });
        self.push_history(self.status.clone());
    }

    fn delete_axis_labels(&mut self) {
        let handles: Vec<u64> = self
            .editor
            .session
            .doc()
            .ok()
            .and_then(|d| d.space(&palpa_cad::doc::Space::Model).map(|st| st.iter()
                .filter(|e| e.common.layer.eq_ignore_ascii_case(crate::symbols::LAYER_AXIS_LABEL))
                .map(|e| e.handle.0)
                .collect::<Vec<u64>>()))
            .unwrap_or_default();
        let n_canvas = handles.len();
        palpa_tx!(self, "删除轴号", |d| {
            for h in &handles {
                d.remove_entity(palpa_cad::doc::Handle(*h));
            }
            true
        });
        let mut n_native = 0usize;
        if let Some(doc) = self.cad_doc.as_mut() {
            let nh: Vec<u64> = doc.entities().filter_map(|e| {
                if e.common().layer.eq_ignore_ascii_case(crate::symbols::LAYER_AXIS_LABEL) {
                    Some(e.common().handle.value())
                } else { None }
            }).collect();
            n_native = nh.len();
            palpa_dwg::writeback::remove_entities(doc, &nh);
        }
        self.status = format!("删除轴号：已删除画布 {} 个、待保存 DWG {} 个轴号图元（图层 {}；可 Ctrl+Z 撤销画布删除）", n_canvas, n_native, crate::symbols::LAYER_AXIS_LABEL);
        self.push_history(self.status.clone());
    }

    fn renumber_axis_labels(&mut self) {
        let mut items: Vec<(u64, f64, f64, String)> = Vec::new();
        if let Ok(d) = self.editor.session.doc() {
            if let Some(st) = d.space(&palpa_cad::doc::Space::Model) {
                for e in st.iter() {
                    if !e.common.layer.eq_ignore_ascii_case(crate::symbols::LAYER_AXIS_LABEL) {
                        continue;
                    }
                    if let palpa_cad::doc::EntityKind::Text(t) = &e.kind {
                        items.push((e.handle.0, t.insert.x, t.insert.y, t.value.clone()));
                    }
                }
            }
        }
        if items.is_empty() {
            self.status = "重排轴号：未找到 AXIS_LABEL 图层上的轴号文字（先用「绘制轴网」生成轴号）".into();
            return;
        }
        let mut num_idx: Vec<usize> = items.iter().enumerate()
            .filter(|(_, it)| it.3.trim().chars().next().is_some_and(|c| c.is_ascii_digit()))
            .map(|(i, _)| i).collect();
        let mut alpha_idx: Vec<usize> = items.iter().enumerate()
            .filter(|(_, it)| !it.3.trim().chars().next().is_some_and(|c| c.is_ascii_digit()))
            .map(|(i, _)| i).collect();
        num_idx.sort_by(|&a, &b| items[a].1.partial_cmp(&items[b].1).unwrap_or(std::cmp::Ordering::Equal));
        alpha_idx.sort_by(|&a, &b| items[a].2.partial_cmp(&items[b].2).unwrap_or(std::cmp::Ordering::Equal));

        let mut updates: Vec<(u64, f64, f64, String)> = Vec::new();
        let start_n: i64 = num_idx.first().and_then(|&i| items[i].3.trim().parse::<i64>().ok()).unwrap_or(1);
        for (k, &i) in num_idx.iter().enumerate() {
            updates.push((items[i].0, items[i].1, items[i].2, (start_n + k as i64).to_string()));
        }
        for (k, s) in crate::symbols::alpha_labels("A", alpha_idx.len()).into_iter().enumerate() {
            let i = alpha_idx[k];
            updates.push((items[i].0, items[i].1, items[i].2, s));
        }

        let u_for_canvas = updates.clone();
        palpa_tx!(self, "重排轴号", |d| {
            if let Some(st) = d.space_mut(&palpa_cad::doc::Space::Model) {
                for (h, _, _, txt) in &u_for_canvas {
                    st.modify(palpa_cad::doc::Handle(*h), |ent| {
                        if let palpa_cad::doc::EntityKind::Text(t) = &mut ent.kind {
                            t.value = txt.clone();
                        }
                    });
                }
            }
            true
        });
        let mut n_nat = 0usize;
        if let Some(doc) = self.cad_doc.as_mut() {
            for (_, x, y, txt) in &updates {
                n_nat += palpa_dwg::writeback::update_texts_near(doc, *x, *y, txt, 2.0);
            }
        }
        self.status = format!("重排轴号：数字轴号 {} 个（按 X 从左往右）、字母轴号 {} 个（按 Y 从下往上，跳 I/O/Z），画布与待保存 DWG 文字均已更新（DWG 命中 {} 处）", num_idx.len(), alpha_idx.len(), n_nat);
        self.push_history(self.status.clone());
    }

    fn set_mono_view(&mut self, mono: bool) {
        use palpa_cad::doc::color::{Color, Rgb};
        if mono {
            if self.mono_backup.is_some() {
                self.status = "图变单色已处于开启状态（点击「颜色恢复 TResColor」退出单色）".into();
                return;
            }
            let mut backup = Vec::new();
            palpa_tx!(self, "图变单色", |d| {
                for l in &mut d.layers {
                    backup.push((l.name.clone(), l.color));
                    l.color = Color::True(Rgb(0xD8, 0xE2, 0xF0));
                }
                !backup.is_empty()
            });
            self.mono_backup = Some(backup);
            self.status = "图变单色已开启：画布图层颜色切换为单色预览（仅显示层，不改 DWG 原生颜色与 TCH 数据；点「颜色恢复 TResColor」还原）".into();
        } else {
            let Some(backup) = self.mono_backup.take() else {
                self.status = "颜色恢复：当前未开启图变单色（图层保持原色）".into();
                return;
            };
            palpa_tx!(self, "颜色恢复", |d| {
                for (name, col) in &backup {
                    if let Some(l) = d.layer_mut(name) {
                        l.color = *col;
                    }
                }
                true
            });
            self.status = format!("颜色恢复：已还原 {} 个图层的原显示颜色", backup.len());
        }
        self.push_history(self.status.clone());
    }

    fn align_symbol_instances(&mut self, only_elev: bool) {
        let indices: Vec<usize> = self.sym_instances.iter().enumerate()
            .filter(|(_, s)| if only_elev { s.kind == "标高标注" } else { true })
            .map(|(i, _)| i).collect();
        if indices.len() < 2 {
            self.status = format!("{}{}对齐需要本次会话已放置至少 2 个目标符号（先连续放置几个再执行）", if only_elev { "标高" } else { "符号" }, if only_elev { "水平" } else { "水平" });
            return;
        }
        let base_y = self.sym_instances[indices[0]].anchor.1;
        let mut moved = 0usize;
        palpa_tx!(self, "符号对齐", |d| {
            for &i in &indices {
                let dy = base_y - self.sym_instances[i].anchor.1;
                if dy.abs() < 1e-6 {
                    continue;
                }
                live::transform_drawing_entities(d, &self.sym_instances[i].canvas_handles, &|x, y| Some((x, y + dy)));
                moved += 1;
            }
            true
        });
        if let Some(doc) = self.cad_doc.as_mut() {
            for &i in &indices {
                let dy = base_y - self.sym_instances[i].anchor.1;
                if dy.abs() < 1e-6 {
                    continue;
                }
                palpa_dwg::writeback::transform_native_geometry(doc, &self.sym_instances[i].native_handles, &|x, y| Some((x, y + dy)));
            }
        }
        for &i in indices.iter() {
            self.sym_instances[i].anchor.1 = base_y;
        }
        self.status = format!("已把 {} 个{}符号水平对齐到 Y = {:.0}（线段、圆、文字整体同步移动）", moved, if only_elev { "标高" } else { "" }, base_y);
        self.push_history(self.status.clone());
    }

    // ── Symbol tools & dialog ────────────────────────────────────────────

    fn handle_symbol_tool(&mut self, st: tianz_ui::SymTool) {
        match st {
            tianz_ui::SymTool::ElevValueEdit => {
                self.sym_dlg = Some((st, crate::symbols::SymParams { val: 0.3, ..Default::default() }));
                self.status = "标高改值：在参数框输入新标高（单位 m），点「确认修改标高文字」".into();
            }
            tianz_ui::SymTool::Place(kind) => {
                if kind.wants_param_dialog() {
                    self.sym_dlg = Some((st, crate::symbols::SymParams::default()));
                    self.status = format!("{}：参数确认后点「在画布放置」（{}点取点）", kind.title(), kind.clicks());
                } else {
                    let p = crate::symbols::SymParams::default();
                    self.place_job = Some(PlaceJob::Symbol(crate::symbols::SymPlace::new(kind, p)));
                    self.dialog = None;
                    self.status = format!("进入{}画布取点：{}", kind.title(), self.place_job.as_ref().map(|j| j.prompt_text()).unwrap_or_default());
                }
            }
        }
    }

    fn sym_dialog_window(&mut self, ctx: &egui::Context) {
        let Some((st, mut p)) = self.sym_dlg.clone() else { return };
        let mut open = true;
        let mut close_requested = false;
        let mut do_place = false;
        let mut do_edit_elev = false;
        egui::Window::new(match st {
            tianz_ui::SymTool::ElevValueEdit => "标高改值（参数）".to_string(),
            tianz_ui::SymTool::Place(kind) => format!("{}（参数）", kind.title()),
        })
            .open(&mut open)
            .default_pos([260.0, 100.0])
            .default_width(380.0)
            .show(ctx, |ui| {
                tianz_ui::apply_theme(ui);
                match st {
                    tianz_ui::SymTool::ElevValueEdit => {
                        ui.label("把已放置标高符号的文字改为新的标高数值（米，保留三位小数）：");
                        row_drag(ui, "新标高 (m)", &mut p.val, 0.05, -1000.0..=1000.0);
                        ui.label(egui::RichText::new("优先改选中构件所属的标高实例；未选中时改最近放置的标高符号").small().color(TEXT_WEAK));
                    }
                    tianz_ui::SymTool::Place(kind) => match kind {
                        crate::symbols::SymbolKind::Grid => {
                            ui.label("支持逗号分隔与 3*3600 倍数写法（单位 mm）：");
                            ui.horizontal(|ui| { ui.label("开间间距"); ui.text_edit_singleline(&mut p.spans_x); });
                            ui.horizontal(|ui| { ui.label("进深间距"); ui.text_edit_singleline(&mut p.spans_y); });
                            row_drag(ui, "轴线出头 mm", &mut p.ext, 50.0, 0.0..=5000.0);
                            row_drag(ui, "轴号圆半径 mm", &mut p.r, 20.0, 100.0..=2000.0);
                            row_drag(ui, "轴号字高 mm", &mut p.h, 20.0, 100.0..=1000.0);
                            ui.horizontal(|ui| {
                                ui.label("起始轴号 X/Y");
                                ui.add(egui::TextEdit::singleline(&mut p.x_start).desired_width(48.0));
                                ui.add(egui::TextEdit::singleline(&mut p.y_start).desired_width(48.0));
                            });
                        }
                        crate::symbols::SymbolKind::DrawingName => {
                            ui.horizontal(|ui| { ui.label("图名"); ui.text_edit_singleline(&mut p.title); });
                            ui.horizontal(|ui| { ui.label("比例"); ui.text_edit_singleline(&mut p.scale); });
                            row_drag(ui, "字高 mm", &mut p.h, 50.0, 150.0..=2000.0);
                        }
                        crate::symbols::SymbolKind::Elevation => {
                            row_drag(ui, "标高值 (m)", &mut p.val, 0.05, -1000.0..=1000.0);
                            row_drag(ui, "符号半宽 mm", &mut p.h, 10.0, 100.0..=800.0);
                        }
                        crate::symbols::SymbolKind::NorthThumb => {
                            row_drag(ui, "圆半径 mm", &mut p.r, 50.0, 300.0..=8000.0);
                            row_drag(ui, "转角 (°)", &mut p.rot_deg, 5.0, -360.0..=360.0);
                            row_drag(ui, "N 字高 mm", &mut p.h, 20.0, 100.0..=1500.0);
                        }
                        crate::symbols::SymbolKind::SingleAxis => {
                            ui.horizontal(|ui| { ui.label("轴号"); ui.text_edit_singleline(&mut p.code); });
                            row_drag(ui, "圆半径 mm", &mut p.r, 20.0, 100.0..=2000.0);
                            row_drag(ui, "出头 mm", &mut p.ext, 50.0, 200.0..=4000.0);
                        }
                        crate::symbols::SymbolKind::Section => {
                            ui.horizontal(|ui| { ui.label("剖切编号"); ui.text_edit_singleline(&mut p.code); });
                            row_drag(ui, "字高 mm", &mut p.h, 20.0, 100.0..=1200.0);
                        }
                        crate::symbols::SymbolKind::IndexPointer => {
                            ui.horizontal(|ui| {
                                ui.label("详图号 / 页码");
                                ui.add(egui::TextEdit::singleline(&mut p.code).desired_width(48.0));
                                ui.add(egui::TextEdit::singleline(&mut p.sub_code).desired_width(48.0));
                            });
                            row_drag(ui, "圆半径 mm", &mut p.r, 20.0, 200.0..=3000.0);
                        }
                        crate::symbols::SymbolKind::Insight => {
                            ui.horizontal(|ui| { ui.label("编号"); ui.text_edit_singleline(&mut p.code); });
                            row_drag(ui, "圆半径 mm", &mut p.r, 20.0, 200.0..=3000.0);
                        }
                        crate::symbols::SymbolKind::Symmetry | crate::symbols::SymbolKind::Rupture => {
                            ui.label("两点取点生成标准建筑几何。");
                        }
                    },
                }
                ui.separator();
                ui.horizontal(|ui| {
                    match st {
                        tianz_ui::SymTool::ElevValueEdit => {
                            if tianz_ui::primary_button(ui, "确认修改标高文字", true) {
                                do_edit_elev = true;
                            }
                        }
                        tianz_ui::SymTool::Place(kind) => {
                            let hint = format!("在画布放置（{}点取点）", kind.clicks());
                            if tianz_ui::primary_button(ui, &hint, true) {
                                do_place = true;
                            }
                        }
                    }
                    if ui.button("取消").clicked() {
                        close_requested = true;
                    }
                });
            });
        if close_requested {
            open = false;
        }
        if do_place {
            if let tianz_ui::SymTool::Place(kind) = st {
                self.place_job = Some(PlaceJob::Symbol(crate::symbols::SymPlace::new(kind, p)));
                self.status = self.place_job.as_ref().map(|j| j.prompt_text()).unwrap_or_default();
                self.push_history(format!("进入符号放置：{}", kind.title()));
            }
            self.sym_dlg = None;
            return;
        }
        if do_edit_elev {
            self.apply_elev_value_change(p.val);
            self.sym_dlg = None;
            return;
        }
        if open {
            self.sym_dlg = Some((st, p));
        } else {
            self.sym_dlg = None;
        }
    }

    fn apply_elev_value_change(&mut self, val_m: f64) {
        if !val_m.is_finite() {
            self.status = "标高值无效".into();
            return;
        }
        let new_txt = if val_m.abs() < 1e-9 { "0.000".to_string() } else { format!("{val_m:.3}") };
        // Prefer the label text handle of a tracked elevation instance.
        let target_idx = self.sym_instances.iter().rposition(|s| s.kind == "标高标注" && s.label_ch.is_some());
        let Some(idx) = target_idx else {
            self.status = "标高改值：本次会话尚未放置标高符号（先用「标高标注 TMElev」放置标高后再改值）".into();
            self.push_history(self.status.clone());
            return;
        };
        let (ch, nh) = {
            let inst = &self.sym_instances[idx];
            (inst.label_ch.unwrap(), inst.label_nh)
        };
        palpa_tx!(self, "标高改值", |d| {
            if let Some(st) = d.space_mut(&palpa_cad::doc::Space::Model) {
                st.modify(palpa_cad::doc::Handle(ch), |ent| {
                    if let palpa_cad::doc::EntityKind::Text(t) = &mut ent.kind {
                        t.value = new_txt.clone();
                    }
                });
            }
            true
        });
        let mut n_nat = 0;
        if let Some(doc) = self.cad_doc.as_mut() {
            if let Some(nh) = nh {
                if palpa_dwg::writeback::set_text_value_by_handle(doc, nh, &new_txt) {
                    n_nat = 1;
                }
            }
            if n_nat == 0 {
                // Position fallback.
                if let Ok(d) = self.editor.session.doc() {
                    if let Some(st) = d.space(&palpa_cad::doc::Space::Model) {
                        if let Some(e) = st.get(palpa_cad::doc::Handle(ch)) {
                            if let palpa_cad::doc::EntityKind::Text(t) = &e.kind {
                                n_nat = palpa_dwg::writeback::update_texts_near(doc, t.insert.x, t.insert.y, &new_txt, 2.0);
                            }
                        }
                    }
                }
            }
        }
        self.sym_instances[idx].text_value = new_txt.clone();
        self.status = format!("标高改值成功：标高文字已改为 {new_txt}（画布已更新{}）", if n_nat > 0 { "，待保存 DWG 同步更新" } else { "，原图非 DWG 来源未写原生文档" });
        self.push_history(self.status.clone());
    }

    // ── Room summary window ──────────────────────────────────────────────

    fn room_window(&mut self, ctx: &egui::Context) {
        if !self.room_win {
            return;
        }
        let rows = self.room_list_rows();
        let total: f64 = rows.iter().map(|r| r.3).sum();
        let mut open = self.room_win;
        let mut locate: Option<(usize, f64, f64)> = None;
        egui::Window::new(format!("原生房间面积表（TCH_SPACE · {} 间）", rows.len()))
            .open(&mut open)
            .default_pos([300.0, 120.0])
            .default_size([640.0, 460.0])
            .show(ctx, |ui| {
                tianz_ui::apply_theme(ui);
                if rows.is_empty() {
                    ui.label("当前 DWG 未检出可解码的原生 TCH_SPACE 房间对象。");
                    ui.label(egui::RichText::new("说明：默认样图 t1-src.dwg 的房间标注是 TCH_TEXT 文字对象而非 TCH_SPACE 房间对象；带 14 个原生房间的样图是 out/exp_space/space-base.dwg。").small().color(TEXT_WEAK));
                    if ui.button("打开含 14 个原生房间的样图 space-base.dwg（开发机路径）").clicked() {
                        let cand = tianz::default_sample_dwg()
                            .and_then(|pb| pb.parent().map(|dir| dir.join("space-base.dwg")))
                            .filter(|p| p.exists())
                            .or_else(|| {
                                let p = std::path::PathBuf::from("/Users/dorian/Documents/troe_projects2/tianz/out/exp_space/space-base.dwg");
                                if p.exists() { Some(p) } else { None }
                            });
                        if let Some(p) = cand {
                            self.open_dwg_in_new_tab(&p);
                        } else {
                            self.status = "未找到 space-base.dwg 路径".into();
                        }
                    }
                    return;
                }
                ui.label(format!("合计净面积（按原生边界多边形 Shoelace 实算）：{:.2} m²", total));
                ui.separator();
                egui::ScrollArea::vertical().show(ui, |ui| {
                    egui::Grid::new("room_area_table").striped(true).num_columns(5).show(ui, |ui| {
                        ui.strong("房间编号"); ui.strong("房间名称"); ui.strong("面积 (m²)"); ui.strong("顶点"); ui.strong("操作"); ui.end_row();
                        for (i, no, nm, area, nv, anc) in &rows {
                            ui.label(no);
                            ui.label(nm);
                            ui.label(format!("{:.2}", area));
                            ui.label(nv.to_string());
                            if ui.small_button("定位选中").clicked() {
                                locate = Some((*i, anc.map(|a| a.0).unwrap_or(0.0), anc.map(|a| a.1).unwrap_or(0.0)));
                            }
                            ui.end_row();
                        }
                    });
                });
            });
        if let Some((idx, x, y)) = locate {
            self.selected = Some(idx);
            self.zoom_to(x, y);
            self.accumulate_selected_room();
        }
        self.room_win = open;
    }

    fn open_dwg_in_new_tab(&mut self, path: &std::path::Path) {
        match open_any(path) {
            Ok((drawing, cad)) => {
                let title = path
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "DWG".into());
                let kind = if cad.is_some() {
                    DocKind::SourceDwg
                } else {
                    DocKind::Canvas
                };
                let mut objects = tianz::load(path).unwrap_or_default();
                for o in &mut objects {
                    if let Some(w) = &o.wall {
                        o.edit.measured_faces =
                            live::measure_wall_faces(&drawing, (w.start[0], w.start[1]), (w.end[0], w.end[1]));
                    }
                }
                // Park the state of the tab we leave before attaching the new one.
                let prev = self.take_doc_fields();
                self.doc_stash.insert(self.active_uid, prev);
                self.leave_tab_transient();
                let idx = self.editor.session.open_drawing(drawing, &title, None);
                self.editor.session.active = idx;
                let uid = self.editor.session.docs[idx].uid;
                self.empty_doc_fields(kind);
                self.objects = objects;
                self.cad_doc = cad;
                self.source_path = Some(path.to_path_buf());
                self.active_uid = uid;
                self.status = format!("已在新页签打开 {}（{} 个 TCH 对象）", title, self.objects.len());
            }
            Err(e) => {
                self.status = format!("打开 {} 失败：{e}", path.display());
            }
        }
    }

    // ── Multi-document tab state (P0-B) ─────────────────────────────────────

    fn take_doc_fields(&mut self) -> DocStash {
        DocStash {
            kind: self.active_kind,
            objects: std::mem::take(&mut self.objects),
            cad_doc: self.cad_doc.take(),
            source_path: self.source_path.take(),
            change_log: std::mem::take(&mut self.change_log),
            native_patch_count: std::mem::replace(&mut self.native_patch_count, 0),
            selected: self.selected.take(),
            sym_instances: std::mem::take(&mut self.sym_instances),
            room_accum: self.room_accum.take(),
            mono_backup: self.mono_backup.take(),
            native_qe: std::mem::take(&mut self.native_qe),
            undo_native: std::mem::take(&mut self.undo_native),
            redo_native: std::mem::take(&mut self.redo_native),
            scene_review: std::mem::take(&mut self.scene_review),
        }
    }

    fn put_doc_fields(&mut self, s: DocStash) {
        self.active_kind = s.kind;
        self.objects = s.objects;
        self.cad_doc = s.cad_doc;
        self.source_path = s.source_path;
        self.change_log = s.change_log;
        self.native_patch_count = s.native_patch_count;
        self.selected = s.selected;
        self.sym_instances = s.sym_instances;
        self.room_accum = s.room_accum;
        self.mono_backup = s.mono_backup;
        self.native_qe = s.native_qe;
        self.undo_native = s.undo_native;
        self.redo_native = s.redo_native;
        self.scene_review = s.scene_review;
    }

    fn empty_doc_fields(&mut self, kind: DocKind) {
        self.active_kind = kind;
        self.objects.clear();
        self.cad_doc = None;
        self.source_path = None;
        self.change_log.clear();
        self.native_patch_count = 0;
        self.selected = None;
        self.sym_instances.clear();
        self.room_accum = None;
        self.mono_backup = None;
        self.native_qe = NativeQeState::default();
        self.undo_native.clear();
        self.redo_native.clear();
        self.scene_review = SceneReviewState::default();
    }

    // ── Undo/redo journalling of the native state (P0-C) ───────────────────

    fn capture_native_snap(&self) -> NativeSnap {
        NativeSnap {
            objects: self.objects.clone(),
            cad_doc: self.cad_doc.clone(),
            change_log: self.change_log.clone(),
            native_patch_count: self.native_patch_count,
            sym_instances: self.sym_instances.clone(),
        }
    }

    fn restore_native_snap(&mut self, s: NativeSnap) {
        self.objects = s.objects;
        self.cad_doc = s.cad_doc;
        self.change_log = s.change_log;
        self.native_patch_count = s.native_patch_count;
        self.sym_instances = s.sym_instances;
        if self.selected.is_some_and(|i| i >= self.objects.len()) {
            self.selected = None;
        }
        // Any dialog / pending confirmation pointed at the old objects.
        self.confirm_delete = None;
        self.dialog = None;
        self.dialog_rect = None;
    }

    fn undo_stack_len(&self) -> usize {
        self.editor.session.state().map(|st| st.undo.len()).unwrap_or(0)
    }

    /// Keep the native journal aligned with the active tab's CADCraft undo and
    /// redo stacks:
    /// - undo (undo shrinks, redo grows): restore the native snapshot of every
    ///   undone step, parking the state we leave on the redo journal;
    /// - redo (redo shrinks, undo grows): re-apply those snapshots;
    /// - cleared stacks / undo marks: forget journal entries without restoring;
    /// - engine-pushed entries (CADCraft's own commands) keep native state and
    ///   get an `Engine` slot.
    fn sync_undo_state(&mut self) {
        let (u, r) = match self.editor.session.state() {
            Ok(st) => (st.undo.len(), st.redo.len()),
            Err(_) => return,
        };
        while self.undo_native.len() > u && self.redo_native.len() < r {
            match self.undo_native.pop() {
                Some(JournalSlot::Snap(snap)) => {
                    let cur = self.capture_native_snap();
                    self.restore_native_snap(snap);
                    self.redo_native.push(JournalSlot::Snap(cur));
                }
                Some(JournalSlot::Evicted) => {
                    self.note_evicted_undo();
                    self.redo_native.push(JournalSlot::Evicted);
                }
                Some(JournalSlot::Engine) | None => self.redo_native.push(JournalSlot::Engine),
            }
        }
        while self.redo_native.len() > r && self.undo_native.len() < u {
            match self.redo_native.pop() {
                Some(JournalSlot::Snap(snap)) => {
                    let cur = self.capture_native_snap();
                    self.restore_native_snap(snap);
                    self.undo_native.push(JournalSlot::Snap(cur));
                    self.evict_old_native_snaps();
                }
                Some(JournalSlot::Evicted) => {
                    self.note_evicted_redo();
                    self.undo_native.push(JournalSlot::Evicted);
                }
                Some(JournalSlot::Engine) | None => self.undo_native.push(JournalSlot::Engine),
            }
        }
        if self.undo_native.len() > u {
            self.undo_native.truncate(u);
        }
        if self.redo_native.len() > r {
            self.redo_native.truncate(r);
        }
        while self.undo_native.len() < u {
            self.undo_native.push(JournalSlot::Engine);
        }
        while self.redo_native.len() < r {
            self.redo_native.push(JournalSlot::Engine);
        }
    }

    fn note_evicted_undo(&mut self) {
        self.status = format!(
            "已撤销画布一步；该步超出原生回滚深度（保留最近 {} 步），原生 TCH 修改未能回滚。请核对后再另存",
            NATIVE_UNDO_CAP
        );
        self.push_history(self.status.clone());
    }

    fn note_evicted_redo(&mut self) {
        self.status = format!(
            "已重做画布一步；该步超出原生回滚深度（保留最近 {} 步），原生 TCH 修改未重做",
            NATIVE_UNDO_CAP
        );
        self.push_history(self.status.clone());
    }

    /// Keep at most `NATIVE_UNDO_CAP` live `NativeSnap`s per tab; the oldest are
    /// replaced by `Evicted` markers (undoing past them warns instead of silently
    /// leaving native state newer than the canvas).
    fn evict_old_native_snaps(&mut self) {
        let mut snaps = self
            .undo_native
            .iter()
            .filter(|s| matches!(s, JournalSlot::Snap(_)))
            .count();
        if snaps <= NATIVE_UNDO_CAP {
            return;
        }
        for slot in self.undo_native.iter_mut() {
            if snaps <= NATIVE_UNDO_CAP {
                break;
            }
            if matches!(slot, JournalSlot::Snap(_)) {
                *slot = JournalSlot::Evicted;
                snaps -= 1;
            }
        }
    }

    /// After a `palpa_tx!` edit: attach `pre` to the undo entry the edit pushed.
    fn record_edit_undo(&mut self, ok: bool, before_len: usize, pre: NativeSnap) {
        if !ok {
            self.sync_undo_state();
            return;
        }
        let after = self.undo_stack_len();
        if self.undo_native.len() == before_len && after == before_len + 1 {
            // The push cleared the redo stack; record the pre-edit native state.
            self.redo_native.clear();
            self.undo_native.push(JournalSlot::Snap(pre));
            self.evict_old_native_snaps();
        } else if after == 1 {
            // UNDO Control::One: the stack was cleared and now holds only this step.
            self.redo_native.clear();
            self.undo_native.clear();
            self.undo_native.push(JournalSlot::Snap(pre));
        } else {
            // Anything else (control none, marks moved the stack): reconcile generically.
            self.sync_undo_state();
        }
    }

    /// Record an undo step for an edit that changed only native data / objects
    /// (no canvas change): pushes a CADCraft undo entry with the unchanged
    /// drawing so Ctrl+Z steps back over it, and journals `pre` for that step.
    fn record_native_only_undo(&mut self, label: &str, pre: NativeSnap) {
        self.sync_undo_state();
        let before = self.undo_stack_len();
        let pushed = live::edit_drawing_tx(&mut self.editor.session, label, |_| true);
        self.record_edit_undo(pushed, before, pre);
    }

    /// Close the per-document transient UI when the active tab changes:
    /// placement, dialogs and pending confirmations belong to the tab left behind.
    fn leave_tab_transient(&mut self) {
        if self.place_job.take().is_some() {
            self.push_history("切换图纸页签：已退出取点/放置模式".into());
        }
        self.dialog = None;
        self.dialog_rect = None;
        self.confirm_delete = None;
        self.ask = None;
        self.tool_dlg = None;
        self.sym_dlg = None;
        self.room_win = false;
        self.info_win = None;
    }

    /// Follow `session.active`: park the document fields of the tab being left
    /// and restore (or adopt) the state of the tab that became active. Keyed by
    /// `DocState.uid` so closing/reordering tabs never mis-assigns state.
    fn sync_active_tab(&mut self) {
        // Drop stash entries of tabs that were closed meanwhile (this holds
        // even when the active tab itself did not change).
        let alive: std::collections::HashSet<u64> =
            self.editor.session.docs.iter().map(|d| d.uid).collect();
        self.doc_stash.retain(|k, _| alive.contains(k));
        let Some((uid, path)) = self
            .editor
            .session
            .docs
            .get(self.editor.session.active)
            .map(|d| (d.uid, d.path.clone()))
        else {
            return;
        };
        if uid == self.active_uid {
            return;
        }
        let old = self.take_doc_fields();
        self.doc_stash.insert(self.active_uid, old);
        self.leave_tab_transient();
        if let Some(stash) = self.doc_stash.remove(&uid) {
            self.put_doc_fields(stash);
        } else if let Some(p) = path.as_deref() {
            // A tab the engine opened itself (not through Palpa): adopt it from
            // its path exactly like `open_dwg_in_new_tab` would.
            self.adopt_tab_file(std::path::Path::new(p));
        } else {
            self.empty_doc_fields(DocKind::Canvas);
        }
        self.active_uid = uid;
    }

    /// Load the object list + native document of `path` into the live fields.
    fn adopt_tab_file(&mut self, path: &std::path::Path) {
        match open_any(path) {
            Ok((drawing, cad)) => {
                let kind = if cad.is_some() {
                    DocKind::SourceDwg
                } else {
                    DocKind::Canvas
                };
                let mut objects = tianz::load(path).unwrap_or_default();
                for o in &mut objects {
                    if let Some(w) = &o.wall {
                        if o.edit.measured_faces.is_none() {
                            o.edit.measured_faces = live::measure_wall_faces(
                                &drawing,
                                (w.start[0], w.start[1]),
                                (w.end[0], w.end[1]),
                            );
                        }
                    }
                }
                self.empty_doc_fields(kind);
                self.objects = objects;
                self.cad_doc = cad;
                self.source_path = Some(path.to_path_buf());
            }
            Err(e) => {
                self.empty_doc_fields(DocKind::Canvas);
                self.status = format!("载入 {} 失败：{e}", path.display());
            }
        }
    }

    // ── Close prompt takeover: our own save / discard / cancel modal ──────

    /// Take the CADCraft close request (`closing.rs` prompt) over from the
    /// engine so Palpa's own modal decides what「保存」means.
    fn take_close_prompt(&mut self) {
        if self.pending_close.is_some() {
            // Our modal owns the request; swallow any duplicate engine prompt.
            if self.editor.closing.is_some() {
                self.editor.closing = None;
            }
            return;
        }
        if self.editor.closing.is_none() {
            return;
        }
        let Some(title) = self.editor.close_prompt().map(str::to_string) else {
            return; // no prompt pending (the engine advances on its own)
        };
        if let Some(closing) = self.editor.closing.take() {
            self.pending_close = Some(PendingClose { closing, title });
        }
    }

    fn close_prompt_window(&mut self, ctx: &egui::Context) {
        let Some(pc) = self.pending_close.as_ref() else {
            return;
        };
        let title = pc.title.clone();
        let has_cad = self.cad_doc.is_some();
        let (uncaptured, by_layer) = self.canvas_only_entities();
        let save_hint = if has_cad && uncaptured == 0 {
            "保存：写出一份新的 DWG 副本（原生 TCH 改写 + 全部画布图元；不覆盖原图）"
        } else if has_cad {
            "保存：导出新的 DXF（画布含仅画布或同句柄原位改动图元，DWG 副本覆盖不到；DXF 才能全部保留）"
        } else {
            "保存：导出新的 DXF（该页签无原生 DWG，只含画布几何）"
        };
        let mut action: Option<CloseAction> = None;
        // egui::Modal blocks the rest of the UI while the close question is up,
        // so the user cannot switch tabs / edit another drawing underneath it.
        egui::Modal::new(egui::Id::new("palpa_close_prompt")).show(ctx, |ui| {
                ui.set_width(400.0);
                tianz_ui::apply_theme(ui);
                ui.label(egui::RichText::new("关闭确认").strong().color(ACCENT));
                ui.add_space(4.0);
                ui.label(egui::RichText::new(format!("「{title}」有未保存的修改。")).color(TEXT));
                ui.label(egui::RichText::new(save_hint).small().color(TEXT_WEAK));
                if uncaptured > 0 {
                    let detail: Vec<String> = by_layer
                        .iter()
                        .take(6)
                        .map(|(l, c)| format!("{l}×{c}"))
                        .collect();
                    ui.label(
                        egui::RichText::new(format!(
                            "仅画布/原位改动图元（未按画布当前几何写入 DWG 副本）：{}",
                            detail.join("、")
                        ))
                        .small()
                        .color(egui::Color32::from_rgb(0xE5, 0xA5, 0x4E)),
                    );
                }
                ui.separator();
                ui.horizontal(|ui| {
                    if tianz_ui::primary_button(ui, "保存副本并关闭", true) {
                        action = Some(CloseAction::Save);
                    }
                    if ui.button("不保存并关闭").clicked() {
                        action = Some(CloseAction::Discard);
                    }
                    if ui.button("取消").clicked() {
                        action = Some(CloseAction::Cancel);
                    }
                });
            });
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            action = Some(CloseAction::Cancel);
        }
        if let Some(a) = action {
            self.handle_close_action(a);
        }
    }

    fn handle_close_action(&mut self, action: CloseAction) {
        let Some(pc) = self.pending_close.take() else {
            return;
        };
        match action {
            CloseAction::Cancel => {
                self.editor.closing = Some(pc.closing);
                self.editor.answer_close(cadcraft_ui_egui::closing::Choice::Cancel);
                self.status = format!("已取消关闭「{}」", pc.title);
                self.push_history(self.status.clone());
            }
            CloseAction::Discard => {
                self.editor.closing = Some(pc.closing);
                self.editor.answer_close(cadcraft_ui_egui::closing::Choice::Discard);
                self.status = format!("不保存并关闭「{}」", pc.title);
                self.push_history(self.status.clone());
                self.sync_active_tab();
                self.sync_undo_state();
            }
            CloseAction::Save => self.close_with_save(pc),
        }
    }

    /// 「保存副本并关闭」: pick the format by what a copy can actually cover —
    /// DWG copy when the canvas has no canvas-only entities, else DXF — ask for
    /// a path, save with verification, mark the drawing saved and let the
    /// engine's close queue continue.
    fn close_with_save(&mut self, pc: PendingClose) {
        self.clear_scene_preview_overlay();
        let has_cad = self.cad_doc.is_some();
        let (uncaptured, _) = self.canvas_only_entities();
        let want_ext = if has_cad && uncaptured == 0 { "dwg" } else { "dxf" };
        let suggested = self.suggested_save_name(want_ext);
        let Some(picked) = crate::filedlg::choose_save_file(&suggested) else {
            // Dialog cancelled → treat as Cancel (the drawing stays open).
            self.editor.closing = Some(pc.closing);
            self.editor.answer_close(cadcraft_ui_egui::closing::Choice::Cancel);
            self.status = format!("已取消保存，「{}」保持打开", pc.title);
            self.push_history(self.status.clone());
            return;
        };
        let mut path = std::path::PathBuf::from(picked);
        if path.extension().is_none() {
            path.set_extension(want_ext);
        }
        self.close_with_save_to(pc, path);
    }

    /// The save half of `close_with_save` with an explicit target path (also
    /// used by the `close_check` demo hook without opening the native dialog).
    fn close_with_save_to(&mut self, pc: PendingClose, path: std::path::PathBuf) {
        self.clear_scene_preview_overlay();
        let has_cad = self.cad_doc.is_some();
        let (uncaptured, _) = self.canvas_only_entities();
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        let res: Result<(std::path::PathBuf, String), String> = match ext.as_str() {
            "dwg" => {
                if !(has_cad && uncaptured == 0) {
                    Err(
                        "当前页签无法写完整 DWG 副本（无原生文档或画布含仅画布/原位改动图元），请改用 .dxf 文件名保存"
                            .into(),
                    )
                } else {
                    self.do_save_dwg_to(&path).map(|(p, bytes, _)| {
                        (p, format!("{:.2} MB", bytes as f64 / 1_048_576.0))
                    })
                }
            }
            "dxf" => self
                .do_export_dxf_to(&path)
                .map(|(p, bytes)| (p, format!("{:.1} KB", bytes as f64 / 1024.0))),
            other => Err(format!("不支持的保存格式 .{other}：请用 .dwg 或 .dxf")),
        };
        match res {
            Ok((path, size)) => {
                // The copy covers the whole drawing → tell CADCraft it is clean
                // and let its close queue continue (Discard just closes now).
                if let Ok(st) = self.editor.session.state_mut() {
                    st.saved = st.doc.clone();
                }
                self.editor.closing = Some(pc.closing);
                self.editor.answer_close(cadcraft_ui_egui::closing::Choice::Discard);
                self.status = format!(
                    "已保存副本 {}（{size}）并关闭「{}」；原图未改动",
                    path.display(),
                    pc.title
                );
                self.push_history(self.status.clone());
                self.sync_active_tab();
                self.sync_undo_state();
            }
            Err(e) => {
                // Keep the modal up so the user can retry or cancel.
                self.pending_close = Some(pc);
                self.status = format!("保存失败：{e}（未关闭）");
                self.push_history(self.status.clone());
            }
        }
    }

    // ── Native open/save requests from the CADCraft menu (P0-A) ────────────

    /// Drain the open/save requests recorded by `filedlg::FileBridge` during
    /// `editor.ui`: Palpa performs the action itself (or refuses with a
    /// visible reason) instead of letting the engine open/write on its own.
    fn process_file_requests(&mut self) {
        if let Some(p) = self.file_bridge.take_open() {
            let path = std::path::PathBuf::from(&p);
            let ext = path
                .extension()
                .map(|e| e.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            match ext.as_str() {
                "dwg" | "dxf" => {
                    self.open_dwg_in_new_tab(&path);
                    self.push_history(format!("打开文件（菜单/快捷键）：{}", path.display()));
                }
                _ => {
                    self.status = format!("Palpa 只能打开 .dwg / .dxf 图纸：{p}");
                    self.push_history(self.status.clone());
                }
            }
        }
        if let Some(p) = self.file_bridge.take_save() {
            let mut path = std::path::PathBuf::from(&p);
            if path.extension().is_none() {
                path.set_extension(if self.cad_doc.is_some() { "dwg" } else { "dxf" });
            }
            let ext = path
                .extension()
                .map(|e| e.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            let same_as_source = match &self.source_path {
                Some(src) => {
                    src == &path
                        || (src.canonicalize().ok().is_some()
                            && src.canonicalize().ok() == path.canonicalize().ok())
                }
                None => false,
            };
            if same_as_source {
                self.status = format!(
                    "拒绝覆盖原图：{} 是当前源图纸；请另选文件名（Palpa 不覆盖已有文件）",
                    path.display()
                );
                self.push_history(self.status.clone());
                return;
            }
            if path.exists() {
                self.status = format!(
                    "目标文件已存在，拒绝覆盖：{}（请换一个文件名，Palpa 不覆盖已有文件）",
                    path.display()
                );
                self.push_history(self.status.clone());
                return;
            }
            match ext.as_str() {
                "dwg" => self.save_dwg_copy_to(&path),
                "dxf" => self.export_canvas_dxf_to(&path),
                _ => {
                    self.status = format!(
                        "不支持的保存格式 .{ext}：Palpa 只写 .dwg（原生副本）或 .dxf（画布几何）"
                    );
                    self.push_history(self.status.clone());
                }
            }
        }
    }

    /// Canvas model-space entities absent from `cad_doc` / overlay tracking
    /// (content drawn only with CADCraft's own commands) — not covered by a
    /// 「另存 DWG」copy.
    fn canvas_only_entities(&self) -> (usize, Vec<(String, usize)>) {
        let (Ok(d), Some(cad)) = (self.editor.session.doc(), self.cad_doc.as_ref()) else {
            return (0, Vec::new());
        };
        live::uncaptured_canvas_entities(d, cad, &self.objects, &self.sym_instances)
    }

    /// Disclosure sentence for save results: whether every canvas entity is
    /// covered by the DWG copy, or which ones are canvas-only.
    fn canvas_disclosure(&self) -> String {
        let (n, by) = self.canvas_only_entities();
        if n == 0 {
            return "；画布图元已全部包含/映射，无仅画布内容".to_string();
        }
        let detail: Vec<String> = by.iter().take(6).map(|(l, c)| format!("{l}×{c}")).collect();
        format!(
            "；注意：画布有 {n} 个仅画布或同句柄原位改动图元（{}）未按当前画布几何写入 DWG 副本，需保留请用「导出 DXF」",
            detail.join("、")
        )
    }

    /// Suggested non-clobbering name for save dialogs (`<stem>_palpa.<ext>`).
    fn suggested_save_name(&self, ext: &str) -> String {
        let stem = self
            .source_path
            .as_ref()
            .and_then(|p| p.file_stem())
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "drawing".into());
        format!("{stem}_palpa.{ext}")
    }

    /// Write the native DWG copy to `target` (verified by re-read, change-log
    /// event recorded); no status side effects.
    fn do_save_dwg_to(
        &mut self,
        target: &std::path::Path,
    ) -> Result<(std::path::PathBuf, u64, std::path::PathBuf), String> {
        // Preview overlay lines are canvas-only; never let them leak into a save.
        self.clear_scene_preview_overlay();
        let res = match self.cad_doc.as_ref() {
            Some(doc) => {
                live::save_native_dwg_to(doc, self.source_path.as_deref(), target, &self.change_log)
            }
            None => Err(
                "当前未载入原生 DWG 文档（例如来源是 DXF 或方案页签）；请改用「导出 DXF」保存画布几何"
                    .into(),
            ),
        }?;
        self.log_event(serde_json::json!({
            "kind": "save_dwg_copy",
            "file": res.0.file_name().map(|s| s.to_string_lossy().into_owned()),
            "bytes": res.1,
        }));
        Ok(res)
    }

    /// Export the canvas DXF to `target` (verified by re-read); no status side effects.
    fn do_export_dxf_to(
        &mut self,
        target: &std::path::Path,
    ) -> Result<(std::path::PathBuf, u64), String> {
        self.clear_scene_preview_overlay();
        let res = match self.editor.session.doc() {
            Ok(d) => live::export_drawing_dxf_to(d, target),
            Err(e) => Err(format!("画布文档不可用：{e}")),
        };
        res
    }

    /// 另存 DWG to a user-chosen path (never an existing file, never the source).
    fn save_dwg_copy_to(&mut self, target: &std::path::Path) {
        let msg = match self.do_save_dwg_to(target) {
            Ok((path, bytes, manifest)) => format!(
                "已另存并回读校验通过：{}（{:.2} MB，含修改清单 {}；原图未改动）{}",
                path.display(),
                bytes as f64 / 1_048_576.0,
                manifest
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                self.canvas_disclosure()
            ),
            Err(e) => format!("另存 DWG 失败：{e}"),
        };
        self.push_history(msg.clone());
        self.status = msg;
    }

    /// 导出画布 DXF to a user-chosen path (all canvas entities, no native TCH).
    fn export_canvas_dxf_to(&mut self, target: &std::path::Path) {
        let msg = match self.do_export_dxf_to(target) {
            Ok((path, bytes)) => format!(
                "已导出 DXF 并回读校验：{}（{:.1} KB；含全部画布图元，不含原生 TCH 对象）",
                path.display(),
                bytes as f64 / 1024.0
            ),
            Err(e) => format!("导出 DXF 失败：{e}"),
        };
        self.push_history(msg.clone());
        self.status = msg;
    }

    /// Left-panel「另存 DWG」: native save dialog prefilled with a non-clobbering
    /// name; cancelling writes nothing (no silent auto-save on macOS).
    fn save_dwg_copy_dialog(&mut self) {
        let suggested = self.suggested_save_name("dwg");
        match crate::filedlg::choose_save_file(&suggested) {
            Some(p) => {
                let mut path = std::path::PathBuf::from(p);
                if path.extension().is_none() {
                    path.set_extension("dwg");
                }
                let ext = path
                    .extension()
                    .map(|e| e.to_string_lossy().to_ascii_lowercase())
                    .unwrap_or_default();
                if ext == "dxf" {
                    self.export_canvas_dxf_to(&path);
                } else {
                    self.save_dwg_copy_to(&path);
                }
            }
            None => {
                #[cfg(target_os = "macos")]
                {
                    self.status = "已取消另存（未写出文件）".into();
                    self.push_history(self.status.clone());
                }
                #[cfg(not(target_os = "macos"))]
                {
                    self.save_dwg_copy();
                }
            }
        }
    }

    // ── Native quick edit on selected TCH object ─────────────────────────

    fn apply_native_quick_edit(&mut self) {
        let Some(i) = self.selected.filter(|i| *i < self.objects.len()) else {
            self.status = "先选择一个对象再改写原生字段".into();
            return;
        };
        let class = self.objects[i].class.clone();
        if self.objects[i].is_new && self.objects[i].edit.native_tch_handle.is_none() {
            self.status = "该对象是标准几何新建构件（非原生 TCH 实例），请直接通过参数框修改".into();
            return;
        }
        let mut ov: std::collections::BTreeMap<String, palpa_codec::Value> = std::collections::BTreeMap::new();
        match class.as_str() {
            "TCH_TEXT" => {
                if self.native_qe.text.trim().is_empty() {
                    self.status = "文字内容不能为空".into();
                    return;
                }
                ov.insert("text_str".into(), palpa_codec::Value::Text { text: self.native_qe.text.clone(), raw: Vec::new() });
            }
            "TCH_SPACE" => {
                ov.insert("s158".into(), palpa_codec::Value::Text { text: self.native_qe.text.clone(), raw: Vec::new() });
            }
            "TCH_BLOCK_INSERT" => {
                ov.insert("rotation".into(), palpa_codec::Value::Float(self.native_qe.angle_deg.to_radians()));
                if self.objects[i].fields.contains_key("scale_x") && self.native_qe.scale > 0.0 {
                    ov.insert("scale_x".into(), palpa_codec::Value::Float(self.native_qe.scale));
                }
                if self.objects[i].fields.contains_key("insert_pt") {
                    let z = self.objects[i].fields.get("insert_pt").and_then(|v| v.as_array()).and_then(|a| a.get(2)).and_then(|v| v.as_f64()).unwrap_or(0.0);
                    ov.insert("insert_pt".into(), palpa_codec::Value::Point3([self.native_qe.px, self.native_qe.py, z]));
                }
            }
            "TCH_DIMENSION2" => {
                let vk = if self.objects[i].fields.contains_key("values") { "values" } else if self.objects[i].fields.contains_key("list170") { "list170" } else { "" };
                if vk.is_empty() {
                    self.status = "该标注对象没有可识别的数值数组字段".into();
                    return;
                }
                let arr: Vec<palpa_codec::Value> = self.objects[i].fields[vk].as_array().map(|items| {
                    items.iter().enumerate().map(|(idx, v)| {
                        if idx == 0 { palpa_codec::Value::Float(self.native_qe.dim_val) }
                        else { palpa_codec::Value::Float(v.as_f64().unwrap_or(0.0)) }
                    }).collect()
                }).unwrap_or_default();
                ov.insert(vk.to_string(), palpa_codec::Value::Array(arr));
            }
            _ => {
                self.status = format!("{class} 不支持此面板的快捷原生字段改写").into();
                return;
            }
        }

        let undo_pre = self.capture_native_snap();
        let target_handle = self.objects[i].edit.native_tch_handle.clone().unwrap_or_else(|| self.objects[i].handle.clone());
        let schema_dir = tianz::schema_dir();
        let res = self.cad_doc.as_mut().map(|doc| {
            palpa_dwg::writeback::patch_custom_entity(doc, &target_handle, &schema_dir, &ov)
        });
        match res {
            Some(Ok(rep)) => {
                match class.as_str() {
                    "TCH_TEXT" => {
                        self.objects[i].fields.insert("text_str".into(), serde_json::json!({"text": self.native_qe.text, "raw_hex": ""}));
                    }
                    "TCH_SPACE" => {
                        self.objects[i].fields.insert("s158".into(), serde_json::json!({"text": self.native_qe.text, "raw_hex": ""}));
                    }
                    "TCH_BLOCK_INSERT" => {
                        self.objects[i].fields.insert("rotation".into(), serde_json::json!(self.native_qe.angle_deg.to_radians()));
                    }
                    "TCH_DIMENSION2" => {
                        let vk = if self.objects[i].fields.contains_key("values") { "values" } else { "list170" };
                        if let Some(arr) = self.objects[i].fields.get_mut(vk).and_then(|v| v.as_array_mut()) {
                            if !arr.is_empty() {
                                arr[0] = serde_json::json!(self.native_qe.dim_val);
                            }
                        }
                    }
                    _ => {}
                }
                self.objects[i].modified = true;
                self.native_qe.key.clear();
                self.native_patch_count += 1;
                let log_handle = target_handle.clone();
                let log_fields = rep.changed.clone();
                self.log_event(serde_json::json!({
                    "kind": "native_quick_edit",
                    "handle": log_handle,
                    "class": class,
                    "changed": log_fields,
                }));
                self.status = format!("已原生改写 {} {} 的字段（自校验通过；改动：{}）。点左上「另存 DWG」落盘，不覆盖原图！", class, target_handle, rep.changed.join("; "));
                self.record_native_only_undo("原生字段改写", undo_pre);
                self.push_history(self.status.clone());
            }
            Some(Err(e)) => {
                self.status = format!("原生字段改写未通过自校验（对象未改动）：{e}");
                self.push_history(self.status.clone());
            }
            None => {
                self.status = "当前不是原生 DWG 文档，无法写原生 TCH 字段（可导出 DXF 几何）".into();
            }
        }
    }

    fn open_dialog(&mut self, kind: tianz_ui::DialogKind) {
        let selected = self.selected.and_then(|i| self.objects.get(i));
        self.dialog = Some(tianz_ui::ActiveDialog::for_kind(kind, selected));
    }

    fn push_history(&mut self, line: String) {
        self.cmd_history.push(line);
        if self.cmd_history.len() > 200 {
            let drop = self.cmd_history.len() - 200;
            self.cmd_history.drain(0..drop);
        }
    }

    fn log_event(&mut self, v: serde_json::Value) {
        self.change_log.push(v);
        if self.change_log.len() > 5000 {
            let drop = self.change_log.len() - 5000;
            self.change_log.drain(0..drop);
        }
    }

    /// After `apply_dialog` updated `objects[i]`: redraw canvas overlay geometry
    /// (with undo snapshot), sync standard geometry in `cad_doc`, and patch the
    /// native `TCH_*` custom record bitstream in `cad_doc`.
    fn after_object_edited(&mut self, sel: Option<usize>) {
        self.after_object_edited_with_pre(sel, None);
    }

    /// Same as `after_object_edited`; `pre` is the native snapshot captured
    /// before `apply_dialog` touched `objects[i]` (P0-C: the undo entry has to
    /// restore the state before the whole dialog apply, not halfway through).
    fn after_object_edited_with_pre(&mut self, sel: Option<usize>, pre: Option<NativeSnap>) {
        let Some(i) = sel.filter(|i| *i < self.objects.len()) else {
            return;
        };
        let handle = self.objects[i].handle.clone();
        let class = self.objects[i].class.clone();

        self.clear_scene_preview_overlay();
        let mut face_move_note: Option<String> = None;
        let mut wall_patched = false;
        let mut wall_changed_fields: Vec<String> = Vec::new();
        let mut wall_blob_hex: Option<String> = None;
        let is_wall = matches!(class.as_str(), "TCH_WALL" | "TCH_CURTAIN_WALL");
        self.objects[i].edit.base_faces_moved = false;
        self.sync_undo_state();
        let before_len = self.undo_stack_len();
        let snap = pre.unwrap_or_else(|| self.capture_native_snap());
        let schema_dir = tianz::schema_dir();
        let ok_tx = live::edit_drawing_tx(&mut self.editor.session, "应用构件参数", |d| {
            if is_wall {
                if let Some(w) = self.objects[i].wall.clone() {
                    let (nl, nr, nh) = (w.faces[0], w.faces[1], w.height);
                    let handle_s = self.objects[i]
                        .edit
                        .native_tch_handle
                        .clone()
                        .unwrap_or_else(|| self.objects[i].handle.clone());
                    // Shared operation (palpa_edit::wall::apply_wall_width): native
                    // TDbWall.faces + height in the blob and the base face lines move
                    // together; the MCP/CLI `cad_edit` transaction runs the same code.
                    let res = match self.cad_doc.as_mut() {
                        Some(doc) => {
                            palpa_edit::wall::apply_wall_width(doc, d, &schema_dir, &handle_s, [nl, nr], nh)
                        }
                        None => Err("当前不是原生 DWG 文档，无法写原生墙宽".to_string()),
                    };
                    match res {
                        Ok(rep) => {
                            wall_patched = true;
                            wall_changed_fields = rep.changed_fields.clone();
                            wall_blob_hex = Some(rep.blob_hex.clone());
                            match &rep.face_lines {
                                Ok(fm) => {
                                    self.objects[i].edit.base_faces_moved = fm.moved || fm.matched_sides() > 0;
                                    face_move_note = Some(format!(
                                        "原地平移底图墙面线：{}；画布改 {} 个图元、原生 DWG 改 {} 个图元",
                                        if fm.moved {
                                            format!("左 {:?}→{:.1}，右 {:?}→{:.1}", fm.left.as_ref().map(|m| m.from), nl, fm.right.as_ref().map(|m| m.from), nr)
                                        } else {
                                            "面线已在目标位置".to_string()
                                        },
                                        fm.canvas_entities, fm.native_entities
                                    ));
                                }
                                Err(e) => {
                                    self.objects[i].edit.base_faces_moved = false;
                                    face_move_note = Some(format!("原生墙宽已改写，但{e}"));
                                }
                            }
                        }
                        Err(e) => {
                            let fallback = live::move_wall_face_lines(d, None, &mut self.objects[i], nl, nr);
                            match fallback {
                                Ok(m) => {
                                    self.objects[i].edit.base_faces_moved = true;
                                    face_move_note = Some(format!("{m}；原生写回未执行（{e}）"));
                                }
                                Err(e2) => {
                                    self.objects[i].edit.base_faces_moved = false;
                                    face_move_note = Some(format!("{e}；{e2}"));
                                }
                            }
                        }
                    }
                }
            }
            live::sync_object_canvas(d, &mut self.objects[i]);
            true
        });
        self.record_edit_undo(ok_tx, before_len, snap);

        let face_extra = face_move_note
            .map(|n| format!("；{n}"))
            .unwrap_or_default();

        let native_note = if wall_patched {
            if let Some(doc) = self.cad_doc.as_mut() {
                live::sync_object_native(doc, &mut self.objects[i]);
            }
            if let Some(hex) = wall_blob_hex {
                self.objects[i].fields.insert("blob_raw".into(), serde_json::Value::from(hex));
            }
            if wall_changed_fields.is_empty() {
                "；原生参数无净变化".to_string()
            } else {
                self.native_patch_count += 1;
                self.log_event(serde_json::json!({
                    "kind": "native_tch_patch",
                    "handle": handle,
                    "class": class,
                    "fields_changed": wall_changed_fields,
                    "via": "palpa_edit::wall::apply_wall_width",
                }));
                "；原生墙宽/墙高已重编码改写（自校验通过），点左上「另存 DWG」写出副本".to_string()
            }
        } else if let Some(doc) = self.cad_doc.as_mut() {
            live::sync_object_native(doc, &mut self.objects[i]);
            match live::patch_native_for_object(doc, &tianz::schema_dir(), &self.objects[i]) {
                Ok(Some(rep)) if !rep.changed.is_empty() => {
                    self.native_patch_count += 1;
                    self.log_event(serde_json::json!({
                        "kind": "native_tch_patch",
                        "handle": handle,
                        "class": class,
                        "fields_changed": rep.changed,
                        "main_bits": [rep.old_main_bits, rep.new_main_bits],
                        "text_bits": [rep.old_text_bits, rep.new_text_bits],
                    }));
                    "；原生 TCH 对象已重编码改写（自校验通过），点左上「另存 DWG」写出副本".to_string()
                }
                Ok(Some(_)) => "；原生参数无净变化".to_string(),
                Ok(None) => {
                    self.log_event(serde_json::json!({
                        "kind": "new_cad_geometry",
                        "handle": handle,
                        "class": class,
                    }));
                    if self.objects[i].edit.base_faces_moved {
                        "；原生自定义对象参数已同步，墙双线几何已原地改入待保存 DWG，点「另存 DWG」生成文件".to_string()
                    } else {
                        "；已写入待保存 DWG 的标准几何图层 PALPA_TCH，点「另存 DWG」生成文件".to_string()
                    }
                }
                Err(e) => format!("；原生写回未执行（{e}）——画布几何已更新，可点「导出 DXF」"),
            }
        } else {
            "；画布几何已更新（非 DWG 来源或无原生文档，请用「导出 DXF」保存）".to_string()
        };
        self.status = format!("{}{}{}", self.status, face_extra, native_note);
        self.push_history(self.status.clone());
    }

    /// Create real native `TCH_*` instances in `cad_doc` for newly placed objects
    /// in `before_len..objects.len()` by cloning verified same-class templates.
    fn clone_native_instances_for_new_range(&mut self, before_len: usize) -> String {
        let Some(doc) = self.cad_doc.as_mut() else {
            return String::new();
        };
        if before_len >= self.objects.len() {
            return String::new();
        }
        let schema_dir = tianz::schema_dir();
        let mut tpl_cache: std::collections::HashMap<String, Vec<String>> = std::collections::HashMap::new();
        let mut ok_n = 0usize;
        let mut last_err: Option<String> = None;
        let mut events = Vec::new();
        for idx in before_len..self.objects.len() {
            let class = self.objects[idx].class.clone();
            if !matches!(class.as_str(), "TCH_WALL" | "TCH_COLUMN" | "TCH_OPENING") {
                continue;
            }
            let tpls = tpl_cache.entry(class.clone()).or_insert_with(|| {
                palpa_dwg::writeback::find_native_templates(doc, &class, 12)
            });
            if tpls.is_empty() {
                last_err = Some(format!("图中没有可克隆的 {class} 原生模板记录"));
                continue;
            }
            let layer_target = self.objects[idx].layer.clone().filter(|l| l != "PALPA_TCH");
            let mut cloned = None;
            for tpl in tpls.iter() {
                match live::try_clone_native_for_new(doc, &schema_dir, tpl, &mut self.objects[idx], layer_target.as_deref()) {
                    Ok(rep) => {
                        cloned = Some(rep);
                        break;
                    }
                    Err(e) => {
                        last_err = Some(e);
                    }
                }
            }
            if let Some(rep) = cloned {
                self.objects[idx].edit.native_tch_handle = Some(rep.new_handle_hex.clone());
                self.objects[idx].handle = rep.new_handle_hex.clone();
                self.objects[idx].verified = true;
                self.objects[idx].layer = Some(rep.layer.clone());
                events.push(serde_json::json!({
                    "kind": "native_tch_clone",
                    "class": class,
                    "new_handle": rep.new_handle_hex,
                    "layer": rep.layer,
                    "changed_fields": rep.changed,
                }));
                ok_n += 1;
            }
        }
        let n_events = events.len();
        for ev in events {
            self.log_event(ev);
        }
        self.native_patch_count += ok_n;
        let _ = n_events;
        if ok_n > 0 {
            format!("；已写入 {ok_n} 个原生 TCH 自定义类新实例到模型空间（自校验通过，点「另存 DWG」落盘）")
        } else if let Some(e) = last_err {
            format!("；未生成原生类实例（{e}），已保留标准几何")
        } else {
            String::new()
        }
    }

    fn start_place_from_dialog(&mut self, d: tianz_ui::ActiveDialog) {
        let job = match d {
            tianz_ui::ActiveDialog::Wall(p) => PlaceJob::Wall { p, start: None },
            tianz_ui::ActiveDialog::Opening(p) => PlaceJob::Opening { p },
            tianz_ui::ActiveDialog::Column(p) => PlaceJob::Column { p },
            tianz_ui::ActiveDialog::Stair(p) => PlaceJob::Stair { p, start: None },
        };
        let label = job.kind_label();
        self.status = job.prompt_text();
        self.push_history(format!("进入放置模式：新建{label}"));
        self.place_job = Some(job);
    }

    fn apply_layer_command(&mut self, cmd: LayerCmd, label: &str) {
        let sel_layer = self
            .selected
            .and_then(|i| self.objects.get(i))
            .and_then(|o| o.layer.clone());
        let mut outcome: Result<usize, String> = Err("画布未就绪".into());
        let committed = palpa_tx!(self, label, |d| {
            outcome = live::apply_layer_cmd(d, self.cad_doc.as_mut(), sel_layer.as_deref(), cmd);
            outcome.is_ok()
        });
        if committed {
            match outcome {
                Ok(n) => {
                    self.status = format!("{label}：已更新 {n} 个图层（画布与待保存 DWG 同步）");
                    self.log_event(serde_json::json!({
                        "kind": "layer_cmd", "cmd": label, "layers_affected": n
                    }));
                }
                Err(e) => self.status = format!("{label}：未执行（{e}）"),
            }
        } else if let Err(e) = outcome {
            self.status = format!("{label}：未执行（{e}）");
        } else {
            self.status = format!("{label}：未执行");
        }
        self.push_history(self.status.clone());
    }

    fn run_tianz_command(&mut self, label: &str, command: &str) {
        match tianz_ui::wired(command) {
            Some(tianz_ui::WiredCommand::Dialog(kind)) => {
                self.open_dialog(kind);
                self.status = format!("{}（{}）：「{}」参数框", label, command, kind.label());
                self.push_history(format!("{command} → 打开「{}」参数框", kind.label()));
            }
            Some(tianz_ui::WiredCommand::ObjectInfo) => {
                if self.selected.is_none() {
                    self.selected = self
                        .objects
                        .iter()
                        .position(|o| {
                            matches!(o.class.as_str(), "TCH_WALL" | "TCH_OPENING" | "TCH_COLUMN")
                        })
                        .or_else(|| (!self.objects.is_empty()).then_some(0));
                }
                self.status = match self.selected.and_then(|i| self.objects.get(i)) {
                    Some(o) => format!(
                        "对象查询：{} {}（{}，{}，{}）",
                        tianz_ui::type_label(o),
                        o.handle,
                        o.class,
                        if o.is_new {
                            "新建构件"
                        } else if o.verified {
                            "逐位验证"
                        } else {
                            "未验证"
                        },
                        if o.modified { "已修改·待保存" } else { "原始" }
                    ),
                    None => "对象查询：图纸里没有 TCH_* 对象".to_string(),
                };
                self.push_history(self.status.clone());
            }
            Some(tianz_ui::WiredCommand::ObjectEdit) => {
                let kind = self
                    .selected
                    .and_then(|i| self.objects.get(i))
                    .and_then(|o| tianz_ui::command_for_class(&o.class));
                match kind {
                    Some(kind) => {
                        self.open_dialog(kind);
                        self.status = format!("对象编辑：打开「{}」参数框", kind.label());
                        self.push_history(format!("TObjEdit → 打开「{}」参数框", kind.label()));
                    }
                    None => {
                        self.status =
                            "对象编辑：当前选中对象没有可编辑的参数框（先点选墙/门窗/柱）".to_string();
                        self.push_history(self.status.clone());
                    }
                }
            }
            Some(tianz_ui::WiredCommand::AllLayersOn) => {
                self.apply_layer_command(LayerCmd::AllOn, label);
            }
            Some(tianz_ui::WiredCommand::LayersDefault) => {
                self.apply_layer_command(LayerCmd::Restore, label);
            }
            Some(tianz_ui::WiredCommand::OffSelectedLayer) => {
                self.apply_layer_command(LayerCmd::OffSelected, label);
            }
            Some(tianz_ui::WiredCommand::FreezeSelectedLayer) => {
                self.apply_layer_command(LayerCmd::FreezeSelected, label);
            }
            Some(tianz_ui::WiredCommand::ThawSelectedLayer) => {
                self.apply_layer_command(LayerCmd::ThawSelected, label);
            }
            Some(tianz_ui::WiredCommand::LayerManager) => {
                let r = self.editor.cmdline("LAYER");
                self.status = match r {
                    Some(err) => format!("图层管理（{command}）：启动 LAYER 返回 {err}；可直接用右侧停靠的「图层」面板开关图层"),
                    None => "图层管理：已执行/启动内置 LAYER（右侧停靠的「图层」面板可直接开关图层）".to_string(),
                };
                self.push_history(self.status.clone());
            }
            Some(tianz_ui::WiredCommand::SymbolTool(st)) => {
                self.handle_symbol_tool(st);
            }
            Some(tianz_ui::WiredCommand::RoomAreaQuery)
            | Some(tianz_ui::WiredCommand::RoomAreaSuite)
            | Some(tianz_ui::WiredCommand::RoomSearch) => {
                self.room_win = true;
                let rooms = self.room_list_rows();
                if let Some(i) = self.selected.filter(|i| self.objects.get(*i).and_then(tianz_ui_room_area).is_some()) {
                    let o = &self.objects[i];
                    let nm = tianz_ui::json_text_of(o.fields.get("s158")).unwrap_or_else(|| "未命名".into());
                    self.status = format!("选中房间「{}」净面积 {:.2} m²（已打开全部 {} 个原生房间面积表）", nm, tianz_ui_room_area(o).unwrap_or(0.0), rooms.len());
                } else {
                    self.status = format!("房间面积汇总：当前图检出 {} 个原生 TCH_SPACE 房间（面积按原生边界多边形实算）", rooms.len());
                }
                self.push_history(self.status.clone());
            }
            Some(tianz_ui::WiredCommand::RoomOutline) => {
                self.generate_room_outlines();
            }
            Some(tianz_ui::WiredCommand::RoomAreaAccum) => {
                if self.room_accum.is_some() {
                    self.finish_room_accum();
                } else {
                    self.room_accum = Some(Vec::new());
                    self.status = "面积累加已开启：在画布或右侧列表点选原生房间（TCH_SPACE）自动累加面积（去重同一房间）；Esc 或再次点击「面积累加」结束".into();
                    self.push_history(self.status.clone());
                }
            }
            Some(tianz_ui::WiredCommand::LabelToggle) => {
                self.toggle_axis_label_layer();
            }
            Some(tianz_ui::WiredCommand::LabelDelete) => {
                self.delete_axis_labels();
            }
            Some(tianz_ui::WiredCommand::LabelRenumber) => {
                self.renumber_axis_labels();
            }
            Some(tianz_ui::WiredCommand::MonoView) => {
                self.set_mono_view(true);
            }
            Some(tianz_ui::WiredCommand::RestoreColorView) => {
                self.set_mono_view(false);
            }
            Some(tianz_ui::WiredCommand::AlignSymbols) => {
                self.align_symbol_instances(false);
            }
            Some(tianz_ui::WiredCommand::AlignElevations) => {
                self.align_symbol_instances(true);
            }
            Some(tianz_ui::WiredCommand::ExportDxfNow) => {
                self.export_canvas_dxf();
            }
            Some(tianz_ui::WiredCommand::Align(mode)) => {
                self.run_align(mode, label, command);
            }
            Some(tianz_ui::WiredCommand::Text(op)) => {
                self.run_text_op(op, label, command);
            }
            Some(tianz_ui::WiredCommand::Line(op)) => {
                self.run_line_op(op, label, command);
            }
            Some(tianz_ui::WiredCommand::Tool2d(alias)) => {
                self.handle_tool2d(alias, label, command);
            }
            Some(tianz_ui::WiredCommand::Site(op)) => {
                self.run_site_op(op, label, command);
            }
            Some(tianz_ui::WiredCommand::RoomRenumber) => {
                self.sort_room_numbers(label, command);
            }
            Some(tianz_ui::WiredCommand::FilletRoad) => {
                self.start_fillet_road(label, command);
            }
            Some(tianz_ui::WiredCommand::Sel(op)) => {
                self.run_sel_op(op, label, command);
            }
            Some(tianz_ui::WiredCommand::Ui(kind)) => {
                self.run_ui_op(kind, label, command);
            }
            Some(tianz_ui::WiredCommand::LayerOther(freeze)) => {
                self.apply_layer_command(
                    if freeze { LayerCmd::FreezeOthers } else { LayerCmd::LockOthers },
                    label,
                );
            }
            Some(tianz_ui::WiredCommand::FillOpening) => {
                self.fill_selected_opening(label, command);
            }
            Some(tianz_ui::WiredCommand::WallParallel) => {
                self.wall_parallel_lines(label, command);
            }
            Some(tianz_ui::WiredCommand::AlignColumn) => {
                self.align_column_to_wall(label, command);
            }
            None => {
                if let Some(spec) = forward::forward_for(command) {
                    self.place_job = None;
                    self.dialog = None;
                    let script = spec
                        .script
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| spec.target.to_ascii_uppercase());
                    let res = self.editor.cmdline(&script);
                    self.status = match res {
                        None => format!(
                            "{}（{command}）→ 内置命令 {}：已启动/执行（{}；在画布取点操作，底部 CADCraft 命令行看提示，回车/空格结束，Esc 取消）",
                            label, spec.target.to_ascii_uppercase(), spec.note
                        ),
                        Some(err) => format!(
                            "{}（{command}）→ 内置命令 {} 报错：{err}",
                            label, spec.target.to_ascii_uppercase()
                        ),
                    };
                    self.log_event(serde_json::json!({
                        "kind": "forward_command",
                        "palpa_alias": command,
                        "target": spec.target,
                        "script": script,
                    }));
                } else {
                    self.status = match triage::note(command) {
                        Some(detail) => format!("{}（{}）：{}", label, command, detail),
                        None => format!(
                            "{}（{}）：未接入执行（依赖参数化对象模型/立面投影/专有构件库等未实现模块；左栏彩色 ▌/↗ 标记的命令可直接执行）",
                            label, command
                        ),
                    };
                }
                self.push_history(self.status.clone());
            }
        }
    }

    /// Entities currently selected in CADCraft's canvas (box / shift-click selection).
    fn selected_handles(&self) -> Vec<u64> {
        self.editor.session.selection().into_iter().map(|h| h.0).collect()
    }

    fn no_selection_status(&mut self, label: &str, command: &str, what: &str) {
        self.status = format!(
            "{label}（{command}）：请先在画布选中{what}（CADCraft 点选/框选；选中后底部会显示选中数量），再执行本命令"
        );
        self.push_history(self.status.clone());
    }

    fn run_align(&mut self, mode: crate::ops2d::AlignMode, label: &str, command: &str) {
        let handles = self.selected_handles();
        if handles.is_empty() {
            self.no_selection_status(label, command, "至少 2 个对象（间距分布需 3 个）");
            return;
        }
        let mut outcome: Result<(usize, usize, usize), String> = Err("画布未就绪".into());
        let committed = palpa_tx!(self, mode.label(), |d| {
            match crate::ops2d::plan_align(d, &handles, mode) {
                Ok(moves) => {
                    let (c, n) = crate::ops2d::apply_moves(d, self.cad_doc.as_mut(), &moves);
                    outcome = Ok((moves.len(), c, n));
                    true
                }
                Err(e) => {
                    outcome = Err(e);
                    false
                }
            }
        });
        self.status = match (committed, outcome) {
            (true, Ok((m, c, n))) => {
                self.log_event(serde_json::json!({
                    "kind": "align_entities", "op": mode.label(), "moved": m, "canvas": c, "native": n
                }));
                format!(
                    "{}（{command}）：按外接框平移 {m} 个对象（画布 {c} / 待保存 DWG {n} 同步；Ctrl+Z 可撤销画布）",
                    mode.label()
                )
            }
            (_, Err(e)) => format!("{label}（{command}）：未执行（{e}）"),
            _ => format!("{label}（{command}）：未执行"),
        };
        self.push_history(self.status.clone());
    }

    fn run_text_op(&mut self, op: tianz_ui::TextOp, label: &str, command: &str) {
        use tianz_ui::TextOp::*;
        let handles = self.selected_handles();
        if matches!(op, EqualHeight) {
            let items = match self.editor.session.doc() {
                Ok(d) => crate::ops2d::collect_texts(d, Some(&handles)),
                Err(_) => Vec::new(),
            };
            if items.is_empty() {
                self.no_selection_status(label, command, "文字对象（TEXT / MTEXT）");
                return;
            }
            let default_h = items[0].height.max(10.0);
            self.ask = Some(AskState {
                title: "统一字高".into(),
                label: format!("目标字高（当前选中 {} 个文字，第一个字高 {:.0} mm）", items.len(), default_h),
                unit: "mm".into(),
                value: default_h,
                min: 10.0,
                max: 100_000.0,
                step: 10.0,
                action: AskAction::TextHeight,
            });
            self.status = format!("{label}（{command}）：在弹窗里输入目标字高并点「确定」");
            self.push_history(self.status.clone());
            return;
        }
        if matches!(op, Extract) {
            let res = match self.editor.session.doc() {
                Ok(d) => {
                    let hs = if handles.is_empty() { None } else { Some(handles.as_slice()) };
                    let rows = crate::ops2d::extract_text_rows(d, hs);
                    if rows.is_empty() {
                        Err("图中（或选区里）没有可提取的文字".to_string())
                    } else {
                        (|| -> Result<(usize, std::path::PathBuf), String> {
                            let dir = palpa_dwg::writeback::workspace_root().join("out/txt");
                            std::fs::create_dir_all(&dir)
                                .map_err(|e| format!("创建 {} 失败：{e}", dir.display()))?;
                            let stamp = std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .map(|x| x.as_secs())
                                .unwrap_or(0);
                            let path = dir.join(format!("text-extract-{stamp}.txt"));
                            let mut body = String::from("value\tx\ty\n");
                            for (v, x, y) in &rows {
                                body.push_str(&format!(
                                    "{}\t{:.1}\t{:.1}\n",
                                    v.replace('\n', " ").replace('\r', " "),
                                    x,
                                    y
                                ));
                            }
                            std::fs::write(&path, body).map_err(|e| format!("写入失败：{e}"))?;
                            Ok((rows.len(), path))
                        })()
                    }
                }
                Err(e) => Err(format!("画布文档不可用：{e}")),
            };
            self.status = match res {
                Ok((n, path)) => {
                    self.log_event(serde_json::json!({ "kind": "text_extract", "count": n, "file": path.display().to_string() }));
                    format!("文字提取：{n} 条文字（值/x/y）已写入 {}（TSV，UTF-8）", path.display())
                }
                Err(e) => format!("{label}（{command}）：未执行（{e}）"),
            };
            self.push_history(self.status.clone());
            return;
        }
        if handles.is_empty() {
            self.no_selection_status(label, command, "文字对象（TEXT / MTEXT）");
            return;
        }
        let mut outcome: Result<String, String> = Err("画布未就绪".into());
        let committed = palpa_tx!(self, label, |d| {
            let cad = self.cad_doc.as_mut();
            let r = match op {
                SnapRotation => {
                    let (n, notes) = crate::ops2d::snap_text_rotations(d, cad, &handles, 5.0);
                    if n == 0 {
                        Err("所选文字转角都不在 5° 正交容差内（或已经是 0/90/180/270°）".to_string())
                    } else {
                        Ok(format!("转角自纠：{n} 个文字归正交（±5° 容差）：{}", notes.join("，")))
                    }
                }
                ConvertKind => crate::ops2d::convert_text_kinds(d, cad, &handles).map(|(a, b)| {
                    format!("文字转化：TEXT→MTEXT {a} 个，MTEXT→TEXT {b} 个（基础 CAD 单行/多行互转，新句柄画布与 DWG 一致）")
                }),
                Merge => crate::ops2d::merge_texts(d, cad, &handles).map(|(n, h)| {
                    format!("文字合并：{n} 个文字合并为 1 个 MTEXT（段落用 \\P，新句柄 0x{h:X}）")
                }),
                T2S => crate::ops2d::traditional_to_simplified(d, cad, &handles).map(|(t, c)| {
                    format!("繁简转换：{t} 个文字共 {c} 字转为简体（内置常用繁简表，非全字库）")
                }),
                AddFrame => crate::ops2d::add_text_frames(d, cad, &handles, 0.2).map(|(f, l)| {
                    format!("文字加框：{f} 个文字外接框，共生成 {l} 条框线（同图层，画布与待保存 DWG 同步）")
                }),
                Swap => crate::ops2d::swap_two_texts(d, cad, &handles),
                CutMid => crate::ops2d::split_texts_mid(d, cad, &handles).map(|(s, a)| {
                    format!("文字打断：{s} 个文字按字符均分打断，新增 {a} 个文字（原文字留左半，后半为新文字）")
                }),
                ChangeAlign => crate::ops2d::normalize_text_base(d, cad, &handles).map(|n| {
                    format!("调字基点：{n} 个文字对齐基点统一到各自外接框左下角（TEXT→左/基线，MTEXT→左下；画布与待保存 DWG 同步）")
                }),
                EqualHeight | Extract => Err("内部错误：该操作应在前置分支处理".into()),
            };
            outcome = r;
            outcome.is_ok()
        });
        self.status = match (committed, outcome) {
            (true, Ok(msg)) => {
                self.log_event(serde_json::json!({ "kind": "text_op", "op": label, "selected": handles.len() }));
                msg
            }
            (_, Err(e)) => format!("{label}（{command}）：未执行（{e}）"),
            _ => format!("{label}（{command}）：未执行"),
        };
        self.push_history(self.status.clone());
    }

    fn run_line_op(&mut self, op: tianz_ui::LineOp, label: &str, command: &str) {
        let handles = self.selected_handles();
        if handles.is_empty() {
            let what = match op {
                tianz_ui::LineOp::ConnectHandrail => "2 条直线（扶手段）",
                _ => "至少 1 个图元（线/多段线）",
            };
            self.no_selection_status(label, command, what);
            return;
        }
        let mut outcome: Result<String, String> = Err("画布未就绪".into());
        let committed = palpa_tx!(self, label, |d| {
            let cad = self.cad_doc.as_mut();
            let r = match op {
                tianz_ui::LineOp::ConnectHandrail => crate::ops2d::connect_two_lines(d, cad, &handles, 5000.0),
                tianz_ui::LineOp::BoldCenter | tianz_ui::LineOp::BoldInward => {
                    crate::ops2d::set_lineweight(d, cad, &handles, 50).map(|n| {
                        format!("{label}：{n} 个图元线宽设为 0.50 mm（列表线宽，画布与待保存 DWG 同步；取消加粗可还原）")
                    })
                }
                tianz_ui::LineOp::BoldClear => crate::ops2d::clear_lineweight(d, cad, &handles).map(|n| {
                    format!("取消加粗：{n} 个图元线宽恢复 ByLayer")
                }),
            };
            outcome = r;
            outcome.is_ok()
        });
        self.status = match (committed, outcome) {
            (true, Ok(msg)) => {
                self.log_event(serde_json::json!({ "kind": "line_op", "op": label, "selected": handles.len() }));
                msg
            }
            (_, Err(e)) => format!("{label}（{command}）：未执行（{e}）"),
            _ => format!("{label}（{command}）：未执行"),
        };
        self.push_history(self.status.clone());
    }

    /// Start a click-placed 2D generator: open its small parameter window first.
    fn handle_tool2d(&mut self, alias: &'static str, label: &str, command: &str) {
        let Some(spec) = crate::tools2d::find(alias) else {
            self.status = format!("{label}（{command}）：工具未登记（内部错误）");
            self.push_history(self.status.clone());
            return;
        };
        self.place_job = None;
        self.dialog = None;
        let params = spec.params();
        self.tool_dlg = Some((spec, params));
        self.status = format!("{}（{command}）：在参数框确认后点「在画布放置」", spec.title);
        self.push_history(self.status.clone());
    }

    /// Parameter window for `tools2d` click generators (1–3 field values + optional text).
    fn tool_dialog_window(&mut self, ctx: &egui::Context) {
        let Some((spec, mut params)) = self.tool_dlg.take() else { return };
        let mut open = true;
        let mut do_place = false;
        let mut cancel = false;
        egui::Window::new(format!("{}（参数）", spec.title))
            .open(&mut open)
            .default_pos([280.0, 110.0])
            .default_width(420.0)
            .show(ctx, |ui| {
                tianz_ui::apply_theme(ui);
                ui.label(
                    egui::RichText::new(format!(
                        "{}（{} 点取点；生成标准 CAD 图元写入图层 {}，非原生参数化对象）",
                        spec.prompt, spec.clicks, spec.layer
                    ))
                    .small()
                    .color(TEXT_WEAK),
                );
                if spec.fields.is_empty() && spec.text_label.is_none() {
                    ui.label("该工具无需参数，直接点下方按钮后在画布取点。");
                }
                if !spec.fields.is_empty() {
                    egui::Grid::new("tool2d_grid").num_columns(2).show(ui, |ui| {
                        for (i, f) in spec.fields.iter().enumerate() {
                            row_drag(
                                ui,
                                &format!("{} ({})", f.label, f.unit),
                                &mut params.nums[i],
                                f.step,
                                f.min..=f.max,
                            );
                        }
                    });
                }
                if let Some(tl) = spec.text_label {
                    ui.horizontal(|ui| {
                        ui.label(tl);
                        ui.add(egui::TextEdit::singleline(&mut params.text).desired_width(240.0));
                    });
                }
                ui.separator();
                ui.horizontal(|ui| {
                    if tianz_ui::primary_button(ui, &format!("在画布放置（{} 点）", spec.clicks), true) {
                        do_place = true;
                    }
                    if ui.button("取消").clicked() {
                        cancel = true;
                    }
                });
            });
        if do_place {
            self.place_job = Some(PlaceJob::Tool2d(crate::tools2d::ToolPlace {
                spec,
                params,
                pts: Vec::new(),
            }));
            self.status = self
                .place_job
                .as_ref()
                .map(|j| j.prompt_text())
                .unwrap_or_default();
            self.push_history(format!("进入放置模式：{}", spec.title));
            self.log_event(serde_json::json!({ "kind": "tool2d_start", "tool": spec.alias, "layer": spec.layer }));
        } else if !cancel && open {
            self.tool_dlg = Some((spec, params));
        }
    }

    /// Numeric prompt window shared by selection tools and click-tool parameters.
    fn ask_window(&mut self, ctx: &egui::Context) {
        let Some(mut ask) = self.ask.take() else { return };
        let mut open = true;
        let mut ok = false;
        let mut cancel = false;
        egui::Window::new(ask.title.clone())
            .open(&mut open)
            .default_pos([320.0, 140.0])
            .default_width(360.0)
            .show(ctx, |ui| {
                tianz_ui::apply_theme(ui);
                ui.label(&ask.label);
                egui::Grid::new("ask_grid").num_columns(2).show(ui, |ui| {
                    row_drag(ui, &ask.unit, &mut ask.value, ask.step, ask.min..=ask.max);
                });
                ui.separator();
                ui.horizontal(|ui| {
                    if tianz_ui::primary_button(ui, "确定", true) {
                        ok = true;
                    }
                    if ui.button("取消").clicked() {
                        cancel = true;
                    }
                });
            });
        if ok {
            self.apply_ask(ask);
        } else if !cancel && open {
            self.ask = Some(ask);
        }
    }

    fn apply_ask(&mut self, ask: AskState) {
        match ask.action {
            AskAction::TextHeight => {
                let handles = self.selected_handles();
                let mut outcome: Result<String, String> = Err("画布未就绪".into());
                let committed = palpa_tx!(self, "统一字高", |d| {
                    match crate::ops2d::set_text_heights(d, self.cad_doc.as_mut(), &handles, ask.value) {
                        Ok(n) => {
                            outcome = Ok(format!("统一字高：{n} 个文字字高设为 {:.0} mm（画布与待保存 DWG 同步）", ask.value));
                            true
                        }
                        Err(e) => {
                            outcome = Err(e);
                            false
                        }
                    }
                });
                self.status = match (committed, outcome) {
                    (true, Ok(msg)) => msg,
                    (_, Err(e)) => format!("统一字高：未执行（{e}）"),
                    _ => "统一字高：未执行".into(),
                };
                self.push_history(self.status.clone());
            }
            AskAction::RedLineBack => self.apply_redline_back(ask.value.max(1.0)),
            AskAction::FilletRoad => self.apply_fillet_road(ask.value.max(1.0)),
            AskAction::SetScale => {
                self.annot_scale = ask.value.clamp(1.0, 1000.0).round();
                self.status = format!(
                    "当前比例：1:{:.0} 已设为会话标注比例（影响后续取点工具的字高换算说明；不改已有图元与原生对象）",
                    self.annot_scale
                );
                self.push_history(self.status.clone());
            }
        }
    }

    fn open_info(&mut self, title: &'static str, body: String) {
        self.status = format!("{title}：见信息窗口");
        self.info_win = Some((title, body));
    }

    fn info_window(&mut self, ctx: &egui::Context) {
        let Some((title, body)) = self.info_win.clone() else { return };
        let mut open = true;
        let mut close = false;
        egui::Window::new(format!("{title}"))
            .open(&mut open)
            .default_pos([360.0, 150.0])
            .default_width(460.0)
            .show(ctx, |ui| {
                tianz_ui::apply_theme(ui);
                ui.label(egui::RichText::new(body.as_str()).color(TEXT));
                ui.separator();
                if tianz_ui::primary_button(ui, "关闭", true) {
                    close = true;
                }
            });
        if close || !open {
            self.info_win = None;
        }
    }

    fn run_ui_op(&mut self, kind: &'static str, label: &str, command: &str) {
        match kind {
            "TPScale" => {
                self.ask = Some(AskState {
                    title: "当前比例".into(),
                    label: format!("比例分母 N（当前会话比例 1:{:.0}）", self.annot_scale),
                    unit: "1/N".into(),
                    value: self.annot_scale,
                    min: 1.0,
                    max: 1000.0,
                    step: 5.0,
                    action: AskAction::SetScale,
                });
                self.status = format!("{label}（{command}）：在弹窗里输入比例分母并点「确定」");
                self.push_history(self.status.clone());
            }
            "TCustomize" => self.open_info(
                "自定义",
                "Palpa 界面：左侧目录面板（可拖宽）、右侧特性/原生字段面板、底部命令栏；内层保留完整 CADCraft 原生界面（工具栏、图层面板、命令行）。\n\n· 命令栏支持中文名或 T* 别名（如 绘制墙体 / TgWall / PLINE）。\n· 取点工具在参数窗确认后点击画布（1–3 点，Esc/右键退出）。\n· 工具栏/菜单自定义不在本命令接入范围（原天正自定义对话框 5185 属纯配置 UI）。"
                    .into(),
            ),
            "TSetWinLab" => {
                let n_open = self.objects.iter().filter(|o| o.class == "TCH_OPENING").count();
                self.open_info(
                    "编号设置",
                    format!(
                        "当前图中 TCH_OPENING 门窗实例 {} 个。\n\nPalpa 现有规则：\n· 编号在「门窗」参数框的「编号」字段填写，写入 palpa_number；批量放置自动追加 -1/-2/-3 后缀。\n· 原生 TCH_OPENING.v9 的 s198/pt180 编号字符串字段语义尚未实证，未写入原生位流。\n· 编号复位/后缀/翻转/归整/检查/门窗表等仍归未接入（N2/G），见 docs/CATALOG-321-INVENTORY.md。",
                        n_open
                    ),
                );
            }
            "TCurTips" => self.open_info(
                "日积月累",
                "· 左栏彩色 ▌ = 原生/参数/工具接入；↗ = 转发 CADCraft 内置命令；灰色 = 未接入（悬停或点击看判定桶与原因）。\n· 墙体/门窗/柱/楼梯参数框可改选中对象并写回原生 TCH 位流；另存 DWG 永远生成新文件不覆盖原图。\n· 「规划排房」从选中 TCH_SPACE 房间播种排房带。\n· 2D 对齐/文字/剖面/场地工具是标准 CAD 图元，不是原生天正对象。".into(),
            ),
            "TAbout" => {
                let wired_n = self.categories.iter().flat_map(|c| c.commands.iter())
                    .filter(|c| tianz_ui::wired(&c.command).is_some()).count();
                let fwd_n = self.categories.iter().flat_map(|c| c.commands.iter())
                    .filter(|c| tianz_ui::wired(&c.command).is_none() && forward::forward_for(&c.command).is_some()).count();
                let total: usize = self.categories.iter().map(|c| c.commands.len()).sum();
                self.open_info(
                    "版本信息",
                    format!(
                        "Palpa desktop 0.1.0（macOS arm64）\n引擎：CADCraft egui 1.4.7 + palpa-dwg / palpa-codec / palpa-schema / palpa-plan\n\n命令目录：{total} 条 = 原生/工具/参数 {wired_n} + 转发 {fwd_n} + 未接入 {}（triage.rs 逐条说明）\n\n原生 TCH 写回：main + v9 sv 文本流三流重拼 + 逐位自校验；另存不覆盖原图。",
                        total.saturating_sub(wired_n + fwd_n)
                    ),
                );
            }
            "TReportBug" => self.open_info(
                "问题报告",
                "问题反馈：请在 https://github.com/Dorian-EAI/palpa 提交 Issue。\n\n请附：\n· 触发的命令别名/中文名与参数；\n· 能复现的 DWG 样本（或最小图元集）；\n· 另存 DWG 同目录生成的 *.changes.json 修改清单；\n· 文字提取/坐标表输出在 out/txt 与 out/ 下。".into(),
            ),
            _ => {
                self.status = format!("{label}（{command}）：未知界面命令");
                self.push_history(self.status.clone());
            }
        }
    }

    fn run_sel_op(&mut self, op: tianz_ui::SelOp, label: &str, command: &str) {
        use tianz_ui::SelOp::*;
        let handles = self.selected_handles();
        if handles.is_empty() {
            let what = match op {
                IntersectBreak => "至少 2 条直线",
                Outline => "至少 1 个图元",
            };
            self.no_selection_status(label, command, what);
            return;
        }
        match op {
            IntersectBreak => {
                let mut outcome: Result<(usize, usize), String> = Err("画布未就绪".into());
                let committed = palpa_tx!(self, label, |d| {
                    match crate::ops2d::split_lines_at_intersections(d, self.cad_doc.as_mut(), &handles) {
                        Ok(v) => {
                            outcome = Ok(v);
                            true
                        }
                        Err(e) => {
                            outcome = Err(e);
                            false
                        }
                    }
                });
                self.status = match (committed, outcome) {
                    (true, Ok((n, added))) => format!(
                        "交点打断：{n} 条直线在内部交点处打断，新增 {added} 条线段（原句柄保留首段；画布与待保存 DWG 句柄同步）"
                    ),
                    (_, Err(e)) => format!("{label}（{command}）：未执行（{e}）"),
                    _ => format!("{label}（{command}）：未执行"),
                };
                self.push_history(self.status.clone());
            }
            Outline => {
                let pts: Vec<(f64, f64)> = match self.editor.session.doc() {
                    Ok(d) => {
                        let mut v = Vec::new();
                        if let Some(store) = d.space(&palpa_cad::doc::Space::Model) {
                            for &h in &handles {
                                if let Some(e) = store.get(palpa_cad::doc::Handle(h)) {
                                    let b = palpa_cad::doc::entity_bounds(d, e, 0);
                                    if !b.is_empty() {
                                        v.push((b.min.x, b.min.y));
                                        v.push((b.max.x, b.min.y));
                                        v.push((b.max.x, b.max.y));
                                        v.push((b.min.x, b.max.y));
                                    }
                                }
                            }
                        }
                        v
                    }
                    Err(_) => Vec::new(),
                };
                let hull = crate::tools2d::convex_hull(&pts);
                if hull.len() < 3 {
                    self.status = format!("{label}（{command}）：所选图元不足 3 个不同顶点，无法生成轮廓");
                    self.push_history(self.status.clone());
                    return;
                }
                let layer = "PALPA_OUTLINE".to_string();
                let mut prims: Vec<(String, crate::symbols::Prim)> = Vec::new();
                for i in 0..hull.len() {
                    let a = hull[i];
                    let b = hull[(i + 1) % hull.len()];
                    prims.push((layer.clone(), crate::symbols::Prim::Line([a.0, a.1], [b.0, b.1])));
                }
                prims.push((
                    layer.clone(),
                    crate::symbols::Prim::Text {
                        x: hull[0].0,
                        y: hull[0].1,
                        h: 300.0,
                        value: "搜索轮廓（所选图元外接框凸包）".into(),
                    },
                ));
                let mut inst_opt = None;
                let _ = palpa_tx!(self, label, |d| {
                    inst_opt = Some(crate::symbols::emit(d, self.cad_doc.as_mut(), "搜索轮廓", hull[0], &prims));
                    true
                });
                if let Some(inst) = inst_opt {
                    self.sym_instances.push(inst);
                    self.status = format!(
                        "搜索轮廓：{} 个所选图元 → 凸包 {} 边写入图层 {layer}（标准几何；非布尔并外轮廓）",
                        handles.len(),
                        hull.len()
                    );
                } else {
                    self.status = format!("{label}（{command}）：未执行（画布未就绪）");
                }
                self.push_history(self.status.clone());
            }
        }
    }

    /// 门窗填墙 (TFillOpening): remove the selected native TCH_OPENING (wall face
    /// lines stay continuous in the base drawing, so the opening is filled back).
    fn fill_selected_opening(&mut self, label: &str, command: &str) {
        let Some(i) = self.selected.filter(|i| *i < self.objects.len()) else {
            self.no_selection_status(label, command, "一个门窗对象（TCH_OPENING）");
            return;
        };
        if self.objects[i].class != "TCH_OPENING" {
            self.status = format!(
                "{label}（{command}）：先选中一个门窗对象（当前选中的是 {}）",
                self.objects[i].class
            );
            self.push_history(self.status.clone());
            return;
        }
        let handle = self.objects[i].handle.clone();
        let was_new = self.objects[i].is_new;
        self.confirm_delete = Some(handle.clone());
        self.delete_selected_confirmed();
        self.status = format!(
            "门窗填墙：已移除 {} {} 的原生记录/叠加几何（{}；墙体双线保留即填回洞口），点「另存 DWG」写出副本",
            label,
            handle,
            if was_new { "新建标准几何，无原生 TCH 记录" } else { "TCH_OPENING 原生记录已从待保存 DWG 移除" }
        );
        self.push_history(self.status.clone());
    }

    /// 墙体平行生线 (TWall2Curve): two auxiliary lines offset at the wall faces,
    /// extended 600 mm past both wall ends.
    fn wall_parallel_lines(&mut self, label: &str, command: &str) {
        let Some(i) = self.selected.filter(|i| *i < self.objects.len()) else {
            self.no_selection_status(label, command, "一条墙（TCH_WALL / TCH_CURTAIN_WALL）");
            return;
        };
        let o_class = self.objects[i].class.clone();
        let o_handle = self.objects[i].handle.clone();
        if !matches!(o_class.as_str(), "TCH_WALL" | "TCH_CURTAIN_WALL") {
            self.status = format!("{label}（{command}）：先选中一条墙（当前选中的是 {o_class}）");
            self.push_history(self.status.clone());
            return;
        }
        let Some(w) = self.objects[i].wall.clone() else {
            self.status = format!("{label}（{command}）：该墙对象没有可用的轴线几何");
            self.push_history(self.status.clone());
            return;
        };
        let (sx, sy, ex, ey) = (w.start[0], w.start[1], w.end[0], w.end[1]);
        let (dx, dy) = (ex - sx, ey - sy);
        let len = dx.hypot(dy);
        if len < 1.0 {
            self.status = format!("{label}（{command}）：墙长为 0");
            self.push_history(self.status.clone());
            return;
        }
        let (ux, uy) = (dx / len, dy / len);
        let (nx, ny) = (-uy, ux);
        let ext = 600.0;
        let mut prims: Vec<(String, crate::symbols::Prim)> = Vec::new();
        let layer = "PALPA_AUX".to_string();
        for off in [w.faces[0].abs().max(1.0), -w.faces[1].abs().max(1.0)] {
            let a = [sx + nx * off - ux * ext, sy + ny * off - uy * ext];
            let b = [ex + nx * off + ux * ext, ey + ny * off + uy * ext];
            prims.push((layer.clone(), crate::symbols::Prim::Line(a, b)));
        }
        let mut inst_opt = None;
        let _ = palpa_tx!(self, label, |d| {
            inst_opt = Some(crate::symbols::emit(d, self.cad_doc.as_mut(), "墙平行生线", (sx, sy), &prims));
            true
        });
        if let Some(inst) = inst_opt {
            self.sym_instances.push(inst);
            self.status = format!(
                "平行生线：沿墙 {} 两侧宽（{:.0}/{:.0}）偏移生成 2 条辅助线，两端各出头 {ext:.0} mm（图层 {layer}，标准几何，画布+DWG 同步）",
                o_handle, w.faces[0], w.faces[1]
            );
        } else {
            self.status = format!("{label}（{command}）：未执行（画布未就绪）");
        }
        self.push_history(self.status.clone());
    }

    /// 柱齐墙边 (TAlignColu): translate the selected native TCH_COLUMN so its
    /// nearest outline edge touches the closest TCH_WALL face; updates o*_pt*
    /// and patches the native column record (self-verified).
    fn align_column_to_wall(&mut self, label: &str, command: &str) {
        let Some(i) = self.selected.filter(|i| *i < self.objects.len()) else {
            self.no_selection_status(label, command, "一根柱（TCH_COLUMN）");
            return;
        };
        if self.objects[i].class != "TCH_COLUMN" {
            self.status = format!(
                "{label}（{command}）：先选中一根柱（当前选中的是 {}）",
                self.objects[i].class
            );
            self.push_history(self.status.clone());
            return;
        }
        let mut col_pts: Vec<(f64, f64)> = crate::tianz::column_point_entries(&self.objects[i].fields)
            .into_iter()
            .map(|(_, p)| (p[0], p[1]))
            .collect();
        if col_pts.is_empty() {
            if let Some(crate::tianz::ColumnOutline::Poly(pts)) = &self.objects[i].outline {
                col_pts = pts.clone();
            }
        }
        let center = self.objects[i]
            .anchor
            .or_else(|| self.objects[i].outline.as_ref().map(|o| o.center()))
            .unwrap_or((0.0, 0.0));
        if col_pts.is_empty() {
            self.status = format!("{label}（{command}）：该柱没有可移动的轮廓顶点");
            self.push_history(self.status.clone());
            return;
        }
        // nearest wall axis
        let mut best: Option<(f64, usize, [f64; 2], [f64; 2], [f64; 2])> = None;
        for (j, o) in self.objects.iter().enumerate() {
            let Some(w) = &o.wall else { continue };
            let (ax, ay, bx, by) = (w.start[0], w.start[1], w.end[0], w.end[1]);
            let (dx, dy) = (bx - ax, by - ay);
            let l2 = dx * dx + dy * dy;
            if l2 < 1e-6 {
                continue;
            }
            let t = (((center.0 - ax) * dx + (center.1 - ay) * dy) / l2).clamp(0.0, 1.0);
            let d = (center.0 - (ax + dx * t)).hypot(center.1 - (ay + dy * t));
            if best.as_ref().map_or(true, |b| d < b.0) {
                best = Some((d, j, [ax, ay], [bx, by], [w.faces[0], w.faces[1]]));
            }
        }
        let Some((dist, wj, ws, we, faces)) = best else {
            self.status = format!("{label}（{command}）：图中没有可对齐的墙体");
            self.push_history(self.status.clone());
            return;
        };
        let Some((dx, dy)) = crate::ops2d::column_align_delta(&col_pts, center, (ws[0], ws[1]), (we[0], we[1]), faces) else {
            self.status = format!("{label}（{command}）：墙体几何退化，无法计算对齐");
            self.push_history(self.status.clone());
            return;
        };
        if dx.hypot(dy) < 1e-6 {
            self.status = format!("{label}（{command}）：柱已齐墙边（最近墙 {}，距离 {:.0} mm）", self.objects[wj].handle, dist);
            self.push_history(self.status.clone());
            return;
        }
        let undo_pre = self.capture_native_snap();
        // move outline points & fields
        let moved = {
            let o = &mut self.objects[i];
            for (key, p) in crate::tianz::column_point_entries(&o.fields) {
                o.fields.insert(
                    key,
                    serde_json::json!([p[0] + dx, p[1] + dy]),
                );
            }
            if let Some(crate::tianz::ColumnOutline::Poly(pts)) = &mut o.outline {
                for p in pts.iter_mut() {
                    p.0 += dx;
                    p.1 += dy;
                }
            } else if let Some(crate::tianz::ColumnOutline::Circle { cx, cy, .. }) = &mut o.outline {
                *cx += dx;
                *cy += dy;
            }
            let (nx, ny) = (center.0 + dx, center.1 + dy);
            o.anchor = Some((nx, ny));
            if o.fields.contains_key("insert_x") {
                o.fields.insert("insert_x".into(), serde_json::json!(nx));
            }
            if o.fields.contains_key("insert_y") {
                o.fields.insert("insert_y".into(), serde_json::json!(ny));
            }
            o.modified = true;
            (nx, ny)
        };
        let mut patched = false;
        let mut failed = String::new();
        if let Some(doc) = self.cad_doc.as_mut() {
            let ov = live::native_overrides_for(&self.objects[i]);
            if !ov.is_empty() {
                let target = self.objects[i]
                    .edit
                    .native_tch_handle
                    .clone()
                    .unwrap_or_else(|| self.objects[i].handle.clone());
                match palpa_dwg::writeback::patch_custom_entity(doc, &target, &crate::tianz::schema_dir(), &ov) {
                    Ok(rep) => patched = !rep.changed.is_empty(),
                    Err(e) => failed = e,
                }
            }
        }
        let wh = self.objects[wj].handle.clone();
        self.status = format!(
            "柱齐墙边：柱 {} 平移 ({dx:.0}, {dy:.0}) → 新中心 ({:.0}, {:.0})，贴靠最近墙 {wh}（轴距 {dist:.0} mm）；原生轮廓点已更新{}",
            self.objects[i].handle,
            moved.0,
            moved.1,
            if patched {
                "并 patch_custom_entity 自校验写回".to_string()
            } else if failed.is_empty() {
                "（无原生记录，仅画布/字段）".to_string()
            } else {
                format!("，但原生写回失败：{failed}")
            }
        );
        self.log_event(serde_json::json!({
            "kind": "align_column", "column": self.objects[i].handle, "wall": wh, "dx": dx, "dy": dy, "patched": patched
        }));
        self.record_native_only_undo("柱齐墙边", undo_pre);
        self.push_history(self.status.clone());
    }

    fn start_fillet_road(&mut self, label: &str, command: &str) {
        let handles = self.selected_handles();
        let lines = match self.editor.session.doc() {
            Ok(d) => palpa_cad::model_entities(d)
                .into_iter()
                .filter(|(h, k)| handles.contains(&h.0) && matches!(k, palpa_cad::doc::EntityKind::Line(_)))
                .count(),
            Err(_) => 0,
        };
        if lines < 2 {
            self.status = format!(
                "{label}（{command}）：请先在画布选中 2 条直线（当前选中 {} 条直线），再执行",
                lines
            );
            self.push_history(self.status.clone());
            return;
        }
        self.ask = Some(AskState {
            title: "道路圆角".into(),
            label: "圆角半径（mm；两直线夹角需非平行且半径不超过可用长度）".into(),
            unit: "mm".into(),
            value: 6000.0,
            min: 100.0,
            max: 100000.0,
            step: 500.0,
            action: AskAction::FilletRoad,
        });
        self.status = format!("{label}（{command}）：在弹窗里输入圆角半径并点「确定」");
        self.push_history(self.status.clone());
    }

    fn apply_fillet_road(&mut self, radius: f64) {
        let handles = self.selected_handles();
        let mut outcome: Result<String, String> = Err("画布未就绪".into());
        let committed = palpa_tx!(self, "道路圆角", |d| {
            match crate::ops2d::fillet_two_lines(d, self.cad_doc.as_mut(), &handles, radius) {
                Ok(msg) => {
                    outcome = Ok(msg);
                    true
                }
                Err(e) => {
                    outcome = Err(e);
                    false
                }
            }
        });
        self.status = match (committed, outcome) {
            (true, Ok(msg)) => {
                self.log_event(serde_json::json!({ "kind": "fillet_road", "radius": radius }));
                msg
            }
            (_, Err(e)) => format!("道路圆角：未执行（{e}）"),
            _ => "道路圆角：未执行".into(),
        };
        self.push_history(self.status.clone());
    }

    fn apply_redline_back(&mut self, dist: f64) {
        let mut outcome: Result<String, String> = Err("画布未就绪".into());
        let mut inst_opt = None;
        let committed = palpa_tx!(self, "红线退让", |d| {
            let Some((x0, y0, x1, y1)) = crate::tools2d::redline_bbox(d) else {
                outcome = Err("SITE_REDLINE 图层没有红线（先执行「场地红线」）".into());
                return false;
            };
            let (ix0, iy0, ix1, iy1) = (x0 + dist, y0 + dist, x1 - dist, y1 - dist);
            if ix1 - ix0 < 500.0 || iy1 - iy0 < 500.0 {
                outcome = Err(format!(
                    "退让 {dist:.0} mm 后内缩过小（红线 {:.0}×{:.0} mm）",
                    x1 - x0,
                    y1 - y0
                ));
                return false;
            }
            let layer = crate::tools2d::L_REDLINE_BACK.to_string();
            let mut prims: Vec<(String, crate::symbols::Prim)> = Vec::new();
            for (a, b) in [([ix0, iy0], [ix1, iy0]), ([ix1, iy0], [ix1, iy1]), ([ix1, iy1], [ix0, iy1]), ([ix0, iy1], [ix0, iy0])] {
                prims.push((layer.clone(), crate::symbols::Prim::Line(a, b)));
            }
            prims.push((
                layer.clone(),
                crate::symbols::Prim::CenterText {
                    cx: (ix0 + ix1) / 2.0,
                    cy: (iy0 + iy1) / 2.0,
                    h: 320.0,
                    value: format!("退让 {:.0}", dist),
                },
            ));
            inst_opt = Some(crate::symbols::emit(d, self.cad_doc.as_mut(), "红线退让", (ix0, iy0), &prims));
            outcome = Ok(format!(
                "红线退让：原红线 {:.0}×{:.0} 内缩 {dist:.0} mm → {:.0}×{:.0}，写入图层 {layer}（标准几何，画布+DWG）",
                x1 - x0,
                y1 - y0,
                ix1 - ix0,
                iy1 - iy0
            ));
            true
        });
        self.status = match (committed, outcome) {
            (true, Ok(msg)) => {
                if let Some(inst) = inst_opt {
                    self.sym_instances.push(inst);
                }
                msg
            }
            (_, Err(e)) => format!("红线退让：未执行（{e}）"),
            _ => "红线退让：未执行".into(),
        };
        self.push_history(self.status.clone());
    }

    fn run_site_op(&mut self, op: tianz_ui::SiteOp, label: &str, command: &str) {
        use tianz_ui::SiteOp::*;
        match op {
            HatchArea => {
                let sel = self.selected_handles();
                let res = match self.editor.session.doc() {
                    Ok(d) => {
                        let hs = if sel.is_empty() { None } else { Some(sel.as_slice()) };
                        let (n, area) = crate::tools2d::hatch_area_m2(d, hs);
                        if n == 0 {
                            Ok(if sel.is_empty() {
                                "填充面积：图中没有 HATCH 填充对象".to_string()
                            } else {
                                "填充面积：选区内没有 HATCH 填充对象".to_string()
                            })
                        } else {
                            Ok(format!(
                                "填充面积：{} HATCH {} 个，总面积 {area:.2} m²（边界顶点 shoelace；外环加/内孔减，弧段按弦近似）",
                                if sel.is_empty() { "全部" } else { "选中" },
                                n
                            ))
                        }
                    }
                    Err(e) => Err(format!("画布文档不可用：{e}")),
                };
                self.status = res.unwrap_or_else(|e| format!("{label}（{command}）：{e}"));
                self.push_history(self.status.clone());
            }
            ProjectArea => {
                let mut rows: Vec<(String, String, f64)> = Vec::new();
                let mut anchors: Vec<(f64, f64)> = Vec::new();
                for o in &self.objects {
                    if o.class != "TCH_SPACE" {
                        continue;
                    }
                    let name = tianz_ui::json_text_of(o.fields.get("s158")).unwrap_or_default();
                    let num = tianz_ui::json_text_of(o.fields.get("s150")).unwrap_or_default();
                    let area = tianz_ui_room_area(o).unwrap_or(0.0);
                    rows.push((if name.trim().is_empty() { "未命名".into() } else { name }, num, area));
                    if let Some(a) = o.anchor {
                        anchors.push(a);
                    }
                }
                if rows.is_empty() || anchors.is_empty() {
                    self.status = format!("{label}（{command}）：图中没有带锚点的原生房间（TCH_SPACE）");
                    self.push_history(self.status.clone());
                    return;
                }
                let min_x = anchors.iter().map(|a| a.0).fold(f64::INFINITY, f64::min);
                let min_y = anchors.iter().map(|a| a.1).fold(f64::INFINITY, f64::min);
                let x0 = min_x;
                let top = min_y - 3500.0;
                let cols = [0.0, 1200.0, 3200.0, 6800.0, 10000.0];
                let rh = 650.0;
                let n = rows.len();
                let total_area: f64 = rows.iter().map(|r| r.2).sum();
                let bottom = top - rh * (n as f64 + 2.0);
                let layer = "PALPA_TABLE".to_string();
                let mut prims: Vec<(String, crate::symbols::Prim)> = Vec::new();
                for r in 0..=n + 2 {
                    let y = top - rh * r as f64;
                    prims.push((layer.clone(), crate::symbols::Prim::Line([x0 + cols[0], y], [x0 + cols[4], y])));
                }
                for c in cols {
                    prims.push((layer.clone(), crate::symbols::Prim::Line([x0 + c, top], [x0 + c, bottom])));
                }
                let mut cell = |c: usize, r: usize, s: &str, h: f64| {
                    prims.push((
                        layer.clone(),
                        crate::symbols::Prim::Text {
                            x: x0 + cols[c] + 80.0,
                            y: top - rh * r as f64 - rh * 0.74,
                            h,
                            value: s.to_string(),
                        },
                    ));
                };
                cell(0, 0, "序号", 280.0);
                cell(1, 0, "编号", 280.0);
                cell(2, 0, "房间", 280.0);
                cell(3, 0, "面积 (m²)", 280.0);
                for (idx, (name, num, area)) in rows.iter().enumerate() {
                    let r = idx + 1;
                    cell(0, r, &format!("{}", idx + 1), 250.0);
                    cell(1, r, num, 250.0);
                    cell(2, r, name, 250.0);
                    cell(3, r, &format!("{area:.2}"), 250.0);
                }
                cell(0, n + 1, "合计", 280.0);
                cell(2, n + 1, &format!("{} 个房间", n), 260.0);
                cell(3, n + 1, &format!("{total_area:.2}"), 280.0);
                let mut inst_opt = None;
                let _ = palpa_tx!(self, label, |d| {
                    inst_opt = Some(crate::symbols::emit(d, self.cad_doc.as_mut(), "住宅面积表", (x0, top), &prims));
                    true
                });
                if let Some(inst) = inst_opt {
                    self.sym_instances.push(inst);
                    self.status = format!(
                        "住宅面积：由 {n} 个原生 TCH_SPACE 实算面积汇总为表格（合计 {total_area:.2} m²，图层 {layer}，普通线+文字，画布+DWG 同步）"
                    );
                } else {
                    self.status = format!("{label}（{command}）：未执行（画布未就绪）");
                }
                self.push_history(self.status.clone());
            }
            RoofLine => {
                let mut pts: Vec<(f64, f64)> = Vec::new();
                for o in &self.objects {
                    if let Some(w) = &o.wall {
                        pts.push((w.start[0], w.start[1]));
                        pts.push((w.end[0], w.end[1]));
                    }
                }
                let hull = crate::tools2d::convex_hull(&pts);
                if hull.len() < 3 {
                    self.status = format!("{label}（{command}）：需至少 3 个墙轴线端点（当前 {} 个）", pts.len());
                    self.push_history(self.status.clone());
                    return;
                }
                let layer = "ROOF".to_string();
                let mut prims: Vec<(String, crate::symbols::Prim)> = Vec::new();
                for i in 0..hull.len() {
                    let a = hull[i];
                    let b = hull[(i + 1) % hull.len()];
                    prims.push((layer.clone(), crate::symbols::Prim::Line([a.0, a.1], [b.0, b.1])));
                }
                prims.push((
                    layer.clone(),
                    crate::symbols::Prim::Text { x: hull[0].0, y: hull[0].1, h: 320.0, value: "屋顶线（墙轴线凸包）".into() },
                ));
                let mut inst_opt = None;
                let _ = palpa_tx!(self, label, |d| {
                    inst_opt = Some(crate::symbols::emit(d, self.cad_doc.as_mut(), "搜屋顶线", hull[0], &prims));
                    true
                });
                if let Some(inst) = inst_opt {
                    self.sym_instances.push(inst);
                    self.status = format!(
                        "搜屋顶线：由 {} 个墙轴线端点求凸包 {} 边写入图层 {layer}（标准几何，非三维屋顶）",
                        pts.len(), hull.len()
                    );
                } else {
                    self.status = format!("{label}（{command}）：未执行（画布未就绪）");
                }
                self.push_history(self.status.clone());
            }
            ParkingStatistic | TreeCount => {
                let res = match self.editor.session.doc() {
                    Ok(d) => {
                        if matches!(op, ParkingStatistic) {
                            let n = crate::tools2d::parking_label_count(d);
                            if n == 0 {
                                Ok("车位统计：SITE_PARKING 图层暂无编号车位（先用「车位布置」生成）".to_string())
                            } else {
                                Ok(format!("车位统计：SITE_PARKING 图层共 {n} 个编号车位（按编号文字计）"))
                            }
                        } else {
                            let n = crate::tools2d::tree_count(d);
                            if n == 0 {
                                Ok("树木统计：SITE_TREE 图层暂无树木符号".to_string())
                            } else {
                                Ok(format!("树木统计：SITE_TREE 图层共 {n} 株乔木（按树冠圆计）"))
                            }
                        }
                    }
                    Err(e) => Err(format!("画布文档不可用：{e}")),
                };
                self.status = res.unwrap_or_else(|e| format!("{label}（{command}）：{e}"));
                self.push_history(self.status.clone());
            }
            ParkingNumber => {
                let mut outcome: Result<usize, String> = Err("画布未就绪".into());
                let committed = palpa_tx!(self, label, |d| {
                    match crate::tools2d::renumber_parking(d, self.cad_doc.as_mut()) {
                        Ok(n) => {
                            outcome = Ok(n);
                            true
                        }
                        Err(e) => {
                            outcome = Err(e);
                            false
                        }
                    }
                });
                self.status = match (committed, outcome) {
                    (true, Ok(n)) => format!("车位编号：{n} 个车位编号已按从上到下、从左到右重排为 1..{n}（画布与待保存 DWG 同步）"),
                    (_, Err(e)) => format!("{label}（{command}）：未执行（{e}）"),
                    _ => format!("{label}（{command}）：未执行"),
                };
                self.push_history(self.status.clone());
            }
            ParkingDelete => {
                let mut outcome: Result<(usize, usize), String> = Err("画布未就绪".into());
                let committed = palpa_tx!(self, label, |d| {
                    let hs = crate::tools2d::layer_entity_handles(d, crate::tools2d::L_PARKING);
                    for h in &hs {
                        d.remove_entity(palpa_cad::doc::Handle(*h));
                    }
                    let native = self
                        .cad_doc
                        .as_mut()
                        .map(|doc| palpa_dwg::writeback::remove_native_entities_on_layer(doc, crate::tools2d::L_PARKING))
                        .unwrap_or(0);
                    outcome = Ok((hs.len(), native));
                    true
                });
                self.status = match (committed, outcome) {
                    (true, Ok((0, 0))) => format!("{label}：SITE_PARKING 图层没有车位可删除"),
                    (true, Ok((c, n))) => format!("删除车位：画布移除 {c} 个图元，待保存 DWG 移除 {n} 个（仅 SITE_PARKING 图层）"),
                    (_, Err(e)) => format!("{label}（{command}）：未执行（{e}）"),
                    _ => format!("{label}（{command}）：未执行"),
                };
                self.push_history(self.status.clone());
            }
            RedLineBack => {
                let has = match self.editor.session.doc() {
                    Ok(d) => crate::tools2d::redline_bbox(d).is_some(),
                    Err(_) => false,
                };
                if !has {
                    self.status = format!("{label}（{command}）：画布 SITE_REDLINE 图层没有红线（先执行「场地红线」）");
                    self.push_history(self.status.clone());
                    return;
                }
                self.ask = Some(AskState {
                    title: "红线退让".into(),
                    label: "退让距离（红线四边内缩，mm）".into(),
                    unit: "mm".into(),
                    value: 3000.0,
                    min: 100.0,
                    max: 50000.0,
                    step: 200.0,
                    action: AskAction::RedLineBack,
                });
                self.status = format!("{label}（{command}）：在弹窗里输入退让距离并点「确定」");
                self.push_history(self.status.clone());
            }
            BuildOutline => {
                let mut pts: Vec<(f64, f64)> = Vec::new();
                for o in &self.objects {
                    if let Some(w) = &o.wall {
                        pts.push((w.start[0], w.start[1]));
                        pts.push((w.end[0], w.end[1]));
                    }
                }
                let hull = crate::tools2d::convex_hull(&pts);
                if hull.len() < 3 {
                    self.status = format!("{label}（{command}）：需至少 3 个墙轴线端点（当前 {} 个）", pts.len());
                    self.push_history(self.status.clone());
                    return;
                }
                let layer = crate::tools2d::L_OUTLINE.to_string();
                let mut prims: Vec<(String, crate::symbols::Prim)> = Vec::new();
                for i in 0..hull.len() {
                    let a = hull[i];
                    let b = hull[(i + 1) % hull.len()];
                    prims.push((layer.clone(), crate::symbols::Prim::Line([a.0, a.1], [b.0, b.1])));
                }
                prims.push((
                    layer.clone(),
                    crate::symbols::Prim::Text { x: hull[0].0, y: hull[0].1, h: 350.0, value: "建筑轮廓（墙轴线凸包）".into() },
                ));
                let mut inst_opt = None;
                let _ = palpa_tx!(self, label, |d| {
                    inst_opt = Some(crate::symbols::emit(d, self.cad_doc.as_mut(), "建筑轮廓", hull[0], &prims));
                    true
                });
                if let Some(inst) = inst_opt {
                    self.sym_instances.push(inst);
                    self.status = format!(
                        "建筑轮廓：由 {} 个墙轴线端点计算凸包 {} 边，写入图层 {layer}（标准几何，画布+DWG 同步）",
                        pts.len(),
                        hull.len()
                    );
                } else {
                    self.status = format!("{label}（{command}）：未执行（画布未就绪）");
                }
                self.push_history(self.status.clone());
            }
            CoordSheet => {
                let mut rows: Vec<(String, f64, f64)> = Vec::new();
                for o in &self.objects {
                    if let Some((x, y)) = o.anchor {
                        if rows.len() >= 40 {
                            break;
                        }
                        rows.push((format!("{} {}", tianz_ui::type_label(o), o.handle), x, y));
                    }
                }
                if rows.is_empty() {
                    self.status = format!("{label}（{command}）：图中没有带锚点的对象（墙/门窗/柱/文字等）");
                    self.push_history(self.status.clone());
                    return;
                }
                let min_x = rows.iter().map(|r| r.1).fold(f64::INFINITY, f64::min);
                let min_y = rows.iter().map(|r| r.2).fold(f64::INFINITY, f64::min);
                let x0 = min_x;
                let top = min_y - 3500.0;
                let cols = [0.0, 1500.0, 5200.0, 8600.0, 12200.0];
                let rh = 650.0;
                let n = rows.len();
                let bottom = top - rh * (n as f64 + 1.0);
                let layer = crate::tools2d::L_COORD.to_string();
                let mut prims: Vec<(String, crate::symbols::Prim)> = Vec::new();
                let push_line = |prims: &mut Vec<(String, crate::symbols::Prim)>, a: [f64; 2], b: [f64; 2]| {
                    prims.push((layer.clone(), crate::symbols::Prim::Line(a, b)));
                };
                for r in 0..=n + 1 {
                    let y = top - rh * r as f64;
                    push_line(&mut prims, [x0 + cols[0], y], [x0 + cols[4], y]);
                }
                for c in cols {
                    push_line(&mut prims, [x0 + c, top], [x0 + c, bottom]);
                }
                let mut cell = |c: usize, r: usize, s: &str, h: f64| {
                    prims.push((
                        layer.clone(),
                        crate::symbols::Prim::Text {
                            x: x0 + cols[c] + 80.0,
                            y: top - rh * r as f64 - rh * 0.72,
                            h,
                            value: s.to_string(),
                        },
                    ));
                };
                cell(0, 0, "序号", 280.0);
                cell(1, 0, "对象", 280.0);
                cell(2, 0, "X (mm)", 280.0);
                cell(3, 0, "Y (mm)", 280.0);
                for (i, (name, x, y)) in rows.iter().enumerate() {
                    let r = i + 1;
                    cell(0, r, &format!("{}", i + 1), 260.0);
                    cell(1, r, name, 240.0);
                    cell(2, r, &format!("{x:.1}"), 260.0);
                    cell(3, r, &format!("{y:.1}"), 260.0);
                }
                let mut inst_opt = None;
                let _ = palpa_tx!(self, label, |d| {
                    inst_opt = Some(crate::symbols::emit(d, self.cad_doc.as_mut(), "坐标表", (x0, top), &prims));
                    true
                });
                if let Some(inst) = inst_opt {
                    self.sym_instances.push(inst);
                    self.status = format!("生坐标表：{n} 个对象锚点已生成坐标表（图层 {layer}，普通线+文字，画布+DWG 同步）");
                } else {
                    self.status = format!("{label}（{command}）：未执行（画布未就绪）");
                }
                self.push_history(self.status.clone());
            }
        }
    }

    /// 房间排序 (TSortSpace): renumber native TCH_SPACE rooms left→right, top→bottom
    /// and patch the native `s150` string of each record (self-verified writeback).
    fn sort_room_numbers(&mut self, label: &str, command: &str) {
        let mut idx: Vec<usize> = self
            .objects
            .iter()
            .enumerate()
            .filter(|(_, o)| o.class == "TCH_SPACE")
            .map(|(i, _)| i)
            .collect();
        if idx.is_empty() {
            self.status = format!("{label}（{command}）：图中没有原生 TCH_SPACE 房间");
            self.push_history(self.status.clone());
            return;
        }
        let undo_pre = self.capture_native_snap();
        idx.sort_by(|&a, &b| {
            let pa = self.objects[a].anchor.unwrap_or((0.0, 0.0));
            let pb = self.objects[b].anchor.unwrap_or((0.0, 0.0));
            pa.0.total_cmp(&pb.0).then(pb.1.total_cmp(&pa.1))
        });
        let four_digit = self.objects.iter().any(|o| {
            o.class == "TCH_SPACE"
                && tianz_ui::json_text_of(o.fields.get("s150"))
                    .and_then(|s| s.trim().parse::<i64>().ok())
                    .is_some_and(|n| n >= 1000)
        });
        let start: i64 = if four_digit { 1001 } else { 1 };
        let mut changes: Vec<(usize, String, String)> = Vec::new();
        for (k, &i) in idx.iter().enumerate() {
            let old = tianz_ui::json_text_of(self.objects[i].fields.get("s150")).unwrap_or_default();
            let new = format!("{}", start + k as i64);
            self.objects[i]
                .fields
                .insert("s150".to_string(), serde_json::Value::String(new.clone()));
            changes.push((i, old, new));
        }
        let (mut patched, mut failed, mut skipped) = (0usize, 0usize, 0usize);
        if let Some(doc) = self.cad_doc.as_mut() {
            let schema = crate::tianz::schema_dir();
            for (i, _, new) in &changes {
                let o = &self.objects[*i];
                if o.is_new && o.edit.native_tch_handle.is_none() {
                    skipped += 1;
                    continue;
                }
                let mut ov = std::collections::BTreeMap::new();
                ov.insert(
                    "s150".to_string(),
                    palpa_codec::Value::Text { text: new.clone(), raw: Vec::new() },
                );
                let target = o.edit.native_tch_handle.as_deref().unwrap_or(&o.handle);
                match palpa_dwg::writeback::patch_custom_entity(doc, target, &schema, &ov) {
                    Ok(rep) if !rep.changed.is_empty() => patched += 1,
                    Ok(_) => skipped += 1,
                    Err(_) => failed += 1,
                }
            }
        }
        let sample: Vec<String> = changes
            .iter()
            .take(4)
            .map(|(_, old, new)| format!("{}→{}", if old.is_empty() { "∅" } else { old.as_str() }, new))
            .collect();
        self.status = format!(
            "房间排序：{} 个房间按位置（左→右、上→下）重编编号（{}…）；原生 TCH_SPACE s150 改写 {patched} 个，跳过 {skipped}，失败 {failed}（举例：{}）",
            changes.len(),
            start,
            sample.join("，")
        );
        self.log_event(serde_json::json!({
            "kind": "room_renumber", "rooms": changes.len(), "patched": patched, "skipped": skipped, "failed": failed
        }));
        self.record_native_only_undo("房间编号重排", undo_pre);
        self.push_history(self.status.clone());
    }

    fn run_command_line(&mut self) {
        let raw = self.command_input.trim().to_string();
        self.command_input.clear();
        if self.editor.session.running.is_some() {
            let out = self.editor.cmdline(&raw);
            self.push_history(format!("命令行输入: {raw}"));
            self.status = match out {
                Some(err) => format!("输入未接受：{err}"),
                None => "已输入到当前 CAD 命令（继续取点或回车结束；Esc 取消）".to_string(),
            };
            return;
        }
        if raw.is_empty() {
            return;
        }
        self.push_history(format!("命令: {raw}"));
        if let Some(cmd) = tianz_ui::resolve_command(&raw) {
            self.run_tianz_command(&cmd.label, &cmd.command);
        } else {
            let out = self.editor.cmdline(&raw);
            let msg = out.unwrap_or_else(|| {
                format!("未知命令: {raw}（不是 Palpa 命令别名/名称，也不是 CADCraft 命令）")
            });
            self.push_history(msg.clone());
            self.status = msg;
        }
    }

    #[allow(dead_code)] // used by the non-macOS fallback of `save_dwg_copy_dialog`
    fn save_dwg_copy(&mut self) {
        let res = match self.cad_doc.as_ref() {
            Some(doc) => live::save_native_dwg_verified(doc, self.source_path.as_deref(), &self.change_log),
            None => Err("当前未载入原生 DWG 文档（例如来源是 DXF）；请用「导出 DXF」保存画布几何".into()),
        };
        self.status = match res {
            Ok((path, bytes, manifest)) => {
                self.log_event(serde_json::json!({
                    "kind": "save_dwg_copy",
                    "file": path.file_name().map(|s| s.to_string_lossy().into_owned()),
                    "bytes": bytes,
                }));
                self.push_history(format!("另存 DWG 成功：{}", path.display()));
                format!(
                    "已另存并回读校验通过：{}（{:.2} MB，含修改清单 {}；原图未改动）{}",
                    path.display(),
                    bytes as f64 / 1_048_576.0,
                    manifest.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
                    self.canvas_disclosure()
                )
            }
            Err(e) => format!("另存 DWG 失败：{e}"),
        };
    }

    fn export_canvas_dxf(&mut self) {
        let source = self.source_path.clone();
        let res = match self.editor.session.doc() {
            Ok(d) => live::export_drawing_dxf(d, source.as_deref(), "_canvas"),
            Err(e) => Err(format!("画布文档不可用：{e}")),
        };
        self.status = match res {
            Ok((path, bytes)) => {
                self.push_history(format!("导出 DXF：{}", path.display()));
                format!(
                    "已导出并回读校验：{}（{:.1} KB；含全部画布图元及 PALPA_TCH 几何）",
                    path.display(),
                    bytes as f64 / 1024.0
                )
            }
            Err(e) => format!("导出 DXF 失败：{e}"),
        };
    }

    fn delete_selected_confirmed(&mut self) {
        let Some(i) = self.selected.filter(|i| *i < self.objects.len()) else {
            self.status = "请先选择要删除的对象".into();
            return;
        };
        let handle = self.objects[i].handle.clone();
        if self.confirm_delete.as_deref() != Some(handle.as_str()) {
            self.confirm_delete = Some(handle.clone());
            self.status = format!("再点一次「确认删除 {handle}」将删除该构件的画布几何及原生对象（可点别处取消）");
            return;
        }
        self.confirm_delete = None;
        let o = &self.objects[i];
        let canvas_handles = o.canvas_handles.clone();
        let native_handles = o.native_handles.clone();
        let is_new = o.is_new;

        palpa_tx!(self, "删除构件几何", |d| {
            for h in &canvas_handles {
                d.remove_entity(palpa_cad::doc::Handle(*h));
            }
            true
        });
        let mut removed_native = false;
        if let Some(doc) = self.cad_doc.as_mut() {
            writeback_remove(doc, &native_handles);
            if !is_new {
                removed_native = palpa_dwg::writeback::remove_native_entity(doc, &handle);
            }
        }
        self.log_event(serde_json::json!({
            "kind": "delete_object",
            "handle": handle,
            "is_new": is_new,
            "removed_native_tch": removed_native,
        }));
        self.objects.remove(i);
        if self.selected.is_some_and(|s| s >= self.objects.len()) {
            self.selected = self.objects.len().checked_sub(1);
        }
        self.status = format!(
            "已删除构件 {handle}（画布{}已移除，{}；点「另存 DWG」写出新文件生效）",
            if canvas_handles.is_empty() { "无叠加几何" } else { "叠加几何" },
            if is_new {
                "新建构件无原生 TCH 记录".to_string()
            } else if removed_native {
                "原生 TCH 记录已从待保存 DWG 文档移除".to_string()
            } else {
                "原生 TCH 记录未找到（可能非 DWG 文档）".to_string()
            }
        );
        self.push_history(self.status.clone());
    }

    /// 天正建筑 tool panel (left): header + save/export + [命令面板] [规划排房].
    fn left_panel(&mut self, ui: &mut egui::Ui) {
        let mut toggle: Option<usize> = None;
        let mut clicked: Option<(String, String)> = None;
        let mut toggle_compact = false;
        let total: usize = self.categories.iter().map(|c| c.commands.len()).sum();
        let wired_count: usize = self
            .categories
            .iter()
            .flat_map(|c| c.commands.iter())
            .filter(|cmd| tianz_ui::wired(&cmd.command).is_some())
            .count();
        let (tools_id, tools_default_w) = if self.compact {
            ("palpa_tianz_tools_c", 220.0)
        } else {
            ("palpa_tianz_tools", 256.0)
        };
        egui::Panel::left(tools_id)
            .resizable(true)
            .default_size(tools_default_w)
            .frame(
                egui::Frame::NONE
                    .fill(PANEL_BG)
                    .inner_margin(egui::Margin::same(8)),
            )
            .show(ui, |ui| {
                tianz_ui::apply_theme(ui);
                ui.horizontal(|ui| {
                    ui.heading(egui::RichText::new("Palpa").size(17.0).color(ACCENT).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if self.compact {
                            ui.toggle_value(&mut self.compact_properties, "特性")
                                .on_hover_text("展开或收起右侧对象列表和属性");
                        }
                        let lbl = if self.compact { "完整布局" } else { "精简布局" };
                        if ui
                            .add(egui::Button::new(egui::RichText::new(lbl).small()).frame(false))
                            .on_hover_text("精简布局优先显示画布，完整布局展开全部工具和属性面板")
                            .clicked()
                        {
                            toggle_compact = true;
                        }
                    });
                });
                tianz_ui::logo_gradient_bar(ui, ui.available_width());
                ui.add_space(4.0);

                // Always-visible save/export strip.
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(
                            self.cad_doc.is_some(),
                            egui::Button::new(
                                egui::RichText::new("另存 DWG").color(INK).strong(),
                            )
                            .fill(ACCENT),
                        )
                        .on_hover_text("选择路径另存为新 DWG 副本（原生 TCH 改写 + 构件几何；不覆盖已有文件/原图），写出后自动重读校验；目标含 .dxf 时改存画布 DXF")
                        .clicked()
                    {
                        self.save_dwg_copy_dialog();
                    }
                    if ui
                        .button("导出 DXF")
                        .on_hover_text("导出当前画布几何为新 DXF（不覆盖原图）")
                        .clicked()
                    {
                        self.export_canvas_dxf();
                    }
                });
                ui.label(
                    egui::RichText::new(format!(
                        "已改原生对象 {} · 记录事件 {}",
                        self.native_patch_count,
                        self.change_log.len()
                    ))
                    .small()
                    .color(TEXT_WEAK),
                );
                ui.separator();

                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.left_tab, 0, "命令面板");
                    ui.selectable_value(&mut self.left_tab, 1, "规划排房");
                    ui.selectable_value(&mut self.left_tab, 2, "场景复核");
                });
                ui.separator();

                if self.left_tab == 1 {
                    self.plan_tab_ui(ui);
                    return;
                }
                if self.left_tab == 2 {
                    self.scene_tab_ui(ui);
                    return;
                }

                let executable_count = wired_count
                    + self.categories.iter().flat_map(|c| c.commands.iter())
                        .filter(|c| tianz_ui::wired(&c.command).is_none() && forward::forward_for(&c.command).is_some()).count();
                ui.label(
                    egui::RichText::new(format!(
                        "面板 21 类 · 命令 {total} 条 · 可执行 {executable_count}（原生 {wired_count} + 转发）",
                    ))
                    .small()
                    .color(TEXT_WEAK),
                );
                egui::ScrollArea::vertical()
                    .id_salt("palpa_tz_categories")
                    .auto_shrink([false, false])
                    .max_height(ui.available_height() - 60.0)
                    .show(ui, |ui| {
                        for (ci, category) in self.categories.iter().enumerate() {
                            let open = self.open_category == Some(ci);
                            let head = format!(
                                "{} {}",
                                if open { "▾" } else { "▸" },
                                category.name
                            );
                            let resp = ui.add(
                                egui::Button::new(
                                    egui::RichText::new(head)
                                        .color(if open { ACCENT } else { TEXT })
                                        .strong(),
                                )
                                .frame(false),
                            );
                            if resp.clicked() {
                                toggle = Some(ci);
                            }
                            if open {
                                ui.indent(("palpa_tz_cat", ci), |ui| {
                                    for cmd in &category.commands {
                                        let is_wired = tianz_ui::wired(&cmd.command).is_some();
                                        let fwd = if is_wired {
                                            None
                                        } else {
                                            forward::forward_for(&cmd.command)
                                        };
                                        let text = if is_wired {
                                            egui::RichText::new(format!("▌ {}", cmd.label))
                                                .color(ACCENT)
                                                .strong()
                                        } else if fwd.is_some() {
                                            egui::RichText::new(format!("↗ {}", cmd.label))
                                                .color(egui::Color32::from_rgb(0xB4, 0xA7, 0xFF))
                                        } else {
                                            egui::RichText::new(format!("   {}", cmd.label))
                                                .color(TEXT_WEAK)
                                        };
                                        let tip = if is_wired {
                                            format!("{} [{}]\n● 参数/原生功能已接入", cmd.label, cmd.command)
                                        } else if let Some(f) = fwd {
                                            format!("{} [{}]\n↗ 基础 CAD 等价转发（{}）\n{}", cmd.label, cmd.command, f.target, f.note)
                                        } else if triage::triage(&cmd.command).is_some() {
                                            format!(
                                                "{} [{}]\n{}",
                                                cmd.label,
                                                cmd.command,
                                                triage::note(&cmd.command).unwrap_or_default()
                                            )
                                        } else {
                                            format!("{} [{}]\n未接入（依赖参数化对象模型/立面/三维等模块）", cmd.label, cmd.command)
                                        };
                                        let resp = ui
                                            .add(egui::Button::new(text).frame(false))
                                            .on_hover_text(tip);
                                        if resp.clicked() {
                                            clicked =
                                                Some((cmd.label.clone(), cmd.command.clone()));
                                        }
                                    }
                                });
                            }
                            ui.add_space(1.0);
                        }
                    });
                ui.separator();
                let n_native = self.categories.iter().flat_map(|c| c.commands.iter()).filter(|c| tianz_ui::wired(&c.command).is_some()).count();
                let n_fwd = self.categories.iter().flat_map(|c| c.commands.iter()).filter(|c| tianz_ui::wired(&c.command).is_none() && forward::forward_for(&c.command).is_some()).count();
                ui.label(
                    egui::RichText::new(format!("可执行 {n_native}/{n_fwd}（▌原生接入 / ↗内置CAD等价）")).small().color(TEXT_WEAK),
                )
                .on_hover_text("▌ 参数框/原生对象改写；↗ 转发到内置 CAD 引擎执行基础几何命令；灰色未接入命令点击会如实说明所属判定桶与原因（详见 CATALOG-321-INVENTORY）");
                ui.add(
                    egui::Label::new(egui::RichText::new(&self.status).small().color(ACCENT)).wrap(),
                );
            });

        if let Some(ci) = toggle {
            self.open_category = if self.open_category == Some(ci) {
                None
            } else {
                Some(ci)
            };
        }
        if let Some((label, command)) = clicked {
            self.run_tianz_command(&label, &command);
        }
        if toggle_compact {
            self.compact = !self.compact;
            palpa_apply_layout(&mut self.editor.ui, self.compact);
            self.status = format!(
                "布局已切到{}：CADCraft 自带工具集/图层面板{}，外栏宽度用{}；可拖动分隔条微调",
                if self.compact { "精简" } else { "完整" },
                if self.compact { "已收起" } else { "已恢复" },
                if self.compact { " 220/276" } else { "默认 256/318" }
            );
            self.push_history(self.status.clone());
        }
    }

    // ── 场景复核（P1）：墙厚预演叠图 + 问题定位 ─────────────────────────────

    /// Remove the preview overlay entities from the active drawing (canvas
    /// only, never in `cad_doc`); keeps the review lists.
    fn clear_scene_preview_overlay(&mut self) {
        let hs = std::mem::take(&mut self.scene_review.overlay_handles);
        if hs.is_empty() {
            return;
        }
        if let Ok(st) = self.editor.session.state_mut() {
            let d = std::sync::Arc::make_mut(&mut st.doc);
            for h in hs {
                d.remove_entity(palpa_cad::doc::Handle(h));
            }
            st.revision += 1;
        }
    }

    fn clear_scene_preview(&mut self) {
        self.clear_scene_preview_overlay();
        self.scene_review.preview = None;
        self.scene_review.classification = None;
        self.scene_review.issues.clear();
        self.scene_review.revision.clear();
        self.scene_review.status = "已清除预演叠图".into();
    }

    /// Add preview lines on the active drawing on PALPA_PREVIEW* layers (no
    /// undo entry, not in `cad_doc`). Returns the new entity handles.
    fn add_preview_segments(&mut self, segs: &[(&'static str, (f64, f64), (f64, f64))]) -> Vec<u64> {
        let mut out = Vec::new();
        if segs.is_empty() {
            return out;
        }
        let Ok(st) = self.editor.session.state_mut() else {
            return out;
        };
        let d = std::sync::Arc::make_mut(&mut st.doc);
        for (layer, a, b) in segs {
            if (a.0 - b.0).hypot(a.1 - b.1) < 1e-6 {
                continue;
            }
            d.ensure_layer(layer);
            let (r, g, bl) = match *layer {
                "PALPA_PREVIEW_OLD" => (0xdcu8, 0x26u8, 0x26u8),
                "PALPA_PREVIEW_NEW" => (0x25, 0x63, 0xeb),
                "PALPA_PREVIEW_PENDING" => (0xf5, 0x9e, 0x0b),
                _ => (0xea, 0x58, 0x0c),
            };
            if let Some(l) = d.layer_mut(layer) {
                l.color = palpa_cad::doc::color::Color::True(palpa_cad::doc::color::Rgb(r, g, bl));
                l.on = true;
                l.frozen = false;
            }
            let kind = palpa_cad::doc::EntityKind::Line(palpa_cad::doc::Line {
                a: palpa_cad::geom::Vec3::new(a.0, a.1, 0.0),
                b: palpa_cad::geom::Vec3::new(b.0, b.1, 0.0),
            });
            if let Ok(h) = palpa_cad::add_model_entity(d, layer, kind) {
                out.push(h.0);
            }
        }
        st.revision += 1;
        out
    }

    /// Run the centred wall-thickness preview for the source drawing on disk
    /// and draw old/new room boundaries + the thickened wall on the canvas.
    fn run_scene_preview(&mut self) {
        self.clear_scene_preview_overlay();
        let Some(path) = self.source_path.clone() else {
            self.scene_review.status = "当前页签没有源 DWG 路径，无法预演（请切到该图的源页签）".into();
            return;
        };
        let schema_dir = tianz::schema_dir();
        let reg = match palpa_schema::Registry::load_dir(&schema_dir) {
            Ok(r) => r,
            Err(e) => {
                self.scene_review.status = format!("加载 schema 失败：{e}");
                return;
            }
        };
        let snap = match palpa_edit::scene_input::scene_from_path(&path, &reg) {
            Ok(s) => s,
            Err(e) => {
                self.scene_review.status = format!("读取源图失败：{e}");
                return;
            }
        };
        let mut handle = self.scene_review.wall_handle.trim().to_string();
        if handle.is_empty() {
            if let Some(o) = self.selected.and_then(|i| self.objects.get(i)).filter(|o| o.wall.is_some()) {
                handle = o.handle.clone();
            }
        }
        if handle.is_empty() {
            self.scene_review.status = "请先选中一面墙，或在「墙句柄」里填写（如 0xFF9E5）".into();
            return;
        }
        let wall = snap.scene["walls"]
            .as_array()
            .and_then(|a| a.iter().find(|w| w["handle"].as_str().map(|h| h.eq_ignore_ascii_case(&handle)) == Some(true)))
            .cloned();
        let Some(wall) = wall else {
            self.scene_review.status = format!("场景中没有句柄为 {handle} 的墙（确认当前页签是这张图）");
            return;
        };
        let current_t = wall["left_mm"].as_f64().unwrap_or(0.0) + wall["right_mm"].as_f64().unwrap_or(0.0);
        let t = if self.scene_review.thickness_mm.is_finite() && self.scene_review.thickness_mm > 0.0 {
            self.scene_review.thickness_mm
        } else {
            current_t + 100.0
        };
        let base = snap.scene["revision"].as_str().unwrap_or_default().to_string();
        let wall_id = wall["id"].as_str().unwrap_or_default().to_string();
        let preview = match palpa_plan::scene::preview(
            &snap.source_sha256,
            &snap.space_revision,
            &snap.input.walls,
            &snap.input.openings,
            &snap.input.scene_skips(),
            &serde_json::json!({"resize": {"base_revision": base, "wall_id": wall_id, "thickness_mm": t}}),
        ) {
            Ok(p) => p,
            Err(e) => {
                self.scene_review.status = format!("预演失败：{e}");
                return;
            }
        };
        // Expected after scene → classification of room boundary changes.
        let idx = snap.input.walls.iter().position(|w| w.handle.eq_ignore_ascii_case(&handle));
        let mut edited = snap.input.walls.clone();
        if let Some(i) = idx {
            edited[i].left = t / 2.0;
            edited[i].right = t / 2.0;
        }
        let after = match palpa_edit::scene_input::scene_from_input(
            &snap.source_sha256,
            &snap.space_revision,
            &palpa_edit::scene_input::SpaceInput {
                walls: edited,
                openings: snap.input.openings.clone(),
                skipped: snap.input.skipped.clone(),
            },
        ) {
            Ok(a) => a,
            Err(e) => {
                self.scene_review.status = format!("重建预演场景失败：{e}");
                return;
            }
        };
        let classification = match palpa_plan::scene::classify_rooms(&snap.scene, &after, &wall_id) {
            Ok(c) => c,
            Err(e) => {
                self.scene_review.status = format!("分类失败：{e}");
                return;
            }
        };
        // Overlay: old boundaries red, new boundaries blue (orange when pending),
        // thickened wall footprint orange.
        let mut segs: Vec<(&'static str, (f64, f64), (f64, f64))> = Vec::new();
        for item in classification["removed"].as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
            let id = item["id"].as_str().unwrap_or("");
            if let Some(room) = snap.scene["rooms"].as_array().and_then(|a| a.iter().find(|r| r["id"].as_str() == Some(id))) {
                for (a, b) in poly_edges(&room["polygon"]) {
                    segs.push(("PALPA_PREVIEW_OLD", a, b));
                }
            }
        }
        for item in classification["added"].as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
            let id = item["id"].as_str().unwrap_or("");
            let pending = item["pending_confirmation"] == true;
            let layer = if pending { "PALPA_PREVIEW_PENDING" } else { "PALPA_PREVIEW_NEW" };
            if let Some(room) = after["rooms"].as_array().and_then(|a| a.iter().find(|r| r["id"].as_str() == Some(id))) {
                for (a, b) in poly_edges(&room["polygon"]) {
                    segs.push((layer, a, b));
                }
            }
        }
        let wa = &preview["wall_after"];
        let fp = wall_footprint_poly(&wa["axis"], wa["left_mm"].as_f64().unwrap_or(0.0), wa["right_mm"].as_f64().unwrap_or(0.0));
        for i in 0..fp.len() {
            segs.push(("PALPA_PREVIEW_WALL", fp[i], fp[(i + 1) % fp.len()]));
        }
        let handles = self.add_preview_segments(&segs);
        // Frame the changed area.
        let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        for list in ["removed", "added"] {
            for item in classification[list].as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
                if let Some(b) = item["bbox"].as_array() {
                    if b.len() == 4 {
                        if let (Some(a0), Some(b0), Some(a1), Some(b1)) = (b[0].as_f64(), b[1].as_f64(), b[2].as_f64(), b[3].as_f64()) {
                            x0 = x0.min(a0); y0 = y0.min(b0); x1 = x1.max(a1); y1 = y1.max(b1);
                        }
                    }
                }
            }
        }
        if x0.is_finite() {
            let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
            self.pending_view = Some((cx, cy, (x1 - x0) * 1.5 + 800.0, (y1 - y0) * 1.5 + 800.0, 8));
        }
        let s = &classification["summary"];
        let msg = format!(
            "预演 {}：{:.0}→{:.0} mm · 房间 {}→{} · 旧边界 {} / 新边界 {} · 待确认 {} · 异常 {} · 叠图 {} 段（仅画布预览，不写入 DWG）",
            handle, current_t, t,
            preview["before"]["rooms"], preview["after"]["rooms"],
            s["removed_rooms"], s["added_rooms"], s["pending_confirmation"], s["anomalies"],
            handles.len()
        );
        self.scene_review.wall_handle = handle;
        self.scene_review.thickness_mm = t;
        self.scene_review.revision = base;
        self.scene_review.issues = snap.scene["issues"].as_array().cloned().unwrap_or_default();
        self.scene_review.preview = Some(preview);
        self.scene_review.classification = Some(classification);
        self.scene_review.overlay_handles = handles;
        self.scene_review.status = msg.clone();
        self.status = msg;
        self.push_history(self.status.clone());
    }

    fn scene_tab_ui(&mut self, ui: &mut egui::Ui) {
        let mut do_preview = false;
        let mut do_clear = false;
        let mut locate: Option<[f64; 4]> = None;
        let src = self
            .source_path
            .as_ref()
            .map(|p| p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default())
            .unwrap_or_else(|| "（无源图）".into());
        ui.label(egui::RichText::new(format!("源图：{src}")).small().color(TEXT_WEAK));
        ui.horizontal(|ui| {
            ui.label("墙句柄");
            ui.add(
                egui::TextEdit::singleline(&mut self.scene_review.wall_handle)
                    .desired_width(84.0)
                    .hint_text("0xFF9E5"),
            );
            if ui.button("取选中墙").on_hover_text("把当前选中的墙体句柄填入").clicked() {
                if let Some(o) = self.selected.and_then(|i| self.objects.get(i)) {
                    if o.wall.is_some() {
                        self.scene_review.wall_handle = o.handle.clone();
                    }
                }
            }
        });
        ui.horizontal(|ui| {
            ui.label("目标墙厚 mm");
            ui.add(egui::DragValue::new(&mut self.scene_review.thickness_mm).speed(10.0).range(0.0..=5000.0))
                .on_hover_text("居中加厚到该总厚（左右各 = 厚度 / 2）；0 表示当前厚度 + 100");
        });
        ui.horizontal(|ui| {
            if ui
                .add(egui::Button::new(egui::RichText::new("预演墙厚").color(INK).strong()).fill(ACCENT))
                .on_hover_text("按源图重新读取场景、居中加厚并叠图；不改 DWG")
                .clicked()
            {
                do_preview = true;
            }
            let can_clear = !self.scene_review.overlay_handles.is_empty() || self.scene_review.preview.is_some();
            if ui.add_enabled(can_clear, egui::Button::new("清除叠图")).clicked() {
                do_clear = true;
            }
        });
        if !self.scene_review.status.is_empty() {
            ui.label(egui::RichText::new(self.scene_review.status.clone()).small().color(TEXT_WEAK));
        }
        if do_preview {
            self.run_scene_preview();
        }
        if do_clear {
            self.clear_scene_preview();
        }
        let cls = self.scene_review.classification.clone();
        let issues = self.scene_review.issues.clone();
        let rev = self.scene_review.revision.clone();
        let Some(cls) = cls else {
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new("选一面墙（或填句柄）→「预演墙厚」：画布叠出旧边界（红）/ 新边界（蓝，待确认橙）/ 加厚后墙面（橙）；下方列出变化房间与问题，点「定位」跳转。")
                    .small()
                    .color(TEXT_WEAK),
            );
            return;
        };
        let s = &cls["summary"];
        ui.separator();
        ui.label(
            egui::RichText::new(format!(
                "不变 {} · 旧边界 {} · 新边界 {} · 待确认 {} · 异常 {} · rev {}",
                s["unchanged_rooms"], s["removed_rooms"], s["added_rooms"], s["pending_confirmation"], s["anomalies"],
                &rev[..rev.len().min(8)]
            ))
            .small()
            .color(TEXT),
        );
        let removed = cls["removed"].as_array().cloned().unwrap_or_default();
        let added = cls["added"].as_array().cloned().unwrap_or_default();
        let pending_col = egui::Color32::from_rgb(0xb4, 0x53, 0x09);
        let bbox_of = |it: &serde_json::Value| -> Option<[f64; 4]> {
            let b = it["bbox"].as_array()?;
            if b.len() != 4 {
                return None;
            }
            Some([b[0].as_f64()?, b[1].as_f64()?, b[2].as_f64()?, b[3].as_f64()?])
        };
        egui::ScrollArea::vertical()
            .id_salt("palpa_scene_review_list")
            .auto_shrink([false, false])
            .max_height(ui.available_height() - 6.0)
            .show(ui, |ui| {
                if !removed.is_empty() || !added.is_empty() {
                    ui.label(egui::RichText::new("边界变化（旧 → 新，IoU）").small().color(TEXT_WEAK));
                }
                for it in &removed {
                    let pending = it["pending_confirmation"] == true;
                    let matched: Vec<String> = it["matches"]
                        .as_array()
                        .map(|a| {
                            a.iter()
                                .filter_map(|m| m["space_ref"].as_str().map(|r| format!("{} {:.2}", r, m["iou"].as_f64().unwrap_or(0.0))))
                                .collect()
                        })
                        .unwrap_or_default();
                    let txt = format!(
                        "旧 {} {:.2}m² [{}] → {}",
                        it["space_ref"].as_str().unwrap_or(""),
                        it["area_m2"].as_f64().unwrap_or(0.0),
                        it["classification"].as_str().unwrap_or(""),
                        if matched.is_empty() { "—".to_string() } else { matched.join(", ") }
                    );
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::Label::new(egui::RichText::new(txt).small().color(if pending { pending_col } else { TEXT }))
                                .truncate(),
                        )
                        .on_hover_text(format!("id {}
{}", it["id"].as_str().unwrap_or(""), it["classification"].as_str().unwrap_or("")));
                        if ui.add(egui::Button::new("定位").small()).clicked() {
                            locate = bbox_of(it);
                        }
                    });
                }
                for it in &added {
                    let pending = it["pending_confirmation"] == true;
                    let matched: Vec<String> = it["matches"]
                        .as_array()
                        .map(|a| {
                            a.iter()
                                .filter_map(|m| m["space_ref"].as_str().map(|r| format!("{} {:.2}", r, m["iou"].as_f64().unwrap_or(0.0))))
                                .collect()
                        })
                        .unwrap_or_default();
                    let txt = format!(
                        "新 {} {:.2}m² [{}] ← {}",
                        it["space_ref"].as_str().unwrap_or(""),
                        it["area_m2"].as_f64().unwrap_or(0.0),
                        it["classification"].as_str().unwrap_or(""),
                        if matched.is_empty() { "—".to_string() } else { matched.join(", ") }
                    );
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::Label::new(egui::RichText::new(txt).small().color(if pending { pending_col } else { TEXT }))
                                .truncate(),
                        )
                        .on_hover_text(format!("id {}
{}", it["id"].as_str().unwrap_or(""), it["classification"].as_str().unwrap_or("")));
                        if ui.add(egui::Button::new("定位").small()).clicked() {
                            locate = bbox_of(it);
                        }
                    });
                }
                ui.separator();
                ui.label(
                    egui::RichText::new(format!("场景问题 {} 条（点「定位」跳到 bbox）", issues.len()))
                        .small()
                        .color(TEXT_WEAK),
                );
                let shown = issues.len().min(60);
                for it in issues.iter().take(shown) {
                    let txt = format!(
                        "{} {}",
                        it["code"].as_str().unwrap_or(""),
                        it["detail"].as_str().unwrap_or("")
                    );
                    ui.horizontal(|ui| {
                        ui.add(egui::Label::new(egui::RichText::new(txt).small().color(TEXT)).truncate());
                        if ui.add(egui::Button::new("定位").small()).clicked() {
                            locate = bbox_of(it);
                        }
                    });
                }
                if issues.len() > shown {
                    ui.label(
                        egui::RichText::new(format!("… 其余 {} 条（MCP cad_scene view=issues 可全量取）", issues.len() - shown))
                            .small()
                            .color(TEXT_WEAK),
                    );
                }
            });
        if let Some(b) = locate {
            let (cx, cy) = ((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0);
            let w = (b[2] - b[0]) * 1.6 + 800.0;
            let h = (b[3] - b[1]) * 1.6 + 800.0;
            self.pending_view = Some((cx, cy, w, h, 10));
            self.status = format!("定位到 [{:.0}, {:.0} .. {:.0}, {:.0}]", b[0], b[1], b[2], b[3]);
        }
    }

    fn plan_tab_ui(&mut self, ui: &mut egui::Ui) {
        let mut do_solve = false;
        let mut do_export = false;
        let mut do_seed = false;
        let mut do_trace = false;
        // PRD F6: the band can come from a real room, and the link back to that
        // object stays on the plan so a reviewer can jump to the source.
        let seed = self
            .selected
            .and_then(|i| self.objects.get(i).and_then(|o| plan_seed(o, i)));
        let tracing = self.plan_source.is_some();
        {
            let f = &mut self.plan_form;
            egui::Grid::new("palpa_plan_form")
                .num_columns(2)
                .spacing([10.0, 5.0])
                .show(ui, |ui| {
                    row_drag(ui, "排布带长 mm", &mut f.length_mm, 500.0, 1000.0..=200_000.0);
                    row_drag(ui, "进深 mm", &mut f.depth_mm, 100.0, 800.0..=30_000.0);
                    row_drag(ui, "走廊宽 mm", &mut f.corridor_w, 50.0, 400.0..=6000.0);
                    row_drag(ui, "走廊净宽校验 mm", &mut f.clearance_mm, 10.0, 300.0..=5000.0);
                    row_drag(ui, "北窗起点(相对) mm", &mut f.window_start_mm, 100.0, 0.0..=200_000.0);
                    row_drag(ui, "北窗终点(相对) mm", &mut f.window_end_mm, 100.0, 0.0..=200_000.0);
                    ui.label("房间数");
                    ui.add(egui::DragValue::new(&mut f.n_rooms).speed(0.2).range(1..=8));
                    ui.end_row();
                    row_drag(ui, "单间最小净宽 mm", &mut f.min_width_mm, 50.0, 500.0..=15_000.0);
                    row_drag(ui, "门净宽 mm", &mut f.door_mm, 10.0, 300.0..=3000.0);
                    row_drag(ui, "门侧预留(每侧) mm", &mut f.door_margin_mm, 5.0, 0.0..=500.0);
                    row_drag(ui, "隔墙厚 mm", &mut f.partition_mm, 10.0, 0.0..=500.0);
                    row_drag(ui, "宽度步长 mm", &mut f.step_mm, 10.0, 10.0..=500.0);
                });
            ui.label(
                egui::RichText::new("参数来自 palpa-plan 显式几何模型；未知/无解如实报告，不拿猜测当结果。")
                    .small()
                    .color(TEXT_WEAK),
            )
            .on_hover_text("");
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(seed.is_some(), egui::Button::new("用选中房间作带"))
                    .on_hover_text("把选中 TCH_SPACE 的包围盒填进排布带，并记住来源房间")
                    .clicked()
                {
                    do_seed = true;
                }
                if ui
                    .add_enabled(tracing, egui::Button::new("回到源房间"))
                    .on_hover_text("切回原图页签、选中来源房间并缩放到它")
                    .clicked()
                {
                    do_trace = true;
                }
            });
            if seed.is_none()
                && self
                    .selected
                    .and_then(|i| self.objects.get(i))
                    .is_some_and(|o| o.class == "TCH_SPACE")
            {
                ui.label(
                    egui::RichText::new(
                        "选中房间不是轴对齐矩形：包围盒不等于真实边界，不能直接作为已确认的带",
                    )
                    .small()
                    .color(TEXT_WEAK),
                );
            }
            if let Some(src) = &self.plan_source {
                ui.label(
                    egui::RichText::new(format!(
                        "带来源：{} · handle {} · {:.2} m²",
                        src.label, src.handle, src.area_m2
                    ))
                    .small()
                    .color(TEXT_WEAK),
                );
            }
            // P0-D: as soon as a parameter drifts from the last successful solve,
            // the shown plan is stale (view-only, export blocked).
            let sig_now = plan_params_sig(&self.plan_form);
            if self.plan_drawing.is_some()
                && self.plan_solved_sig.as_deref() != Some(sig_now.as_str())
            {
                self.plan_stale = true;
            }
            self.refresh_plan_preview_title();
            ui.add_space(4.0);
            if ui
                .add(egui::Button::new(egui::RichText::new("求解排房").color(INK).strong()).fill(ACCENT))
                .clicked()
            {
                do_solve = true;
            }
            let export_ok = plan_export_allowed(self.plan_drawing.is_some(), self.plan_stale);
            if ui
                .add_enabled(
                    export_ok,
                    egui::Button::new(format!(
                        "导出方案 DXF（#{}，含基准+对比面板）",
                        self.plan_run_count.max(1)
                    )),
                )
                .on_hover_text(if self.plan_stale {
                    "参数已改或上次求解失败：上次方案过期，不允许导出；请先重新求解"
                } else {
                    "导出最近一次成功求解的方案对比 DXF：基准 + 全部对比面板（不是当前视图范围）"
                })
                .clicked()
            {
                do_export = true;
            }
            if self.plan_stale && self.plan_drawing.is_some() {
                ui.label(
                    egui::RichText::new(format!(
                        "参数已改变：上次方案（#{}）未按当前参数重算，仅供查看、不可导出。",
                        self.plan_run_count.max(1)
                    ))
                    .small()
                    .color(egui::Color32::from_rgb(0xE5, 0xA5, 0x4E)),
                );
            }
            ui.add_space(6.0);
            ui.add(
                egui::Label::new(
                    egui::RichText::new(&self.plan_summary)
                        .small()
                        .color(if self.plan_summary.is_empty() {
                            TEXT_WEAK
                        } else if self.plan_stale {
                            egui::Color32::from_rgb(0xE5, 0xA5, 0x4E)
                        } else {
                            ACCENT
                        }),
                )
                .wrap(),
            );
        }

        if do_solve {
            self.run_plan_now();
        }
        if do_seed {
            if let Some(src) = &seed {
                self.plan_form.length_mm = src.x1 - src.x0;
                self.plan_form.depth_mm = src.y1 - src.y0;
                self.plan_source = Some(src.clone());
                self.plan_source_uid = Some(self.active_uid);
                self.status = format!(
                    "带已取自源房间「{}」（{:.0}×{:.0} mm，{:.2} m²，handle {}）；求解后可「回到源房间」回溯",
                    src.label,
                    src.x1 - src.x0,
                    src.y1 - src.y0,
                    src.area_m2,
                    src.handle
                );
                self.push_history(self.status.clone());
            }
        }
        if do_trace {
            self.trace_plan_source();
        }
        if do_export {
            if self.plan_stale {
                self.status = format!(
                    "方案导出被阻止：参数已改或上次求解失败，上次方案（#{}）已过期；请先重新求解",
                    self.plan_run_count.max(1)
                );
                self.push_history(self.status.clone());
                return;
            }
            let source = self.source_path.clone();
            let res = match self.plan_drawing.as_ref() {
                Some(d) => live::export_drawing_dxf(d, source.as_deref(), "_plan"),
                None => Err("尚未求解出方案图".into()),
            };
            match res {
                Ok((path, bytes)) => {
                    self.status = format!(
                        "方案 DXF 已导出并校验：{}（{:.1} KB，含 PALPA-BAND/ROOM/DOOR/WINDOW/TEXT 图层）",
                        path.display(),
                        bytes as f64 / 1024.0
                    );
                    self.push_history(self.status.clone());
                }
                Err(e) => self.status = format!("导出方案 DXF 失败：{e}"),
            }
        }
    }

    fn run_plan_now(&mut self) {
        match live::run_plan(&self.plan_form) {
            Ok(run) => {
                self.plan_summary = format!(
                    "{}（首案 {} 间房；新页签展示首选单案，「导出方案 DXF」含基准与全部对比面板）",
                    run.summary,
                    run.room_count,
                );
                self.plan_drawing = Some(run.drawing.clone());
                self.plan_solved_sig = Some(plan_params_sig(&self.plan_form));
                self.plan_stale = false;
                self.plan_run_count += 1;
                let framed = palpa_cad::preview::model_extents(&run.preview_drawing);
                let title = format!("Palpa 方案 #{}", self.plan_run_count);
                // The preview gets its own tab and its own (empty) document
                // context; the solved plan stays the app-level planning result.
                let prev = self.take_doc_fields();
                self.doc_stash.insert(self.active_uid, prev);
                self.leave_tab_transient();
                let idx = self.editor.session.open_drawing(run.preview_drawing, &title, None);
                self.editor.session.active = idx;
                let uid = self.editor.session.docs[idx].uid;
                self.empty_doc_fields(DocKind::PlanPreview);
                self.active_uid = uid;
                self.plan_preview_uid = Some(uid);
                if !framed.is_empty() {
                    self.editor.session.docs[idx].set_view_quiet(cadcraft_engine::View {
                        center: framed.center(),
                        height: live::fit_view_height(framed.width(), framed.height(), 1.0, 1.2),
                    });
                    self.pending_view = Some((framed.center().x, framed.center().y, framed.width(), framed.height(), 8));
                }
                self.log_event(serde_json::json!({
                    "kind": "plan_solve",
                    "feasible": matches!(run.outcome, palpa_plan::Outcome::Feasible(_)),
                    "panels_in_export": run.panel_count,
                    "summary": self.plan_summary,
                    "length_mm": self.plan_form.length_mm,
                    "n_rooms": self.plan_form.n_rooms,
                    "door_mm": self.plan_form.door_mm,
                }));
            }
            Err(e) => {
                // Keep the previous drawing for viewing only; it is no longer
                // a result of the current parameters.
                self.plan_stale = true;
                self.plan_summary = format!("排房求解失败：{e}（上次方案已过期，不可导出）");
            }
        }
        self.refresh_plan_preview_title();
        self.status = self.plan_summary.clone();
        self.push_history(format!("规划排房：{}", self.status));
    }

    /// Give the plan preview tab a "（过期）" suffix while the shown solution no
    /// longer matches the form / the last solve failed (P0-D).
    fn refresh_plan_preview_title(&mut self) {
        let Some(uid) = self.plan_preview_uid else {
            return;
        };
        let Some(idx) = self.editor.session.docs.iter().position(|d| d.uid == uid) else {
            return;
        };
        let base = format!("Palpa 方案 #{}", self.plan_run_count.max(1));
        let want = if self.plan_stale {
            format!("{base}（过期）")
        } else {
            base
        };
        if self.editor.session.docs[idx].title != want {
            self.editor.session.docs[idx].title = want;
        }
    }

    /// 特性 panel (right): object picker + AutoCAD-style property groups.
    fn right_panel(&mut self, ui: &mut egui::Ui) {
        let mut clicked_object: Option<usize> = None;
        let mut zoom_to: Option<(f64, f64)> = None;
        let mut open_command: Option<tianz_ui::DialogKind> = None;
        let mut do_delete = false;
        let objects = &self.objects;
        let selected = self.selected;
        let filter = &mut self.filter;
        let verified = objects.iter().filter(|o| o.verified).count();
        let nqe = &mut self.native_qe;
        let mut nqe_submit = false;

        let (prop_id, prop_default_w) = if self.compact {
            ("palpa_tianz_properties_c", 276.0)
        } else {
            ("palpa_tianz_properties", 318.0)
        };
        egui::Panel::right(prop_id)
            .default_size(prop_default_w)
            .resizable(true)
            .frame(
                egui::Frame::NONE
                    .fill(PANEL_BG)
                    .inner_margin(egui::Margin::same(8)),
            )
            .show(ui, |ui| {
                tianz_ui::apply_theme(ui);
                ui.horizontal(|ui| {
                    ui.heading(egui::RichText::new("特性").size(16.0).color(ACCENT));
                    ui.label(egui::RichText::new("Palpa 对象").small().color(TEXT_WEAK));
                    ui.strong(
                        egui::RichText::new(format!("{} · {verified} verified", objects.len()))
                            .small()
                            .color(TEXT),
                    );
                });
                ui.add(egui::TextEdit::singleline(filter).hint_text("过滤 类名 / 句柄"));
                egui::ScrollArea::vertical()
                    .id_salt("palpa_tz_object_list")
                    .max_height(150.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        let needle = filter.to_lowercase();
                        for (i, o) in objects.iter().enumerate() {
                            if !needle.is_empty()
                                && !o.class.to_lowercase().contains(&needle)
                                && !o.handle.to_lowercase().contains(&needle)
                            {
                                continue;
                            }
                            let label = format!(
                                "{}{}  {}",
                                if o.modified || o.is_new { "● " } else { "" },
                                tianz_ui::type_label(o),
                                o.handle
                            );
                            let is_selected = selected == Some(i);
                            let button = if is_selected {
                                egui::Button::new(
                                    egui::RichText::new(label).color(INK).strong(),
                                )
                                .fill(ACCENT)
                                .stroke(egui::Stroke::NONE)
                            } else {
                                egui::Button::new(egui::RichText::new(label).color(TEXT))
                                    .frame(false)
                            };
                            if ui
                                .add(button)
                                .on_hover_text(format!(
                                    "{} · {}{}",
                                    o.class,
                                    o.handle,
                                    if o.verified { "" } else { " · 未验证/新建" }
                                ))
                                .clicked()
                            {
                                clicked_object = Some(i);
                            }
                        }
                    });
                ui.separator();

                let Some(i) = selected else {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(
                                "在列表或画布上点选对象。参数框「应用到选中对象」会同步画布与原生 DWG 文档；「放置新…」在画布连续取点生成新构件。",
                            )
                            .color(TEXT_WEAK),
                        )
                        .wrap(),
                    );
                    return;
                };
                let Some(o) = objects.get(i) else {
                    ui.label("对象不存在");
                    return;
                };
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("类型").color(TEXT_WEAK));
                    ui.heading(
                        egui::RichText::new(tianz_ui::type_label(o))
                            .size(19.0)
                            .color(ACCENT),
                    );
                    if o.is_new {
                        ui.label(egui::RichText::new("● 新建").small().color(tianz_ui::PURPLE));
                    } else if o.modified {
                        ui.label(egui::RichText::new("● 已改（待另存）").small().color(tianz_ui::PURPLE));
                    }
                });
                ui.label(
                    egui::RichText::new(format!(
                        "{} · {} · {}",
                        o.class,
                        o.handle,
                        if o.is_new {
                            "新建构件"
                        } else if o.verified {
                            "已验证"
                        } else {
                            "未验证"
                        }
                    ))
                    .small()
                    .color(TEXT_WEAK),
                );
                ui.horizontal(|ui| {
                    if ui.button("定位到对象").clicked() {
                        zoom_to = o.anchor;
                    }
                    if let Some(kind) = tianz_ui::command_for_class(&o.class) {
                        if ui
                            .button(format!("打开「{}」参数框", kind.label()))
                            .clicked()
                        {
                            open_command = Some(kind);
                        }
                    }
                });
                ui.horizontal(|ui| {
                    let confirm = self.confirm_delete.as_deref() == Some(o.handle.as_str());
                    let txt = if confirm {
                        format!("确认删除 {}", o.handle)
                    } else {
                        "删除选中构件".to_string()
                    };
                    let btn = egui::Button::new(
                        egui::RichText::new(txt).color(if confirm { INK } else { TEXT }),
                    )
                    .fill(if confirm { ACCENT } else { tianz_ui::ROW_BG });
                    if ui
                        .add(btn)
                        .on_hover_text("删除该对象在画布与待保存 DWG 中的几何及原生 TCH 记录；需点「另存 DWG」后落盘")
                        .clicked()
                    {
                        do_delete = true;
                    }
                });
                ui.separator();
                egui::ScrollArea::vertical()
                    .id_salt("palpa_tz_properties")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for (group, rows) in tianz_ui::property_groups(o) {
                            egui::CollapsingHeader::new(
                                egui::RichText::new(group).color(tianz_ui::PURPLE).strong(),
                            )
                            .default_open(true)
                            .show(ui, |ui| {
                                for (key, value) in rows {
                                    kv(ui, &key, &value);
                                }
                            });
                        }
                        egui::CollapsingHeader::new(
                            egui::RichText::new("解码字段（Palpa schema）")
                                .color(TEXT_WEAK)
                                .small(),
                        )
                        .default_open(false)
                        .show(ui, |ui| {
                            for key in o.fields.keys() {
                                if let Some(text) = o.field_text(key) {
                                    kv(ui, key, &text);
                                }
                            }
                        });
                        nqe_draw(ui, nqe, o, &mut nqe_submit);
                    });
            });

        if let Some(i) = clicked_object {
            self.selected = Some(i);
            self.confirm_delete = None;
            self.accumulate_selected_room();
        }
        if nqe_submit {
            self.apply_native_quick_edit();
        }
        if let Some(kind) = open_command {
            let selected = self.selected.and_then(|i| self.objects.get(i));
            self.dialog = Some(tianz_ui::ActiveDialog::for_kind(kind, selected));
            self.status = format!("已打开「{}」参数框", kind.label());
        }
        if let Some((x, y)) = zoom_to {
            self.zoom_to(x, y);
        }
        if do_delete {
            self.delete_selected_confirmed();
        }
    }

    /// Bottom command line (outer bar, independent of CADCraft's overlay).
    fn command_bar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let mut submit = false;
        let mut toggle_history = false;
        // 当前模式（取点放置 / CADCraft 转发命令运行中）在命令栏明确显示。
        let mode = if let Some(j) = &self.place_job {
            format!(
                "● 放置中：{} · 已放置 {} · Esc/右键退出",
                j.kind_label(),
                self.place_seq
            )
        } else if let Some(r) = &self.editor.session.running {
            format!("● CAD 命令运行中（{}）· Esc 取消", r.id)
        } else {
            String::new()
        };
        {
            let PalpaWindow {
                command_input,
                status,
                ..
            } = self;
            egui::Panel::bottom("palpa_tianz_cmdline")
                .exact_size(32.0)
                .frame(
                    egui::Frame::NONE
                        .fill(DIALOG_BG)
                        .inner_margin(egui::Margin::symmetric(8, 4)),
                )
                .show(ui, |ui| {
                    tianz_ui::apply_theme(ui);
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("命令:").color(ACCENT).strong());
                        let resp = ui.add(
                            egui::TextEdit::singleline(command_input)
                                .desired_width(280.0)
                                .hint_text("TgWall / 绘制墙体 / TOpening / TGColumn / 图层全开 / PLINE …"),
                        );
                        let enter =
                            resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if ui.button("执行").clicked() || enter {
                            submit = true;
                            if enter {
                                resp.request_focus();
                            }
                        }
                        if ui.button("历史 F2").clicked() {
                            toggle_history = true;
                        }
                        if !mode.is_empty() {
                            ui.separator();
                            ui.label(
                                egui::RichText::new(mode.as_str())
                                    .small()
                                    .color(egui::Color32::from_rgb(0xE5, 0xA5, 0x4E)),
                            );
                        }
                        ui.separator();
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(status.as_str()).small().color(ACCENT),
                            )
                            .truncate(),
                        )
                        .on_hover_text(status.clone());
                    });
                });
        }
        // 输入中给出候选（别名/中文名前缀优先，其次包含；未接入的命令带 ○ 标记）。
        if !self.command_input.trim().is_empty() {
            let q = self.command_input.trim().to_lowercase();
            let mut hits: Vec<(String, String)> = Vec::new();
            for cat in &self.categories {
                for c in &cat.commands {
                    let cl = c.label.to_lowercase();
                    let cc = c.command.to_lowercase();
                    if cc.starts_with(&q) || cl.starts_with(&q) || cl.contains(&q) {
                        hits.push((c.label.clone(), c.command.clone()));
                    }
                }
            }
            hits.sort_by_key(|(label, cmd)| {
                let cl = label.to_lowercase();
                let cc = cmd.to_lowercase();
                !(cc == q || cl == q || cc.starts_with(&q) || cl.starts_with(&q))
            });
            hits.truncate(8);
            if !hits.is_empty() {
                let mut pick: Option<String> = None;
                egui::Area::new(egui::Id::new("palpa_cmd_suggest"))
                    .anchor(egui::Align2::LEFT_BOTTOM, [8.0, -40.0])
                    .show(&ctx, |ui| {
                        egui::Frame::popup(ui.style()).show(ui, |ui| {
                            tianz_ui::apply_theme(ui);
                            for (label, cmd) in &hits {
                                let tag = if tianz_ui::wired(cmd).is_some() {
                                    "▌ 原生/工具接入"
                                } else if forward::forward_for(cmd).is_some() {
                                    "↗ 转发 CAD"
                                } else {
                                    "○ 未接入"
                                };
                                if ui
                                    .add(
                                        egui::Button::new(format!("{label}  [{cmd}]  {tag}"))
                                            .frame(false),
                                    )
                                    .clicked()
                                {
                                    pick = Some(cmd.clone());
                                }
                            }
                        });
                    });
                if let Some(cmd) = pick {
                    self.command_input = cmd;
                    submit = true;
                }
            }
        }
        if toggle_history {
            self.show_history = !self.show_history;
        }
        if submit {
            self.run_command_line();
        }
    }

    fn canvas_click_or_place(&mut self, ctx: &egui::Context) {
        if self.pending_close.is_some() {
            // Close question is modal: no canvas selecting/placing underneath it.
            return;
        }
        let Some(xf) = self.editor.canvas.xf else {
            return;
        };
        if self.place_job.is_some() {
            // Right-click inside canvas exits placement (and discards current wall start).
            if ctx.input(|i| i.pointer.secondary_clicked()) {
                if let Some(pos) = ctx.input(|i| i.pointer.interact_pos()) {
                    if xf.rect.contains(pos) {
                        self.place_job = None;
                        self.status = "已退出放置模式（右键）".into();
                        self.push_history(self.status.clone());
                    }
                }
            }
            if !ctx.input(|i| i.pointer.primary_clicked()) {
                return;
            }
            let Some(pos) = ctx.input(|i| i.pointer.interact_pos()) else {
                return;
            };
            if !xf.rect.contains(pos) || self.dialog_rect.is_some_and(|r| r.contains(pos)) {
                return;
            }
            let world = xf.to_world(pos);
            let wx = world.x;
            let wy = world.y;
            let Some(mut job) = self.place_job.take() else { return };
            let before_len = self.objects.len();
            let mut step = PlaceStep::Rejected("未执行".into());
            palpa_tx!(self, "放置新构件", |d| {
                step = job.click(
                    (wx, wy),
                    &mut self.objects,
                    &mut self.place_seq,
                    d,
                    self.cad_doc.as_mut(),
                );
                matches!(step, PlaceStep::Placed { .. })
            });
            match step {
                PlaceStep::SymbolPlaced(inst, message) => {
                    self.sym_instances.push(*inst);
                    self.status = message;
                    self.push_history(self.status.clone());
                }
                PlaceStep::Placed { index, message } => {
                    self.selected = Some(index);
                    self.log_event(serde_json::json!({
                        "kind": "place_click",
                        "placed": self.objects.get(index).map(|o| o.handle.clone()),
                        "x": wx,
                        "y": wy,
                    }));
                    let extra = self.clone_native_instances_for_new_range(before_len);
                    self.status = format!("{message}{extra}");
                    self.push_history(self.status.clone());
                }
                PlaceStep::Progress(msg) => {
                    self.status = msg;
                    self.push_history(self.status.clone());
                }
                PlaceStep::Rejected(msg) => {
                    self.status = format!("未放置：{msg}");
                    self.push_history(self.status.clone());
                }
            }
            // Keep placing until Esc / right-click.
            self.place_job = Some(job);
            return;
        }

        // Normal selection mode.
        if !ctx.input(|i| i.pointer.primary_clicked()) {
            return;
        }
        let Some(pos) = ctx.input(|i| i.pointer.interact_pos()) else {
            return;
        };
        if !xf.rect.contains(pos) {
            return;
        }
        if self.dialog_rect.is_some_and(|r| r.contains(pos)) {
            return;
        }
        let world = xf.to_world(pos);
        let tol = (14.0 / xf.scale.max(1e-9)).max(1.0);
        if let Some(i) = tianz_ui::pick_object(&self.objects, world.x, world.y, tol) {
            self.selected = Some(i);
            self.confirm_delete = None;
            self.accumulate_selected_room();
            let o = &self.objects[i];
            self.status = format!(
                "点选：{} {}（{}）",
                tianz_ui::type_label(o),
                o.handle,
                o.class
            );
        } else if self.selected.take().is_some() {
            // Clicking empty canvas clears the Palpa selection, so the panels
            // are not left editing an object the user just clicked away from.
            self.confirm_delete = None;
            self.status = "点击空白：已清除选择".into();
        }
    }

    fn draw_overlay(&self, ui: &egui::Ui) {
        let Some(xf) = self.editor.canvas.xf else {
            return;
        };
        let painter = ui.painter().with_clip_rect(xf.rect);
        let to_screen = |x: f64, y: f64| xf.to_screen(palpa_cad::geom::Vec2::new(x, y));

        // Selected object highlight (accent).
        if let Some(o) = self.selected.and_then(|i| self.objects.get(i)) {
            if let Some(w) = &o.wall {
                let a = to_screen(w.start[0], w.start[1]);
                let b = to_screen(w.end[0], w.end[1]);
                painter.line_segment([a, b], egui::Stroke::new(2.0, ACCENT));
                painter.circle_stroke(a, 5.0, egui::Stroke::new(2.0, ACCENT));
                painter.circle_stroke(b, 5.0, egui::Stroke::new(2.0, ACCENT));
            }
            if let Some((x, y)) = o.anchor {
                let p = to_screen(x, y);
                painter.circle_stroke(p, 8.0, egui::Stroke::new(2.0, ACCENT));
                painter.circle_filled(p, 2.5, ACCENT);
                let label = format!(
                    "{}{} {}",
                    if o.modified || o.is_new { "● " } else { "" },
                    tianz_ui::type_label(o),
                    o.handle
                );
                painter.text(
                    p + egui::vec2(12.0, -12.0),
                    egui::Align2::LEFT_BOTTOM,
                    label,
                    egui::FontId::proportional(12.0),
                    ACCENT,
                );
            }
        }

        // Placement rubber-band preview + banner.
        if let Some(job) = &self.place_job {
            if let Some(hp) = ui.ctx().input(|i| i.pointer.hover_pos()) {
                if xf.rect.contains(hp) && !self.dialog_rect.is_some_and(|r| r.contains(hp)) {
                    let w = xf.to_world(hp);
                    let (segs, circles) = job.preview((w.x, w.y), &self.objects);
                    let stroke = egui::Stroke::new(2.0, tianz_ui::PURPLE);
                    for (a, b) in &segs {
                        painter.line_segment([to_screen(a[0], a[1]), to_screen(b[0], b[1])], stroke);
                    }
                    for (cx, cy, r) in circles {
                        let c = to_screen(cx, cy);
                        let r_px = (r * xf.scale).max(2.0) as f32;
                        painter.circle_stroke(c, r_px, stroke);
                    }
                }
            }
            let bw = (xf.rect.width() - 32.0).clamp(180.0, 760.0);
            let galley = painter.layout(
                job.prompt_text(),
                egui::FontId::proportional(11.5),
                TEXT,
                (bw - 16.0).max(120.0),
            );
            let bh = galley.size().y.max(22.0) + 10.0;
            let rect = egui::Rect::from_min_size(
                xf.rect.min + egui::vec2(16.0, 12.0),
                egui::vec2(bw, bh),
            );
            painter.rect_filled(rect, 4.0, PANEL_BG);
            painter.rect_stroke(rect, 4.0, egui::Stroke::new(1.5, ACCENT), egui::StrokeKind::Outside);
            painter.galley(rect.min + egui::vec2(8.0, 5.0), galley, TEXT);
        }
    }

    fn history_window(&mut self, ctx: &egui::Context) {
        if !self.show_history {
            return;
        }
        let mut open = true;
        egui::Window::new("命令历史（F2）")
            .default_pos([320.0, 300.0])
            .default_size([540.0, 260.0])
            .open(&mut open)
            .frame(
                egui::Frame::NONE
                    .fill(DIALOG_BG)
                    .inner_margin(10.0)
                    .stroke(egui::Stroke::new(1.0, tianz_ui::ACCENT_DIM)),
            )
            .show(ctx, |ui| {
                tianz_ui::apply_theme(ui);
                egui::ScrollArea::vertical()
                    .id_salt("palpa_tz_history")
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        for line in &self.cmd_history {
                            ui.label(egui::RichText::new(line).monospace().color(TEXT));
                        }
                    });
            });
        self.show_history = open;
    }

    fn zoom_to(&mut self, x: f64, y: f64) {
        let index = self.editor.session.active;
        if let Some(state) = self.editor.session.docs.get_mut(index) {
            state.set_view_quiet(cadcraft_engine::View {
                center: palpa_cad::geom::Vec2::new(x, y),
                height: 12_000.0,
            });
        }
    }

    /// PRD F6 trace-back: switch to the source drawing tab, select the room the
    /// band came from, and frame it.
    fn trace_plan_source(&mut self) {
        let Some(src) = self.plan_source.clone() else {
            return;
        };
        let Some(uid) = self.plan_source_uid else {
            self.status = "回溯源房间失败：排布带不是从房间取来的（没有来源页签）".into();
            self.push_history(self.status.clone());
            return;
        };
        let Some(idx) = self.editor.session.docs.iter().position(|d| d.uid == uid) else {
            self.status = format!(
                "回溯源房间失败：来源图纸页签已关闭（原图应含 handle {}）；请重新打开源图后再试",
                src.handle
            );
            self.push_history(self.status.clone());
            return;
        };
        if idx != self.editor.session.active {
            self.editor.session.active = idx;
            self.sync_active_tab();
        }
        // Re-find the room by its handle in the source tab (index only as fallback).
        let Some(oi) = self
            .objects
            .iter()
            .position(|o| o.handle == src.handle)
            .or_else(|| {
                self.objects
                    .get(src.object)
                    .filter(|o| o.handle == src.handle)
                    .map(|_| src.object)
            })
        else {
            self.status = format!(
                "回溯源房间失败：来源图纸（{} 个对象）里已找不到 handle {}；可能该对象已被删除",
                self.objects.len(),
                src.handle
            );
            self.push_history(self.status.clone());
            return;
        };
        self.selected = Some(oi);
        let index = self.editor.session.active;
        if let Some(state) = self.editor.session.docs.get_mut(index) {
            state.set_view_quiet(cadcraft_engine::View {
                center: palpa_cad::geom::Vec2::new((src.x0 + src.x1) / 2.0, (src.y0 + src.y1) / 2.0),
                height: ((src.y1 - src.y0).max(src.x1 - src.x0) * 1.8).max(1000.0),
            });
        }
        self.status = format!(
            "已回到源房间「{}」（handle {}，{:.2} m²）：排布带取自它的包围盒 {:.0}×{:.0} mm",
            src.label,
            src.handle,
            src.area_m2,
            src.x1 - src.x0,
            src.y1 - src.y0
        );
        self.push_history(self.status.clone());
    }
}

fn writeback_remove(doc: &mut acadrust::CadDocument, handles: &[u64]) {
    palpa_dwg::writeback::remove_entities(doc, handles);
}

fn row_drag(
    ui: &mut egui::Ui,
    label: &str,
    v: &mut f64,
    speed: f64,
    range: std::ops::RangeInclusive<f64>,
) {
    ui.label(label);
    ui.add(egui::DragValue::new(v).speed(speed).range(range));
    ui.end_row();
}

fn kv(ui: &mut egui::Ui, key: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.add_sized(
            [128.0, 16.0],
            egui::Label::new(egui::RichText::new(key).color(TEXT_WEAK)).truncate(),
        );
        ui.label(egui::RichText::new(value).color(TEXT));
    });
}

/// Toggle CADCraft's own side panels for Palpa's compact layout: the outer
/// Palpa panels stay, CADCraft's toolbar / file tabs / command line / status
/// bar remain reachable (menus, shortcuts and typed commands keep working);
/// only the duplicated tool-set and layer/properties docks are hidden.
fn palpa_apply_layout(ui: &mut cadcraft_ui_egui::UiState, compact: bool) {
    ui.show_toolsets = !compact;
    ui.show_palettes = !compact;
}

fn main() -> eframe::Result<()> {
    let arg = std::env::args().nth(1).map(std::path::PathBuf::from);
    let (startup, is_sample) = match resolve_startup_path(arg) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("palpa-gui: {e}");
            std::process::exit(2);
        }
    };
    let path = Some(startup);

    let mut session = Session::empty();
    let mut initial_view: Option<(f64, f64, f64, f64)> = None;
    let mut objects = Vec::new();
    let mut cad_doc: Option<acadrust::CadDocument> = None;
    if let Some(path) = &path {
        match open_any(path) {
            Ok((drawing, native)) => {
                let title = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "drawing".to_string());
                let framed = palpa_cad::preview::model_extents(&drawing);
                let index =
                    session.open_drawing(drawing, &title, None); // path=None → qsave routes to the Palpa file bridge, never overwrites the source DWG
                if !framed.is_empty() {
                    session.docs[index].set_view_quiet(cadcraft_engine::View {
                        center: framed.center(),
                        height: live::fit_view_height(framed.width(), framed.height(), 1.4, 1.1),
                    });
                    initial_view = Some((framed.center().x, framed.center().y, framed.width(), framed.height()));
                }
                match tianz::load(path) {
                    Ok(list) => {
                        eprintln!("palpa-gui: {} TCH objects", list.len());
                        objects = list;
                    }
                    Err(e) => eprintln!("palpa-gui: TCH decode failed: {e}"),
                }
                cad_doc = native;
            }
            Err(e) => {
                eprintln!("palpa-gui: {}: {e}", path.display());
                std::process::exit(1);
            }
        }
    }

    let initial_uid = session.docs.first().map(|d| d.uid).unwrap_or(0);
    let initial_kind = if cad_doc.is_some() {
        DocKind::SourceDwg
    } else {
        DocKind::Canvas
    };
    let file_bridge = crate::filedlg::FileBridge::default();
    let mut editor = CadApp::new(session, file_bridge.services());
    // Keep all CADCraft chrome enabled (defaults) alongside the outer Palpa panels.
    editor.ui.interface_language = cadcraft_ui_egui::i18n::Preference::Chinese;
    // Default to a wide canvas. PALPA_GUI_COMPACT=0 restores all panels.
    let compact = std::env::var("PALPA_GUI_COMPACT")
        .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "on" | "yes"))
        .unwrap_or(true);
    palpa_apply_layout(&mut editor.ui, compact);

    let categories = tianz_ui::catalog();
    let open_category = categories.iter().position(|c| c.name == "墙体");
    let mut selected = std::env::var("PALPA_GUI_SELECT").ok().and_then(|want| {
        objects
            .iter()
            .position(|o| o.class == want || o.handle.eq_ignore_ascii_case(&want))
    });
    let dialog = std::env::var("PALPA_GUI_DIALOG").ok().and_then(|name| {
        let kind = match name.as_str() {
            "wall" => tianz_ui::DialogKind::Wall,
            "opening" => tianz_ui::DialogKind::Opening,
            "column" => tianz_ui::DialogKind::Column,
            "stair" => tianz_ui::DialogKind::Stair,
            _ => return None,
        };
        let selected_obj = selected.and_then(|i| objects.get(i));
        Some(tianz_ui::ActiveDialog::for_kind(kind, selected_obj))
    });
    if selected.is_none() && std::env::var("PALPA_GUI_SELECT").is_ok() {
        selected = None;
    }
    let left_tab = match std::env::var("PALPA_GUI_LEFT_TAB").ok().as_deref() {
        Some("1") | Some("plan") => 1,
        _ => 0,
    };
    let window = PalpaWindow {
        editor,
        objects,
        categories,
        open_category,
        selected,
        filter: String::new(),
        dialog,
        dialog_rect: None,
        status: if is_sample {
            "样图模式：未指定图纸路径，当前打开的是内置样图（文件 ▸ 打开 / ⌘O 可选择自己的 DWG/DXF；左栏可另存 DWG / 导出 DXF 或切「规划排房」）"
                .to_string()
        } else {
            "就绪：左栏可「另存 DWG / 导出 DXF」或切「规划排房」；参数框可应用到选中对象或放置新构件。"
                .to_string()
        },
        command_input: String::new(),
        cmd_history: Vec::new(),
        show_history: false,
        frames: 0,
        source_path: path.clone(),
        cad_doc,
        change_log: Vec::new(),
        native_patch_count: 0,
        confirm_delete: None,
        place_job: None,
        place_seq: 0,
        left_tab,
        plan_form: live::PlanForm::default(),
        plan_drawing: None,
        plan_summary: String::new(),
        plan_run_count: 0,
        plan_source: None,
        plan_source_uid: None,
        plan_solved_sig: None,
        plan_stale: false,
        demo_done: false,
        pending_view: initial_view.map(|(cx, cy, w, h)| (cx, cy, w, h, 5)),
        sym_dlg: None,
        sym_instances: Vec::new(),
        room_win: false,
        room_accum: None,
        mono_backup: None,
        native_qe: NativeQeState::default(),
        ask: None,
        tool_dlg: None,
        info_win: None,
        annot_scale: 100.0,
        active_uid: initial_uid,
        active_kind: initial_kind,
        doc_stash: HashMap::new(),
        file_bridge,
        undo_native: Vec::new(),
        redo_native: Vec::new(),
        pending_close: None,
        plan_preview_uid: None,
        compact,
        compact_properties: false,
        layout_probe_done: false,
        scene_review: SceneReviewState::default(),
    };

    let window_title = format!(
        "Palpa — {}{}",
        path.as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        if is_sample { "（样图）" } else { "" }
    );
    // PALPA_GUI_WINDOW=1280x800 → fixed-size window for layout measurements
    // (default keeps the previous maximised 1680×1000 behaviour).
    let manual_window = std::env::var("PALPA_GUI_WINDOW").ok().and_then(|s| {
        let (w, h) = s.split_once('x')?;
        Some([w.trim().parse::<f32>().ok()?, h.trim().parse::<f32>().ok()?])
    });
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(manual_window.unwrap_or([1680.0, 1000.0]))
            .with_maximized(manual_window.is_none())
            .with_min_inner_size([1100.0, 700.0])
            .with_title(window_title)
            .with_icon(window_icon()),
        ..Default::default()
    };
    eframe::run_native("Palpa", options, Box::new(|_cc| Ok(Box::new(window))))
}

/// Open DWG (keeping native `CadDocument` for lossless custom-object write-back)
/// or DXF (canvas only, `None` native document).
pub(crate) fn open_any(
    path: &std::path::Path,
) -> Result<(palpa_cad::doc::Drawing, Option<acadrust::CadDocument>), String> {
    let is_dxf = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("dxf"));
    if is_dxf {
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        let drawing = palpa_cad::dxf::read(&bytes, &path.to_string_lossy())?;
        return Ok((drawing, None));
    }
    let cad_doc = palpa_dwg::writeback::load_doc(path)?;
    let mut bridge = palpa_cad::bridge::from_acadrust(&cad_doc);
    bridge
        .drawing
        .header
        .set_str("ACADVER", cad_doc.version.as_str());
    Ok((bridge.drawing, Some(cad_doc)))
}

fn install_cjk_fonts(ctx: &egui::Context) {
    let candidates: &[&str] = if cfg!(target_os = "macos") {
        &[
            "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
            "/Library/Fonts/Arial Unicode.ttf",
            "/System/Library/Fonts/STHeiti Light.ttc",
        ]
    } else if cfg!(windows) {
        &[
            "C:\\Windows\\Fonts\\msyh.ttc",
            "C:\\Windows\\Fonts\\simhei.ttf",
            "C:\\Windows\\Fonts\\simsun.ttc",
        ]
    } else {
        &[
            "/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf",
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
        ]
    };
    let Some(bytes) = candidates.iter().find_map(|p| std::fs::read(p).ok()) else {
        return;
    };
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "palpa-cjk".to_string(),
        std::sync::Arc::new(egui::FontData::from_owned(bytes)),
    );
    for family in [
        egui::FontFamily::Proportional,
        egui::FontFamily::Monospace,
    ] {
        if let Some(list) = fonts.families.get_mut(&family) {
            list.push("palpa-cjk".to_string());
        }
    }
    ctx.set_fonts(fonts);
}

fn window_icon() -> egui::IconData {
    let png = include_bytes!("../assets/palpa-icon.png");
    let image = image::load_from_memory(png)
        .expect("palpa-icon.png is rendered from docs/assets/palpa-logo.svg")
        .into_rgba8();
    let (width, height) = image.dimensions();
    egui::IconData {
        rgba: image.into_raw(),
        width,
        height,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::BTreeMap;

    fn room_fields() -> BTreeMap<String, serde_json::Value> {
        let mut fields = BTreeMap::new();
        fields.insert("s158".into(), json!({"text": "会议室"}));
        fields.insert(
            "poly1b0".into(),
            json!({"pts": [
                {"xy": [0.0, 0.0]},
                {"xy": [4000.0, 0.0]},
                {"xy": [4000.0, 3000.0]},
                {"xy": [0.0, 3000.0]},
            ]}),
        );
        fields
    }

    #[test]
    fn a_room_seeds_the_band_and_keeps_the_trace_back() {
        let fields = room_fields();
        let seed = plan_seed_from("TCH_SPACE", "0xFF10", &fields, 7).expect("room seeds a band");
        assert_eq!(seed.object, 7, "object index travels with the seed");
        assert_eq!(seed.handle, "0xFF10");
        assert_eq!(seed.label, "会议室");
        assert_eq!((seed.x0, seed.y0, seed.x1, seed.y1), (0.0, 0.0, 4000.0, 3000.0));
        assert!((seed.area_m2 - 12.0).abs() < 1e-9, "4.0 x 3.0 m");
    }

    #[test]
    fn only_native_rooms_seed_a_band() {
        let fields = room_fields();
        assert!(plan_seed_from("TCH_WALL", "0x1", &fields, 0).is_none());
        let empty = BTreeMap::new();
        assert!(plan_seed_from("TCH_SPACE", "0x2", &empty, 0).is_none());
    }

    #[test]
    fn a_non_rectangular_room_cannot_seed_a_band() {
        // L-shape: 4000x3000 box minus a 2000x1500 corner → 30 % smaller than
        // its bounding box, so it must be refused rather than delivered as a
        // confirmed rectangle (PRD v1.3 第五批 P0).
        let mut fields = BTreeMap::new();
        fields.insert("s158".into(), json!({"text": "L 形房间"}));
        fields.insert(
            "poly1b0".into(),
            json!({"pts": [
                {"xy": [0.0, 0.0]},
                {"xy": [4000.0, 0.0]},
                {"xy": [4000.0, 1500.0]},
                {"xy": [2000.0, 1500.0]},
                {"xy": [2000.0, 3000.0]},
                {"xy": [0.0, 3000.0]},
            ]}),
        );
        assert!(
            plan_seed_from("TCH_SPACE", "0xFF20", &fields, 3).is_none(),
            "an L-shaped room has no rectangular band"
        );
    }

    #[test]
    fn startup_path_never_substitutes_the_sample() {
        // Explicit existing path → that file, not flagged as sample.
        let tmp = std::env::temp_dir().join("palpa_startup_probe.dwg");
        std::fs::write(&tmp, b"x").unwrap();
        let (p, sample) = resolve_startup_path(Some(tmp.clone())).unwrap();
        assert_eq!(p, tmp);
        assert!(!sample);
        // Explicit missing path → error, never the sample.
        let missing = tmp.with_file_name("palpa_startup_missing_xyz.dwg");
        let _ = std::fs::remove_file(&missing);
        assert!(resolve_startup_path(Some(missing)).is_err());
        // No argument → the sample, flagged as such.
        if tianz::default_sample_dwg().is_some() {
            let (_, sample) = resolve_startup_path(None).unwrap();
            assert!(sample);
        }
        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn plan_export_requires_a_fresh_solve() {
        let base = live::PlanForm::default();
        let sig = plan_params_sig(&base);
        assert_eq!(sig, plan_params_sig(&live::PlanForm::default()));
        let mut changed = base.clone();
        changed.length_mm += 500.0;
        assert_ne!(sig, plan_params_sig(&changed), "any parameter change drifts the signature");
        assert!(plan_export_allowed(true, false));
        assert!(!plan_export_allowed(true, true), "stale result cannot be exported");
        assert!(!plan_export_allowed(false, false), "nothing to export before solving");
    }
}
