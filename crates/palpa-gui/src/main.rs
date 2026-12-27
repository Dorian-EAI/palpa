//! Palpa desktop window — Tianzheng-style interaction over the CADCraft canvas.
//!
//! Per the GUI REA (`docs/palpa-GUI.md`, `out/arx/gui/`):
//! - left: 天正建筑 tool panel — 21 categories, 428 commands (T20V8 `tchcmd.txt`);
//!   the wired commands open their REA parameter windows;
//! - right: 特性 panel — AutoCAD-style Chinese field names (`左侧宽`/`右侧宽`/
//!   `墙高` …) read from the decoded `TCH_*` objects;
//! - bottom: 命令 line — accepts Tianzheng aliases / Chinese labels (TgWall,
//!   TOpening, 绘制墙体 …) and forwards anything else to CADCraft's command line;
//! - canvas: click a wall / opening / column / text to select it (gold marker).
//!
//! Editing: parameter windows can apply values to the selected TCH object in
//! this session (memory); binary DWG write-back is not implemented yet.

mod tianz;
mod tianz_ui;

use cadcraft_engine::Session;
use cadcraft_ui_egui::{CadApp, Services};
use eframe::egui;
use tianz_ui::{GOLD, GOLD_DIM, INK, PANEL_BG, TEXT, TEXT_WEAK};

struct PalpaWindow {
    editor: CadApp,
    objects: Vec<tianz::TchObject>,
    categories: Vec<tianz_ui::Category>,
    /// Accordion: the one expanded Tianzheng category.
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
}

impl eframe::App for PalpaWindow {
    /// Forward CADCraft's per-frame logic (close requests, fonts, theme,
    /// shortcuts, dropped files) — layout is ours, so `ui` does not run
    /// `editor.ui` (which would also draw CADCraft's Aphrody-purple chrome).
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.editor.logic(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // CadApp re-installs its own font set on its first frame; on the next
        // frame we put a CJK-capable font in front so both the Chinese CADCraft
        // chrome and the Tianzheng panels render Chinese instead of tofu.
        if self.frames == 1 {
            install_cjk_fonts(&ctx);
            ctx.request_repaint();
        }
        self.frames = self.frames.saturating_add(1);
        if ctx.input(|i| i.key_pressed(egui::Key::F2)) {
            self.show_history = !self.show_history;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.dialog = None;
        }

        self.left_panel(ui);
        self.right_panel(ui);
        self.command_bar(ui);
        // Only the canvas: CADCraft's chrome (menus, tabs, status bar, dynamic
        // input) paints with Aphrody-purple tokens and is not used here.
        let lang = self.editor.language();
        cadcraft_ui_egui::i18n::with_language(lang, || {
            cadcraft_ui_egui::canvas::show(&mut self.editor, ui);
        });
        // `canvas::show` strokes the active model tile with `Tokens::accent`
        // (Aphrody purple); paint a gold outer frame over it.
        if let Some(rect) = self.editor.canvas.xf.map(|xf| xf.rect) {
            ui.painter().rect_stroke(
                rect,
                0.0,
                egui::Stroke::new(3.0, GOLD),
                egui::StrokeKind::Outside,
            );
        }

        self.canvas_click(&ctx);
        self.draw_overlay(ui);
        let selected = self.selected;
        self.dialog_rect = tianz_ui::show_dialog(
            &ctx,
            &mut self.dialog,
            &mut self.objects,
            selected,
            &mut self.status,
        );
        self.history_window(&ctx);
    }
}

impl PalpaWindow {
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

    fn run_tianz_command(&mut self, label: &str, command: &str) {
        match tianz_ui::wired(command) {
            Some(tianz_ui::WiredCommand::Dialog(kind)) => {
                self.open_dialog(kind);
                self.status = format!(
                    "{}（{}）：「{}」参数框（REA）",
                    label,
                    command,
                    kind.label()
                );
                self.push_history(format!("{command} → 打开「{}」参数框", kind.label()));
            }
            Some(tianz_ui::WiredCommand::ObjectInfo) => {
                if self.selected.is_none() {
                    self.selected = self
                        .objects
                        .iter()
                        .position(|o| {
                            matches!(
                                o.class.as_str(),
                                "TCH_WALL" | "TCH_OPENING" | "TCH_COLUMN"
                            )
                        })
                        .or_else(|| (!self.objects.is_empty()).then_some(0));
                }
                self.status = match self.selected.and_then(|i| self.objects.get(i)) {
                    Some(o) => format!(
                        "对象查询：{} {}（{}，{}，{}）",
                        tianz_ui::type_label(o),
                        o.handle,
                        o.class,
                        if o.verified { "逐位验证" } else { "未验证" },
                        if o.modified { "已修改·内存" } else { "原始" }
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
            None => {
                self.status = format!(
                    "{}（{}）：已登记于 REA 命令表，Palpa 未接入执行",
                    label, command
                );
                self.push_history(self.status.clone());
            }
        }
    }

    fn run_command_line(&mut self) {
        let raw = self.command_input.trim().to_string();
        self.command_input.clear();
        if raw.is_empty() {
            return;
        }
        self.push_history(format!("命令: {raw}"));
        if let Some(cmd) = tianz_ui::resolve_command(&raw) {
            self.run_tianz_command(&cmd.label, &cmd.command);
        } else {
            let out = self.editor.cmdline(&raw);
            let msg = out.unwrap_or_else(|| {
                format!("未知命令: {raw}（不是天正命令别名/名称，也不是 CADCraft 命令）")
            });
            self.push_history(msg.clone());
            self.status = msg;
        }
    }

    /// 天正建筑 tool panel (left): categories from the T20V8 capture.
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
            .resizable(false)
            .exact_size(236.0)
            .frame(
                egui::Frame::NONE
                    .fill(PANEL_BG)
                    .inner_margin(egui::Margin::same(8)),
            )
            .show(ui, |ui| {
                tianz_ui::apply_theme(ui);
                ui.horizontal(|ui| {
                    ui.heading(egui::RichText::new("天正建筑").size(16.0).color(GOLD));
                    ui.label(egui::RichText::new("T20V8 · REA").small().color(TEXT_WEAK));
                });
                ui.label(
                    egui::RichText::new(format!(
                        "面板 21 类 · 命令 {total} 条 · 已接入 {wired_count}",
                    ))
                    .small()
                    .color(TEXT_WEAK),
                );
                ui.separator();
                egui::ScrollArea::vertical()
                    .id_salt("palpa_tz_categories")
                    .auto_shrink([false, false])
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
                                        .color(if open { GOLD } else { TEXT })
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
                                        let wired = tianz_ui::wired(&cmd.command).is_some();
                                        let text = if wired {
                                            egui::RichText::new(format!("▌ {}", cmd.label))
                                                .color(GOLD)
                                                .strong()
                                        } else {
                                            egui::RichText::new(format!("   {}", cmd.label))
                                                .color(TEXT_WEAK)
                                        };
                                        let resp = ui
                                            .add(egui::Button::new(text).frame(false))
                                            .on_hover_text(format!(
                                                "{}  [{}]",
                                                cmd.label, cmd.command
                                            ));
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
                ui.add(
                    egui::Label::new(egui::RichText::new(&self.status).small().color(GOLD)).wrap(),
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

    /// 特性 panel (right): object picker + AutoCAD-style property groups.
    fn right_panel(&mut self, ui: &mut egui::Ui) {
        let mut clicked_object: Option<usize> = None;
        let mut zoom_to: Option<(f64, f64)> = None;
        let mut open_command: Option<tianz_ui::DialogKind> = None;
        let objects = &self.objects;
        let selected = self.selected;
        let filter = &mut self.filter;
        let verified = objects.iter().filter(|o| o.verified).count();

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
                    ui.heading(egui::RichText::new("特性").size(16.0).color(GOLD));
                    ui.label(egui::RichText::new("天正对象").small().color(TEXT_WEAK));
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
                                if o.modified { "● " } else { "" },
                                tianz_ui::type_label(o),
                                o.handle
                            );
                            let is_selected = selected == Some(i);
                            let button = if is_selected {
                                egui::Button::new(
                                    egui::RichText::new(label).color(INK).strong(),
                                )
                                .fill(GOLD)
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
                                    if o.verified { "" } else { " · 未验证" }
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
                                "在列表或画布上点选 TCH_* 对象。属性按 REA 的天正字段名显示：类型（墙/门窗/柱…）与数据（左侧宽、右侧宽、墙高、门宽、门高、门槛高…）。",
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
                            .color(GOLD),
                    );
                    if o.modified {
                        ui.label(egui::RichText::new("● 已改（内存）").small().color(GOLD));
                    }
                });
                ui.label(
                    egui::RichText::new(format!(
                        "{} · {} · {}",
                        o.class,
                        o.handle,
                        if o.verified { "已验证" } else { "未验证" }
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
                ui.separator();
                egui::ScrollArea::vertical()
                    .id_salt("palpa_tz_properties")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for (group, rows) in tianz_ui::property_groups(o) {
                            egui::CollapsingHeader::new(
                                egui::RichText::new(group).color(GOLD).strong(),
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
                    });
            });

        if let Some(i) = clicked_object {
            self.selected = Some(i);
        }
        if let Some(kind) = open_command {
            let selected = self.selected.and_then(|i| self.objects.get(i));
            self.dialog = Some(tianz_ui::ActiveDialog::for_kind(kind, selected));
            self.status = format!("已打开「{}」参数框（REA）", kind.label());
        }
        if let Some((x, y)) = zoom_to {
            self.zoom_to(x, y);
        }
    }

    /// Bottom Tianzheng/AutoCAD-style command line.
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
                        .fill(tianz_ui::DIALOG_BG)
                        .inner_margin(egui::Margin::symmetric(8, 4)),
                )
                .show(ui, |ui| {
                    tianz_ui::apply_theme(ui);
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("命令:").color(GOLD).strong());
                        let resp = ui.add(
                            egui::TextEdit::singleline(command_input)
                                .desired_width(300.0)
                                .hint_text("TgWall / 绘制墙体 / TOpening / TRStair / PLINE …"),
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
                                egui::RichText::new(status.as_str()).small().color(GOLD),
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

    /// Click on the canvas → select the nearest TCH object (walls along their
    /// axis segment, others at their placement anchor).
    fn canvas_click(&mut self, ctx: &egui::Context) {
        if !ctx.input(|i| i.pointer.primary_clicked()) {
            return;
        }
        let Some(pos) = ctx.input(|i| i.pointer.interact_pos()) else {
            return;
        };
        let Some(xf) = self.editor.canvas.xf else {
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
            let o = &self.objects[i];
            self.status = format!(
                "点选：{} {}（{}）",
                tianz_ui::type_label(o),
                o.handle,
                o.class
            );
        }
    }

    /// Gold highlight for the selected object on the canvas.
    fn draw_overlay(&self, ui: &egui::Ui) {
        let Some(xf) = self.editor.canvas.xf else {
            return;
        };
        let Some(o) = self.selected.and_then(|i| self.objects.get(i)) else {
            return;
        };
        // Draw on the root canvas Ui layer (below parameter windows), so the
        // selection marker never paints over a dialog.
        let painter = ui.painter().with_clip_rect(xf.rect);
        let to_screen = |x: f64, y: f64| xf.to_screen(palpa_cad::geom::Vec2::new(x, y));
        if let Some(w) = &o.wall {
            let a = to_screen(w.start[0], w.start[1]);
            let b = to_screen(w.end[0], w.end[1]);
            painter.line_segment([a, b], egui::Stroke::new(3.0, GOLD));
            painter.circle_stroke(a, 5.0, egui::Stroke::new(2.0, GOLD));
            painter.circle_stroke(b, 5.0, egui::Stroke::new(2.0, GOLD));
        }
        if let Some((x, y)) = o.anchor {
            let p = to_screen(x, y);
            painter.circle_stroke(p, 8.0, egui::Stroke::new(2.0, GOLD));
            painter.circle_filled(p, 2.5, GOLD);
            let label = format!(
                "{}{} {}",
                if o.modified { "● " } else { "" },
                tianz_ui::type_label(o),
                o.handle
            );
            painter.text(
                p + egui::vec2(12.0, -12.0),
                egui::Align2::LEFT_BOTTOM,
                label,
                egui::FontId::proportional(12.0),
                GOLD,
            );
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
                    .fill(tianz_ui::DIALOG_BG)
                    .inner_margin(10.0)
                    .stroke(egui::Stroke::new(1.0, GOLD_DIM)),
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

/// One label/value row, indented like a property grid.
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
    // Positional arg 1 if it is a real file (macOS also passes `-psn_...`), else
    // the bundled sample inside a `.app`, then the workspace sample.
    let arg = std::env::args().nth(1).map(std::path::PathBuf::from);
    let path = match arg.filter(|p| p.exists() || p.extension().is_some_and(|e| e == "dwg" || e == "dxf")) {
        Some(p) if p.exists() => Some(p),
        _ => tianz::default_sample_dwg(),
    };

    let mut session = Session::empty();
    let mut objects = Vec::new();
    if let Some(path) = &path {
        match open(path) {
            Ok(drawing) => {
                let title = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "drawing".to_string());
                let framed = palpa_cad::preview::model_extents(&drawing);
                let index =
                    session.open_drawing(drawing, &title, Some(path.display().to_string()));
                // `open_drawing` frames the document extents, which here include a
                // block reference parked 13.5 km away whose content we never
                // bridged — the plan would be a speck. Frame what actually draws.
                if !framed.is_empty() {
                    session.docs[index].set_view_quiet(cadcraft_engine::View {
                        center: framed.center(),
                        height: (framed.height() * 1.1).max(1.0),
                    });
                }
                match tianz::load(path) {
                    Ok(list) => {
                        eprintln!("palpa-gui: {} Tianzheng objects", list.len());
                        objects = list;
                    }
                    Err(e) => eprintln!("palpa-gui: Tianzheng decode failed: {e}"),
                }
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
    // The Tianzheng panel replaces CADCraft's generic Drafting/Modeling tool
    // palette; the canvas and status bar stay (Tianzheng itself lives inside an
    // AutoCAD-like host; our own bottom bar plays the Tianzheng command line).
    editor.ui.show_toolsets = false;
    editor.ui.show_palettes = false;
    editor.ui.show_toolbar = false;
    editor.ui.show_command_line = false;
    editor.ui.show_status_bar = false;
    editor.ui.show_file_tabs = false;
    editor.ui.show_viewcube = false;
    // Chinese host UI (like AutoCAD 中文 + 天正): also makes CadApp install a
    // system CJK font for egui, which our Tianzheng panels need as well.
    editor.ui.interface_language = cadcraft_ui_egui::i18n::Preference::Chinese;

    let categories = tianz_ui::catalog();
    let open_category = categories.iter().position(|c| c.name == "墙体");
    // Dev/demo switches for screenshots and the REA regression captures:
    // PALPA_GUI_SELECT=TCH_WALL picks the first object of that class (or handle),
    // PALPA_GUI_DIALOG=wall|opening|column|stair opens its parameter window.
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
    let window = PalpaWindow {
        editor,
        objects,
        categories,
        open_category,
        selected,
        filter: String::new(),
        dialog,
        dialog_rect: None,
        status: "就绪：左侧 428 条天正命令；画布或右侧列表点选对象；底部命令可输入 TgWall/绘制墙体 等，其余转给 CADCraft。"
            .to_string(),
        command_input: String::new(),
        cmd_history: Vec::new(),
        show_history: false,
        frames: 0,
    };

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1440.0, 900.0])
            .with_min_inner_size([900.0, 600.0])
            .with_title("Palpa")
            .with_icon(window_icon()),
        ..Default::default()
    };
    eframe::run_native("Palpa", options, Box::new(|_cc| Ok(Box::new(window))))
}

/// Install a system CJK font into egui (the same approach CADCraft uses, but
/// preferring a single-face TTF: macOS `PingFang.ttc` is a collection that egui
/// renders as tofu).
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

/// The logo as the window/dock icon. `docs/assets/palpa-icon.svg` stays the
/// source of truth; `assets/palpa-icon.png` is that file rendered at 512².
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

/// DWG → `Drawing`, with the same bridge the CLI uses.
fn open(path: &std::path::Path) -> Result<palpa_cad::doc::Drawing, String> {
    let mut reader = acadrust::DwgReader::from_file(path).map_err(|e| e.to_string())?;
    let doc: acadrust::CadDocument = reader.read().map_err(|e| e.to_string())?;
    let mut bridge = palpa_cad::bridge::from_acadrust(&doc);
    bridge
        .drawing
        .header
        .set_str("ACADVER", doc.version.as_str());
    Ok(bridge.drawing)
}
