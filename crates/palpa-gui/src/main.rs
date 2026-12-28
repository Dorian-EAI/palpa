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

mod forward;
mod symbols;
mod triage;
mod live;
mod tianz;
mod tianz_ui;

use cadcraft_engine::Session;
use cadcraft_ui_egui::{CadApp, Services};
use eframe::egui;
use live::{LayerCmd, PlaceJob, PlaceStep};
use tianz_ui::{ACCENT, DIALOG_BG, INK, PANEL_BG, TEXT, TEXT_WEAK};


fn tianz_ui_room_area(o: &tianz::TchObject) -> Option<f64> {
    tianz::space_area_m2(o)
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
    demo_done: bool,
    pending_view: Option<(f64, f64, f64, f64, u8)>,
    // Round 7 additions: rooms, symbols, native quick edit
    sym_dlg: Option<(tianz_ui::SymTool, crate::symbols::SymParams)>,
    sym_instances: Vec<crate::symbols::SymInstance>,
    room_win: bool,
    room_accum: Option<Vec<(usize, f64, String)>>,
    mono_backup: Option<Vec<(String, palpa_cad::doc::color::Color)>>,
    native_qe: NativeQeState,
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
        self.right_panel(ui);
        self.command_bar(ui);
        self.editor.ui(ui);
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
        if frame.applied {
            self.after_object_edited(selected);
        }
        if let Some(d) = frame.place_dialog {
            self.start_place_from_dialog(d);
        }
        self.history_window(&ctx);
        self.sym_dialog_window(&ctx);
        self.room_window(&ctx);
    }
}

impl PalpaWindow {
    /// Optional screenshot/regression hook (`PALPA_GUI_DEMO`):
    /// `apply_wall` | `place_wall` | `plan`. Only runs when explicitly set.
    fn run_demo_hook(&mut self, _ctx: &egui::Context) {
        let Ok(kind) = std::env::var("PALPA_GUI_DEMO") else {
            return;
        };
        match kind.as_str() {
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
                    live::edit_drawing_tx(&mut self.editor.session, "放置新构件", |d| {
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
                    live::edit_drawing_tx(&mut self.editor.session, "放置楼梯几何", |d| {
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
                live::edit_drawing_tx(&mut self.editor.session, "生成轴网与建筑符号", |d| {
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
        live::edit_drawing_tx(&mut self.editor.session, "生成房间轮廓", |d| {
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
        live::edit_drawing_tx(&mut self.editor.session, "轴号显隐", |d| {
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
        live::edit_drawing_tx(&mut self.editor.session, "删除轴号", |d| {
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
        live::edit_drawing_tx(&mut self.editor.session, "重排轴号", |d| {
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
            live::edit_drawing_tx(&mut self.editor.session, "图变单色", |d| {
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
            live::edit_drawing_tx(&mut self.editor.session, "颜色恢复", |d| {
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
        let cad_doc = &mut self.cad_doc;
        live::edit_drawing_tx(&mut self.editor.session, "符号对齐", |d| {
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
        if let Some(doc) = cad_doc.as_mut() {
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
        live::edit_drawing_tx(&mut self.editor.session, "标高改值", |d| {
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
                let title = path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "DWG".into());
                let mut objects = tianz::load(path).unwrap_or_default();
                for o in &mut objects {
                    if let Some(w) = &o.wall {
                        o.edit.measured_faces = live::measure_wall_faces(&drawing, (w.start[0], w.start[1]), (w.end[0], w.end[1]));
                    }
                }
                let idx = self.editor.session.open_drawing(drawing, &title, None);
                self.editor.session.active = idx;
                self.objects = objects;
                self.cad_doc = cad;
                self.source_path = Some(path.to_path_buf());
                self.status = format!("已在新页签打开 {}（{} 个 TCH 对象）", title, self.objects.len());
            }
            Err(e) => {
                self.status = format!("打开 {} 失败：{e}", path.display());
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
        let Some(i) = sel.filter(|i| *i < self.objects.len()) else {
            return;
        };
        let handle = self.objects[i].handle.clone();
        let class = self.objects[i].class.clone();

        let mut face_move_note: Option<String> = None;
        let is_wall = matches!(class.as_str(), "TCH_WALL" | "TCH_CURTAIN_WALL");
        self.objects[i].edit.base_faces_moved = false;
        let objects = &mut self.objects;
        let cad_doc = &mut self.cad_doc;
        live::edit_drawing_tx(&mut self.editor.session, "应用构件参数", |d| {
            if is_wall {
                if let Some(w) = objects[i].wall.as_ref() {
                    let (nl, nr) = (w.faces[0], w.faces[1]);
                    let res = live::move_wall_face_lines(d, cad_doc.as_mut(), &mut objects[i], nl, nr);
                    match res {
                        Ok(m) => {
                            objects[i].edit.base_faces_moved = true;
                            face_move_note = Some(m);
                        }
                        Err(e) => {
                            objects[i].edit.base_faces_moved = false;
                            face_move_note = Some(e);
                        }
                    }
                }
            }
            live::sync_object_canvas(d, &mut objects[i]);
            true
        });

        let face_extra = face_move_note
            .map(|n| format!("；{n}"))
            .unwrap_or_default();

        let native_note = if let Some(doc) = self.cad_doc.as_mut() {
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
        let committed = live::edit_drawing_tx(&mut self.editor.session, label, |d| {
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
                    "已另存并回读校验通过：{}（{:.2} MB，含修改清单 {}；原图未改动。提示：顶部 CADCraft 菜单的保存只管画布几何，原生 TCH 请用本按钮）",
                    path.display(),
                    bytes as f64 / 1_048_576.0,
                    manifest.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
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

        live::edit_drawing_tx(&mut self.editor.session, "删除构件几何", |d| {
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
        let total: usize = self.categories.iter().map(|c| c.commands.len()).sum();
        let wired_count: usize = self
            .categories
            .iter()
            .flat_map(|c| c.commands.iter())
            .filter(|cmd| tianz_ui::wired(&cmd.command).is_some())
            .count();
        egui::Panel::left("palpa_tianz_tools")
            .resizable(true)
            .default_size(256.0)
            .frame(
                egui::Frame::NONE
                    .fill(PANEL_BG)
                    .inner_margin(egui::Margin::same(8)),
            )
            .show(ui, |ui| {
                tianz_ui::apply_theme(ui);
                ui.heading(egui::RichText::new("Palpa").size(17.0).color(ACCENT).strong());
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
                        .on_hover_text("将原生 TCH 改写与构件几何另存为新 DWG 副本（不覆盖原图），写出后自动重读校验")
                        .clicked()
                    {
                        self.save_dwg_copy();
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
                });
                ui.separator();

                if self.left_tab == 1 {
                    self.plan_tab_ui(ui);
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
    }

    fn plan_tab_ui(&mut self, ui: &mut egui::Ui) {
        let mut do_solve = false;
        let mut do_export = false;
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
            if ui
                .add(egui::Button::new(egui::RichText::new("求解排房").color(INK).strong()).fill(ACCENT))
                .clicked()
            {
                do_solve = true;
            }
            if ui
                .add_enabled(self.plan_drawing.is_some(), egui::Button::new("导出方案 DXF"))
                .clicked()
            {
                do_export = true;
            }
            ui.add_space(6.0);
            ui.add(
                egui::Label::new(
                    egui::RichText::new(&self.plan_summary)
                        .small()
                        .color(if self.plan_summary.is_empty() { TEXT_WEAK } else { ACCENT }),
                )
                .wrap(),
            );
        }

        if do_solve {
            self.run_plan_now();
        }
        if do_export {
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
                self.plan_run_count += 1;
                let framed = palpa_cad::preview::model_extents(&run.preview_drawing);
                let title = format!("Palpa 方案 #{}", self.plan_run_count);
                let idx = self.editor.session.open_drawing(run.preview_drawing, &title, None);
                self.editor.session.active = idx;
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
                self.plan_summary = format!("排房求解失败：{e}");
            }
        }
        self.status = self.plan_summary.clone();
        self.push_history(format!("规划排房：{}", self.status));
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

        egui::Panel::right("palpa_tianz_properties")
            .default_size(318.0)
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
        let mut submit = false;
        let mut toggle_history = false;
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
                                .desired_width(300.0)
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
                        ui.separator();
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(status.as_str()).small().color(ACCENT),
                            )
                            .truncate(),
                        );
                    });
                });
        }
        if toggle_history {
            self.show_history = !self.show_history;
        }
        if submit {
            self.run_command_line();
        }
    }

    fn canvas_click_or_place(&mut self, ctx: &egui::Context) {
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
            live::edit_drawing_tx(&mut self.editor.session, "放置新构件", |d| {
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

fn main() -> eframe::Result<()> {
    let arg = std::env::args().nth(1).map(std::path::PathBuf::from);
    let path = match arg.filter(|p| p.exists() || p.extension().is_some_and(|e| e == "dwg" || e == "dxf")) {
        Some(p) if p.exists() => Some(p),
        _ => tianz::default_sample_dwg(),
    };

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
                    session.open_drawing(drawing, &title, None); // path=None → qsave routes to safe ui.saveas (no-op), never overwrites source DWG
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

    let mut editor = CadApp::new(
        session,
        Services {
            pick_open: None,
            pick_save: None,
        },
    );
    // Keep all CADCraft chrome enabled (defaults) alongside the outer Palpa panels.
    editor.ui.interface_language = cadcraft_ui_egui::i18n::Preference::Chinese;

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
        status: "就绪：左栏可「另存 DWG / 导出 DXF」或切「规划排房」；参数框可应用到选中对象或放置新构件。"
            .to_string(),
        command_input: String::new(),
        cmd_history: Vec::new(),
        show_history: false,
        frames: 0,
        source_path: path,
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
        demo_done: false,
        pending_view: initial_view.map(|(cx, cy, w, h)| (cx, cy, w, h, 5)),
        sym_dlg: None,
        sym_instances: Vec::new(),
        room_win: false,
        room_accum: None,
        mono_backup: None,
        native_qe: NativeQeState::default(),
    };

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1680.0, 1000.0])
            .with_maximized(true)
            .with_min_inner_size([1100.0, 700.0])
            .with_title("Palpa")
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
